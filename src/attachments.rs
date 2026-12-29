use std::collections::HashMap;
use std::path::PathBuf;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Extension;
use base64::Engine as _;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::json;
use tokio_util::io::ReaderStream;

use crate::auth::{json_response, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::ledgers_data::*;
use crate::models::*;
use crate::permissions::{assert_permission, require_ledger_read};
use crate::state::AppState;
use crate::util::{now_ms, parse_json_array, sha256_hex};
use crate::validation::{
    check_len, parse_json, trim_required, validate_id, AttachmentRef, Nullable,
};

const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

fn decode_upload_data(data: &str) -> ApiResult<Vec<u8>> {
    let base64_str = if data.starts_with("data:") {
        match data.find(";base64,") {
            Some(idx) => &data[idx + 8..],
            None => data,
        }
    } else {
        data
    };
    let cleaned: String = base64_str.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(cleaned.as_bytes()))
        .map_err(|_| ApiError::new(400, "INVALID_FILE", "文件内容不合法"))?;
    if bytes.is_empty() {
        return Err(ApiError::new(400, "INVALID_FILE", "文件内容为空"));
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(ApiError::new(
            413,
            "FILE_TOO_LARGE",
            "文件过大（最大 10MB）",
        ));
    }
    Ok(bytes)
}

fn attachment_to_json(
    row: &LedgerAttachmentRow,
    usage_count: i64,
    base_path: &str,
) -> serde_json::Value {
    json!({
        "id": row.upload_id,
        "name": row.name,
        "size": row.upload_size,
        "type": row.upload_type,
        "url": crate::config::upload_url(base_path, &row.upload_id),
        "folderId": row.folder_id,
        "createdAt": row.created_at,
        "updatedAt": row.updated_at,
        "usageCount": usage_count,
    })
}

fn folder_to_json(id: &str, name: &str, created_at: i64) -> serde_json::Value {
    json!({ "id": id, "name": name, "createdAt": created_at })
}

#[derive(Debug, Clone)]
struct FolderRow {
    id: String,
    name: String,
    created_at: i64,
}

fn get_folder_row(
    conn: &rusqlite::Connection,
    ledger_id: &str,
    folder_id: &str,
) -> ApiResult<FolderRow> {
    conn.query_row(
        "SELECT id, name, created_at FROM ledger_attachment_folders WHERE ledger_id = ?1 AND id = ?2",
        params![ledger_id, folder_id],
        |r| {
            Ok(FolderRow {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("FOLDER_NOT_FOUND", "文件夹不存在"))
}

fn get_attachment_joined(
    conn: &rusqlite::Connection,
    ledger_id: &str,
    attachment_id: &str,
) -> ApiResult<LedgerAttachmentRow> {
    get_ledger_attachment_with_upload(conn, ledger_id, attachment_id)?
        .ok_or_else(|| ApiError::not_found("ATTACHMENT_NOT_FOUND", "附件不存在"))
}

fn usage_counts_of(
    conn: &rusqlite::Connection,
    ledger_id: &str,
) -> ApiResult<HashMap<String, i64>> {
    let mut counts: HashMap<String, i64> = HashMap::new();
    for table in ["bills", "settlements"] {
        let mut stmt = conn.prepare(&format!(
            "SELECT attachments FROM {table} WHERE ledger_id = ?1"
        ))?;
        let rows = stmt.query_map(params![ledger_id], |r| r.get::<_, String>(0))?;
        for row in rows {
            let raw = row?;
            let items = parse_json_array::<serde_json::Value>(Some(&raw));
            for item in items {
                if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                    *counts.entry(id.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    Ok(counts)
}

fn usage_count_of(
    conn: &rusqlite::Connection,
    ledger_id: &str,
    attachment_id: &str,
) -> ApiResult<i64> {
    Ok(usage_counts_of(conn, ledger_id)?
        .get(attachment_id)
        .copied()
        .unwrap_or(0))
}

// ---------- 请求结构 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentUploadReq {
    name: String,
    #[serde(rename = "type")]
    mime_type: Option<String>,
    data: String,
    folder_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentUpdateReq {
    name: Option<String>,
    #[serde(default)]
    folder_id: Nullable<String>,
}

#[derive(Deserialize)]
struct FolderReq {
    name: String,
}

// ---------- 附件库 ----------

pub async fn list_attachments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    let ledger_id = access.ledger.id.clone();
    let mut folder_stmt = conn.prepare(
        "SELECT id, name, created_at FROM ledger_attachment_folders
         WHERE ledger_id = ?1 ORDER BY name COLLATE NOCASE ASC, created_at ASC",
    )?;
    let folders: Vec<serde_json::Value> = folder_stmt
        .query_map(params![ledger_id], |r| {
            Ok(FolderRow {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .map(|f| folder_to_json(&f.id, &f.name, f.created_at))
        .collect();
    let mut att_stmt = conn.prepare(&format!(
        "{JOINED_ATTACHMENT_SELECT} WHERE la.ledger_id = ?1 ORDER BY la.created_at DESC, la.rowid DESC"
    ))?;
    let rows: Vec<LedgerAttachmentRow> = att_stmt
        .query_map(params![ledger_id], map_joined_attachment)?
        .collect::<Result<Vec<_>, _>>()?;
    let usage = usage_counts_of(&conn, &ledger_id)?;
    let attachments: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            attachment_to_json(
                row,
                usage.get(&row.upload_id).copied().unwrap_or(0),
                &state.base_path,
            )
        })
        .collect();
    Ok(json_response(
        200,
        &json!({ "folders": folders, "attachments": attachments }),
        None,
    ))
}

pub async fn upload_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: AttachmentUploadReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "文件名不能为空")?;
    check_len(&name, "name", 1, 255, "文件名不能为空", "文件名过长")?;
    if let Some(t) = &input.mime_type {
        if t.chars().count() > 120 {
            return Err(ApiError::validation("type", "文件类型过长"));
        }
    }
    if input.data.is_empty() {
        return Err(ApiError::validation("data", "文件内容为空"));
    }
    let folder_id = input
        .folder_id
        .as_ref()
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty());
    if let Some(fid) = &folder_id {
        validate_id(fid, "folderId")?;
    }
    let bytes = decode_upload_data(&input.data)?;
    let sha256 = sha256_hex(&bytes);
    let now = now_ms();
    let uploads_dir = state.uploads_dir();

    // 先在锁内处理去重/文件夹/插入，避免持锁写文件太久也可接受（文件<=10MB 本地）
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_write, "当前权限不足，无法管理附件")?;
    let ledger_id = access.ledger.id.clone();
    if let Some(fid) = &folder_id {
        get_folder_row(&conn, &ledger_id, fid)?;
    }
    let existing = conn
        .query_row(
            &format!(
                "{JOINED_ATTACHMENT_SELECT} WHERE la.ledger_id = ?1 AND u.sha256 = ?2 ORDER BY la.created_at ASC LIMIT 1"
            ),
            params![ledger_id, sha256],
            map_joined_attachment,
        )
        .optional()?;
    if let Some(row) = existing {
        let usage = usage_count_of(&conn, &ledger_id, &row.upload_id)?;
        return Ok(json_response(
            200,
            &json!({ "attachment": attachment_to_json(&row, usage, &state.base_path), "duplicate": true }),
            None,
        ));
    }
    std::fs::create_dir_all(&uploads_dir)?;
    let upload_id = state.next_id()?;
    let mime = input
        .mime_type
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("application/octet-stream")
        .to_string();
    std::fs::write(uploads_dir.join(&upload_id), &bytes)?;
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO uploads (id, name, type, size, path, uploaded_by, created_at, sha256)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                upload_id,
                name,
                mime,
                bytes.len() as i64,
                upload_id,
                user.id,
                now,
                sha256
            ],
        )?;
        conn.execute(
            "INSERT INTO ledger_attachments (ledger_id, upload_id, name, folder_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![ledger_id, upload_id, name, folder_id, now, now],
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
            let _ = std::fs::remove_file(uploads_dir.join(&upload_id));
            return Err(e);
        }
    }
    let row = get_ledger_attachment_with_upload(&conn, &ledger_id, &upload_id)?
        .ok_or_else(ApiError::internal)?;
    Ok(json_response(
        201,
        &json!({ "attachment": attachment_to_json(&row, 0, &state.base_path), "duplicate": false }),
        None,
    ))
}

pub async fn update_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, attachment_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: AttachmentUpdateReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_attachments, "当前权限不足，无法管理附件")?;
    let ledger_id = access.ledger.id.clone();
    let row = get_attachment_joined(&conn, &ledger_id, &attachment_id)?;
    let name = match input.name {
        Some(n) => {
            let trimmed = trim_required(&n, "name", "文件名不能为空")?;
            check_len(&trimmed, "name", 1, 255, "文件名不能为空", "文件名过长")?;
            trimmed
        }
        None => row.name.clone(),
    };
    let mut folder_id = row.folder_id.clone();
    match &input.folder_id {
        Nullable::Absent => {}
        Nullable::Null => folder_id = None,
        Nullable::Value(fid) => {
            let trimmed = fid.trim().to_string();
            if trimmed.is_empty() {
                return Err(ApiError::validation("folderId", "文件夹 ID 不合法"));
            }
            get_folder_row(&conn, &ledger_id, &trimmed)?;
            folder_id = Some(trimmed);
        }
    }
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "UPDATE ledger_attachments SET name = ?1, folder_id = ?2, updated_at = ?3
             WHERE ledger_id = ?4 AND upload_id = ?5",
            params![name, folder_id, now, ledger_id, attachment_id],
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
    let updated = get_attachment_joined(&conn, &ledger_id, &attachment_id)?;
    let usage = usage_count_of(&conn, &ledger_id, &attachment_id)?;
    Ok(json_response(
        200,
        &json!({ "attachment": attachment_to_json(&updated, usage, &state.base_path) }),
        None,
    ))
}

pub async fn delete_attachment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, attachment_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_attachments, "当前权限不足，无法管理附件")?;
    let ledger_id = access.ledger.id.clone();
    let row = get_attachment_joined(&conn, &ledger_id, &attachment_id)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        for table in ["bills", "settlements"] {
            let rows: Vec<(String, String)> = {
                let mut stmt = conn.prepare(&format!(
                    "SELECT id, attachments FROM {table} WHERE ledger_id = ?1"
                ))?;
                let mapped = stmt.query_map(params![ledger_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                mapped.collect::<Result<Vec<_>, _>>()?
            };
            for (record_id, attachments) in rows {
                let items = parse_json_array::<serde_json::Value>(Some(&attachments));
                let filtered: Vec<serde_json::Value> = items
                    .iter()
                    .filter(|item| {
                        item.get("id").and_then(|v| v.as_str()) != Some(attachment_id.as_str())
                    })
                    .cloned()
                    .collect();
                if filtered.len() == items.len() {
                    continue;
                }
                conn.execute(
                    &format!("UPDATE {table} SET attachments = ?1, updated_at = ?2 WHERE id = ?3"),
                    params![
                        serde_json::to_string(&filtered).unwrap_or_else(|_| "[]".to_string()),
                        now,
                        record_id
                    ],
                )?;
            }
        }
        conn.execute(
            "DELETE FROM ledger_attachments WHERE ledger_id = ?1 AND upload_id = ?2",
            params![ledger_id, attachment_id],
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
    let still_used: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM ledger_attachments WHERE upload_id = ?1 LIMIT 1",
            params![attachment_id],
            |r| r.get(0),
        )
        .optional()?;
    if still_used.is_none() {
        conn.execute("DELETE FROM uploads WHERE id = ?1", params![attachment_id])?;
        let file_path = state.uploads_dir().join(&row.upload_path);
        let _ = std::fs::remove_file(file_path);
    }
    Ok(json_response(200, &json!({ "ok": true }), None))
}

// ---------- 附件文件夹 ----------

pub async fn create_folder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: FolderReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "请输入文件夹名称")?;
    check_len(
        &name,
        "name",
        1,
        40,
        "请输入文件夹名称",
        "文件夹名称最多 40 个字符",
    )?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_attachments, "当前权限不足，无法管理附件")?;
    let ledger_id = access.ledger.id.clone();
    let duplicate: Option<String> = conn
        .query_row(
            "SELECT id FROM ledger_attachment_folders WHERE ledger_id = ?1 AND name = ?2",
            params![ledger_id, name],
            |r| r.get(0),
        )
        .optional()?;
    if duplicate.is_some() {
        return Err(ApiError::new(400, "FOLDER_NAME_EXISTS", "已存在同名文件夹"));
    }
    let folder_id = state.next_id()?;
    let now = now_ms();
    conn.execute(
        "INSERT INTO ledger_attachment_folders (id, ledger_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![folder_id, ledger_id, name, now],
    )?;
    touch_ledger(&conn, &ledger_id, now)?;
    Ok(json_response(
        201,
        &json!({ "folder": folder_to_json(&folder_id, &name, now) }),
        None,
    ))
}

pub async fn rename_folder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, folder_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: FolderReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "请输入文件夹名称")?;
    check_len(
        &name,
        "name",
        1,
        40,
        "请输入文件夹名称",
        "文件夹名称最多 40 个字符",
    )?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_attachments, "当前权限不足，无法管理附件")?;
    let ledger_id = access.ledger.id.clone();
    let folder = get_folder_row(&conn, &ledger_id, &folder_id)?;
    let duplicate: Option<String> = conn
        .query_row(
            "SELECT id FROM ledger_attachment_folders WHERE ledger_id = ?1 AND name = ?2 AND id != ?3",
            params![ledger_id, name, folder.id],
            |r| r.get(0),
        )
        .optional()?;
    if duplicate.is_some() {
        return Err(ApiError::new(400, "FOLDER_NAME_EXISTS", "已存在同名文件夹"));
    }
    conn.execute(
        "UPDATE ledger_attachment_folders SET name = ?1 WHERE id = ?2",
        params![name, folder.id],
    )?;
    touch_ledger(&conn, &ledger_id, now_ms())?;
    Ok(json_response(
        200,
        &json!({ "folder": folder_to_json(&folder.id, &name, folder.created_at) }),
        None,
    ))
}

pub async fn delete_folder(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, folder_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let access = require_ledger_read(&conn, &id, &user)?;
    assert_permission(access.can_manage_attachments, "当前权限不足，无法管理附件")?;
    let ledger_id = access.ledger.id.clone();
    let folder = get_folder_row(&conn, &ledger_id, &folder_id)?;
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "DELETE FROM ledger_attachment_folders WHERE id = ?1",
            params![folder.id],
        )?;
        touch_ledger(&conn, &ledger_id, now_ms())?;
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

// ---------- 旧版通用上传接口 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyUploadReq {
    name: String,
    #[serde(rename = "type")]
    mime_type: Option<String>,
    data: String,
}

pub async fn legacy_upload(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: LegacyUploadReq = parse_json(&body)?;
    let name = trim_required(&input.name, "name", "文件名不能为空")?;
    check_len(&name, "name", 1, 255, "文件名不能为空", "文件名过长")?;
    if let Some(t) = &input.mime_type {
        if t.chars().count() > 120 {
            return Err(ApiError::validation("type", "文件类型过长"));
        }
    }
    if input.data.is_empty() {
        return Err(ApiError::validation("data", "文件内容为空"));
    }
    let bytes = decode_upload_data(&input.data)?;
    let uploads_dir = state.uploads_dir();
    std::fs::create_dir_all(&uploads_dir)?;
    let id = state.next_id()?;
    let mime = input
        .mime_type
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("application/octet-stream")
        .to_string();
    let now = now_ms();
    let sha256 = sha256_hex(&bytes);
    std::fs::write(uploads_dir.join(&id), &bytes)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = conn.execute(
        "INSERT INTO uploads (id, name, type, size, path, uploaded_by, created_at, sha256)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, name, mime, bytes.len() as i64, id, user.id, now, sha256],
    ) {
        let _ = std::fs::remove_file(uploads_dir.join(&id));
        return Err(e.into());
    }
    Ok(json_response(
        201,
        &json!({
            "attachment": {
                "id": id,
                "name": name,
                "size": bytes.len() as i64,
                "type": mime,
                "url": crate::config::upload_url(&state.base_path, &id),
            }
        }),
        None,
    ))
}

pub async fn get_upload(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let (row, allowed): (Option<UploadRow>, bool) = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let row = conn
            .query_row(
                "SELECT id, name, type, size, path, uploaded_by, created_at, sha256 FROM uploads WHERE id = ?1",
                params![id],
                |r| {
                    Ok(UploadRow {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        r#type: r.get(2)?,
                        size: r.get(3)?,
                        path: r.get(4)?,
                        uploaded_by: r.get(5)?,
                        created_at: r.get(6)?,
                        sha256: r.get(7)?,
                    })
                },
            )
            .optional()?;
        let allowed = match &row {
            Some(upload) => {
                if upload.uploaded_by.as_deref() == Some(user.id.as_str()) {
                    true
                } else {
                    // 附件被某个账本引用，且当前用户是该账本成员（任意权限，含只读）。
                    conn.query_row(
                        "SELECT 1 FROM ledger_attachments la
                         JOIN ledger_members m ON m.ledger_id = la.ledger_id
                         WHERE la.upload_id = ?1 AND m.user_id = ?2 LIMIT 1",
                        params![upload.id, user.id],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some()
                }
            }
            None => false,
        };
        (row, allowed)
    };
    let row = match (row, allowed) {
        (Some(row), true) => row,
        // 无权访问与不存在统一返回 404，不泄漏文件是否存在。
        _ => return Err(ApiError::not_found("FILE_NOT_FOUND", "文件不存在")),
    };
    let file_path: PathBuf = state.uploads_dir().join(&row.path);
    let file = tokio::fs::File::open(&file_path)
        .await
        .map_err(|_| ApiError::not_found("FILE_NOT_FOUND", "文件不存在"))?;
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_str(&row.r#type)
            .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream")),
    );
    response.headers_mut().insert(
        header::CONTENT_LENGTH,
        header::HeaderValue::from_str(&row.size.to_string())
            .unwrap_or_else(|_| header::HeaderValue::from_static("0")),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, max-age=3600"),
    );
    // 允许站内同源 iframe 预览（PDF 等），禁止第三方页面嵌入。
    response.headers_mut().insert(
        header::X_FRAME_OPTIONS,
        header::HeaderValue::from_static("SAMEORIGIN"),
    );
    Ok(response)
}

#[allow(dead_code)]
fn _unused(_: AttachmentRef) -> Response {
    ApiError::internal().into_response()
}
