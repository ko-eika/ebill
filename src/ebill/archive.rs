//! `.ebill` 归档解析：校验 ZIP / manifest / ledger.json 并解出附件到临时目录。

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use serde_json::Value;
use zip::ZipArchive;

use super::fail;
use super::types::*;
use crate::error::ApiResult;
use crate::util::{sha256_hex, to_cents};

pub(crate) fn js_value_to_string(v: Option<&Value>) -> String {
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
