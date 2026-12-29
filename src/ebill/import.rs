use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;

use rusqlite::{params, OptionalExtension};
use serde_json::json;

use super::plan::{build_import_plan, ImportPlan, PlanInput, PlanItem, TargetLedgerInfo};
use super::types::*;
use crate::error::{ApiError, ApiResult};
use crate::ledgers::data::*;
use crate::models::*;
use crate::state::AppState;
use crate::util::{normalize_key, now_ms, parse_json_array, to_cents};

#[derive(Debug, Clone)]
pub struct EbillImportOptions {
    pub decisions: Option<ImportDecisions>,
    pub mode: String,
    pub target_ledger_id: Option<String>,
    pub bind_member_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ExistingUpload {
    id: String,
    name: String,
    folder_id: Option<String>,
    created_at: i64,
    updated_at: i64,
    mime_type: String,
    size: i64,
    sha256: Option<String>,
    path: String,
}

pub(crate) fn fail(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(400, code, message)
}

pub(crate) fn incoming_item<'a>(
    plan: &'a ImportPlan,
    section: &str,
    index: usize,
) -> Option<&'a PlanItem> {
    let items = match section {
        "bills" => &plan.sections.bills,
        "settlements" => &plan.sections.settlements,
        "members" => &plan.sections.members,
        "categories" => &plan.sections.categories,
        "attachmentFolders" => &plan.sections.attachment_folders,
        "attachments" => &plan.sections.attachments,
        _ => return None,
    };
    let key = format!("incoming:{index}");
    items.iter().find(|i| i.key == key)
}

pub(crate) fn parse_attachment_ids(raw: Option<&str>) -> Vec<String> {
    parse_json_array::<serde_json::Value>(raw)
        .iter()
        .filter_map(|v| v.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()))
        .collect()
}

pub(crate) fn existing_id_of(item: &PlanItem) -> Option<String> {
    item.existing
        .as_ref()
        .and_then(|v| v.get("id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub fn import_ebill(
    state: &AppState,
    parsed: &ParsedEbill,
    options: &EbillImportOptions,
) -> ApiResult<String> {
    let data = &parsed.data;
    let mode = options.mode.as_str();
    if !data.members.iter().any(|m| m.id == options.bind_member_id) {
        return Err(fail(
            "INVALID_BIND_MEMBER",
            "所选导入人绑定的成员不存在于文件中",
        ));
    }
    if !mode_is_valid(mode) {
        return Err(fail("INVALID_IMPORT_MODE", "不支持的导入模式"));
    }
    let is_new = mode == "new";

    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let ledger_id = if is_new {
        state.next_id()?
    } else {
        let target_id = options
            .target_ledger_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| fail("INVALID_TARGET_LEDGER", "请选择目标账本"))?;
        let _existing = get_ledger_row(&conn, target_id)?;
        if !is_ledger_owner(&conn, target_id, &options.user_id)? {
            return Err(ApiError::new(
                400,
                "FORBIDDEN",
                "只能覆盖或合并所有权属于当前用户的账本",
            ));
        }
        target_id.to_string()
    };

    let now = now_ms();
    let uploads_dir = state.uploads_dir();
    std::fs::create_dir_all(&uploads_dir)?;

    let existing_bills: Vec<BillRow> = if is_new {
        Vec::new()
    } else {
        let mut s = conn.prepare(&format!(
            "{BILL_SELECT} WHERE ledger_id = ?1 ORDER BY rowid ASC"
        ))?;
        let v = s
            .query_map(params![ledger_id], map_bill_row)?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let existing_settlements: Vec<SettlementRow> = if is_new {
        Vec::new()
    } else {
        let mut s = conn.prepare(&format!(
            "{SETTLEMENT_SELECT} WHERE ledger_id = ?1 ORDER BY rowid ASC"
        ))?;
        let v = s
            .query_map(params![ledger_id], map_settlement_row)?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let existing_members: Vec<MemberRow> = if is_new {
        Vec::new()
    } else {
        let mut s = conn.prepare(
            "SELECT id, ledger_id, name, user_id, role, permission, joined_at FROM ledger_members WHERE ledger_id = ?1 ORDER BY rowid ASC",
        )?;
        let v = s
            .query_map(params![ledger_id], map_member_row)?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let existing_categories: Vec<CategoryRow> = if is_new {
        Vec::new()
    } else {
        let mut s = conn.prepare(
            "SELECT id, ledger_id, name, color, icon, parent_id FROM ledger_categories WHERE ledger_id = ?1 ORDER BY rowid ASC",
        )?;
        let v = s
            .query_map(params![ledger_id], map_category_row)?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let existing_folders: Vec<TargetFolder> = if is_new {
        Vec::new()
    } else {
        let mut s = conn.prepare(
            "SELECT id, name, created_at FROM ledger_attachment_folders WHERE ledger_id = ?1 ORDER BY rowid ASC",
        )?;
        let v = s
            .query_map(params![ledger_id], |r| {
                Ok(TargetFolder {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };
    let existing_uploads: Vec<ExistingUpload> = if is_new {
        Vec::new()
    } else {
        let mut s = conn.prepare(
            "SELECT la.upload_id, la.name, la.folder_id, la.created_at, la.updated_at, u.type, u.size, u.sha256, u.path
             FROM ledger_attachments la JOIN uploads u ON u.id = la.upload_id
             WHERE la.ledger_id = ?1 ORDER BY la.rowid ASC",
        )?;
        let v = s
            .query_map(params![ledger_id], |r| {
                Ok(ExistingUpload {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    folder_id: r.get(2)?,
                    created_at: r.get(3)?,
                    updated_at: r.get(4)?,
                    mime_type: r.get(5)?,
                    size: r.get(6)?,
                    sha256: r.get(7)?,
                    path: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        v
    };

    let target_ledger_json = if is_new {
        None
    } else {
        Some(build_ledger_json(&conn, &ledger_id, &state.base_path)?)
    };
    let target_attachments: Vec<EbillAttachment> = existing_uploads
        .iter()
        .map(|u| EbillAttachment {
            id: u.id.clone(),
            name: u.name.clone(),
            mime_type: u.mime_type.clone(),
            size: u.size,
            sha256: u.sha256.clone().unwrap_or_default(),
            folder_id: u.folder_id.clone(),
            file: String::new(),
            created_at: u.created_at,
            updated_at: u.updated_at,
        })
        .collect();
    let target_ledgers: Vec<TargetLedgerInfo> = Vec::new();
    let plan = build_import_plan(PlanInput {
        parsed,
        mode: mode.to_string(),
        target_ledger_id: if is_new {
            None
        } else {
            Some(ledger_id.clone())
        },
        target_ledger: target_ledger_json.as_ref(),
        target_folders: &existing_folders,
        target_attachments: &target_attachments,
        target_ledger_name: target_ledger_json.as_ref().map(|l| l.name.clone()),
        bind_member_id: options.bind_member_id.clone(),
        target_ledgers,
        decisions: options.decisions.as_ref(),
    });

    let mut decision_map: HashMap<String, HashMap<String, String>> = HashMap::new();
    for section in [
        "bills",
        "settlements",
        "members",
        "categories",
        "attachmentFolders",
        "attachments",
    ] {
        let items = match section {
            "bills" => &plan.sections.bills,
            "settlements" => &plan.sections.settlements,
            "members" => &plan.sections.members,
            "categories" => &plan.sections.categories,
            "attachmentFolders" => &plan.sections.attachment_folders,
            "attachments" => &plan.sections.attachments,
            _ => continue,
        };
        let mut m = HashMap::new();
        for item in items {
            m.insert(item.key.clone(), item.decision.clone());
            if let Some(eid) = existing_id_of(item) {
                m.insert(format!("existing:{eid}"), item.decision.clone());
            }
        }
        decision_map.insert(section.to_string(), m);
    }
    let inc_dec = |section: &str, index: usize| -> String {
        decision_map
            .get(section)
            .and_then(|m| m.get(&format!("incoming:{index}")))
            .cloned()
            .unwrap_or_else(|| "keep".to_string())
    };
    let ex_dec = |section: &str, id: &str| -> String {
        decision_map
            .get(section)
            .and_then(|m| m.get(&format!("existing:{id}")))
            .cloned()
            .unwrap_or_else(|| "keep".to_string())
    };

    // ---------- 预校验（不写库） ----------
    let bind_index = data
        .members
        .iter()
        .position(|m| m.id == options.bind_member_id);
    let Some(bind_index) = bind_index else {
        return Err(fail(
            "INVALID_BIND_MEMBER",
            "所选导入人绑定的成员不存在于文件中",
        ));
    };
    let dropped_bill_ids: HashSet<String> = existing_bills
        .iter()
        .filter(|b| ex_dec("bills", &b.id) == "drop")
        .map(|b| b.id.clone())
        .collect();
    let overwritten_bill_ids: HashSet<String> = plan
        .sections
        .bills
        .iter()
        .filter(|i| i.existing.is_some() && i.incoming.is_some() && i.decision == "take")
        .filter_map(existing_id_of)
        .collect();
    let dropped_settlement_ids: HashSet<String> = existing_settlements
        .iter()
        .filter(|s| ex_dec("settlements", &s.id) == "drop")
        .map(|s| s.id.clone())
        .collect();
    let overwritten_settlement_ids: HashSet<String> = plan
        .sections
        .settlements
        .iter()
        .filter(|i| i.existing.is_some() && i.incoming.is_some() && i.decision == "take")
        .filter_map(existing_id_of)
        .collect();
    let dropped_member_ids: HashSet<String> = existing_members
        .iter()
        .filter(|m| ex_dec("members", &m.id) == "drop")
        .map(|m| m.id.clone())
        .collect();
    let dropped_category_ids: HashSet<String> = existing_categories
        .iter()
        .filter(|c| ex_dec("categories", &c.id) == "drop")
        .map(|c| c.id.clone())
        .collect();
    let dropped_folder_ids: HashSet<String> = existing_folders
        .iter()
        .filter(|f| ex_dec("attachmentFolders", &f.id) == "drop")
        .map(|f| f.id.clone())
        .collect();
    let dropped_attachment_ids: HashSet<String> = existing_uploads
        .iter()
        .filter(|u| ex_dec("attachments", &u.id) == "drop")
        .map(|u| u.id.clone())
        .collect();

    let member_name_of = |id: &str| {
        existing_members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let category_name_of = |id: &str| {
        existing_categories
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| id.to_string())
    };

    for b in existing_bills
        .iter()
        .filter(|b| !dropped_bill_ids.contains(&b.id) && !overwritten_bill_ids.contains(&b.id))
    {
        if dropped_category_ids.contains(&b.category_id) {
            return Err(fail(
                "INVALID_DECISION",
                format!(
                    "账目「{}」引用的分类「{}」被删除，请保留该分类或删除账目",
                    b.title,
                    category_name_of(&b.category_id)
                ),
            ));
        }
        for payer in parse_json_array::<PaymentDetailStored>(Some(&b.payers)) {
            let cid = &payer.category_id;
            if !cid.is_empty() && dropped_category_ids.contains(cid) {
                return Err(fail(
                    "INVALID_DECISION",
                    format!(
                        "账目「{}」引用的分类「{}」被删除，请调整决策",
                        b.title,
                        category_name_of(cid)
                    ),
                ));
            }
            if let Some(mid) = &payer.member_id {
                if dropped_member_ids.contains(mid) {
                    return Err(fail(
                        "INVALID_DECISION",
                        format!(
                            "账目「{}」的付款成员「{}」被删除，请调整决策",
                            b.title,
                            member_name_of(mid)
                        ),
                    ));
                }
            }
        }
        for bearer in parse_json_array::<BearerDetailStored>(Some(&b.bearer_ids)) {
            if dropped_member_ids.contains(&bearer.member_id) {
                return Err(fail(
                    "INVALID_DECISION",
                    format!(
                        "账目「{}」的承担成员「{}」被删除，请调整决策",
                        b.title,
                        member_name_of(&bearer.member_id)
                    ),
                ));
            }
        }
        if !b.created_by.is_empty() && dropped_member_ids.contains(&b.created_by) {
            return Err(fail(
                "INVALID_DECISION",
                format!(
                    "账目「{}」的记录人「{}」被删除，请调整决策",
                    b.title,
                    member_name_of(&b.created_by)
                ),
            ));
        }
        for aid in parse_attachment_ids(Some(&b.attachments)) {
            if dropped_attachment_ids.contains(&aid) {
                return Err(fail(
                    "INVALID_DECISION",
                    format!(
                        "账目「{}」引用的附件被删除，请保留对应附件或删除账目",
                        b.title
                    ),
                ));
            }
        }
    }

    for s in existing_settlements.iter().filter(|s| {
        !dropped_settlement_ids.contains(&s.id) && !overwritten_settlement_ids.contains(&s.id)
    }) {
        for mid in [&s.from_member_id, &s.to_member_id, &s.created_by] {
            if !mid.is_empty() && dropped_member_ids.contains(mid) {
                return Err(fail(
                    "INVALID_DECISION",
                    format!(
                        "结算记录引用的成员「{}」被删除，请调整决策",
                        member_name_of(mid)
                    ),
                ));
            }
        }
        for aid in parse_attachment_ids(Some(&s.attachments)) {
            if dropped_attachment_ids.contains(&aid) {
                return Err(fail(
                    "INVALID_DECISION",
                    "结算记录引用的附件被删除，请保留对应附件或删除结算记录",
                ));
            }
        }
    }

    if let Some(owner) = existing_members.iter().find(|m| m.role == "owner") {
        if dropped_member_ids.contains(&owner.id) && mode != "replace" {
            return Err(fail(
                "INVALID_DECISION",
                format!("不能删除账本所有者成员「{}」", owner.name),
            ));
        }
    }

    if mode != "merge" {
        let bind_member = &data.members[bind_index];
        let existing_match = if is_new {
            None
        } else {
            existing_members
                .iter()
                .find(|m| normalize_key(&m.name) == normalize_key(&bind_member.name))
        };
        let existing_resolved = existing_match
            .map(|m| ex_dec("members", &m.id) != "drop")
            .unwrap_or(false);
        let incoming_resolved = inc_dec("members", bind_index) == "take";
        if !existing_resolved && !incoming_resolved {
            return Err(fail(
                "INVALID_BIND_MEMBER",
                "导入人绑定的成员未被采用，无法完成导入",
            ));
        }
    }

    let mut archive =
        zip::ZipArchive::new(std::fs::File::open(&parsed.archive_path).map_err(ApiError::from)?)
            .map_err(|_| fail("INVALID_EBILL", "不是有效的 .ebill（ZIP）文件"))?;
    let mut written_files: Vec<PathBuf> = Vec::new();

    let result: ApiResult<()> = (|| -> ApiResult<()> {
        conn.execute("BEGIN", [])?;
        for b in &existing_bills {
            if dropped_bill_ids.contains(&b.id) || overwritten_bill_ids.contains(&b.id) {
                conn.execute("DELETE FROM bills WHERE id = ?1", params![b.id])?;
            }
        }
        for s in &existing_settlements {
            if dropped_settlement_ids.contains(&s.id) || overwritten_settlement_ids.contains(&s.id)
            {
                conn.execute("DELETE FROM settlements WHERE id = ?1", params![s.id])?;
            }
        }
        for u in &existing_uploads {
            if !dropped_attachment_ids.contains(&u.id) {
                continue;
            }
            conn.execute(
                "DELETE FROM ledger_attachments WHERE ledger_id = ?1 AND upload_id = ?2",
                params![ledger_id, u.id],
            )?;
            let used: i64 = conn.query_row(
                "SELECT COUNT(*) FROM ledger_attachments WHERE upload_id = ?1",
                params![u.id],
                |r| r.get(0),
            )?;
            if used == 0 {
                conn.execute("DELETE FROM uploads WHERE id = ?1", params![u.id])?;
                let file = uploads_dir.join(
                    std::path::Path::new(&u.path)
                        .file_name()
                        .unwrap_or_default(),
                );
                if file.exists() {
                    let _ = std::fs::remove_file(&file);
                }
            }
        }
        for f in &existing_folders {
            if !dropped_folder_ids.contains(&f.id) {
                continue;
            }
            conn.execute("UPDATE ledger_attachments SET folder_id = NULL WHERE ledger_id = ?1 AND folder_id = ?2", params![ledger_id, f.id])?;
            conn.execute(
                "DELETE FROM ledger_attachment_folders WHERE id = ?1",
                params![f.id],
            )?;
        }
        for c in &existing_categories {
            if dropped_category_ids.contains(&c.id) {
                conn.execute("UPDATE ledger_categories SET parent_id = NULL WHERE ledger_id = ?1 AND parent_id = ?2", params![ledger_id, c.id])?;
            }
        }
        for c in &existing_categories {
            if dropped_category_ids.contains(&c.id) {
                conn.execute("DELETE FROM ledger_categories WHERE id = ?1", params![c.id])?;
            }
        }
        for m in &existing_members {
            if dropped_member_ids.contains(&m.id) {
                conn.execute("DELETE FROM ledger_members WHERE id = ?1", params![m.id])?;
            }
        }

        if is_new {
            conn.execute(
                "INSERT INTO ledgers (id, name, description, color, created_by, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![ledger_id, data.ledger.name, data.ledger.description, data.ledger.color, options.user_id, now, now],
            )?;
        } else if mode == "replace" {
            conn.execute(
                "UPDATE ledgers SET name = ?1, description = ?2, color = ?3, updated_at = ?4 WHERE id = ?5",
                params![data.ledger.name, data.ledger.description, data.ledger.color, now, ledger_id],
            )?;
        }

        // ---------- 成员 ----------
        let mut member_map: HashMap<String, String> = HashMap::new();
        let existing_member_by_name: HashMap<String, &MemberRow> = existing_members
            .iter()
            .map(|m| (normalize_key(&m.name), m))
            .collect();
        let make_owner = |member_id: &str| -> ApiResult<()> {
            conn.execute(
                "UPDATE ledger_members SET role = 'member' WHERE ledger_id = ?1 AND id != ?2 AND role = 'owner'",
                params![ledger_id, member_id],
            )?;
            conn.execute(
                "UPDATE ledger_members SET user_id = NULL WHERE ledger_id = ?1 AND id != ?2 AND user_id = ?3",
                params![ledger_id, member_id, options.user_id],
            )?;
            conn.execute(
                "UPDATE ledger_members SET user_id = ?1, role = 'owner', permission = 'admin' WHERE id = ?2",
                params![options.user_id, member_id],
            )?;
            conn.execute(
                "UPDATE ledgers SET created_by = ?1 WHERE id = ?2",
                params![options.user_id, ledger_id],
            )?;
            Ok(())
        };
        for (i, m) in data.members.iter().enumerate() {
            let decision = inc_dec("members", i);
            let existing = if is_new {
                None
            } else {
                existing_member_by_name
                    .get(&normalize_key(&m.name))
                    .copied()
            };
            if let Some(existing) = existing {
                let ed = ex_dec("members", &existing.id);
                if ed == "drop" {
                    continue;
                }
                member_map.insert(m.id.clone(), existing.id.clone());
                if ed == "take" {
                    conn.execute(
                        "UPDATE ledger_members SET name = ?1, permission = ?2 WHERE id = ?3",
                        params![m.name, m.permission, existing.id],
                    )?;
                }
                if mode != "merge" && m.id == options.bind_member_id {
                    make_owner(&existing.id)?;
                }
                continue;
            }
            if decision != "take" {
                continue;
            }
            let target_id = state.next_id()?;
            let joined = if m.joined_at == 0 { now } else { m.joined_at };
            conn.execute(
                "INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at) VALUES (?1, ?2, ?3, NULL, 'member', ?4, ?5)",
                params![target_id, ledger_id, m.name, m.permission, joined],
            )?;
            if mode != "merge" && m.id == options.bind_member_id {
                make_owner(&target_id)?;
            }
            member_map.insert(m.id.clone(), target_id);
        }
        if mode != "merge" {
            let owner_id = member_map
                .get(&options.bind_member_id)
                .cloned()
                .ok_or_else(|| {
                    fail("INVALID_DECISION", "最终账本缺少引用的绑定成员，请调整决策")
                })?;
            make_owner(&owner_id)?;
        }
        let owner_member_id: String = conn
            .query_row(
                "SELECT id FROM ledger_members WHERE ledger_id = ?1 AND role = 'owner' ORDER BY rowid LIMIT 1",
                params![ledger_id],
                |r| r.get(0),
            )
            .optional()?
            .or_else(|| member_map.get(&options.bind_member_id).cloned())
            .unwrap_or_default();
        if owner_member_id.is_empty() {
            return Err(fail("INVALID_DECISION", "最终账本缺少所有者成员"));
        }

        // ---------- 分类（父级优先） ----------
        let mut category_map: HashMap<String, String> = HashMap::new();
        let source_categories: HashMap<&str, &EbillCategory> =
            data.categories.iter().map(|c| (c.id.as_str(), c)).collect();
        let category_depth = |id: &str| -> usize {
            let mut depth = 0;
            let mut cursor: Option<&str> = Some(id);
            let mut seen: HashSet<&str> = HashSet::new();
            while let Some(cid) = cursor {
                if !seen.insert(cid) {
                    break;
                }
                match source_categories.get(cid) {
                    Some(c) => {
                        depth += 1;
                        cursor = c.parent_id.as_deref();
                    }
                    None => break,
                }
            }
            depth
        };
        let mut order: Vec<(usize, &EbillCategory, usize)> = data
            .categories
            .iter()
            .enumerate()
            .map(|(idx, c)| (idx, c, category_depth(&c.id)))
            .collect();
        order.sort_by_key(|(_, _, d)| *d);
        for (index, c, _) in &order {
            let item = incoming_item(&plan, "categories", *index);
            let existing_id = item.and_then(existing_id_of);
            let existing_alive = existing_id
                .as_ref()
                .map(|id| !dropped_category_ids.contains(id))
                .unwrap_or(false);
            if existing_alive {
                category_map.insert(c.id.clone(), existing_id.unwrap());
                continue;
            }
            if inc_dec("categories", *index) != "take" {
                continue;
            }
            let target_id = state.next_id()?;
            let parent_id = c
                .parent_id
                .as_ref()
                .and_then(|p| category_map.get(p).cloned());
            conn.execute(
                "INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![target_id, ledger_id, c.name, c.color, c.icon, parent_id],
            )?;
            category_map.insert(c.id.clone(), target_id);
        }
        for (index, c, _) in &order {
            if inc_dec("categories", *index) != "take" {
                continue;
            }
            let Some(target_id) = category_map.get(&c.id) else {
                continue;
            };
            let parent_id = c
                .parent_id
                .as_ref()
                .and_then(|p| category_map.get(p).cloned());
            conn.execute(
                "UPDATE ledger_categories SET name = ?1, color = ?2, icon = ?3, parent_id = ?4 WHERE id = ?5",
                params![c.name, c.color, c.icon, parent_id, target_id],
            )?;
        }

        // ---------- 附件夹 ----------
        let mut folder_map: HashMap<String, String> = HashMap::new();
        for (i, f) in data.attachment_folders.iter().enumerate() {
            let item = incoming_item(&plan, "attachmentFolders", i);
            let existing_id = item.and_then(existing_id_of);
            let existing_alive = existing_id
                .as_ref()
                .map(|id| !dropped_folder_ids.contains(id))
                .unwrap_or(false);
            let decision = inc_dec("attachmentFolders", i);
            if existing_alive {
                if decision == "drop" {
                    continue;
                }
                let eid = existing_id.unwrap();
                folder_map.insert(f.id.clone(), eid.clone());
                if decision == "take" {
                    conn.execute(
                        "UPDATE ledger_attachment_folders SET name = ?1 WHERE id = ?2",
                        params![f.name, eid],
                    )?;
                }
                continue;
            }
            if decision != "take" {
                continue;
            }
            let target_id = state.next_id()?;
            let created = if f.created_at == 0 { now } else { f.created_at };
            conn.execute(
                "INSERT INTO ledger_attachment_folders (id, ledger_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![target_id, ledger_id, f.name, created],
            )?;
            folder_map.insert(f.id.clone(), target_id);
        }

        // ---------- 附件 ----------
        let mut attachment_map: HashMap<String, String> = HashMap::new();
        let mut sha_to_upload: HashMap<String, String> = HashMap::new();
        for u in &existing_uploads {
            if let Some(sha) = &u.sha256 {
                if !sha.is_empty() && !dropped_attachment_ids.contains(&u.id) {
                    sha_to_upload.insert(sha.clone(), u.id.clone());
                }
            }
        }
        for (i, a) in data.attachments.iter().enumerate() {
            let decision = inc_dec("attachments", i);
            let item = incoming_item(&plan, "attachments", i);
            let existing_id = item.and_then(existing_id_of);
            let existing_alive = existing_id
                .as_ref()
                .map(|id| !dropped_attachment_ids.contains(id))
                .unwrap_or(false);
            let folder_id = a
                .folder_id
                .as_ref()
                .and_then(|fid| folder_map.get(fid).cloned());
            if existing_alive {
                if decision == "drop" {
                    continue;
                }
                let eid = existing_id.unwrap();
                attachment_map.insert(a.id.clone(), eid.clone());
                if decision == "take" {
                    let updated = if a.updated_at == 0 { now } else { a.updated_at };
                    conn.execute(
                        "UPDATE ledger_attachments SET name = ?1, folder_id = ?2, updated_at = ?3 WHERE ledger_id = ?4 AND upload_id = ?5",
                        params![a.name, folder_id, updated, ledger_id, eid],
                    )?;
                }
                continue;
            }
            if decision != "take" {
                continue;
            }
            let mut bytes = Vec::new();
            {
                let mut entry = archive
                    .by_name(&a.file)
                    .map_err(|_| fail("INVALID_EBILL", format!("缺少附件文件：{}", a.file)))?;
                entry
                    .read_to_end(&mut bytes)
                    .map_err(|_| fail("INVALID_EBILL", "附件读取失败"))?;
            }
            let mut upload_id = sha_to_upload.get(&a.sha256).cloned();
            if upload_id.is_none() {
                let new_id = state.next_id()?;
                let file_path = uploads_dir.join(&new_id);
                std::fs::write(&file_path, &bytes)?;
                written_files.push(file_path);
                let created = if a.created_at == 0 { now } else { a.created_at };
                conn.execute(
                    "INSERT INTO uploads (id, name, type, size, path, uploaded_by, created_at, sha256) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![new_id, a.name, a.mime_type, bytes.len() as i64, new_id, options.user_id, created, a.sha256],
                )?;
                sha_to_upload.insert(a.sha256.clone(), new_id.clone());
                upload_id = Some(new_id);
            }
            let upload_id = upload_id.unwrap();
            attachment_map.insert(a.id.clone(), upload_id.clone());
            let created = if a.created_at == 0 { now } else { a.created_at };
            let updated = if a.updated_at == 0 { now } else { a.updated_at };
            conn.execute(
                "INSERT OR IGNORE INTO ledger_attachments (ledger_id, upload_id, name, folder_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![ledger_id, upload_id, a.name, folder_id, created, updated],
            )?;
        }

        let require_ref = |value: Option<&String>, label: String| -> ApiResult<String> {
            value.cloned().ok_or_else(|| {
                fail(
                    "INVALID_DECISION",
                    format!("最终账本缺少引用的{label}，请调整决策"),
                )
            })
        };

        // ---------- 账目 ----------
        for (i, b) in data.bills.iter().enumerate() {
            if inc_dec("bills", i) != "take" {
                continue;
            }
            let bill_id = incoming_item(&plan, "bills", i)
                .and_then(existing_id_of)
                .unwrap_or(state.next_id()?);
            let mut payment_details: Vec<PaymentDetailStored> = Vec::new();
            for p in &b.payment_details {
                let category_id = require_ref(
                    category_map.get(&p.category_id),
                    format!("分类 {}", p.category_id),
                )?;
                let member_id = match &p.member_id {
                    Some(mid) => Some(require_ref(member_map.get(mid), format!("成员 {mid}"))?),
                    None => None,
                };
                payment_details.push(PaymentDetailStored {
                    id: state.next_id()?,
                    category_id,
                    member_id,
                    amount_cents: to_cents(p.amount),
                    paid_at: p.paid_at.clone(),
                });
            }
            let mut bearer_details: Vec<BearerDetailStored> = Vec::new();
            for d in &b.bearer_details {
                let member_id = require_ref(
                    member_map.get(&d.member_id),
                    format!("成员 {}", d.member_id),
                )?;
                bearer_details.push(BearerDetailStored {
                    member_id,
                    amount_cents: to_cents(d.amount),
                });
            }
            let mut bill_attachments: Vec<serde_json::Value> = Vec::new();
            for aid in &b.attachments {
                let upload_id = require_ref(attachment_map.get(aid), format!("附件 {aid}"))?;
                bill_attachments.push(json!({ "id": upload_id }));
            }
            let first_category = payment_details[0].category_id.clone();
            let created_by = member_map
                .get(&b.created_by)
                .or_else(|| member_map.get(&options.bind_member_id))
                .cloned()
                .unwrap_or_else(|| owner_member_id.clone());
            let created_at = if b.created_at == 0 { now } else { b.created_at };
            let updated_at = if b.updated_at == 0 { now } else { b.updated_at };
            conn.execute(
                "INSERT INTO bills (id, ledger_id, title, amount_cents, category_id, date, payers,
                    bearer_ids, bearer_weights, note, attachments, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10, ?11, ?12, ?13)",
                params![
                    bill_id,
                    ledger_id,
                    b.title,
                    to_cents(b.amount),
                    first_category,
                    b.date,
                    serde_json::to_string(&payment_details).unwrap_or_else(|_| "[]".to_string()),
                    serde_json::to_string(&bearer_details).unwrap_or_else(|_| "[]".to_string()),
                    b.note,
                    serde_json::to_string(&bill_attachments).unwrap_or_else(|_| "[]".to_string()),
                    created_by,
                    created_at,
                    updated_at
                ],
            )?;
        }

        // ---------- 结算 ----------
        for (i, s) in data.settlements.iter().enumerate() {
            if inc_dec("settlements", i) != "take" {
                continue;
            }
            let settlement_id = incoming_item(&plan, "settlements", i)
                .and_then(existing_id_of)
                .unwrap_or(state.next_id()?);
            let from_member_id = require_ref(
                member_map.get(&s.from_member_id),
                format!("成员 {}", s.from_member_id),
            )?;
            let to_member_id = require_ref(
                member_map.get(&s.to_member_id),
                format!("成员 {}", s.to_member_id),
            )?;
            let mut attachments: Vec<serde_json::Value> = Vec::new();
            for aid in &s.attachments {
                let upload_id = require_ref(attachment_map.get(aid), format!("附件 {aid}"))?;
                attachments.push(json!({ "id": upload_id }));
            }
            let created_by = member_map
                .get(&s.created_by)
                .or_else(|| member_map.get(&options.bind_member_id))
                .cloned()
                .unwrap_or_else(|| owner_member_id.clone());
            let created_at = if s.created_at == 0 { now } else { s.created_at };
            let updated_at = if s.updated_at == 0 { now } else { s.updated_at };
            conn.execute(
                "INSERT INTO settlements (id, ledger_id, from_member_id, to_member_id, amount_cents, date, note, attachments, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    settlement_id,
                    ledger_id,
                    from_member_id,
                    to_member_id,
                    to_cents(s.amount),
                    s.date,
                    s.note,
                    serde_json::to_string(&attachments).unwrap_or_else(|_| "[]".to_string()),
                    created_by,
                    created_at,
                    updated_at
                ],
            )?;
        }

        touch_ledger(&conn, &ledger_id, now)?;
        Ok(())
    })();

    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
            Ok(ledger_id)
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            for f in &written_files {
                let _ = std::fs::remove_file(f);
            }
            Err(e)
        }
    }
}
