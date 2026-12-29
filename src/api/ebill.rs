//! `.ebill` 导入导出 HTTP 处理器（`/api/ledgers/{id}/export`、`/api/ledgers/import*`）。

use std::collections::HashMap;
use std::path::PathBuf;

use axum::body::{Body, Bytes};
use axum::extract::{Path as AxPath, Query, State};
use axum::http::header;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Extension;
use base64::Engine as _;
use rusqlite::{params, Connection};
use serde_json::json;
use tokio_util::io::ReaderStream;

use super::json_response;
use crate::auth::*;
use crate::ebill::export::{encode_uri_component, export_ebill_to_file, TempFileStream, TempPath};
use crate::ebill::import::{import_ebill, EbillImportOptions};
use crate::ebill::plan::{build_import_plan, PlanInput, TargetLedgerInfo};
use crate::ebill::types::*;
use crate::ebill::{fail, parse_ebill_archive};
use crate::error::{ApiError, ApiResult};
use crate::ledgers::data::*;
use crate::models::*;
use crate::permissions::require_ledger_read;
use crate::state::AppState;

pub(crate) fn target_ledgers_for(
    conn: &Connection,
    user_id: &str,
) -> ApiResult<Vec<TargetLedgerInfo>> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.name, l.updated_at FROM ledgers l
         JOIN ledger_members lm ON lm.ledger_id = l.id AND lm.role = 'owner'
         WHERE lm.user_id = ?1 ORDER BY l.updated_at DESC",
    )?;
    let rows = stmt
        .query_map(params![user_id], |r| {
            Ok(TargetLedgerInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                updated_at: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn read_decisions(headers: &HeaderMap) -> ApiResult<Option<ImportDecisions>> {
    let Some(value) = headers.get("X-Ebill-Decisions") else {
        return Ok(None);
    };
    let raw = value
        .to_str()
        .map_err(|_| fail("INVALID_DECISION", "决策参数格式错误"))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw)
        .map_err(|_| fail("INVALID_DECISION", "决策参数格式错误"))?;
    let text =
        String::from_utf8(bytes).map_err(|_| fail("INVALID_DECISION", "决策参数格式错误"))?;
    serde_json::from_str::<ImportDecisions>(&text)
        .map(Some)
        .map_err(|_| fail("INVALID_DECISION", "决策参数格式错误"))
}

pub(crate) async fn save_and_parse_ebill(
    state: &AppState,
    body: &Bytes,
) -> ApiResult<(ParsedEbill, TempPath)> {
    let tmp_dir = state.data_dir.join("ebill-tmp");
    std::fs::create_dir_all(&tmp_dir)?;
    let tmp_path = tmp_dir.join(format!("upload-{}.ebill", state.next_id()?));
    let guard = TempPath(tmp_path.clone());
    tokio::fs::write(&tmp_path, body).await?;
    let path_for_parse = tmp_path.clone();
    let parsed = tokio::task::spawn_blocking(move || parse_ebill_archive(&path_for_parse))
        .await
        .map_err(|_| ApiError::internal())??;
    Ok((parsed, guard))
}

pub async fn export(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    AxPath(id): AxPath<String>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let state2 = state.clone();
    let ledger_id = id.clone();
    let user2 = user.clone();
    let (tmp_path, ledger_name) =
        tokio::task::spawn_blocking(move || -> ApiResult<(PathBuf, String)> {
            let conn = state2.db.lock().unwrap_or_else(|e| e.into_inner());
            let access = require_ledger_read(&conn, &ledger_id, &user2)?;
            let name = access.ledger.name.clone();
            let (path, _) = export_ebill_to_file(&state2, &conn, &ledger_id)?;
            Ok((path, name))
        })
        .await
        .map_err(|_| ApiError::internal())??;

    let file = tokio::fs::File::open(&tmp_path).await?;
    let len = file.metadata().await?.len();
    let stream = TempFileStream {
        inner: ReaderStream::new(file),
        path: tmp_path,
    };
    let mut response = Response::new(Body::from_stream(stream));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/octet-stream"),
    );
    let disposition = format!(
        "attachment; filename=\"ledger.ebill\"; filename*=UTF-8''{}.ebill",
        encode_uri_component(&ledger_name)
    );
    if let Ok(hv) = header::HeaderValue::from_str(&disposition) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, hv);
    }
    if let Ok(hv) = header::HeaderValue::from_str(&len.to_string()) {
        response.headers_mut().insert(header::CONTENT_LENGTH, hv);
    }
    Ok(response)
}

pub async fn import_plan(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let mode = query
        .get("mode")
        .cloned()
        .unwrap_or_else(|| "new".to_string());
    if !mode_is_valid(&mode) {
        return Err(fail("INVALID_IMPORT_MODE", "不支持的导入模式"));
    }
    let bind_param = query.get("bindMemberId").cloned().unwrap_or_default();
    let (parsed, _guard) = save_and_parse_ebill(&state, &body).await?;
    let decisions = read_decisions(&headers)?;
    let mut bind_member_id = bind_param;
    if bind_member_id.is_empty() {
        bind_member_id = parsed
            .data
            .members
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default();
    }
    let target_id_param = query
        .get("targetLedgerId")
        .cloned()
        .filter(|s| !s.is_empty());

    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let mut target_ledger_json: Option<LedgerJson> = None;
    let mut target_folders: Vec<TargetFolder> = Vec::new();
    let mut target_attachments: Vec<EbillAttachment> = Vec::new();
    let mut effective_target_id: Option<String> = None;
    if mode != "new" {
        if let Some(target_id) = &target_id_param {
            let _existing = get_ledger_row(&conn, target_id)?;
            if !is_ledger_owner(&conn, target_id, &user.id)? {
                return Err(ApiError::new(
                    400,
                    "FORBIDDEN",
                    "只能覆盖或合并所有权属于当前用户的账本",
                ));
            }
            target_ledger_json = Some(build_ledger_json(&conn, target_id, &state.base_path)?);
            let mut folder_stmt = conn.prepare(
                "SELECT id, name, created_at FROM ledger_attachment_folders WHERE ledger_id = ?1",
            )?;
            target_folders = folder_stmt
                .query_map(params![target_id], |r| {
                    Ok(TargetFolder {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        created_at: r.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut att_stmt = conn.prepare(
                "SELECT la.upload_id, la.name, u.type, u.size, u.sha256, la.folder_id, la.created_at, la.updated_at
                 FROM ledger_attachments la JOIN uploads u ON u.id = la.upload_id WHERE la.ledger_id = ?1",
            )?;
            target_attachments = att_stmt
                .query_map(params![target_id], |r| {
                    Ok(EbillAttachment {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        mime_type: r.get(2)?,
                        size: r.get(3)?,
                        sha256: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        folder_id: r.get(5)?,
                        file: String::new(),
                        created_at: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            effective_target_id = Some(target_id.clone());
        }
    }
    let target_ledgers = target_ledgers_for(&conn, &user.id)?;
    let plan = build_import_plan(PlanInput {
        parsed: &parsed,
        mode: mode.clone(),
        target_ledger_id: effective_target_id,
        target_ledger: target_ledger_json.as_ref(),
        target_folders: &target_folders,
        target_attachments: &target_attachments,
        target_ledger_name: target_ledger_json.as_ref().map(|l| l.name.clone()),
        bind_member_id,
        target_ledgers,
        decisions: decisions.as_ref(),
    });
    Ok(json_response(200, &json!({ "plan": plan }), None))
}

pub async fn import(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let mode = query
        .get("mode")
        .cloned()
        .unwrap_or_else(|| "new".to_string());
    if !mode_is_valid(&mode) {
        return Err(fail("INVALID_IMPORT_MODE", "不支持的导入模式"));
    }
    let bind_member_id = query.get("bindMemberId").cloned().unwrap_or_default();
    if bind_member_id.is_empty() {
        return Err(fail("INVALID_BIND_MEMBER", "请选择导入人绑定的成员"));
    }
    let decisions = read_decisions(&headers)?;
    let (parsed, _guard) = save_and_parse_ebill(&state, &body).await?;
    let options = EbillImportOptions {
        decisions,
        mode,
        target_ledger_id: query
            .get("targetLedgerId")
            .cloned()
            .filter(|s| !s.is_empty()),
        bind_member_id,
        user_id: user.id.clone(),
    };
    let ledger_id = import_ebill(&state, &parsed, &options)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let ledger = build_ledger_json(&conn, &ledger_id, &state.base_path)?;
    Ok(json_response(200, &json!({ "ledger": ledger }), None))
}
