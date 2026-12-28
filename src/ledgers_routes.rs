use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::Extension;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::json;

use crate::auth::{json_response, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::ledgers_data::*;
use crate::models::*;
use crate::permissions::{assert_permission, require_ledger_read};
use crate::state::AppState;
use crate::util::{allocate_cents, now_ms, parse_json_array, to_cents};
use crate::validation::*;

fn ledger_response(
    conn: &Connection,
    ledger_id: &str,
    base_path: &str,
    status: u16,
) -> ApiResult<Response> {
    let ledger = build_ledger_json(conn, ledger_id, base_path)?;
    Ok(json_response(status, &json!({ "ledger": ledger }), None))
}

fn get_active_user(conn: &Connection, user_id: &str) -> ApiResult<(String, String)> {
    let row = conn
        .query_row(
            "SELECT id, display_name, is_active FROM users WHERE id = ?1",
            params![user_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    match row {
        Some((id, display_name, 1)) => Ok((id, display_name)),
        _ => Err(ApiError::new(400, "USER_NOT_FOUND", "用户不存在或已停用")),
    }
}

// ---------- 请求结构 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DefaultCategoryReq {
    name: String,
    color: String,
    icon: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LedgerCreateReq {
    name: String,
    description: Option<String>,
    color: Option<String>,
    default_categories: Option<Vec<DefaultCategoryReq>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LedgerUpdateReq {
    name: String,
    description: Option<String>,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemberCreateReq {
    name: Option<String>,
    user_id: Option<String>,
    permission: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemberUpdateReq {
    name: Option<String>,
    #[serde(default)]
    user_id: Nullable<String>,
    permission: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferOwnershipReq {
    user_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CategoryCreateReq {
    name: String,
    color: String,
    icon: Option<String>,
    parent_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CategoryUpdateReq {
    name: String,
    color: String,
    icon: Option<String>,
    #[serde(default)]
    parent_id: Nullable<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaymentDetailReq {
    category_id: String,
    member_id: Option<String>,
    amount: f64,
    paid_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BearerDetailReq {
    member_id: String,
    amount: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BillReq {
    title: String,
    amount: f64,
    date: String,
    payment_details: Vec<PaymentDetailReq>,
    bearer_details: Vec<BearerDetailReq>,
    note: Option<String>,
    attachments: Option<Vec<AttachmentRef>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettlementReq {
    from_member_id: String,
    to_member_id: String,
    amount: f64,
    date: String,
    note: Option<String>,
    attachments: Option<Vec<AttachmentRef>>,
}

// ---------- 账本 ----------

pub async fn list_ledgers(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let ids: Vec<String> = if user.role == "admin" {
        let mut stmt =
            conn.prepare("SELECT id FROM ledgers ORDER BY updated_at DESC, rowid DESC")?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    } else {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT l.id AS id FROM ledgers l
             JOIN ledger_members lm ON lm.ledger_id = l.id
             WHERE lm.user_id = ?1
             ORDER BY l.updated_at DESC, l.rowid DESC",
        )?;
        let rows = stmt
            .query_map(params![user.id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let mut ledgers = Vec::new();
    for id in ids {
        ledgers.push(build_ledger_json(&conn, &id, &state.base_path)?);
    }
    Ok(json_response(200, &json!({ "ledgers": ledgers }), None))
}

pub async fn create_ledger(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: LedgerCreateReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "请输入账本名称")?;
    check_len(
        &name,
        "name",
        1,
        30,
        "请输入账本名称",
        "账本名称最多 30 个字符",
    )?;
    let description = match input.description {
        Some(d) => {
            let v = d.trim().to_string();
            check_len(&v, "description", 0, 120, "", "说明最多 120 个字符")?;
            v
        }
        None => String::new(),
    };
    let color_input = match input.color {
        Some(c) => Some(validate_color(&c, "color", "颜色不能为空")?),
        None => None,
    };
    let mut custom_categories: Vec<(String, String, String)> = Vec::new();
    if let Some(cats) = input.default_categories {
        if cats.len() > 20 {
            return Err(ApiError::validation("defaultCategories", "分类数量过多"));
        }
        for c in cats {
            let cname = trim_required(&c.name, "defaultCategories.name", "请输入分类名称")?;
            check_len(
                &cname,
                "defaultCategories.name",
                1,
                20,
                "请输入分类名称",
                "分类名称最多 20 个字符",
            )?;
            let ccolor = validate_color(&c.color, "defaultCategories.color", "颜色不能为空")?;
            let cicon = c.icon.unwrap_or_default().trim().to_string();
            if cicon.chars().count() > 32 {
                return Err(ApiError::validation("defaultCategories.icon", "图标名过长"));
            }
            custom_categories.push((cname, ccolor, cicon));
        }
    }
    let now = now_ms();
    let ledger_id = state.next_id()?;
    let mut category_ids = Vec::new();
    for _ in 0..(if custom_categories.is_empty() {
        4
    } else {
        custom_categories.len()
    }) {
        category_ids.push(state.next_id()?);
    }
    let owner_member_id = state.next_id()?;
    let count: i64 = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row("SELECT COUNT(*) FROM ledgers", [], |r| r.get(0))?
    };
    let color = color_input
        .unwrap_or_else(|| LEDGER_COLORS[(count as usize) % LEDGER_COLORS.len()].to_string());
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO ledgers (id, name, description, color, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![ledger_id, name, description, color, user.id, now, now],
        )?;
        conn.execute(
            "INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at)
             VALUES (?1, ?2, ?3, ?4, 'owner', 'admin', ?5)",
            params![owner_member_id, ledger_id, user.display_name, user.id, now],
        )?;
        if custom_categories.is_empty() {
            for (i, (cname, ccolor, cicon)) in DEFAULT_CATEGORIES.iter().enumerate() {
                conn.execute(
                    "INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![category_ids[i], ledger_id, cname, ccolor, cicon],
                )?;
            }
        } else {
            for (i, (cname, ccolor, cicon)) in custom_categories.iter().enumerate() {
                conn.execute(
                    "INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
                    params![category_ids[i], ledger_id, cname, ccolor, cicon],
                )?;
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 201)
}

pub async fn update_ledger(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法编辑账本信息")?;
    let input: LedgerUpdateReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "请输入账本名称")?;
    check_len(
        &name,
        "name",
        1,
        30,
        "请输入账本名称",
        "账本名称最多 30 个字符",
    )?;
    let description = match input.description {
        Some(d) => {
            let v = d.trim().to_string();
            check_len(&v, "description", 0, 120, "", "说明最多 120 个字符")?;
            v
        }
        None => String::new(),
    };
    let color = match input.color {
        Some(c) => Some(validate_color(&c, "color", "颜色不能为空")?),
        None => None,
    };
    let now = now_ms();
    conn.execute(
        "UPDATE ledgers SET name = ?1, description = ?2, color = COALESCE(?3, color), updated_at = ?4 WHERE id = ?5",
        params![name, description, color, now, access.ledger.id],
    )?;
    ledger_response(&conn, &access.ledger.id, &state.base_path, 200)
}

pub async fn delete_ledger(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(
        access.can_delete_ledger,
        "只有账本所有者或系统管理员可以删除账本",
    )?;
    let ledger_id = access.ledger.id;
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute("DELETE FROM bills WHERE ledger_id = ?1", params![ledger_id])?;
        conn.execute(
            "DELETE FROM settlements WHERE ledger_id = ?1",
            params![ledger_id],
        )?;
        conn.execute(
            "UPDATE ledger_categories SET parent_id = NULL WHERE ledger_id = ?1",
            params![ledger_id],
        )?;
        conn.execute(
            "DELETE FROM ledger_categories WHERE ledger_id = ?1",
            params![ledger_id],
        )?;
        conn.execute(
            "DELETE FROM ledger_members WHERE ledger_id = ?1",
            params![ledger_id],
        )?;
        conn.execute("DELETE FROM ledgers WHERE id = ?1", params![ledger_id])?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    Ok(json_response(200, &json!({ "ok": true }), None))
}

// ---------- 成员 ----------

pub async fn add_member(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(
        access.can_manage_members,
        "只有账本所有者或系统管理员可以管理成员",
    )?;
    let input: MemberCreateReq = parse_json(&body)?;
    let ledger_id = access.ledger.id.clone();
    let mut bound_user: Option<(String, String)> = None;
    if let Some(uid) = input
        .user_id
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let target = get_active_user(&conn, uid)?;
        if find_member_by_user_id(&conn, &ledger_id, &target.0)?.is_some() {
            return Err(ApiError::new(
                409,
                "USER_ALREADY_MEMBER",
                "该用户已绑定为账本成员",
            ));
        }
        bound_user = Some(target);
    }
    let raw_name = input.name.unwrap_or_default().trim().to_string();
    if raw_name.chars().count() > 20 {
        return Err(ApiError::validation("name", "成员名称最多 20 个字符"));
    }
    let name = if !raw_name.is_empty() {
        raw_name
    } else if let Some((_, display)) = &bound_user {
        display.clone()
    } else {
        String::new()
    };
    if name.is_empty() {
        return Err(ApiError::invalid_input("请输入成员名称"));
    }
    let requested_permission = match input.permission {
        Some(p) => validate_permission(&p, "permission")?,
        None => "write".to_string(),
    };
    let permission = if bound_user.is_some() {
        requested_permission
    } else {
        "write".to_string()
    };
    let member_id = state.next_id()?;
    let now = now_ms();
    let bound_id = bound_user.as_ref().map(|u| u.0.clone());
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at)
             VALUES (?1, ?2, ?3, ?4, 'member', ?5, ?6)",
            params![member_id, ledger_id, name, bound_id, permission, now],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 201)
}

pub async fn update_member(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, member_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(
        access.can_manage_members,
        "只有账本所有者或系统管理员可以管理成员",
    )?;
    let ledger_id = access.ledger.id.clone();
    let input: MemberUpdateReq = parse_json(&body)?;
    let member = get_member_row(&conn, &ledger_id, &member_id)?;
    if member.role == "owner" {
        let name = input.name.unwrap_or_default().trim().to_string();
        if name.is_empty() {
            return Err(ApiError::invalid_input("请输入成员名称"));
        }
        if name.chars().count() > 20 {
            return Err(ApiError::validation("name", "成员名称最多 20 个字符"));
        }
        conn.execute(
            "UPDATE ledger_members SET name = ?1 WHERE id = ?2",
            params![name, member.id],
        )?;
        touch_ledger(&conn, &ledger_id, now_ms())?;
        return ledger_response(&conn, &ledger_id, &state.base_path, 200);
    }
    let name = match input.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::invalid_input("请输入成员名称"));
            }
            if trimmed.chars().count() > 20 {
                return Err(ApiError::validation("name", "成员名称最多 20 个字符"));
            }
            trimmed
        }
        None => member.name.clone(),
    };
    let mut next_user_id: Option<String> = member.user_id.clone();
    match &input.user_id {
        Nullable::Null => next_user_id = None,
        Nullable::Value(uid) => {
            let target = get_active_user(&conn, uid)?;
            if let Some(existing) = find_member_by_user_id(&conn, &ledger_id, &target.0)? {
                if existing.id != member.id {
                    return Err(ApiError::new(
                        409,
                        "USER_ALREADY_MEMBER",
                        "该用户已绑定为账本成员",
                    ));
                }
            }
            next_user_id = Some(target.0);
        }
        Nullable::Absent => {}
    }
    let permission = if next_user_id.is_none() {
        "write".to_string()
    } else {
        match input.permission {
            Some(p) => validate_permission(&p, "permission")?,
            None => member.permission.clone(),
        }
    };
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "UPDATE ledger_members SET name = ?1, user_id = ?2, permission = ?3 WHERE id = ?4",
            params![name, next_user_id, permission, member.id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

pub async fn remove_member(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, member_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(
        access.can_manage_members,
        "只有账本所有者或系统管理员可以管理成员",
    )?;
    let ledger_id = access.ledger.id.clone();
    let member = get_member_row(&conn, &ledger_id, &member_id)?;
    if member.role == "owner" {
        return Err(ApiError::new(
            400,
            "CANNOT_REMOVE_OWNER",
            "不能移除账本所有者",
        ));
    }
    let owner = get_owner_member(&conn, &ledger_id)?;
    let now = now_ms();
    let mut stmt = conn.prepare(&format!("{BILL_SELECT} WHERE ledger_id = ?1"))?;
    let bills: Vec<BillRow> = stmt
        .query_map(params![ledger_id], map_bill_row)?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "DELETE FROM settlements WHERE ledger_id = ?1 AND (from_member_id = ?2 OR to_member_id = ?2)",
            params![ledger_id, member.id],
        )?;
        for bill in &bills {
            let mut changed = false;
            let old_bearers: Vec<BearerDetailStored> = parse_json_array(Some(&bill.bearer_ids));
            let mut bearers: Vec<BearerDetailStored> = old_bearers
                .iter()
                .filter(|entry| entry.member_id != member.id)
                .cloned()
                .collect();
            if bearers.len() != old_bearers.len() {
                changed = true;
                if bearers.is_empty() {
                    bearers = vec![BearerDetailStored {
                        member_id: owner.id.clone(),
                        amount_cents: bill.amount_cents,
                    }];
                } else {
                    let weights: Vec<f64> = bearers.iter().map(|b| b.amount_cents as f64).collect();
                    let shares = allocate_cents(bill.amount_cents, &weights);
                    for (i, b) in bearers.iter_mut().enumerate() {
                        b.amount_cents = shares[i];
                    }
                }
            }
            let old_payments: Vec<PaymentDetailStored> = parse_json_array(Some(&bill.payers));
            let mut payments = old_payments.clone();
            if old_payments
                .iter()
                .any(|p| p.member_id.as_deref() == Some(member.id.as_str()))
            {
                changed = true;
                for p in payments.iter_mut() {
                    if p.member_id.as_deref() == Some(member.id.as_str()) {
                        p.member_id = None;
                        p.paid_at = None;
                    }
                }
            }
            if !changed {
                continue;
            }
            conn.execute(
                "UPDATE bills SET bearer_ids = ?1, payers = ?2, bearer_weights = NULL, updated_at = ?3 WHERE id = ?4",
                params![
                    serde_json::to_string(&bearers).unwrap_or_else(|_| "[]".to_string()),
                    serde_json::to_string(&payments).unwrap_or_else(|_| "[]".to_string()),
                    now,
                    bill.id
                ],
            )?;
        }
        conn.execute(
            "DELETE FROM ledger_members WHERE id = ?1",
            params![member.id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

pub async fn transfer_ownership(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(
        access.can_transfer_ownership,
        "只有账本所有者或系统管理员可以转让所有权",
    )?;
    let ledger_id = access.ledger.id.clone();
    let input: TransferOwnershipReq = parse_json(&body)?;
    let target_user = get_active_user(&conn, input.user_id.trim())?;
    let owner = get_owner_member(&conn, &ledger_id)?;
    if owner.user_id.as_deref() == Some(target_user.0.as_str()) {
        return Err(ApiError::new(
            400,
            "ALREADY_OWNER",
            "该用户已经是账本所有者",
        ));
    }
    let now = now_ms();
    let target_member = find_member_by_user_id(&conn, &ledger_id, &target_user.0)?;
    let new_target_id = if target_member.is_none() {
        Some(state.next_id()?)
    } else {
        None
    };
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        let target_id = match &target_member {
            Some(m) => m.id.clone(),
            None => {
                let tid = new_target_id.clone().unwrap();
                conn.execute(
                    "INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at)
                     VALUES (?1, ?2, ?3, ?4, 'member', 'admin', ?5)",
                    params![tid, ledger_id, target_user.1, target_user.0, now],
                )?;
                tid
            }
        };
        conn.execute(
            "UPDATE ledger_members SET role = 'member', permission = 'admin' WHERE id = ?1",
            params![owner.id],
        )?;
        conn.execute(
            "UPDATE ledger_members SET role = 'owner', permission = 'admin' WHERE id = ?1",
            params![target_id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

// ---------- 分类 ----------

fn assert_sibling_name_free(
    conn: &Connection,
    ledger_id: &str,
    parent_id: Option<&str>,
    name: &str,
    exclude_id: Option<&str>,
) -> ApiResult<()> {
    let row: Option<String> = match parent_id {
        None => conn
            .query_row(
                "SELECT id FROM ledger_categories WHERE ledger_id = ?1 AND parent_id IS NULL AND name = ?2",
                params![ledger_id, name],
                |r| r.get(0),
            )
            .optional()?,
        Some(pid) => conn
            .query_row(
                "SELECT id FROM ledger_categories WHERE ledger_id = ?1 AND parent_id = ?2 AND name = ?3",
                params![ledger_id, pid, name],
                |r| r.get(0),
            )
            .optional()?,
    };
    if let Some(id) = row {
        if exclude_id.map(|e| e != id).unwrap_or(true) {
            return Err(ApiError::new(
                400,
                "CATEGORY_NAME_EXISTS",
                "同级下已存在同名分类",
            ));
        }
    }
    Ok(())
}

pub async fn add_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_categories, "当前权限不足，无法管理分类")?;
    let ledger_id = access.ledger.id.clone();
    let input: CategoryCreateReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "请输入分类名称")?;
    check_len(
        &name,
        "name",
        1,
        20,
        "请输入分类名称",
        "分类名称最多 20 个字符",
    )?;
    let color = validate_color(&input.color, "color", "颜色不能为空")?;
    let icon = input.icon.unwrap_or_default().trim().to_string();
    if icon.chars().count() > 32 {
        return Err(ApiError::validation("icon", "图标名过长"));
    }
    let parent_id = input
        .parent_id
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    if let Some(pid) = &parent_id {
        get_category_row(&conn, &ledger_id, pid)?;
    }
    assert_sibling_name_free(&conn, &ledger_id, parent_id.as_deref(), &name, None)?;
    let category_id = state.next_id()?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![category_id, ledger_id, name, color, icon, parent_id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 201)
}

pub async fn update_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, category_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_categories, "当前权限不足，无法管理分类")?;
    let ledger_id = access.ledger.id.clone();
    let input: CategoryUpdateReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "请输入分类名称")?;
    check_len(
        &name,
        "name",
        1,
        20,
        "请输入分类名称",
        "分类名称最多 20 个字符",
    )?;
    let color = validate_color(&input.color, "color", "颜色不能为空")?;
    let icon = input.icon.unwrap_or_default().trim().to_string();
    if icon.chars().count() > 32 {
        return Err(ApiError::validation("icon", "图标名过长"));
    }
    let category = get_category_row(&conn, &ledger_id, &category_id)?;
    let parent_id: Option<String> = match &input.parent_id {
        Nullable::Absent => category.parent_id.clone(),
        Nullable::Null => None,
        Nullable::Value(p) => {
            let trimmed = p.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }
    };
    if let Some(pid) = &parent_id {
        get_category_row(&conn, &ledger_id, pid)?;
        let mut cursor: Option<String> = Some(pid.clone());
        while let Some(cid) = cursor {
            if cid == category.id {
                return Err(ApiError::new(
                    400,
                    "CATEGORY_CYCLE",
                    "不能将分类移动到自身或其子分类下",
                ));
            }
            cursor = conn
                .query_row(
                    "SELECT parent_id FROM ledger_categories WHERE ledger_id = ?1 AND id = ?2",
                    params![ledger_id, cid],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
        }
    }
    assert_sibling_name_free(
        &conn,
        &ledger_id,
        parent_id.as_deref(),
        &name,
        Some(&category.id),
    )?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "UPDATE ledger_categories SET name = ?1, color = ?2, icon = ?3, parent_id = ?4 WHERE id = ?5",
            params![name, color, icon, parent_id, category.id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

pub async fn delete_category(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, category_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_categories, "当前权限不足，无法管理分类")?;
    let ledger_id = access.ledger.id.clone();
    let category = get_category_row(&conn, &ledger_id, &category_id)?;
    let child: Option<String> = conn
        .query_row(
            "SELECT id FROM ledger_categories WHERE parent_id = ?1 LIMIT 1",
            params![category.id],
            |r| r.get(0),
        )
        .optional()?;
    let mut used = false;
    {
        let mut stmt = conn.prepare("SELECT payers FROM bills WHERE ledger_id = ?1")?;
        let rows = stmt.query_map(params![ledger_id], |r| r.get::<_, String>(0))?;
        for row in rows {
            let raw = row?;
            let items: Vec<PaymentDetailStored> = parse_json_array(Some(&raw));
            if items.iter().any(|p| p.category_id == category.id) {
                used = true;
                break;
            }
        }
    }
    if child.is_some() || used {
        return Err(ApiError::new(
            400,
            "CATEGORY_IN_USE",
            "该分类下还有账目或子分类，无法删除",
        ));
    }
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "DELETE FROM ledger_categories WHERE id = ?1",
            params![category.id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

// ---------- 账目 ----------

struct BuiltBillFields {
    title: String,
    amount_cents: i64,
    category_id: String,
    date: String,
    payments_json: String,
    bearers_json: String,
    note: String,
    attachments_json: String,
}

fn validate_bill_input(
    input: &BillReq,
) -> ApiResult<(String, f64, String, String, Vec<AttachmentRef>)> {
    let title = trim_required(&input.title, "title", "请输入名称")?;
    check_len(&title, "title", 1, 60, "请输入名称", "名称最多 60 个字符")?;
    let amount = validate_amount(input.amount, "amount")?;
    let date = validate_date(&input.date, "date")?;
    if input.payment_details.is_empty() {
        return Err(ApiError::validation(
            "paymentDetails",
            "请至少添加一条付款明细",
        ));
    }
    if input.payment_details.len() > 200 {
        return Err(ApiError::validation("paymentDetails", "付款明细过多"));
    }
    if input.bearer_details.is_empty() {
        return Err(ApiError::validation(
            "bearerDetails",
            "请至少添加一条承担明细",
        ));
    }
    if input.bearer_details.len() > 200 {
        return Err(ApiError::validation("bearerDetails", "承担明细过多"));
    }
    let note = input.note.clone().unwrap_or_default();
    validate_note(&note, "note")?;
    let attachments = validate_attachments(input.attachments.clone(), "attachments")?;
    Ok((title, amount, date, note.trim().to_string(), attachments))
}

fn build_bill_fields(
    conn: &Connection,
    state: &AppState,
    ledger_id: &str,
    input: &BillReq,
) -> ApiResult<BuiltBillFields> {
    let (title, amount, date, note, attachment_refs) = validate_bill_input(input)?;
    let amount_cents = to_cents(amount);
    let member_ids = get_ledger_member_ids(conn, ledger_id)?;
    let mut payments: Vec<PaymentDetailStored> = Vec::new();
    for entry in &input.payment_details {
        validate_id(&entry.category_id, "paymentDetails.categoryId")?;
        get_category_row(conn, ledger_id, &entry.category_id)?;
        validate_amount(entry.amount, "paymentDetails.amount")?;
        let member_id = entry.member_id.clone();
        if let Some(mid) = &member_id {
            if !member_ids.contains(mid) {
                return Err(ApiError::new(400, "INVALID_MEMBER", "付款人不存在"));
            }
        }
        let paid_at = match &entry.paid_at {
            Some(s) => Some(validate_paid_at(s, "paymentDetails.paidAt")?),
            None => None,
        };
        if member_id.is_some() && paid_at.is_none() {
            return Err(ApiError::invalid_input("请填写付款日期"));
        }
        payments.push(PaymentDetailStored {
            id: state.next_id()?,
            category_id: entry.category_id.clone(),
            member_id: member_id.clone(),
            amount_cents: to_cents(entry.amount),
            paid_at: if member_id.is_some() { paid_at } else { None },
        });
    }
    let payment_total: i64 = payments.iter().map(|p| p.amount_cents).sum();
    if payment_total != amount_cents {
        return Err(ApiError::invalid_input("付款明细金额合计需等于账目金额"));
    }
    let mut bearer_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut bearers: Vec<BearerDetailStored> = Vec::new();
    for entry in &input.bearer_details {
        validate_id(&entry.member_id, "bearerDetails.memberId")?;
        validate_amount(entry.amount, "bearerDetails.amount")?;
        if !member_ids.contains(&entry.member_id) {
            return Err(ApiError::new(400, "INVALID_MEMBER", "承担人不存在"));
        }
        if !bearer_seen.insert(entry.member_id.clone()) {
            return Err(ApiError::new(400, "INVALID_MEMBER", "承担人不能重复"));
        }
        bearers.push(BearerDetailStored {
            member_id: entry.member_id.clone(),
            amount_cents: to_cents(entry.amount),
        });
    }
    let bearer_total: i64 = bearers.iter().map(|b| b.amount_cents).sum();
    if bearer_total != amount_cents {
        return Err(ApiError::invalid_input("承担明细金额合计需等于账目金额"));
    }
    let attachments = resolve_attachments(
        conn,
        ledger_id,
        &attachment_refs,
        now_ms(),
        &state.base_path,
    )?;
    Ok(BuiltBillFields {
        title,
        amount_cents,
        category_id: payments[0].category_id.clone(),
        date,
        payments_json: serde_json::to_string(&payments).unwrap_or_else(|_| "[]".to_string()),
        bearers_json: serde_json::to_string(&bearers).unwrap_or_else(|_| "[]".to_string()),
        note,
        attachments_json: serde_json::to_string(&attachments).unwrap_or_else(|_| "[]".to_string()),
    })
}

pub async fn add_bill(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: BillReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理账目")?;
    let ledger_id = access.ledger.id.clone();
    let fields = build_bill_fields(&conn, &state, &ledger_id, &input)?;
    let now = now_ms();
    let bill_id = state.next_id()?;
    let created_by = current_member_id(&conn, &ledger_id, &user.id)?;
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO bills (id, ledger_id, title, amount_cents, category_id, date, payers,
                bearer_ids, bearer_weights, note, attachments, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10, ?11, ?12, ?13)",
            params![
                bill_id,
                ledger_id,
                fields.title,
                fields.amount_cents,
                fields.category_id,
                fields.date,
                fields.payments_json,
                fields.bearers_json,
                fields.note,
                fields.attachments_json,
                created_by,
                now,
                now
            ],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 201)
}

pub async fn update_bill(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, bill_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: BillReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理账目")?;
    let ledger_id = access.ledger.id.clone();
    let bill = get_bill_row(&conn, &ledger_id, &bill_id)?;
    let fields = build_bill_fields(&conn, &state, &ledger_id, &input)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "UPDATE bills SET title = ?1, amount_cents = ?2, category_id = ?3, date = ?4, payers = ?5,
                bearer_ids = ?6, bearer_weights = NULL, note = ?7, attachments = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                fields.title,
                fields.amount_cents,
                fields.category_id,
                fields.date,
                fields.payments_json,
                fields.bearers_json,
                fields.note,
                fields.attachments_json,
                now,
                bill.id
            ],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

pub async fn delete_bill(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, bill_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理账目")?;
    let ledger_id = access.ledger.id.clone();
    let bill = get_bill_row(&conn, &ledger_id, &bill_id)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute("DELETE FROM bills WHERE id = ?1", params![bill.id])?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

// ---------- 转账记录（结算） ----------

struct BuiltSettlementFields {
    from_member_id: String,
    to_member_id: String,
    amount_cents: i64,
    date: String,
    note: String,
    attachments_json: String,
}

fn validate_settlement_input(
    input: &SettlementReq,
) -> ApiResult<(String, String, f64, String, String, Vec<AttachmentRef>)> {
    validate_id(&input.from_member_id, "fromMemberId")?;
    validate_id(&input.to_member_id, "toMemberId")?;
    let amount = validate_amount(input.amount, "amount")?;
    let date = validate_date(&input.date, "date")?;
    let note = input.note.clone().unwrap_or_default();
    validate_note(&note, "note")?;
    let attachments = validate_attachments(input.attachments.clone(), "attachments")?;
    Ok((
        input.from_member_id.clone(),
        input.to_member_id.clone(),
        amount,
        date,
        note.trim().to_string(),
        attachments,
    ))
}

fn build_settlement_fields(
    conn: &Connection,
    state: &AppState,
    ledger_id: &str,
    input: &SettlementReq,
) -> ApiResult<BuiltSettlementFields> {
    let (from_member_id, to_member_id, amount, date, note, attachment_refs) =
        validate_settlement_input(input)?;
    if from_member_id == to_member_id {
        return Err(ApiError::new(
            400,
            "INVALID_SETTLEMENT",
            "转账人与收款人不能是同一成员",
        ));
    }
    get_member_row(conn, ledger_id, &from_member_id)?;
    get_member_row(conn, ledger_id, &to_member_id)?;
    let attachments = resolve_attachments(
        conn,
        ledger_id,
        &attachment_refs,
        now_ms(),
        &state.base_path,
    )?;
    Ok(BuiltSettlementFields {
        from_member_id,
        to_member_id,
        amount_cents: to_cents(amount),
        date,
        note,
        attachments_json: serde_json::to_string(&attachments).unwrap_or_else(|_| "[]".to_string()),
    })
}

pub async fn add_settlement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: SettlementReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理转账记录")?;
    let ledger_id = access.ledger.id.clone();
    let fields = build_settlement_fields(&conn, &state, &ledger_id, &input)?;
    let now = now_ms();
    let settlement_id = state.next_id()?;
    let created_by = current_member_id(&conn, &ledger_id, &user.id)?;
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO settlements (id, ledger_id, from_member_id, to_member_id, amount_cents, date, note, attachments, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                settlement_id,
                ledger_id,
                fields.from_member_id,
                fields.to_member_id,
                fields.amount_cents,
                fields.date,
                fields.note,
                fields.attachments_json,
                created_by,
                now,
                now
            ],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 201)
}

pub async fn update_settlement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, settlement_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: SettlementReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理转账记录")?;
    let ledger_id = access.ledger.id.clone();
    let settlement = get_settlement_row(&conn, &ledger_id, &settlement_id)?;
    let fields = build_settlement_fields(&conn, &state, &ledger_id, &input)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "UPDATE settlements SET from_member_id = ?1, to_member_id = ?2, amount_cents = ?3, date = ?4, note = ?5,
                attachments = ?6, updated_at = ?7 WHERE id = ?8",
            params![
                fields.from_member_id,
                fields.to_member_id,
                fields.amount_cents,
                fields.date,
                fields.note,
                fields.attachments_json,
                now,
                settlement.id
            ],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}

pub async fn delete_settlement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, settlement_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理转账记录")?;
    let ledger_id = access.ledger.id.clone();
    let settlement = get_settlement_row(&conn, &ledger_id, &settlement_id)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "DELETE FROM settlements WHERE id = ?1",
            params![settlement.id],
        )?;
        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    ledger_response(&conn, &ledger_id, &state.base_path, 200)
}
