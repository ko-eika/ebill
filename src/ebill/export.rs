//! `.ebill` 导出：把账本与附件打包为临时 ZIP 文件，供处理器流式响应并自动清理。

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::Bytes;
use futures_core::Stream;
use rusqlite::{params, Connection};
use tokio_util::io::ReaderStream;

use crate::state::AppState;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::types::*;
use super::zip_err;
use crate::error::{ApiError, ApiResult};
use crate::ledgers::data::*;
use crate::util::{now_iso, sha256_hex};

pub(crate) struct TempFileStream {
    pub(crate) inner: ReaderStream<tokio::fs::File>,
    pub(crate) path: PathBuf,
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

pub(crate) struct TempPath(pub(crate) PathBuf);

impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn encode_uri_component(input: &str) -> String {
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

pub(crate) struct ExportAttachmentRow {
    pub(crate) upload_id: String,
    pub(crate) name: String,
    pub(crate) folder_id: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) updated_at: i64,
    pub(crate) mime_type: String,
    pub(crate) path: String,
}

pub(crate) fn export_ebill_to_file(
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
