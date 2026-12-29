use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::types::*;
use crate::models::{BillJson, LedgerJson, MemberJson, SettlementJson};
use crate::util::{normalize_key, to_cents};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub key: String,
    pub decision: String,
    pub suggested_decision: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incoming: Option<Value>,
    pub diff_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EntityCount {
    pub bills: i64,
    pub settlements: i64,
    pub members: i64,
    pub categories: i64,
    pub attachment_folders: i64,
    pub attachments: i64,
    pub total_amount_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanSections {
    pub bills: Vec<PlanItem>,
    pub settlements: Vec<PlanItem>,
    pub members: Vec<PlanItem>,
    pub categories: Vec<PlanItem>,
    pub attachment_folders: Vec<PlanItem>,
    pub attachments: Vec<PlanItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BindMemberOption {
    pub id: String,
    pub name: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetLedgerInfo {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanSource {
    pub ledger_name: String,
    pub format_version: i64,
    pub exported_at: String,
    pub ledger_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanTotals {
    pub before: EntityCount,
    pub after: EntityCount,
    pub delta: EntityCount,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPlan {
    pub source: PlanSource,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_ledger_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_ledger_name: Option<String>,
    pub bind_member_id: String,
    pub bind_member_options: Vec<BindMemberOption>,
    pub target_ledgers: Vec<TargetLedgerInfo>,
    pub totals: PlanTotals,
    pub sections: PlanSections,
    pub warnings: Vec<String>,
}

pub struct PlanInput<'a> {
    pub parsed: &'a ParsedEbill,
    pub mode: String,
    pub target_ledger_id: Option<String>,
    pub target_ledger: Option<&'a LedgerJson>,
    pub target_folders: &'a [TargetFolder],
    pub target_attachments: &'a [EbillAttachment],
    pub target_ledger_name: Option<String>,
    pub bind_member_id: String,
    pub target_ledgers: Vec<TargetLedgerInfo>,
    pub decisions: Option<&'a ImportDecisions>,
}

pub(crate) fn json_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => {
            x.as_f64().unwrap_or(0.0) == y.as_f64().unwrap_or(0.0)
        }
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(a, b)| json_equal(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).map(|yv| json_equal(v, yv)).unwrap_or(false))
        }
        _ => false,
    }
}

pub(crate) const IGNORED_DIFF_FIELDS: [&str; 4] = ["id", "boundUser", "createdByName", "createdBy"];

pub(crate) fn diff_fields_of(existing: Option<&Value>, incoming: Option<&Value>) -> Vec<String> {
    let (Some(e), Some(i)) = (existing, incoming) else {
        return Vec::new();
    };
    let (Some(eo), Some(io)) = (e.as_object(), i.as_object()) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = eo.keys().cloned().collect();
    for k in io.keys() {
        if !eo.contains_key(k) {
            keys.push(k.clone());
        }
    }
    let mut fields = Vec::new();
    for key in keys {
        if IGNORED_DIFF_FIELDS.contains(&key.as_str()) {
            continue;
        }
        let av = eo.get(&key).cloned().unwrap_or(Value::Null);
        let bv = io.get(&key).cloned().unwrap_or(Value::Null);
        if !json_equal(&av, &bv) {
            fields.push(key);
        }
    }
    fields
}

pub(crate) fn bill_key(b: &EbillBill) -> String {
    format!(
        "{}|{}|{}",
        normalize_key(&b.date),
        to_cents(b.amount),
        normalize_key(&b.title)
    )
}

pub(crate) fn settlement_key(s: &EbillSettlement, names: &dyn Fn(&str) -> String) -> String {
    format!(
        "{}|{}|{}|{}",
        normalize_key(&s.date),
        to_cents(s.amount),
        normalize_key(&names(&s.from_member_id)),
        normalize_key(&names(&s.to_member_id))
    )
}

pub(crate) type CategoryLookup<'a> = &'a dyn Fn(&str) -> Option<(String, Option<String>)>;

pub(crate) fn category_path(id: &str, lookup: CategoryLookup<'_>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut cursor: Option<String> = Some(id.to_string());
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(cid) = cursor {
        if !seen.insert(cid.clone()) {
            break;
        }
        match lookup(&cid) {
            Some((name, parent)) => {
                parts.insert(0, normalize_key(&name));
                cursor = parent;
            }
            None => break,
        }
    }
    parts.join("\u{0}")
}

pub(crate) fn bill_summary(
    b: &EbillBill,
    names: &dyn Fn(&str) -> String,
    attachment_names: &dyn Fn(&[String]) -> String,
) -> Value {
    let payment_details: Vec<Value> = b
        .payment_details
        .iter()
        .map(|p| {
            json!({
                "categoryId": p.category_id,
                "memberId": p.member_id,
                "amount": p.amount,
                "paidAt": p.paid_at,
            })
        })
        .collect();
    let bearer_details: Vec<Value> = b
        .bearer_details
        .iter()
        .map(|d| json!({ "memberId": d.member_id, "amount": d.amount }))
        .collect();
    json!({
        "id": b.id,
        "title": b.title,
        "amount": b.amount,
        "date": b.date,
        "note": b.note,
        "paymentDetails": payment_details,
        "bearerDetails": bearer_details,
        "attachments": b.attachments,
        "attachmentNames": attachment_names(&b.attachments),
        "createdBy": b.created_by,
        "createdByName": names(&b.created_by),
    })
}

pub(crate) fn settlement_summary(
    s: &EbillSettlement,
    names: &dyn Fn(&str) -> String,
    attachment_names: &dyn Fn(&[String]) -> String,
) -> Value {
    json!({
        "id": s.id,
        "fromMemberId": s.from_member_id,
        "fromMemberName": names(&s.from_member_id),
        "toMemberId": s.to_member_id,
        "toMemberName": names(&s.to_member_id),
        "amount": s.amount,
        "date": s.date,
        "note": s.note,
        "attachments": s.attachments,
        "attachmentNames": attachment_names(&s.attachments),
    })
}

pub(crate) fn count_from_ledger(ledger: &LedgerJson) -> EntityCount {
    let attachments: i64 = ledger
        .bills
        .iter()
        .map(|b| b.attachments.len() as i64)
        .sum::<i64>()
        + ledger
            .settlements
            .iter()
            .map(|s| s.attachments.len() as i64)
            .sum::<i64>();
    EntityCount {
        bills: ledger.bills.len() as i64,
        settlements: ledger.settlements.len() as i64,
        members: ledger.members.len() as i64,
        categories: ledger.categories.len() as i64,
        attachment_folders: 0,
        attachments,
        total_amount_cents: ledger.bills.iter().map(|b| to_cents(b.amount)).sum(),
    }
}

pub(crate) fn convert_bill_json(b: &BillJson) -> EbillBill {
    EbillBill {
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
        attachments: b.attachments.iter().map(|a| a.id.clone()).collect(),
        created_by: b.created_by.clone(),
        created_at: b.created_at,
        updated_at: b.updated_at,
    }
}

pub(crate) fn convert_settlement_json(s: &SettlementJson) -> EbillSettlement {
    EbillSettlement {
        id: s.id.clone(),
        from_member_id: s.from_member_id.clone(),
        to_member_id: s.to_member_id.clone(),
        amount: s.amount,
        date: s.date.clone(),
        note: s.note.clone(),
        attachments: s.attachments.iter().map(|a| a.id.clone()).collect(),
        created_by: s.created_by.clone(),
        created_at: s.created_at,
        updated_at: s.updated_at,
    }
}

pub fn build_import_plan(input: PlanInput) -> ImportPlan {
    let data = &input.parsed.data;
    let override_dec = input.decisions;
    let is_new = input.mode == "new" || input.target_ledger.is_none();
    let existing_only_suggested = if input.mode == "replace" {
        "drop"
    } else {
        "keep"
    };

    let target_members: &[MemberJson] = input
        .target_ledger
        .map(|l| l.members.as_slice())
        .unwrap_or(&[]);
    let member_names = |id: &str| -> String {
        target_members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .or_else(|| {
                data.members
                    .iter()
                    .find(|m| m.id == id)
                    .map(|m| m.name.clone())
            })
            .unwrap_or_default()
    };
    let incoming_member_names = |id: &str| -> String {
        data.members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .unwrap_or_default()
    };
    let existing_target_attachments = input.target_attachments;
    let incoming_attachment_names = |ids: &[String]| -> String {
        ids.iter()
            .map(|id| {
                data.attachments
                    .iter()
                    .find(|a| &a.id == id)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| id.clone())
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let existing_attachment_names = |ids: &[String]| -> String {
        ids.iter()
            .map(|id| {
                existing_target_attachments
                    .iter()
                    .find(|a| &a.id == id)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| id.clone())
            })
            .collect::<Vec<_>>()
            .join(", ")
    };

    let make_item = |section: &str,
                     key: String,
                     suggested: &str,
                     existing: Option<Value>,
                     incoming: Option<Value>|
     -> PlanItem {
        let decision = override_dec
            .and_then(|d| d.get(section))
            .and_then(|m| m.get(&key))
            .cloned()
            .unwrap_or_else(|| suggested.to_string());
        let diff_fields = diff_fields_of(existing.as_ref(), incoming.as_ref());
        let status = if existing.is_some() && incoming.is_some() {
            if diff_fields.is_empty() {
                "unchanged"
            } else if decision == "drop" {
                "removed"
            } else {
                "conflict"
            }
        } else if incoming.is_some() {
            if decision == "keep" {
                "unchanged"
            } else {
                "added"
            }
        } else if decision == "drop" {
            "removed"
        } else {
            "unchanged"
        };
        PlanItem {
            key,
            decision,
            suggested_decision: suggested.to_string(),
            status: status.to_string(),
            existing,
            incoming,
            diff_fields,
        }
    };

    // ---------- 账目 ----------
    let mut existing_bill_by_key: HashMap<String, EbillBill> = HashMap::new();
    if let Some(target) = input.target_ledger {
        for b in &target.bills {
            let converted = convert_bill_json(b);
            existing_bill_by_key.insert(bill_key(&converted), converted);
        }
    }
    let mut matched_bills: HashSet<String> = HashSet::new();
    let mut bills_items: Vec<PlanItem> = Vec::new();
    for (i, incoming) in data.bills.iter().enumerate() {
        let key = bill_key(incoming);
        let existing = existing_bill_by_key.get(&key);
        let in_summary = bill_summary(incoming, &incoming_member_names, &incoming_attachment_names);
        let ex_summary =
            existing.map(|e| bill_summary(e, &member_names, &existing_attachment_names));
        let same = diff_fields_of(ex_summary.as_ref(), Some(&in_summary)).is_empty();
        let suggested = if is_new {
            "take"
        } else if existing.is_some() {
            if same {
                "keep"
            } else {
                "take"
            }
        } else {
            "take"
        };
        if let Some(e) = existing {
            matched_bills.insert(e.id.clone());
        }
        bills_items.push(make_item(
            "bills",
            format!("incoming:{i}"),
            suggested,
            ex_summary,
            Some(in_summary),
        ));
    }
    if !is_new {
        if let Some(target) = input.target_ledger {
            for b in &target.bills {
                if matched_bills.contains(&b.id) {
                    continue;
                }
                let converted = convert_bill_json(b);
                let summary = bill_summary(&converted, &member_names, &existing_attachment_names);
                bills_items.push(make_item(
                    "bills",
                    format!("existing:{}", b.id),
                    existing_only_suggested,
                    Some(summary),
                    None,
                ));
            }
        }
    }

    // ---------- 结算 ----------
    let mut existing_settlement_by_key: HashMap<String, EbillSettlement> = HashMap::new();
    if let Some(target) = input.target_ledger {
        for s in &target.settlements {
            let converted = convert_settlement_json(s);
            existing_settlement_by_key.insert(settlement_key(&converted, &member_names), converted);
        }
    }
    let mut matched_settlements: HashSet<String> = HashSet::new();
    let mut settlement_items: Vec<PlanItem> = Vec::new();
    for (i, incoming) in data.settlements.iter().enumerate() {
        let key = settlement_key(incoming, &incoming_member_names);
        let existing = existing_settlement_by_key.get(&key);
        let in_summary =
            settlement_summary(incoming, &incoming_member_names, &incoming_attachment_names);
        let ex_summary =
            existing.map(|e| settlement_summary(e, &member_names, &existing_attachment_names));
        let same = diff_fields_of(ex_summary.as_ref(), Some(&in_summary)).is_empty();
        let suggested = if is_new {
            "take"
        } else if existing.is_some() {
            if same {
                "keep"
            } else {
                "take"
            }
        } else {
            "take"
        };
        if let Some(e) = existing {
            matched_settlements.insert(e.id.clone());
        }
        settlement_items.push(make_item(
            "settlements",
            format!("incoming:{i}"),
            suggested,
            ex_summary,
            Some(in_summary),
        ));
    }
    if !is_new {
        if let Some(target) = input.target_ledger {
            for s in &target.settlements {
                if matched_settlements.contains(&s.id) {
                    continue;
                }
                let converted = convert_settlement_json(s);
                let summary =
                    settlement_summary(&converted, &member_names, &existing_attachment_names);
                settlement_items.push(make_item(
                    "settlements",
                    format!("existing:{}", s.id),
                    existing_only_suggested,
                    Some(summary),
                    None,
                ));
            }
        }
    }

    // ---------- 成员 ----------
    let mut existing_member_by_name: HashMap<String, String> = HashMap::new();
    for m in target_members {
        existing_member_by_name.insert(normalize_key(&m.name), m.id.clone());
    }
    let mut matched_members: HashSet<String> = HashSet::new();
    let mut member_items: Vec<PlanItem> = Vec::new();
    for (i, m) in data.members.iter().enumerate() {
        let existing_id = existing_member_by_name.get(&normalize_key(&m.name));
        let existing = existing_id.and_then(|id| target_members.iter().find(|x| &x.id == id));
        let suggested = if is_new {
            "take"
        } else if existing.is_some() {
            "keep"
        } else {
            "take"
        };
        if let Some(e) = existing {
            matched_members.insert(e.id.clone());
        }
        let ex_summary = existing.map(|e| {
            json!({
                "id": e.id,
                "name": e.name,
                "role": e.role,
                "permission": e.permission,
            })
        });
        let in_summary = json!({
            "id": m.id,
            "name": m.name,
            "role": m.role,
            "permission": m.permission,
            "boundUser": m.bound_user.as_ref().map(|b| json!({
                "userId": b.user_id,
                "username": b.username,
            })),
        });
        member_items.push(make_item(
            "members",
            format!("incoming:{i}"),
            suggested,
            ex_summary,
            Some(in_summary),
        ));
    }
    if !is_new {
        for m in target_members {
            if matched_members.contains(&m.id) {
                continue;
            }
            let summary = json!({
                "id": m.id,
                "name": m.name,
                "role": m.role,
                "permission": m.permission,
            });
            member_items.push(make_item(
                "members",
                format!("existing:{}", m.id),
                existing_only_suggested,
                Some(summary),
                None,
            ));
        }
    }

    // ---------- 分类 ----------
    let existing_categories: &[crate::models::CategoryJson] = input
        .target_ledger
        .map(|l| l.categories.as_slice())
        .unwrap_or(&[]);
    let mut existing_category_by_id: HashMap<String, (String, Option<String>)> = HashMap::new();
    for c in existing_categories {
        existing_category_by_id.insert(c.id.clone(), (c.name.clone(), c.parent_id.clone()));
    }
    let mut existing_category_by_path: HashMap<String, String> = HashMap::new();
    for c in existing_categories {
        let path = category_path(&c.id, &|id| existing_category_by_id.get(id).cloned());
        existing_category_by_path.insert(path, c.id.clone());
    }
    let mut incoming_category_by_id: HashMap<String, (String, Option<String>)> = HashMap::new();
    for c in &data.categories {
        incoming_category_by_id.insert(c.id.clone(), (c.name.clone(), c.parent_id.clone()));
    }
    let mut matched_categories: HashSet<String> = HashSet::new();
    let mut category_items: Vec<PlanItem> = Vec::new();
    for (i, c) in data.categories.iter().enumerate() {
        let path = category_path(&c.id, &|id| incoming_category_by_id.get(id).cloned());
        let existing_id = existing_category_by_path.get(&path);
        let existing = existing_id.and_then(|id| existing_categories.iter().find(|x| &x.id == id));
        let suggested = if is_new {
            "take"
        } else if existing.is_some() {
            "keep"
        } else {
            "take"
        };
        if let Some(e) = existing {
            matched_categories.insert(e.id.clone());
        }
        let ex_summary = existing
            .map(|e| json!({ "id": e.id, "name": e.name, "color": e.color, "icon": e.icon }));
        let in_summary = json!({
            "id": c.id,
            "name": c.name,
            "color": c.color,
            "icon": c.icon,
        });
        category_items.push(make_item(
            "categories",
            format!("incoming:{i}"),
            suggested,
            ex_summary,
            Some(in_summary),
        ));
    }
    if !is_new {
        for c in existing_categories {
            if matched_categories.contains(&c.id) {
                continue;
            }
            let summary = json!({
                "id": c.id,
                "name": c.name,
                "color": c.color,
                "icon": c.icon,
            });
            category_items.push(make_item(
                "categories",
                format!("existing:{}", c.id),
                existing_only_suggested,
                Some(summary),
                None,
            ));
        }
    }

    // ---------- 附件夹 ----------
    let existing_folders = input.target_folders;
    let mut folder_by_name: HashMap<String, &TargetFolder> = HashMap::new();
    for f in existing_folders {
        folder_by_name.insert(normalize_key(&f.name), f);
    }
    let mut matched_folders: HashSet<String> = HashSet::new();
    let mut folder_items: Vec<PlanItem> = Vec::new();
    for (i, f) in data.attachment_folders.iter().enumerate() {
        let existing = folder_by_name.get(&normalize_key(&f.name));
        let suggested = if is_new {
            "take"
        } else if existing.is_some() {
            "keep"
        } else {
            "take"
        };
        if let Some(e) = existing {
            matched_folders.insert(e.id.clone());
        }
        let ex_summary = existing.map(|e| json!({ "id": e.id, "name": e.name }));
        let in_summary = json!({ "id": f.id, "name": f.name });
        folder_items.push(make_item(
            "attachmentFolders",
            format!("incoming:{i}"),
            suggested,
            ex_summary,
            Some(in_summary),
        ));
    }
    if !is_new {
        for f in existing_folders {
            if matched_folders.contains(&f.id) {
                continue;
            }
            let summary = json!({ "id": f.id, "name": f.name });
            folder_items.push(make_item(
                "attachmentFolders",
                format!("existing:{}", f.id),
                existing_only_suggested,
                Some(summary),
                None,
            ));
        }
    }

    // ---------- 附件 ----------
    let mut existing_attachment_by_sha: HashMap<String, &EbillAttachment> = HashMap::new();
    for a in existing_target_attachments {
        if !a.sha256.is_empty() {
            existing_attachment_by_sha.insert(a.sha256.clone(), a);
        }
    }
    let mut matched_attachments: HashSet<String> = HashSet::new();
    let mut attachment_items: Vec<PlanItem> = Vec::new();
    for (i, a) in data.attachments.iter().enumerate() {
        let existing = existing_attachment_by_sha.get(&a.sha256);
        let suggested = if is_new {
            "take"
        } else if existing.is_some() {
            "keep"
        } else {
            "take"
        };
        if let Some(e) = existing {
            matched_attachments.insert(e.id.clone());
        }
        let ex_summary = existing
            .map(|e| json!({ "id": e.id, "name": e.name, "size": e.size, "sha256": e.sha256 }));
        let in_summary = json!({
            "id": a.id,
            "name": a.name,
            "size": a.size,
            "sha256": a.sha256,
        });
        attachment_items.push(make_item(
            "attachments",
            format!("incoming:{i}"),
            suggested,
            ex_summary,
            Some(in_summary),
        ));
    }
    if !is_new {
        for a in existing_target_attachments {
            if matched_attachments.contains(&a.id) {
                continue;
            }
            let summary = json!({ "id": a.id, "name": a.name, "size": a.size });
            attachment_items.push(make_item(
                "attachments",
                format!("existing:{}", a.id),
                existing_only_suggested,
                Some(summary),
                None,
            ));
        }
    }

    // ---------- 汇总 ----------
    let before = match input.target_ledger {
        Some(target) => {
            let mut c = count_from_ledger(target);
            c.attachment_folders = existing_folders.len() as i64;
            c.attachments = existing_target_attachments.len() as i64;
            c
        }
        None => EntityCount::default(),
    };
    let mut bill_by_id: HashMap<String, f64> = HashMap::new();
    for item in &bills_items {
        let d = item.decision.as_str();
        if d == "drop" {
            continue;
        }
        let ex_id = item
            .existing
            .as_ref()
            .and_then(|v| v.get("id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let inc_id = item
            .incoming
            .as_ref()
            .and_then(|v| v.get("id"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let ex_amount = item
            .existing
            .as_ref()
            .and_then(|v| v.get("amount"))
            .and_then(|v| v.as_f64());
        let inc_amount = item
            .incoming
            .as_ref()
            .and_then(|v| v.get("amount"))
            .and_then(|v| v.as_f64());
        if let (Some(eid), Some(inc)) = (&ex_id, inc_amount) {
            if item.incoming.is_some() {
                bill_by_id.insert(
                    eid.clone(),
                    if d == "take" {
                        inc
                    } else {
                        ex_amount.unwrap_or(inc)
                    },
                );
                continue;
            }
        }
        if let (Some(eid), Some(ex)) = (&ex_id, ex_amount) {
            bill_by_id.insert(eid.clone(), ex);
        } else if let (Some(iid), Some(inc)) = (&inc_id, inc_amount) {
            if d == "take" {
                bill_by_id.insert(iid.clone(), inc);
            }
        }
    }
    let mut after = EntityCount {
        bills: bill_by_id.len() as i64,
        settlements: settlement_items
            .iter()
            .filter(|i| i.decision != "drop")
            .count() as i64,
        members: member_items.iter().filter(|i| i.decision != "drop").count() as i64,
        categories: category_items
            .iter()
            .filter(|i| i.decision != "drop")
            .count() as i64,
        attachment_folders: folder_items.iter().filter(|i| i.decision != "drop").count() as i64,
        attachments: attachment_items
            .iter()
            .filter(|i| i.decision != "drop")
            .count() as i64,
        total_amount_cents: bill_by_id.values().map(|a| to_cents(*a)).sum(),
    };
    let delta = EntityCount {
        bills: after.bills - before.bills,
        settlements: after.settlements - before.settlements,
        members: after.members - before.members,
        categories: after.categories - before.categories,
        attachment_folders: after.attachment_folders - before.attachment_folders,
        attachments: after.attachments - before.attachments,
        total_amount_cents: after.total_amount_cents - before.total_amount_cents,
    };
    let _ = &mut after;

    let mut warnings: Vec<String> = Vec::new();
    let bind_item = member_items.iter().find(|i| {
        i.incoming
            .as_ref()
            .and_then(|v| v.get("id"))
            .and_then(|v| v.as_str())
            == Some(input.bind_member_id.as_str())
    });
    if bind_item.is_none() || bind_item.map(|i| i.decision == "drop").unwrap_or(false) {
        warnings.push("bind_member_dropped".to_string());
    }
    if is_new && !data.members.iter().any(|m| m.id == input.bind_member_id) {
        warnings.push("bind_member_invalid".to_string());
    }

    ImportPlan {
        source: PlanSource {
            ledger_name: input.parsed.manifest.ledger_name.clone(),
            format_version: input.parsed.manifest.format_version,
            exported_at: input.parsed.manifest.exported_at.clone(),
            ledger_id: input.parsed.manifest.ledger_id.clone(),
        },
        mode: input.mode,
        target_ledger_id: input.target_ledger_id,
        target_ledger_name: input.target_ledger_name,
        bind_member_id: input.bind_member_id,
        bind_member_options: data
            .members
            .iter()
            .map(|m| BindMemberOption {
                id: m.id.clone(),
                name: m.name.clone(),
                role: m.role.clone(),
            })
            .collect(),
        target_ledgers: input.target_ledgers,
        totals: PlanTotals {
            before,
            after,
            delta,
        },
        sections: PlanSections {
            bills: bills_items,
            settlements: settlement_items,
            members: member_items,
            categories: category_items,
            attachment_folders: folder_items,
            attachments: attachment_items,
        },
        warnings,
    }
}
