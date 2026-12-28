use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::Extension;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::json;

use crate::auth::{hash_password, map_user_row_full, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::models::{PublicUser, UserRow};
use crate::state::AppState;
use crate::util::{now_ms, sha256_hex};
use crate::validation::{
    check_len, parse_json, validate_display_name, validate_id, validate_password, validate_role,
    validate_username,
};

fn get_user_row(conn: &Connection, id: &str) -> ApiResult<UserRow> {
    conn.query_row(
        "SELECT * FROM users WHERE id = ?1",
        params![id],
        map_user_row_full,
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("USER_NOT_FOUND", "用户不存在"))
}

fn count_active_admins(conn: &Connection) -> ApiResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM users WHERE role = 'admin' AND is_active = 1",
        [],
        |r| r.get(0),
    )?)
}

fn is_unique_violation(err: &rusqlite::Error) -> bool {
    match err {
        rusqlite::Error::SqliteFailure(e, _) => e.code == rusqlite::ErrorCode::ConstraintViolation,
        _ => false,
    }
}

pub async fn directory(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let mut stmt = conn.prepare(
        "SELECT id, username, display_name FROM users WHERE is_active = 1 ORDER BY id ASC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "username": row.get::<_, String>(1)?,
                "displayName": row.get::<_, String>(2)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(crate::auth::json_response(
        200,
        &json!({ "users": rows }),
        None,
    ))
}

pub async fn list_users(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    auth.require_admin()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let mut stmt = conn.prepare("SELECT * FROM users ORDER BY id ASC")?;
    let rows: Vec<PublicUser> = stmt
        .query_map([], map_user_row_full)?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .map(|u| u.to_public())
        .collect();
    Ok(crate::auth::json_response(
        200,
        &json!({ "users": rows }),
        None,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateUserReq {
    username: String,
    display_name: Option<String>,
    password: String,
    role: Option<String>,
}

pub async fn create_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    auth.require_admin()?;
    let input: CreateUserReq = parse_json(&body)?;
    let username = validate_username(&input.username)?;
    let display_name = match input.display_name {
        Some(name) => validate_display_name(&name, "displayName")?,
        None => username.clone(),
    };
    validate_password(&input.password, "password")?;
    let role = validate_role(input.role.as_deref().unwrap_or("user"), "role")?;
    let pwd = input.password;
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&pwd))
        .await
        .map_err(|_| ApiError::internal())??;
    let id = state.next_id()?;
    let now = now_ms();
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let insert_res = conn.execute(
        "INSERT INTO users (id, username, display_name, password_hash, role, is_active, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
        params![id, username, display_name, password_hash, role, now],
    );
    if let Err(err) = insert_res {
        if is_unique_violation(&err) {
            return Err(ApiError::new(409, "USERNAME_TAKEN", "用户名已存在"));
        }
        return Err(err.into());
    }
    let user = get_user_row(&conn, &id)?;
    Ok(crate::auth::json_response(
        201,
        &json!({ "user": user.to_public() }),
        None,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateUserReq {
    display_name: Option<String>,
    role: Option<String>,
    is_active: Option<bool>,
}

pub async fn update_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let self_user = auth.require_admin()?;
    let id = validate_id(&id, "id")?;
    let input: UpdateUserReq = parse_json(&body)?;
    if input.display_name.is_none() && input.role.is_none() && input.is_active.is_none() {
        return Err(ApiError::validation("", "没有需要更新的字段"));
    }
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let target = get_user_row(&conn, &id)?;

    if id == self_user.id && input.is_active == Some(false) {
        return Err(ApiError::new(
            400,
            "CANNOT_DISABLE_SELF",
            "不能停用当前登录账号",
        ));
    }
    if id == self_user.id && input.role.as_deref().map(|r| r != "admin").unwrap_or(false) {
        return Err(ApiError::new(
            400,
            "CANNOT_DEMOTE_SELF",
            "不能取消自己的管理员角色",
        ));
    }
    if let Some(role) = &input.role {
        validate_role(role, "role")?;
    }
    let display_name = match &input.display_name {
        Some(name) => Some(validate_display_name(name, "displayName")?),
        None => None,
    };
    let removing_active_admin = target.role == "admin"
        && target.is_active == 1
        && (input.role.as_deref() == Some("user") || input.is_active == Some(false));
    if removing_active_admin && count_active_admins(&conn)? <= 1 {
        return Err(ApiError::new(
            400,
            "LAST_ADMIN",
            "至少需要保留一名启用状态的管理员",
        ));
    }
    let mut fields: Vec<String> = Vec::new();
    if let Some(name) = &display_name {
        fields.push(format!("display_name = '{}'", name.replace('\'', "''")));
    }
    if let Some(role) = &input.role {
        fields.push(format!("role = '{}'", role.replace('\'', "''")));
    }
    if let Some(active) = input.is_active {
        fields.push(format!("is_active = {}", if active { 1 } else { 0 }));
    }
    if fields.is_empty() {
        return Err(ApiError::validation("", "没有需要更新的字段"));
    }
    conn.execute(
        &format!("UPDATE users SET {} WHERE id = ?1", fields.join(", ")),
        params![id],
    )?;
    if input.is_active == Some(false) {
        conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![id])?;
    }
    let updated = get_user_row(&conn, &id)?;
    Ok(crate::auth::json_response(
        200,
        &json!({ "user": updated.to_public() }),
        None,
    ))
}

#[derive(Deserialize)]
struct ResetPasswordReq {
    password: String,
}

pub async fn reset_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    auth.require_admin()?;
    let id = validate_id(&id, "id")?;
    let input: ResetPasswordReq = parse_json(&body)?;
    validate_password(&input.password, "password")?;
    {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        get_user_row(&conn, &id)?;
    }
    let pwd = input.password;
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&pwd))
        .await
        .map_err(|_| ApiError::internal())??;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    conn.execute(
        "UPDATE users SET password_hash = ?1 WHERE id = ?2",
        params![password_hash, id],
    )?;
    conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![id])?;
    Ok(crate::auth::json_response(
        200,
        &json!({ "ok": true }),
        None,
    ))
}

pub async fn delete_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let self_user = auth.require_admin()?;
    let id = validate_id(&id, "id")?;
    if id == self_user.id {
        return Err(ApiError::new(
            400,
            "CANNOT_DELETE_SELF",
            "不能删除当前登录账号",
        ));
    }
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    get_user_row(&conn, &id)?;
    conn.execute("DELETE FROM users WHERE id = ?1", params![id])?;
    Ok(crate::auth::json_response(
        200,
        &json!({ "ok": true }),
        None,
    ))
}

#[allow(dead_code)]
fn _unused(_: &str) -> String {
    let _ = check_len("", "", 0, 0, "", "");
    let _ = sha256_hex(b"");
    String::new()
}
