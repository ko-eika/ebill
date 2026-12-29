//! 账本领域规则：当前用户解析、同级重名校验，账目与转账输入校验及字段组装（不依赖 HTTP 层）。

use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::ledgers::data::*;
use crate::models::*;
use crate::state::AppState;
use crate::util::*;
use crate::validation::*;

pub(crate) fn get_active_user(conn: &Connection, user_id: &str) -> ApiResult<(String, String)> {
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

pub(crate) fn assert_sibling_name_free(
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PaymentDetailReq {
    pub(crate) category_id: String,
    pub(crate) member_id: Option<String>,
    pub(crate) amount: f64,
    pub(crate) paid_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BearerDetailReq {
    pub(crate) member_id: String,
    pub(crate) amount: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BillReq {
    pub(crate) title: String,
    pub(crate) amount: f64,
    pub(crate) date: String,
    pub(crate) payment_details: Vec<PaymentDetailReq>,
    pub(crate) bearer_details: Vec<BearerDetailReq>,
    pub(crate) note: Option<String>,
    pub(crate) attachments: Option<Vec<AttachmentRef>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SettlementReq {
    pub(crate) from_member_id: String,
    pub(crate) to_member_id: String,
    pub(crate) amount: f64,
    pub(crate) date: String,
    pub(crate) note: Option<String>,
    pub(crate) attachments: Option<Vec<AttachmentRef>>,
}

// ---------- 账本 ----------

pub(crate) struct BuiltBillFields {
    pub(crate) title: String,
    pub(crate) amount_cents: i64,
    pub(crate) category_id: String,
    pub(crate) date: String,
    pub(crate) payments_json: String,
    pub(crate) bearers_json: String,
    pub(crate) note: String,
    pub(crate) attachments_json: String,
}

pub(crate) fn validate_bill_input(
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

pub(crate) fn build_bill_fields(
    conn: &Connection,
    state: &AppState,
    ledger_id: &str,
    input: &BillReq,
    user_id: &str,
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
        user_id,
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

pub(crate) struct BuiltSettlementFields {
    pub(crate) from_member_id: String,
    pub(crate) to_member_id: String,
    pub(crate) amount_cents: i64,
    pub(crate) date: String,
    pub(crate) note: String,
    pub(crate) attachments_json: String,
}

pub(crate) fn validate_settlement_input(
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

pub(crate) fn build_settlement_fields(
    conn: &Connection,
    state: &AppState,
    ledger_id: &str,
    input: &SettlementReq,
    user_id: &str,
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
        user_id,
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
