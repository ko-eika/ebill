use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::extract::{Path as AxPath, Query, State};
use axum::http::{header, HeaderMap};
use axum::response::Response;
use axum::Extension;
use base64::Engine as _;
use futures_core::Stream;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tokio_util::io::ReaderStream;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::auth::{json_response, AuthUser};
use crate::ebill_import::{import_ebill, EbillImportOptions};
use crate::ebill_plan::{build_import_plan, PlanInput, TargetLedgerInfo};
use crate::ebill_types::*;
use crate::error::{ApiError, ApiResult};
use crate::ledgers_data::*;
use crate::models::*;
use crate::permissions::require_ledger_read;
use crate::state::AppState;
use crate::util::{now_iso, sha256_hex, to_cents};

struct TempFileStream {
    inner: ReaderStream<tokio::fs::File>,
    path: PathBuf,
}

impl Stream for TempFileStream {
    type Item = Result<Bytes, std::io::Error>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.inner).poll_next(cx)
    }
}

impl Drop for TempFileStream {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct TempPath(PathBuf);

impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn zip_err(_e: impl std::fmt::Display) -> ApiError {
    ApiError::internal()
}

fn encode_uri_component(input: &str) -> String {
    let mut out = String::new();
    for b in input.as_bytes() {
        let ch = *b as char;
        if ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
        {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

struct ExportAttachmentRow {
    upload_id: String,
    name: String,
    folder_id: Option<String>,
    created_at: i64,
    updated_at: i64,
    mime_type: String,
    path: String,
}

fn export_ebill_to_file(
    state: &AppState,
    conn: &Connection,
    ledger_id: &str,
) -> ApiResult<(PathBuf, String)> {
    let ledger_json = build_ledger_json(conn, ledger_id, &state.base_path)?;
    let ledger_name = ledger_json.name.clone();
    let tmp_dir = state.data_dir.join("ebill-tmp");
    std::fs::create_dir_all(&tmp_dir)?;
    let tmp_path = tmp_dir.join(format!("export-{}.ebill", state.next_id()?));
    let file = std::fs::File::create(&tmp_path)?;
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut folder_stmt = conn.prepare(
        "SELECT id, name, created_at FROM ledger_attachment_folders WHERE ledger_id = ?1 ORDER BY rowid ASC",
    )?;
    let folders: Vec<EbillAttachmentFolder> = folder_stmt
        .query_map(params![ledger_id], |r| {
            Ok(EbillAttachmentFolder {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut att_stmt = conn.prepare(
        "SELECT la.upload_id, la.name, la.folder_id, la.created_at, la.updated_at, u.type, u.path
         FROM ledger_attachments la JOIN uploads u ON u.id = la.upload_id
         WHERE la.ledger_id = ?1 ORDER BY la.rowid ASC",
    )?;
    let att_rows: Vec<ExportAttachmentRow> = att_stmt
        .query_map(params![ledger_id], |r| {
            Ok(ExportAttachmentRow {
                upload_id: r.get(0)?,
                name: r.get(1)?,
                folder_id: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
                mime_type: r.get(5)?,
                path: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let uploads_dir = state.uploads_dir();
    let mut manifest_files: Vec<EbillManifestFile> = Vec::new();
    let mut ebill_attachments: Vec<EbillAttachment> = Vec::new();
    let mut emitted_paths: HashSet<String> = HashSet::new();
    let mut exported_attachment_ids: HashSet<String> = HashSet::new();
    for row in &att_rows {
        let file_name = Path::new(&row.path).file_name().unwrap_or_default();
        let file_path = uploads_dir.join(file_name);
        if !file_path.is_file() {
            // 本地附件文件缺失时无法导出原始字节，跳过该附件及其在账目/结算中的引用，
            // 避免生成引用不存在附件、导入时必然失败的 .ebill 文件。
            tracing::warn!(
                upload_id = %row.upload_id,
                name = %row.name,
                "导出账本时跳过缺失的附件文件"
            );
            continue;
        }
        let bytes = std::fs::read(&file_path)?;
        let hash = sha256_hex(&bytes);
        let entry_path = format!("files/{hash}");
        if emitted_paths.insert(entry_path.clone()) {
            writer
                .start_file(entry_path.clone(), options)
                .map_err(zip_err)?;
            writer.write_all(&bytes).map_err(zip_err)?;
            manifest_files.push(EbillManifestFile {
                path: entry_path.clone(),
                sha256: hash.clone(),
                size: bytes.len(),
            });
        }
        exported_attachment_ids.insert(row.upload_id.clone());
        ebill_attachments.push(EbillAttachment {
            id: row.upload_id.clone(),
            name: row.name.clone(),
            mime_type: row.mime_type.clone(),
            size: bytes.len() as i64,
            sha256: hash,
            folder_id: row.folder_id.clone(),
            file: entry_path,
            created_at: row.created_at,
            updated_at: row.updated_at,
        });
    }

    let members: Vec<EbillMember> = ledger_json
        .members
        .iter()
        .map(|m| {
            let bound_user = match (&m.user_id, &m.username) {
                (Some(uid), Some(un)) => Some(BoundUser {
                    user_id: uid.clone(),
                    username: un.clone(),
                }),
                _ => None,
            };
            EbillMember {
                id: m.id.clone(),
                name: m.name.clone(),
                role: m.role.clone(),
                permission: m.permission.clone(),
                joined_at: m.joined_at,
                bound_user,
            }
        })
        .collect();
    let categories: Vec<EbillCategory> = ledger_json
        .categories
        .iter()
        .map(|c| EbillCategory {
            id: c.id.clone(),
            name: c.name.clone(),
            color: c.color.clone(),
            icon: c.icon.clone(),
            parent_id: c.parent_id.clone(),
        })
        .collect();
    let bills: Vec<EbillBill> = ledger_json
        .bills
        .iter()
        .map(|b| EbillBill {
            id: b.id.clone(),
            title: b.title.clone(),
            amount: b.amount,
            date: b.date.clone(),
            payment_details: b
                .payment_details
                .iter()
                .map(|p| EbillPaymentDetail {
                    id: p.id.clone(),
                    category_id: p.category_id.clone(),
                    member_id: p.member_id.clone(),
                    amount: p.amount,
                    paid_at: p.paid_at.clone(),
                })
                .collect(),
            bearer_details: b
                .bearer_details
                .iter()
                .map(|d| EbillBearerDetail {
                    member_id: d.member_id.clone(),
                    amount: d.amount,
                })
                .collect(),
            note: b.note.clone(),
            attachments: b
                .attachments
                .iter()
                .map(|a| a.id.clone())
                .filter(|id| exported_attachment_ids.contains(id))
                .collect(),
            created_by: b.created_by.clone(),
            created_at: b.created_at,
            updated_at: b.updated_at,
        })
        .collect();
    let settlements: Vec<EbillSettlement> = ledger_json
        .settlements
        .iter()
        .map(|s| EbillSettlement {
            id: s.id.clone(),
            from_member_id: s.from_member_id.clone(),
            to_member_id: s.to_member_id.clone(),
            amount: s.amount,
            date: s.date.clone(),
            note: s.note.clone(),
            attachments: s
                .attachments
                .iter()
                .map(|a| a.id.clone())
                .filter(|id| exported_attachment_ids.contains(id))
                .collect(),
            created_by: s.created_by.clone(),
            created_at: s.created_at,
            updated_at: s.updated_at,
        })
        .collect();
    let data = EbillLedger {
        ledger: EbillLedgerMeta {
            name: ledger_json.name.clone(),
            description: ledger_json.description.clone(),
            color: ledger_json.color.clone(),
            created_at: ledger_json.created_at,
            updated_at: ledger_json.updated_at,
        },
        members,
        categories,
        bills,
        settlements,
        attachment_folders: folders,
        attachments: ebill_attachments,
    };
    let ledger_bytes = serde_json::to_vec_pretty(&data).map_err(|_| ApiError::internal())?;
    let manifest = EbillManifest {
        format: EBILL_FORMAT.to_string(),
        format_version: EBILL_FORMAT_VERSION,
        app_version: EBILL_APP_VERSION.to_string(),
        exported_at: now_iso(),
        id_algorithm: "snowflake-2020".to_string(),
        ledger_id: ledger_json.id.clone(),
        ledger_name: ledger_json.name.clone(),
        ledger_sha256: sha256_hex(&ledger_bytes),
        files: manifest_files,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|_| ApiError::internal())?;
    writer.start_file("ledger.json", options).map_err(zip_err)?;
    writer.write_all(&ledger_bytes).map_err(zip_err)?;
    writer
        .start_file("manifest.json", options)
        .map_err(zip_err)?;
    writer.write_all(&manifest_bytes).map_err(zip_err)?;
    writer.finish().map_err(zip_err)?;
    Ok((tmp_path, ledger_name))
}

fn fail(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(400, code, message)
}

fn js_value_to_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|x| js_value_to_string(Some(x)))
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

pub fn parse_ebill_archive(path: &Path) -> ApiResult<ParsedEbill> {
    let meta = std::fs::metadata(path)?;
    let size = meta.len() as usize;
    if size == 0 || size > EBILL_MAX_ARCHIVE_BYTES {
        return Err(fail("INVALID_EBILL", "文件内容为空或超过 100MB 上限"));
    }
    let file = std::fs::File::open(path)?;
    let mut archive =
        ZipArchive::new(file).map_err(|_| fail("INVALID_EBILL", "不是有效的 .ebill（ZIP）文件"))?;

    let mut manifest_bytes = Vec::new();
    match archive.by_name("manifest.json") {
        Ok(mut f) => {
            f.read_to_end(&mut manifest_bytes)
                .map_err(|_| fail("INVALID_EBILL", "不是有效的 .ebill（ZIP）文件"))?;
        }
        Err(_) => return Err(fail("INVALID_EBILL", "缺少 manifest.json 或 ledger.json")),
    }
    let mut ledger_bytes = Vec::new();
    match archive.by_name("ledger.json") {
        Ok(mut f) => {
            f.read_to_end(&mut ledger_bytes)
                .map_err(|_| fail("INVALID_EBILL", "不是有效的 .ebill（ZIP）文件"))?;
        }
        Err(_) => return Err(fail("INVALID_EBILL", "缺少 manifest.json 或 ledger.json")),
    }
    let manifest_value: Value = serde_json::from_slice(&manifest_bytes).map_err(|_| {
        fail(
            "INVALID_EBILL",
            "manifest.json 或 ledger.json 不是合法 JSON",
        )
    })?;
    let data_value: Value = serde_json::from_slice(&ledger_bytes).map_err(|_| {
        fail(
            "INVALID_EBILL",
            "manifest.json 或 ledger.json 不是合法 JSON",
        )
    })?;

    if !manifest_value.is_object()
        || manifest_value.get("format").and_then(|v| v.as_str()) != Some(EBILL_FORMAT)
    {
        return Err(fail("INVALID_EBILL", "不是 EikaBill 账本文件格式"));
    }
    let version_ok =
        manifest_value.get("formatVersion").and_then(|v| v.as_i64()) == Some(EBILL_FORMAT_VERSION);
    if !version_ok {
        return Err(fail(
            "UNSUPPORTED_EBILL_VERSION",
            format!(
                "不支持的 .ebill 版本：{}",
                js_value_to_string(manifest_value.get("formatVersion"))
            ),
        ));
    }
    if !manifest_value
        .get("files")
        .map(|v| v.is_array())
        .unwrap_or(false)
        || !manifest_value
            .get("ledgerSha256")
            .map(|v| v.is_string())
            .unwrap_or(false)
    {
        return Err(fail("INVALID_EBILL", "manifest.json 结构不完整"));
    }
    let declared_sha = manifest_value
        .get("ledgerSha256")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if sha256_hex(&ledger_bytes) != declared_sha {
        return Err(fail(
            "EBILL_CHECKSUM_MISMATCH",
            "ledger.json 校验失败，文件可能已损坏",
        ));
    }
    let manifest: EbillManifest = serde_json::from_value(manifest_value)
        .map_err(|_| fail("INVALID_EBILL", "manifest.json 结构不完整"))?;
    for file in &manifest.files {
        let mut entry = archive
            .by_name(&file.path)
            .map_err(|_| fail("EBILL_MISSING_FILE", format!("缺少附件文件：{}", file.path)))?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|_| {
            fail(
                "EBILL_CHECKSUM_MISMATCH",
                format!("附件校验失败：{}", file.path),
            )
        })?;
        if bytes.len() != file.size || sha256_hex(&bytes) != file.sha256 {
            return Err(fail(
                "EBILL_CHECKSUM_MISMATCH",
                format!("附件校验失败：{}", file.path),
            ));
        }
    }

    if !data_value.is_object()
        || !data_value
            .get("ledger")
            .map(|v| v.is_object())
            .unwrap_or(false)
        || !data_value
            .get("ledger")
            .and_then(|v| v.get("name"))
            .map(|v| v.is_string())
            .unwrap_or(false)
    {
        return Err(fail("INVALID_EBILL", "ledger.json 结构不完整"));
    }
    for key in [
        "members",
        "categories",
        "bills",
        "settlements",
        "attachmentFolders",
        "attachments",
    ] {
        if !data_value.get(key).map(|v| v.is_array()).unwrap_or(false) {
            return Err(fail(
                "INVALID_EBILL",
                format!("ledger.json 缺少 {key} 数组"),
            ));
        }
    }
    let ledger_data: EbillLedger = serde_json::from_value(data_value)
        .map_err(|_| fail("INVALID_EBILL", "ledger.json 结构不完整"))?;

    let member_ids: HashSet<&str> = ledger_data.members.iter().map(|m| m.id.as_str()).collect();
    let category_ids: HashSet<&str> = ledger_data
        .categories
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let folder_ids: HashSet<&str> = ledger_data
        .attachment_folders
        .iter()
        .map(|f| f.id.as_str())
        .collect();
    let file_paths: HashSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    let mut attachment_ids: HashSet<&str> = HashSet::new();
    for a in &ledger_data.attachments {
        if a.id.is_empty() || a.file.is_empty() || !file_paths.contains(a.file.as_str()) {
            return Err(fail(
                "INVALID_EBILL",
                format!("附件 {} 引用的文件不存在", a.name),
            ));
        }
        if let Some(fid) = &a.folder_id {
            if !folder_ids.contains(fid.as_str()) {
                return Err(fail(
                    "INVALID_EBILL",
                    format!("附件 {} 引用的文件夹不存在", a.name),
                ));
            }
        }
        if !attachment_ids.insert(a.id.as_str()) {
            return Err(fail("INVALID_EBILL", "附件 ID 重复"));
        }
    }
    for c in &ledger_data.categories {
        if let Some(pid) = &c.parent_id {
            if !category_ids.contains(pid.as_str()) {
                return Err(fail(
                    "INVALID_EBILL",
                    format!("分类 {} 引用的父级分类不存在", c.name),
                ));
            }
        }
    }
    for b in &ledger_data.bills {
        if b.payment_details.is_empty() {
            return Err(fail(
                "INVALID_EBILL",
                format!("账目 {} 缺少付款明细", b.title),
            ));
        }
        if b.bearer_details.is_empty() {
            return Err(fail(
                "INVALID_EBILL",
                format!("账目 {} 缺少承担明细", b.title),
            ));
        }
        let pay_total: i64 = b.payment_details.iter().map(|p| to_cents(p.amount)).sum();
        let bear_total: i64 = b.bearer_details.iter().map(|d| to_cents(d.amount)).sum();
        if to_cents(b.amount) != pay_total || to_cents(b.amount) != bear_total {
            return Err(fail(
                "INVALID_EBILL",
                format!("账目 {} 的明细金额合计不等于总额", b.title),
            ));
        }
        for p in &b.payment_details {
            if !category_ids.contains(p.category_id.as_str()) {
                return Err(fail(
                    "INVALID_EBILL",
                    format!("账目 {} 的付款分类不存在", b.title),
                ));
            }
            if let Some(mid) = &p.member_id {
                if !member_ids.contains(mid.as_str()) {
                    return Err(fail(
                        "INVALID_EBILL",
                        format!("账目 {} 的付款人不存在", b.title),
                    ));
                }
            }
        }
        for d in &b.bearer_details {
            if !member_ids.contains(d.member_id.as_str()) {
                return Err(fail(
                    "INVALID_EBILL",
                    format!("账目 {} 的承担人不存在", b.title),
                ));
            }
        }
        for id in &b.attachments {
            if !attachment_ids.contains(id.as_str()) {
                return Err(fail(
                    "INVALID_EBILL",
                    format!("账目 {} 引用了不存在的附件", b.title),
                ));
            }
        }
        if !b.created_by.is_empty() && !member_ids.contains(b.created_by.as_str()) {
            return Err(fail(
                "INVALID_EBILL",
                format!("账目 {} 的记录人不存在", b.title),
            ));
        }
    }
    for s in &ledger_data.settlements {
        if !member_ids.contains(s.from_member_id.as_str())
            || !member_ids.contains(s.to_member_id.as_str())
        {
            return Err(fail(
                "INVALID_EBILL",
                format!("转账记录 {} 引用了不存在的成员", s.id),
            ));
        }
        for id in &s.attachments {
            if !attachment_ids.contains(id.as_str()) {
                return Err(fail(
                    "INVALID_EBILL",
                    format!("转账记录 {} 引用了不存在的附件", s.id),
                ));
            }
        }
        if !s.created_by.is_empty() && !member_ids.contains(s.created_by.as_str()) {
            return Err(fail(
                "INVALID_EBILL",
                format!("转账记录 {} 的记录人不存在", s.id),
            ));
        }
    }

    Ok(ParsedEbill {
        manifest,
        data: ledger_data,
        archive_path: path.to_path_buf(),
    })
}

fn target_ledgers_for(conn: &Connection, user_id: &str) -> ApiResult<Vec<TargetLedgerInfo>> {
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

fn read_decisions(headers: &HeaderMap) -> ApiResult<Option<ImportDecisions>> {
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

async fn save_and_parse_ebill(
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
