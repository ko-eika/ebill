//! 附件领域：上传数据解码、附件与文件夹行查询、引用计数与 JSON 组装（不依赖 HTTP 层）。

use std::collections::HashMap;

use base64::Engine as _;
use rusqlite::{params, OptionalExtension};
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::ledgers::data::*;
use crate::models::*;
use crate::util::parse_json_array;

pub(crate) const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

pub(crate) fn decode_upload_data(data: &str) -> ApiResult<Vec<u8>> {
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

pub(crate) fn attachment_to_json(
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

pub(crate) fn folder_to_json(id: &str, name: &str, created_at: i64) -> serde_json::Value {
    json!({ "id": id, "name": name, "createdAt": created_at })
}

#[derive(Debug, Clone)]
pub(crate) struct FolderRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) created_at: i64,
}

pub(crate) fn get_folder_row(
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

pub(crate) fn get_attachment_joined(
    conn: &rusqlite::Connection,
    ledger_id: &str,
    attachment_id: &str,
) -> ApiResult<LedgerAttachmentRow> {
    get_ledger_attachment_with_upload(conn, ledger_id, attachment_id)?
        .ok_or_else(|| ApiError::not_found("ATTACHMENT_NOT_FOUND", "附件不存在"))
}

pub(crate) fn usage_counts_of(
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

pub(crate) fn usage_count_of(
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
