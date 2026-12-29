//! 助手工具集：账本概览、查账目、分类统计、成员余额、查重与账单草稿卡片生成。
//! 所有工具按当前登录用户的账本权限执行，写操作只产出草稿卡片、不落库。

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::Connection;
use serde_json::{json, Value};

use super::context::*;
use crate::models::{BearerDetailStored, PublicUser};
use crate::permissions::require_ledger_read;
use crate::util::{allocate_cents, cents_to_amount};

pub(crate) fn tools_definition() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "get_ledger_overview",
                "description": "查询账本在指定日期范围内的总支出、账目数量与已付/未付金额（金额单位：元）。不传日期表示全部时间。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ledgerId": { "type": "string", "description": "账本 ID；当前会话已指定账本时可省略" },
                        "from": { "type": "string", "description": "开始日期 YYYY-MM-DD（可选）" },
                        "to": { "type": "string", "description": "结束日期 YYYY-MM-DD（可选）" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "query_bills",
                "description": "查询账目明细（最多 30 条）；可按日期范围、分类名、成员名、关键词、金额范围筛选，返回合计金额与条数。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ledgerId": { "type": "string", "description": "账本 ID，可省略" },
                        "from": { "type": "string", "description": "开始日期 YYYY-MM-DD" },
                        "to": { "type": "string", "description": "结束日期 YYYY-MM-DD" },
                        "category": { "type": "string", "description": "分类名称（或 ID）" },
                        "member": { "type": "string", "description": "成员姓名（付款人或承担人包含该成员即可）" },
                        "keyword": { "type": "string", "description": "标题或备注关键词" },
                        "minAmount": { "type": "number", "description": "最小金额（元）" },
                        "maxAmount": { "type": "number", "description": "最大金额（元）" },
                        "limit": { "type": "integer", "description": "返回条数上限，默认 20，最大 30" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "category_stats",
                "description": "按分类汇总指定日期范围的支出（金额、笔数、占比），用于消费结构分析。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ledgerId": { "type": "string", "description": "账本 ID，可省略" },
                        "from": { "type": "string", "description": "开始日期 YYYY-MM-DD" },
                        "to": { "type": "string", "description": "结束日期 YYYY-MM-DD" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "member_balances",
                "description": "计算账本各成员当前余额与建议转账方案（正数=应收，负数=应付）；只统计已付款账目与已记录的结算转账。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ledgerId": { "type": "string", "description": "账本 ID，可省略" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "find_duplicates",
                "description": "查找疑似重复记账的账目（金额相同、标题相同且日期相差不超过 3 天）。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ledgerId": { "type": "string", "description": "账本 ID，可省略" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "suggest_bill_draft",
                "description": "生成一笔账目草稿卡片让用户确认（不会直接保存到账本）。金额单位为元；bearers 为共同承担人的姓名列表（按人数平均分摊），不传表示当前用户自己承担；payer 为付款人姓名，不传表示当前用户；category 使用账本已有分类名称，没有合适的分类时填一个建议的新分类名。",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "ledgerId": { "type": "string", "description": "账本 ID，可省略" },
                        "title": { "type": "string", "description": "账目标题，如商户名或用途" },
                        "amount": { "type": "number", "description": "总金额（元）" },
                        "date": { "type": "string", "description": "日期 YYYY-MM-DD，默认今天" },
                        "category": { "type": "string", "description": "分类名称（已有分类优先）" },
                        "payer": { "type": "string", "description": "付款人姓名，默认当前用户" },
                        "bearers": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "共同承担人姓名列表（平均分摊）；省略表示当前用户独立承担"
                        },
                        "note": { "type": "string", "description": "备注（可选）" }
                    },
                    "required": ["title", "amount"]
                }
            }
        }
    ])
}

// ---------- 工具执行 ----------

pub(crate) fn resolve_ledger_id(
    conn: &Connection,
    user: &PublicUser,
    ctx: &ChatContext,
    args: &Value,
) -> Result<String, String> {
    let arg_id = args
        .get("ledgerId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match &ctx.ledger {
        Some(ledger) => {
            if let Some(arg) = arg_id {
                if arg != ledger.id {
                    return Err("当前会话限定在一个账本内，不能操作其他账本".into());
                }
            }
            Ok(ledger.id.clone())
        }
        None => {
            let id = arg_id.ok_or_else(|| {
                "缺少 ledgerId：请根据系统提示中的账本列表填写，或先询问用户要处理哪个账本"
                    .to_string()
            })?;
            require_ledger_read(conn, id, user)
                .map_err(|_| "账本不存在或没有访问权限".to_string())?;
            Ok(id.to_string())
        }
    }
}

pub(crate) fn tool_get_ledger_overview(
    conn: &Connection,
    ctx: &ChatContext,
    args: &Value,
    user: &PublicUser,
) -> Result<Value, String> {
    let ledger_id = resolve_ledger_id(conn, user, ctx, args)?;
    let from = opt_date_arg(args, "from")?;
    let to = opt_date_arg(args, "to")?;
    let ledger_name: String = conn
        .query_row(
            "SELECT name FROM ledgers WHERE id = ?1",
            [&ledger_id],
            |r| r.get(0),
        )
        .map_err(|_| "账本不存在".to_string())?;
    let bills = load_bills(conn, &ledger_id)?;
    let mut total_cents = 0i64;
    let mut paid_cents = 0i64;
    let mut unpaid_cents = 0i64;
    let mut count = 0usize;
    let mut first_date: Option<String> = None;
    let mut last_date: Option<String> = None;
    for bill in &bills {
        if !in_date_range(&bill.date, from.as_deref(), to.as_deref()) {
            continue;
        }
        count += 1;
        total_cents += bill.amount_cents;
        for payment in &bill.payments {
            if payment.member_id.is_some() {
                paid_cents += payment.amount_cents;
            } else {
                unpaid_cents += payment.amount_cents;
            }
        }
        if first_date
            .as_deref()
            .map(|d| bill.date.as_str() < d)
            .unwrap_or(true)
        {
            first_date = Some(bill.date.clone());
        }
        if last_date
            .as_deref()
            .map(|d| bill.date.as_str() > d)
            .unwrap_or(true)
        {
            last_date = Some(bill.date.clone());
        }
    }
    Ok(json!({
        "ledgerId": ledger_id,
        "ledgerName": ledger_name,
        "from": from,
        "to": to,
        "billCount": count,
        "totalSpent": cents_to_amount(total_cents),
        "paidAmount": cents_to_amount(paid_cents),
        "unpaidAmount": cents_to_amount(unpaid_cents),
        "firstDate": first_date,
        "lastDate": last_date,
        "currency": "CNY",
    }))
}

pub(crate) fn tool_query_bills(
    conn: &Connection,
    ctx: &ChatContext,
    args: &Value,
    user: &PublicUser,
) -> Result<Value, String> {
    let ledger_id = resolve_ledger_id(conn, user, ctx, args)?;
    let from = opt_date_arg(args, "from")?;
    let to = opt_date_arg(args, "to")?;
    let members = load_members(conn, &ledger_id)?;
    let categories = load_categories(conn, &ledger_id)?;
    let category_filter = match args
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(match_category(&categories, raw).ok_or_else(|| {
            format!(
                "分类「{}」不存在；可选分类：{}",
                raw,
                categories
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            )
        })?),
        None => None,
    };
    let member_filter = match args
        .get("member")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(resolve_member(&members, raw, &user.id)?),
        None => None,
    };
    let keyword = args
        .get("keyword")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let min_cents = args
        .get("minAmount")
        .and_then(Value::as_f64)
        .map(|v| (v * 100.0).round() as i64);
    let max_cents = args
        .get("maxAmount")
        .and_then(Value::as_f64)
        .map(|v| (v * 100.0).round() as i64);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).clamp(1, 30))
        .unwrap_or(20);

    let member_map: HashMap<&str, &str> = members
        .iter()
        .map(|m| (m.id.as_str(), m.name.as_str()))
        .collect();
    let category_map: HashMap<&str, &str> = categories
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();

    let bills = load_bills(conn, &ledger_id)?;
    let mut matched: Vec<&BillLite> = Vec::new();
    let mut total_cents = 0i64;
    for bill in &bills {
        if !in_date_range(&bill.date, from.as_deref(), to.as_deref()) {
            continue;
        }
        if let Some(min) = min_cents {
            if bill.amount_cents < min {
                continue;
            }
        }
        if let Some(max) = max_cents {
            if bill.amount_cents > max {
                continue;
            }
        }
        if let Some(cat) = &category_filter {
            if !bill.payments.iter().any(|p| p.category_id == cat.id) {
                continue;
            }
        }
        if let Some(member) = &member_filter {
            let involved = bill
                .payments
                .iter()
                .any(|p| p.member_id.as_deref() == Some(member.id.as_str()))
                || bill.bearers.iter().any(|b| b.member_id == member.id);
            if !involved {
                continue;
            }
        }
        if let Some(kw) = &keyword {
            let haystack = format!("{} {}", bill.title, bill.note).to_lowercase();
            if !haystack.contains(kw) {
                continue;
            }
        }
        total_cents += bill.amount_cents;
        matched.push(bill);
    }
    let total_matched = matched.len();
    matched.reverse();
    let mut rows = Vec::new();
    for bill in matched.into_iter().take(limit) {
        let mut cats: Vec<String> = Vec::new();
        for payment in &bill.payments {
            let name = category_map
                .get(payment.category_id.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| "未分类".to_string());
            if !cats.contains(&name) {
                cats.push(name);
            }
        }
        let mut payers: Vec<String> = Vec::new();
        let mut has_unpaid = false;
        for payment in &bill.payments {
            match &payment.member_id {
                Some(id) => {
                    if let Some(name) = member_map.get(id.as_str()) {
                        if !payers.contains(&name.to_string()) {
                            payers.push(name.to_string());
                        }
                    }
                }
                None => has_unpaid = true,
            }
        }
        let mut bearers: Vec<String> = Vec::new();
        for bearer in &bill.bearers {
            if let Some(name) = member_map.get(bearer.member_id.as_str()) {
                if !bearers.contains(&name.to_string()) {
                    bearers.push(name.to_string());
                }
            }
        }
        rows.push(json!({
            "id": bill.id,
            "date": bill.date,
            "title": truncate_chars(&bill.title, 80),
            "amount": cents_to_amount(bill.amount_cents),
            "category": cats.join("、"),
            "payer": if payers.is_empty() && has_unpaid { "未付款".to_string() } else { payers.join("、") },
            "bearers": bearers,
            "note": truncate_chars(&bill.note, 100),
        }));
    }
    let ledger_name: String = conn
        .query_row(
            "SELECT name FROM ledgers WHERE id = ?1",
            [&ledger_id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    Ok(json!({
        "ledgerId": ledger_id,
        "ledgerName": ledger_name,
        "from": from,
        "to": to,
        "totalMatched": total_matched,
        "totalAmount": cents_to_amount(total_cents),
        "returned": rows.len(),
        "bills": rows,
    }))
}

pub(crate) fn tool_category_stats(
    conn: &Connection,
    ctx: &ChatContext,
    args: &Value,
    user: &PublicUser,
) -> Result<Value, String> {
    let ledger_id = resolve_ledger_id(conn, user, ctx, args)?;
    let from = opt_date_arg(args, "from")?;
    let to = opt_date_arg(args, "to")?;
    let categories = load_categories(conn, &ledger_id)?;
    let category_names: HashMap<&str, &str> = categories
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();
    let bills = load_bills(conn, &ledger_id)?;

    let mut totals: HashMap<String, i64> = HashMap::new();
    let mut counts: HashMap<String, HashSet<String>> = HashMap::new();
    let mut total_cents = 0i64;
    for bill in &bills {
        if !in_date_range(&bill.date, from.as_deref(), to.as_deref()) {
            continue;
        }
        total_cents += bill.amount_cents;
        for payment in &bill.payments {
            let name = category_names
                .get(payment.category_id.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| "未分类".to_string());
            *totals.entry(name.clone()).or_insert(0) += payment.amount_cents;
            counts.entry(name).or_default().insert(bill.id.clone());
        }
    }
    let mut items: Vec<(String, i64, usize)> = totals
        .into_iter()
        .map(|(name, cents)| {
            let count = counts.get(&name).map(|s| s.len()).unwrap_or(0);
            (name, cents, count)
        })
        .collect();
    items.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let rows: Vec<Value> = items
        .into_iter()
        .take(30)
        .map(|(name, cents, count)| {
            let percent = if total_cents > 0 {
                ((cents as f64 / total_cents as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            json!({
                "categoryName": name,
                "amount": cents_to_amount(cents),
                "count": count,
                "percent": percent,
            })
        })
        .collect();
    Ok(json!({
        "ledgerId": ledger_id,
        "from": from,
        "to": to,
        "totalSpent": cents_to_amount(total_cents),
        "items": rows,
    }))
}

pub(crate) fn tool_member_balances(
    conn: &Connection,
    ctx: &ChatContext,
    args: &Value,
    user: &PublicUser,
) -> Result<Value, String> {
    let ledger_id = resolve_ledger_id(conn, user, ctx, args)?;
    let members = load_members(conn, &ledger_id)?;
    let bills = load_bills(conn, &ledger_id)?;
    let member_ids: HashSet<&str> = members.iter().map(|m| m.id.as_str()).collect();

    struct Entry {
        paid: i64,
        paid_share: i64,
        unpaid_share: i64,
        out: i64,
        incoming: i64,
    }
    let mut entries: HashMap<String, Entry> = members
        .iter()
        .map(|m| {
            (
                m.id.clone(),
                Entry {
                    paid: 0,
                    paid_share: 0,
                    unpaid_share: 0,
                    out: 0,
                    incoming: 0,
                },
            )
        })
        .collect();

    for bill in &bills {
        let bearers: Vec<&BearerDetailStored> = bill
            .bearers
            .iter()
            .filter(|b| member_ids.contains(b.member_id.as_str()) && b.amount_cents > 0)
            .collect();
        let weights: Vec<f64> = bearers.iter().map(|b| b.amount_cents as f64).collect();
        for payment in &bill.payments {
            let is_paid = payment.member_id.is_some();
            if let Some(payer_id) = &payment.member_id {
                if let Some(entry) = entries.get_mut(payer_id) {
                    entry.paid += payment.amount_cents;
                }
            }
            if weights.is_empty() {
                continue;
            }
            let shares = allocate_cents(payment.amount_cents, &weights);
            for (bearer, share) in bearers.iter().zip(shares.iter()) {
                if let Some(entry) = entries.get_mut(&bearer.member_id) {
                    if is_paid {
                        entry.paid_share += *share;
                    } else {
                        entry.unpaid_share += *share;
                    }
                }
            }
        }
    }

    let mut stmt = conn
        .prepare(
            "SELECT from_member_id, to_member_id, amount_cents FROM settlements WHERE ledger_id = ?1",
        )
        .map_err(|e| format!("读取结算记录失败：{e}"))?;
    let settlement_rows = stmt
        .query_map([&ledger_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|e| format!("读取结算记录失败：{e}"))?;
    for row in settlement_rows {
        let (from_id, to_id, cents) = row.map_err(|e| format!("读取结算记录失败：{e}"))?;
        if let Some(entry) = entries.get_mut(&from_id) {
            entry.out += cents;
        }
        if let Some(entry) = entries.get_mut(&to_id) {
            entry.incoming += cents;
        }
    }

    let mut balances: Vec<(String, String, i64)> = Vec::new();
    let mut member_rows = Vec::new();
    for member in &members {
        let entry = entries.get(&member.id).expect("成员条目已初始化");
        let balance = entry.paid - entry.paid_share + (entry.out - entry.incoming);
        balances.push((member.id.clone(), member.name.clone(), balance));
        member_rows.push(json!({
            "memberId": member.id,
            "name": member.name,
            "balance": cents_to_amount(balance),
            "paid": cents_to_amount(entry.paid),
            "paidShare": cents_to_amount(entry.paid_share),
            "unpaidShare": cents_to_amount(entry.unpaid_share),
        }));
    }

    let mut creditors: Vec<(String, String, i64)> = balances
        .iter()
        .filter(|(_, _, b)| *b > 0)
        .cloned()
        .collect();
    let mut debtors: Vec<(String, String, i64)> = balances
        .iter()
        .filter(|(_, _, b)| *b < 0)
        .map(|(id, name, b)| (id.clone(), name.clone(), -*b))
        .collect();
    creditors.sort_by_key(|item| std::cmp::Reverse(item.2));
    debtors.sort_by_key(|item| std::cmp::Reverse(item.2));
    let mut plan = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < creditors.len() && j < debtors.len() {
        let amount = creditors[i].2.min(debtors[j].2);
        if amount > 0 {
            plan.push(json!({
                "fromMemberId": debtors[j].0,
                "from": debtors[j].1,
                "toMemberId": creditors[i].0,
                "to": creditors[i].1,
                "amount": cents_to_amount(amount),
            }));
        }
        creditors[i].2 -= amount;
        debtors[j].2 -= amount;
        if creditors[i].2 <= 0 {
            i += 1;
        }
        if debtors[j].2 <= 0 {
            j += 1;
        }
    }
    Ok(json!({
        "ledgerId": ledger_id,
        "note": "balance 为正表示应收（别人应还给他），为负表示应付；仅统计已付款账目与已记录结算",
        "members": member_rows,
        "settlePlan": plan,
    }))
}

pub(crate) fn tool_find_duplicates(
    conn: &Connection,
    ctx: &ChatContext,
    args: &Value,
    user: &PublicUser,
) -> Result<Value, String> {
    let ledger_id = resolve_ledger_id(conn, user, ctx, args)?;
    let bills = load_bills(conn, &ledger_id)?;
    let categories = load_categories(conn, &ledger_id)?;
    let category_map: HashMap<&str, &str> = categories
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();
    let members = load_members(conn, &ledger_id)?;
    let member_map: HashMap<&str, &str> = members
        .iter()
        .map(|m| (m.id.as_str(), m.name.as_str()))
        .collect();

    let mut groups = Vec::new();
    'outer: for i in 0..bills.len() {
        for j in (i + 1)..bills.len() {
            let a = &bills[i];
            let b = &bills[j];
            if a.amount_cents != b.amount_cents {
                continue;
            }
            let title_a = normalize_name(&a.title);
            let title_b = normalize_name(&b.title);
            if title_a.is_empty() || title_a != title_b {
                continue;
            }
            let (Some(da), Some(db)) = (
                NaiveDate::parse_from_str(&a.date, "%Y-%m-%d").ok(),
                NaiveDate::parse_from_str(&b.date, "%Y-%m-%d").ok(),
            ) else {
                continue;
            };
            if (da - db).num_days().abs() > 3 {
                continue;
            }
            let row_of = |bill: &BillLite| {
                let category = bill
                    .payments
                    .first()
                    .and_then(|p| category_map.get(p.category_id.as_str()))
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "未分类".to_string());
                let payer = bill
                    .payments
                    .iter()
                    .find_map(|p| p.member_id.as_ref())
                    .and_then(|id| member_map.get(id.as_str()))
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "未付款".to_string());
                json!({
                    "id": bill.id,
                    "date": bill.date,
                    "title": truncate_chars(&bill.title, 80),
                    "amount": cents_to_amount(bill.amount_cents),
                    "category": category,
                    "payer": payer,
                })
            };
            groups.push(json!({
                "reason": "金额与标题相同，日期相差不超过 3 天",
                "bills": [row_of(a), row_of(b)],
            }));
            if groups.len() >= 10 {
                break 'outer;
            }
        }
    }
    Ok(json!({
        "ledgerId": ledger_id,
        "note": "疑似重复仅为规则筛查结果，请让用户核对后再决定是否删除；不要自动删除账目",
        "groups": groups,
    }))
}

pub(crate) fn tool_suggest_bill_draft(
    conn: &Connection,
    ctx: &ChatContext,
    args: &Value,
    user: &PublicUser,
) -> Result<ToolResult, String> {
    let ledger_id = resolve_ledger_id(conn, user, ctx, args)?;
    let access = require_ledger_read(conn, &ledger_id, user)
        .map_err(|_| "账本不存在或没有访问权限".to_string())?;
    if !access.can_write {
        return Err("当前用户在账本只有只读权限，不能生成记账草稿".into());
    }
    let title_raw = args
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if title_raw.is_empty() {
        return Err("title 不能为空".into());
    }
    let title = truncate_chars(title_raw, 100);
    let amount = args
        .get("amount")
        .and_then(|v| {
            v.as_f64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        })
        .ok_or_else(|| "amount 需为数字（单位：元）".to_string())?;
    if !amount.is_finite() || amount <= 0.0 || amount > 1_000_000_000.0 {
        return Err("amount 需为大于 0 的金额（单位：元）".into());
    }
    let total_cents = (amount * 100.0).round() as i64;
    if total_cents <= 0 {
        return Err("amount 过小".into());
    }
    let date = opt_date_arg(args, "date")?.unwrap_or_else(|| ctx.today.clone());
    let members = load_members(conn, &ledger_id)?;
    if members.is_empty() {
        return Err("账本还没有成员，无法生成记账草稿".into());
    }
    let categories = load_categories(conn, &ledger_id)?;
    let ledger_name: String = access.ledger.name.clone();

    let payer = match args
        .get("payer")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => resolve_member(&members, raw, &user.id)?,
        None => current_member_id(&members, &user.id)
            .ok_or_else(|| "未指定付款人，且当前用户不是账本成员；请指定 payer".to_string())?,
    };

    let mut bearer_names: Vec<String> = Vec::new();
    match args.get("bearers") {
        Some(Value::Array(list)) => {
            for item in list {
                match item.as_str() {
                    Some(name) if !name.trim().is_empty() => bearer_names.push(name.to_string()),
                    _ => return Err("bearers 需为成员姓名字符串数组".into()),
                }
            }
        }
        Some(Value::Null) | None => {}
        Some(_) => return Err("bearers 需为成员姓名字符串数组".into()),
    }
    let mut bearers: Vec<MemberInfo> = Vec::new();
    if bearer_names.is_empty() {
        bearers.push(payer.clone());
    } else {
        let mut seen = HashSet::new();
        for name in &bearer_names {
            let member = resolve_member(&members, name, &user.id)?;
            if seen.insert(member.id.clone()) {
                bearers.push(member);
            }
        }
    }
    let weights = vec![1.0; bearers.len()];
    let shares = allocate_cents(total_cents, &weights);
    if shares.iter().any(|s| *s <= 0) {
        return Err("金额过小，无法在这么多承担人之间均分".into());
    }
    let bearer_rows: Vec<Value> = bearers
        .iter()
        .zip(shares.iter())
        .map(|(member, cents)| {
            json!({
                "memberId": member.id,
                "name": member.name,
                "amount": cents_to_amount(*cents),
            })
        })
        .collect();

    let category_raw = args
        .get("category")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let (category_id, category_name, suggested_category) = match category_raw {
        Some(raw) => match match_category(&categories, raw) {
            Some(cat) => (Some(cat.id), Some(cat.name), None::<String>),
            None => (
                None,
                Some(truncate_chars(raw, 40)),
                Some(truncate_chars(raw, 40)),
            ),
        },
        None => (None, None, None),
    };
    let note = args
        .get("note")
        .and_then(Value::as_str)
        .map(|s| truncate_chars(s.trim(), 500))
        .unwrap_or_default();

    let draft = json!({
        "type": "bill_draft",
        "ledgerId": ledger_id,
        "ledgerName": ledger_name,
        "title": title,
        "amount": cents_to_amount(total_cents),
        "date": date,
        "categoryId": category_id,
        "categoryName": category_name,
        "suggestedCategoryName": suggested_category,
        "payerId": payer.id,
        "payerName": payer.name,
        "bearers": bearer_rows,
        "note": note,
    });
    let content = json!({
        "ok": true,
        "message": "已生成账目草稿卡片，等待用户在界面上确认后才会保存；请提醒用户核对并点击确认。",
    });
    Ok(ToolResult {
        content,
        card: Some(draft),
    })
}

pub(crate) fn run_tool(
    conn: &Connection,
    user: &PublicUser,
    ctx: &ChatContext,
    name: &str,
    args: &Value,
) -> Result<ToolResult, String> {
    if !args.is_object() {
        return Err("工具参数需为 JSON 对象".into());
    }
    match name {
        "get_ledger_overview" => Ok(ToolResult {
            content: tool_get_ledger_overview(conn, ctx, args, user)?,
            card: None,
        }),
        "query_bills" => Ok(ToolResult {
            content: tool_query_bills(conn, ctx, args, user)?,
            card: None,
        }),
        "category_stats" => Ok(ToolResult {
            content: tool_category_stats(conn, ctx, args, user)?,
            card: None,
        }),
        "member_balances" => Ok(ToolResult {
            content: tool_member_balances(conn, ctx, args, user)?,
            card: None,
        }),
        "find_duplicates" => Ok(ToolResult {
            content: tool_find_duplicates(conn, ctx, args, user)?,
            card: None,
        }),
        "suggest_bill_draft" => tool_suggest_bill_draft(conn, ctx, args, user),
        _ => Err(format!("未知工具：{name}")),
    }
}

// ---------- 对话入口 ----------
