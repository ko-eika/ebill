//! 认证与个人资料 HTTP 处理器（`/api/auth/*`）及会话中间件 `attach_user`。

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Extension;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::json;

use super::json_response;
use crate::auth::*;
use crate::error::{ApiError, ApiResult};
use crate::models::UserRow;
use crate::state::AppState;
use crate::users::map_user_row;
use crate::util::now_ms;

pub(crate) fn csrf_rejected() -> Response {
    ApiError::new(403, "CSRF_INVALID", "CSRF 校验失败，请刷新页面后重试").into_response()
}

pub async fn attach_user(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let token = read_session_token(req.headers());
    let user = token.as_deref().and_then(|t| {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        resolve_session(&conn, t)
    });
    // 已登录会话的非安全方法必须携带与会话绑定的 X-CSRF-Token（常量时间比较）。
    let is_safe = matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if !is_safe {
        if let (Some(token), Some(_)) = (token.as_deref(), user.as_ref()) {
            let expected = csrf_token_for(token);
            let provided = req
                .headers()
                .get(CSRF_HEADER)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
                return csrf_rejected();
            }
        }
    }
    req.extensions_mut().insert(AuthUser(user));
    next.run(req).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetupReq {
    pub(crate) username: String,
    pub(crate) display_name: Option<String>,
    pub(crate) password: String,
}

#[derive(Deserialize)]
pub(crate) struct LoginReq {
    pub(crate) username: String,
    pub(crate) password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfileReq {
    pub(crate) display_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangePasswordReq {
    pub(crate) current_password: String,
    pub(crate) new_password: String,
}

// ---------- 路由处理 ----------

pub async fn auth_status(State(state): State<AppState>) -> ApiResult<Response> {
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    Ok(json_response(
        200,
        &json!({ "initialized": count > 0 }),
        None,
    ))
}

pub async fn auth_setup(State(state): State<AppState>, body: Bytes) -> ApiResult<Response> {
    let input: SetupReq = crate::validation::parse_json(&body)?;
    let username = crate::validation::validate_username(&input.username)?;
    let password = input.password;
    crate::validation::validate_password(&password, "password")?;
    let display_name = match input.display_name {
        Some(name) => crate::validation::validate_display_name(&name, "displayName")?,
        None => username.clone(),
    };
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| ApiError::internal())??;
    let now = now_ms();
    let id = state.next_id()?;
    let session;
    {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        if count > 0 {
            return Err(ApiError::new(
                409,
                "ALREADY_INITIALIZED",
                "账号已创建，请直接登录",
            ));
        }
        conn.execute(
            "INSERT INTO users (id, username, display_name, password_hash, role, is_active, created_at)
             VALUES (?1, ?2, ?3, ?4, 'admin', 1, ?5)",
            params![id, username, display_name, password_hash, now],
        )?;
        session = create_session(&conn, &id, state.cookie_secure, &state.base_path)?;
    }
    let user = UserRow {
        id,
        username,
        display_name,
        password_hash: String::new(),
        role: "admin".to_string(),
        is_active: 1,
        created_at: now,
    };
    Ok(json_response(
        201,
        &json!({ "user": user.to_public(), "csrfToken": session.csrf_token }),
        Some(session.cookie),
    ))
}

pub async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let input: LoginReq = crate::validation::parse_json(&body)?;
    let username = input.username.trim().to_string();
    if username.is_empty() {
        return Err(ApiError::validation("username", "请输入用户名"));
    }
    if input.password.is_empty() {
        return Err(ApiError::validation("password", "请输入密码"));
    }
    let limiter_key = client_key(&username, &headers);
    if let Some(retry_after) = state.login_limiter.retry_after_secs(&limiter_key) {
        return Err(
            ApiError::new(429, "TOO_MANY_REQUESTS", "登录尝试过于频繁，请稍后再试")
                .with_retry_after(retry_after),
        );
    }
    let user = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT id, username, display_name, password_hash, role, is_active, created_at FROM users WHERE username = ?1",
            params![username],
            map_user_row,
        )
        .optional()?
    };
    let password = input.password;
    let valid = match &user {
        Some(u) => {
            let hash = u.password_hash.clone();
            let candidate = password.clone();
            tokio::task::spawn_blocking(move || verify_password(&candidate, &hash))
                .await
                .map_err(|_| ApiError::internal())?
        }
        None => false,
    };
    let user = match user {
        Some(u) if valid => u,
        _ => {
            state.login_limiter.record_failure(&limiter_key);
            return Err(ApiError::new(
                401,
                "INVALID_CREDENTIALS",
                "用户名或密码错误",
            ));
        }
    };
    if user.is_active != 1 {
        state.login_limiter.record_failure(&limiter_key);
        return Err(ApiError::new(
            403,
            "ACCOUNT_DISABLED",
            "账号已停用，请联系管理员",
        ));
    }
    state.login_limiter.reset(&limiter_key);
    let session = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        create_session(&conn, &user.id, state.cookie_secure, &state.base_path)?
    };
    // 机会式升级：旧 scrypt 哈希在**成功登录后**重写为 argon2id（失败登录不会触发）。
    // 升级失败只告警、不影响本次登录；写回时带原哈希条件，避免覆盖并发修改。
    if needs_rehash(&user.password_hash) {
        let pwd = password.clone();
        match tokio::task::spawn_blocking(move || hash_password(&pwd)).await {
            Ok(Ok(upgraded)) => {
                let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
                match conn.execute(
                    "UPDATE users SET password_hash = ?1 WHERE id = ?2 AND password_hash = ?3",
                    params![upgraded, user.id, user.password_hash],
                ) {
                    Ok(changed) => tracing::info!(
                        user_id = %user.id,
                        changed,
                        "登录成功后把密码哈希升级为 argon2id"
                    ),
                    Err(err) => tracing::warn!(
                        user_id = %user.id,
                        error = %err,
                        "升级密码哈希失败，保留旧哈希"
                    ),
                }
            }
            Ok(Err(err)) => tracing::warn!(
                user_id = %user.id,
                error = ?err,
                "生成 argon2id 哈希失败，保留旧哈希"
            ),
            Err(_) => tracing::warn!(user_id = %user.id, "密码哈希升级任务异常，保留旧哈希"),
        }
    }
    Ok(json_response(
        200,
        &json!({ "user": user.to_public(), "csrfToken": session.csrf_token }),
        Some(session.cookie),
    ))
}

pub async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let cookie = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        clear_session(&conn, &headers, state.cookie_secure, &state.base_path)?
    };
    Ok(json_response(200, &json!({ "ok": true }), Some(cookie)))
}

pub async fn auth_me(
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let csrf_token = read_session_token(&headers)
        .map(|t| csrf_token_for(&t))
        .unwrap_or_default();
    Ok(json_response(
        200,
        &json!({ "user": user, "csrfToken": csrf_token }),
        None,
    ))
}

pub async fn auth_update_me(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: ProfileReq = crate::validation::parse_json(&body)?;
    let display_name =
        crate::validation::validate_display_name(&input.display_name, "displayName")?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    conn.execute(
        "UPDATE users SET display_name = ?1 WHERE id = ?2",
        params![display_name, user.id],
    )?;
    let row = conn.query_row(
        "SELECT id, username, display_name, password_hash, role, is_active, created_at FROM users WHERE id = ?1",
        params![user.id],
        map_user_row,
    )?;
    Ok(json_response(
        200,
        &json!({ "user": row.to_public() }),
        None,
    ))
}

pub async fn auth_change_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: ChangePasswordReq = crate::validation::parse_json(&body)?;
    if input.current_password.is_empty() {
        return Err(ApiError::validation("currentPassword", "请输入当前密码"));
    }
    crate::validation::validate_password(&input.new_password, "newPassword")?;
    let row = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT id, username, display_name, password_hash, role, is_active, created_at FROM users WHERE id = ?1",
            params![user.id],
            map_user_row,
        )?
    };
    let current = input.current_password.clone();
    let stored = row.password_hash.clone();
    let valid = tokio::task::spawn_blocking(move || verify_password(&current, &stored))
        .await
        .map_err(|_| ApiError::internal())?;
    if !valid {
        return Err(ApiError::new(
            400,
            "INVALID_CURRENT_PASSWORD",
            "当前密码不正确",
        ));
    }
    let new_password = input.new_password;
    let new_hash = tokio::task::spawn_blocking(move || hash_password(&new_password))
        .await
        .map_err(|_| ApiError::internal())??;
    let session = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![new_hash, user.id],
        )?;
        conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![user.id])?;
        create_session(&conn, &user.id, state.cookie_secure, &state.base_path)?
    };
    let _ = headers;
    Ok(json_response(
        200,
        &json!({ "ok": true, "csrfToken": session.csrf_token }),
        Some(session.cookie),
    ))
}
