use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::util::{cents_to_amount, parse_json_array};

pub fn map_ledger_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LedgerRow> {
    Ok(LedgerRow {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        color: row.get(3)?,
        created_by: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub fn get_ledger_row(conn: &Connection, ledger_id: &str) -> ApiResult<LedgerRow> {
    conn.query_row(
        "SELECT id, name, description, color, created_by, created_at, updated_at FROM ledgers WHERE id = ?1",
        params![ledger_id],
        map_ledger_row,
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("LEDGER_NOT_FOUND", "账本不存在或你没有访问权限"))
}

pub fn map_member_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemberRow> {
    Ok(MemberRow {
        id: row.get(0)?,
        ledger_id: row.get(1)?,
        name: row.get(2)?,
        user_id: row.get(3)?,
        role: row.get(4)?,
        permission: row.get(5)?,
        joined_at: row.get(6)?,
    })
}

pub fn get_member_row(conn: &Connection, ledger_id: &str, member_id: &str) -> ApiResult<MemberRow> {
    conn.query_row(
        "SELECT id, ledger_id, name, user_id, role, permission, joined_at
         FROM ledger_members WHERE ledger_id = ?1 AND id = ?2",
        params![ledger_id, member_id],
        map_member_row,
    )
    .optional()?
    .ok_or_else(|| ApiError::new(400, "INVALID_MEMBER", "成员不存在"))
}

pub fn get_ledger_member_ids(conn: &Connection, ledger_id: &str) -> ApiResult<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT id FROM ledger_members WHERE ledger_id = ?1")?;
    let ids = stmt
        .query_map(params![ledger_id], |r| r.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    Ok(ids)
}

pub fn find_member_by_user_id(
    conn: &Connection,
    ledger_id: &str,
    user_id: &str,
) -> ApiResult<Option<MemberRow>> {
    Ok(conn
        .query_row(
            "SELECT id, ledger_id, name, user_id, role, permission, joined_at
             FROM ledger_members WHERE ledger_id = ?1 AND user_id = ?2",
            params![ledger_id, user_id],
            map_member_row,
        )
        .optional()?)
}

pub fn is_ledger_owner(conn: &Connection, ledger_id: &str, user_id: &str) -> ApiResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM ledger_members
             WHERE ledger_id = ?1 AND user_id = ?2 AND role = 'owner' LIMIT 1",
            params![ledger_id, user_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

pub fn get_owner_member(conn: &Connection, ledger_id: &str) -> ApiResult<MemberRow> {
    conn.query_row(
        "SELECT id, ledger_id, name, user_id, role, permission, joined_at
         FROM ledger_members WHERE ledger_id = ?1 AND role = 'owner' LIMIT 1",
        params![ledger_id],
        map_member_row,
    )
    .optional()?
    .ok_or_else(|| ApiError::new(400, "NO_OWNER", "账本缺少所有者"))
}

pub fn current_member_id(conn: &Connection, ledger_id: &str, user_id: &str) -> ApiResult<String> {
    if let Some(member) = find_member_by_user_id(conn, ledger_id, user_id)? {
        return Ok(member.id);
    }
    let owner = conn
        .query_row(
            "SELECT id FROM ledger_members WHERE ledger_id = ?1 AND role = 'owner' LIMIT 1",
            params![ledger_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    owner.ok_or_else(|| ApiError::new(400, "NO_OWNER", "账本缺少所有者"))
}

pub fn touch_ledger(conn: &Connection, ledger_id: &str, at: i64) -> ApiResult<()> {
    conn.execute(
        "UPDATE ledgers SET updated_at = ?1 WHERE id = ?2",
        params![at, ledger_id],
    )?;
    Ok(())
}

pub fn map_category_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CategoryRow> {
    Ok(CategoryRow {
        id: row.get(0)?,
        ledger_id: row.get(1)?,
        name: row.get(2)?,
        color: row.get(3)?,
        icon: row.get(4)?,
        parent_id: row.get(5)?,
    })
}

pub fn get_category_row(
    conn: &Connection,
    ledger_id: &str,
    category_id: &str,
) -> ApiResult<CategoryRow> {
    conn.query_row(
        "SELECT id, ledger_id, name, color, icon, parent_id
         FROM ledger_categories WHERE ledger_id = ?1 AND id = ?2",
        params![ledger_id, category_id],
        map_category_row,
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("CATEGORY_NOT_FOUND", "分类不存在"))
}

pub fn map_bill_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BillRow> {
    Ok(BillRow {
        id: row.get(0)?,
        ledger_id: row.get(1)?,
        title: row.get(2)?,
        amount_cents: row.get(3)?,
        category_id: row.get(4)?,
        date: row.get(5)?,
        payers: row.get(6)?,
        bearer_ids: row.get(7)?,
        note: row.get(8)?,
        attachments: row.get(9)?,
        created_by: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

pub const BILL_SELECT: &str =
    "SELECT id, ledger_id, title, amount_cents, category_id, date, payers, bearer_ids, note, attachments, created_by, created_at, updated_at FROM bills";

pub fn get_bill_row(conn: &Connection, ledger_id: &str, bill_id: &str) -> ApiResult<BillRow> {
    conn.query_row(
        &format!("{BILL_SELECT} WHERE ledger_id = ?1 AND id = ?2"),
        params![ledger_id, bill_id],
        map_bill_row,
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("BILL_NOT_FOUND", "账目不存在"))
}

pub fn map_settlement_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SettlementRow> {
    Ok(SettlementRow {
        id: row.get(0)?,
        ledger_id: row.get(1)?,
        from_member_id: row.get(2)?,
        to_member_id: row.get(3)?,
        amount_cents: row.get(4)?,
        date: row.get(5)?,
        note: row.get(6)?,
        attachments: row.get(7)?,
        created_by: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub const SETTLEMENT_SELECT: &str =
    "SELECT id, ledger_id, from_member_id, to_member_id, amount_cents, date, note, attachments, created_by, created_at, updated_at FROM settlements";

pub fn get_settlement_row(
    conn: &Connection,
    ledger_id: &str,
    settlement_id: &str,
) -> ApiResult<SettlementRow> {
    conn.query_row(
        &format!("{SETTLEMENT_SELECT} WHERE ledger_id = ?1 AND id = ?2"),
        params![ledger_id, settlement_id],
        map_settlement_row,
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("SETTLEMENT_NOT_FOUND", "转账记录不存在"))
}

pub fn map_joined_attachment(row: &rusqlite::Row<'_>) -> rusqlite::Result<LedgerAttachmentRow> {
    Ok(LedgerAttachmentRow {
        ledger_id: row.get(0)?,
        upload_id: row.get(1)?,
        name: row.get(2)?,
        folder_id: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        upload_name: row.get(6)?,
        upload_type: row.get(7)?,
        upload_size: row.get(8)?,
        upload_path: row.get(9)?,
        upload_uploaded_by: row.get(10)?,
        upload_created_at: row.get(11)?,
        upload_sha256: row.get(12)?,
    })
}

pub const JOINED_ATTACHMENT_SELECT: &str =
    "SELECT la.ledger_id, la.upload_id, la.name, la.folder_id, la.created_at, la.updated_at,
            u.name AS upload_name, u.type AS upload_type, u.size AS upload_size,
            u.path AS upload_path, u.uploaded_by AS upload_uploaded_by,
            u.created_at AS upload_created_at, u.sha256 AS upload_sha256
     FROM ledger_attachments la JOIN uploads u ON u.id = la.upload_id";

pub fn get_ledger_attachment_with_upload(
    conn: &Connection,
    ledger_id: &str,
    upload_id: &str,
) -> ApiResult<Option<LedgerAttachmentRow>> {
    Ok(conn
        .query_row(
            &format!("{JOINED_ATTACHMENT_SELECT} WHERE la.ledger_id = ?1 AND la.upload_id = ?2"),
            params![ledger_id, upload_id],
            map_joined_attachment,
        )
        .optional()?)
}

pub fn ensure_ledger_attachment(
    conn: &Connection,
    ledger_id: &str,
    upload_id: &str,
    fallback_name: Option<&str>,
    now: i64,
) -> ApiResult<LedgerAttachmentRow> {
    let upload = conn
        .query_row(
            "SELECT id, name FROM uploads WHERE id = ?1",
            params![upload_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
        .ok_or_else(|| ApiError::new(400, "INVALID_ATTACHMENT", "附件不存在或已失效"))?;
    if let Some(row) = get_ledger_attachment_with_upload(conn, ledger_id, upload_id)? {
        return Ok(row);
    }
    let name = fallback_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(upload.1);
    conn.execute(
        "INSERT OR IGNORE INTO ledger_attachments (ledger_id, upload_id, name, folder_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, NULL, ?4, ?5)",
        params![ledger_id, upload_id, name, now, now],
    )?;
    get_ledger_attachment_with_upload(conn, ledger_id, upload_id)?.ok_or_else(ApiError::internal)
}

pub fn resolve_attachments(
    conn: &Connection,
    ledger_id: &str,
    attachments: &[crate::validation::AttachmentRef],
    now: i64,
    base_path: &str,
    user_id: &str,
) -> ApiResult<Vec<AttachmentJson>> {
    let mut result: Vec<AttachmentJson> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in attachments {
        if !seen.insert(item.id.clone()) {
            continue;
        }
        if get_ledger_attachment_with_upload(conn, ledger_id, &item.id)?.is_none() {
            // 允许成员将本人上传的 upload 关联进账本；禁止引用其他用户未入本账本库的附件。
            let uploaded_by: Option<Option<String>> = conn
                .query_row(
                    "SELECT uploaded_by FROM uploads WHERE id = ?1",
                    params![item.id],
                    |r| r.get(0),
                )
                .optional()?;
            match uploaded_by {
                Some(Some(uid)) if uid == user_id => {}
                _ => return Err(ApiError::forbidden("当前权限不足，无法管理附件")),
            }
        }
        let row = ensure_ledger_attachment(conn, ledger_id, &item.id, None, now)?;
        result.push(AttachmentJson {
            id: row.upload_id.clone(),
            name: row.name,
            size: row.upload_size,
            mime_type: row.upload_type,
            url: crate::config::upload_url(base_path, &row.upload_id),
        });
    }
    Ok(result)
}

pub fn hydrate_attachments(
    conn: &Connection,
    ledger_id: &str,
    raw: Option<&str>,
    base_path: &str,
) -> ApiResult<Vec<AttachmentJson>> {
    let parsed = parse_json_array::<serde_json::Value>(raw);
    let mut result: Vec<AttachmentJson> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in parsed {
        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        if let Some(row) = get_ledger_attachment_with_upload(conn, ledger_id, id)? {
            result.push(AttachmentJson {
                id: row.upload_id.clone(),
                name: row.name,
                size: row.upload_size,
                mime_type: row.upload_type,
                url: crate::config::upload_url(base_path, &row.upload_id),
            });
            continue;
        }
        let upload = conn
            .query_row(
                "SELECT id, name, size, type FROM uploads WHERE id = ?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;
        if let Some((uid, name, size, mime)) = upload {
            result.push(AttachmentJson {
                id: uid.clone(),
                name,
                size,
                mime_type: mime,
                url: crate::config::upload_url(base_path, &uid),
            });
        }
    }
    Ok(result)
}

pub fn build_ledger_json(
    conn: &Connection,
    ledger_id: &str,
    base_path: &str,
) -> ApiResult<LedgerJson> {
    let ledger = get_ledger_row(conn, ledger_id)?;

    let mut members_stmt = conn.prepare(
        "SELECT lm.id, lm.ledger_id, lm.name, lm.user_id, lm.role, lm.permission, lm.joined_at, u.username
         FROM ledger_members lm LEFT JOIN users u ON u.id = lm.user_id
         WHERE lm.ledger_id = ?1 ORDER BY lm.rowid ASC",
    )?;
    let members: Vec<MemberRowWithUser> = members_stmt
        .query_map(params![ledger_id], |row| {
            Ok(MemberRowWithUser {
                id: row.get(0)?,
                ledger_id: row.get(1)?,
                name: row.get(2)?,
                user_id: row.get(3)?,
                role: row.get(4)?,
                permission: row.get(5)?,
                joined_at: row.get(6)?,
                username: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut cat_stmt = conn.prepare(
        "SELECT id, ledger_id, name, color, icon, parent_id FROM ledger_categories WHERE ledger_id = ?1 ORDER BY rowid ASC",
    )?;
    let categories: Vec<CategoryJson> = cat_stmt
        .query_map(params![ledger_id], map_category_row)?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|c| CategoryJson {
            id: c.id,
            name: c.name,
            color: c.color,
            icon: c.icon,
            parent_id: c.parent_id,
        })
        .collect();

    let mut bill_stmt = conn.prepare(&format!(
        "{BILL_SELECT} WHERE ledger_id = ?1 ORDER BY rowid ASC"
    ))?;
    let bill_rows: Vec<BillRow> = bill_stmt
        .query_map(params![ledger_id], map_bill_row)?
        .collect::<Result<Vec<_>, _>>()?;

    let mut settlement_stmt = conn.prepare(&format!(
        "{SETTLEMENT_SELECT} WHERE ledger_id = ?1 ORDER BY rowid ASC"
    ))?;
    let settlement_rows: Vec<SettlementRow> = settlement_stmt
        .query_map(params![ledger_id], map_settlement_row)?
        .collect::<Result<Vec<_>, _>>()?;

    let members_json = members
        .into_iter()
        .map(|m| {
            let (user_id, username) = if m.user_id.is_some() {
                (m.user_id, m.username)
            } else {
                (None, None)
            };
            MemberJson {
                id: m.id,
                name: m.name,
                username: if user_id.is_some() { username } else { None },
                user_id,
                role: m.role,
                permission: m.permission,
                joined_at: m.joined_at,
            }
        })
        .collect::<Vec<_>>();

    let bills_json = bill_rows
        .into_iter()
        .map(|row| {
            let payment_details: Vec<PaymentDetailStored> = parse_json_array(Some(&row.payers));
            let bearer_details: Vec<BearerDetailStored> = parse_json_array(Some(&row.bearer_ids));
            let attachments =
                hydrate_attachments(conn, &row.ledger_id, Some(&row.attachments), base_path)?;
            Ok(BillJson {
                id: row.id,
                ledger_id: row.ledger_id,
                title: row.title,
                amount: cents_to_amount(row.amount_cents),
                date: row.date,
                payment_details: payment_details
                    .into_iter()
                    .map(|p| PaymentDetailJson {
                        id: p.id,
                        category_id: p.category_id,
                        member_id: p.member_id,
                        amount: cents_to_amount(p.amount_cents),
                        paid_at: p.paid_at,
                    })
                    .collect(),
                bearer_details: bearer_details
                    .into_iter()
                    .map(|d| BearerDetailJson {
                        member_id: d.member_id,
                        amount: cents_to_amount(d.amount_cents),
                    })
                    .collect(),
                note: row.note,
                attachments,
                created_by: row.created_by,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;

    let settlements_json = settlement_rows
        .into_iter()
        .map(|row| {
            let attachments =
                hydrate_attachments(conn, &row.ledger_id, Some(&row.attachments), base_path)?;
            Ok(SettlementJson {
                id: row.id,
                ledger_id: row.ledger_id,
                from_member_id: row.from_member_id,
                to_member_id: row.to_member_id,
                amount: cents_to_amount(row.amount_cents),
                date: row.date,
                note: row.note,
                attachments,
                created_by: row.created_by,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
        })
        .collect::<ApiResult<Vec<_>>>()?;

    Ok(LedgerJson {
        id: ledger.id,
        name: ledger.name,
        description: ledger.description,
        color: ledger.color,
        members: members_json,
        categories,
        bills: bills_json,
        settlements: settlements_json,
        created_at: ledger.created_at,
        updated_at: ledger.updated_at,
    })
}

pub fn attachment_mime(row: &LedgerAttachmentRow) -> String {
    row.upload_type.clone()
}

#[allow(dead_code)]
fn _unused(_m: HashMap<String, String>) {}
