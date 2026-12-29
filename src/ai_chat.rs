//! AI 账单助手：把用户消息交给 OpenAI 兼容模型，由后端执行只读查询工具并拼装结果。
//!
//! 设计约束（面向 9B 级本地模型）：
//! - 模型只负责理解语言与选择工具；金额、统计、余额、均摊全部由后端计算；
//! - 写操作只生成「账目草稿卡片」，用户在界面上确认后走现有 REST 接口落库；
//! - 所有工具按当前登录用户的账本权限执行；指定账本的会话不能跨账本访问；
//! - 最后一条用户消息可附带一张图片（支持视觉的模型直接在小票 / 截图上识图并调用草稿工具）。

use std::collections::{HashMap, HashSet};

use axum::body::Bytes;
use axum::extract::State;
use axum::response::Response;
use axum::Extension;
use base64::Engine as _;
use chrono::{Local, NaiveDate};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::ai_client::{
    build_client, chat_completion, parse_extra_body, UpstreamModel, CHAT_TIMEOUT_SECS,
};
use crate::ai_models::require_accessible_model;
use crate::auth::{json_response, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::models::{BearerDetailStored, PaymentDetailStored, PublicUser};
use crate::permissions::require_ledger_read;
use crate::state::AppState;
use crate::util::{allocate_cents, cents_to_amount, parse_json_array};
use crate::validation::parse_json;

const MAX_MESSAGES: usize = 20;
const MAX_MESSAGE_CHARS: usize = 4000;
const MAX_TOTAL_CHARS: usize = 16000;
const MAX_IMAGE_BYTES: usize = 8_000_000;
const MAX_TOOL_CALLS: usize = 5;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatReq {
    model_id: String,
    #[serde(default)]
    ledger_id: Option<String>,
    messages: Vec<ChatMessage>,
    #[serde(default)]
    image: Option<ChatImage>,
}

#[derive(Debug, Clone, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatImage {
    data_url: String,
}

#[derive(Clone)]
struct MemberInfo {
    id: String,
    name: String,
    user_id: Option<String>,
    is_current: bool,
}

#[derive(Clone)]
struct CategoryInfo {
    id: String,
    name: String,
}

struct LedgerMeta {
    id: String,
    name: String,
    members: Vec<MemberInfo>,
    categories: Vec<CategoryInfo>,
}

struct LedgerOption {
    id: String,
    name: String,
}

struct ChatContext {
    ledger: Option<LedgerMeta>,
    ledgers: Vec<LedgerOption>,
    today: String,
}

struct BillLite {
    id: String,
    title: String,
    amount_cents: i64,
    date: String,
    note: String,
    payments: Vec<PaymentDetailStored>,
    bearers: Vec<BearerDetailStored>,
}

struct ToolResult {
    content: Value,
    card: Option<Value>,
}

// ---------- 通用校验 / 解析 ----------

fn valid_date(s: &str) -> bool {
    s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

fn validate_image(data_url: &str) -> ApiResult<()> {
    let prefixes = [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/jpg;base64,",
        "data:image/webp;base64,",
        "data:image/gif;base64,",
    ];
    let prefix = prefixes
        .iter()
        .find(|p| data_url.starts_with(**p))
        .ok_or_else(|| ApiError::validation("image", "仅支持 PNG / JPEG / WEBP / GIF 图片"))?;
    let payload = &data_url[prefix.len()..];
    if payload.is_empty() || payload.len() > MAX_IMAGE_BYTES {
        return Err(ApiError::validation(
            "image",
            "图片过大，请压缩到 5MB 以内后重试",
        ));
    }
    base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|_| ApiError::validation("image", "图片数据不是合法的 base64"))?;
    Ok(())
}

fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("")
        .to_lowercase()
}

fn opt_date_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(value) => {
            if !valid_date(value) {
                Err(format!("参数 {key} 日期格式应为 YYYY-MM-DD"))
            } else {
                Ok(Some(value.to_string()))
            }
        }
        None => Ok(None),
    }
}

fn in_date_range(date: &str, from: Option<&str>, to: Option<&str>) -> bool {
    if let Some(from) = from {
        if date < from {
            return false;
        }
    }
    if let Some(to) = to {
        if date > to {
            return false;
        }
    }
    true
}

// ---------- 数据装载 ----------

fn load_members(conn: &Connection, ledger_id: &str) -> Result<Vec<MemberInfo>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, user_id FROM ledger_members WHERE ledger_id = ?1 ORDER BY rowid ASC",
        )
        .map_err(|e| format!("读取成员失败：{e}"))?;
    let rows = stmt
        .query_map([ledger_id], |row| {
            Ok(MemberInfo {
                id: row.get(0)?,
                name: row.get(1)?,
                user_id: row.get(2)?,
                is_current: false,
            })
        })
        .map_err(|e| format!("读取成员失败：{e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("读取成员失败：{e}"))
}

fn load_categories(conn: &Connection, ledger_id: &str) -> Result<Vec<CategoryInfo>, String> {
    let mut stmt = conn
        .prepare("SELECT id, name FROM ledger_categories WHERE ledger_id = ?1 ORDER BY rowid ASC")
        .map_err(|e| format!("读取分类失败：{e}"))?;
    let rows = stmt
        .query_map([ledger_id], |row| {
            Ok(CategoryInfo {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })
        .map_err(|e| format!("读取分类失败：{e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("读取分类失败：{e}"))
}

fn load_bills(conn: &Connection, ledger_id: &str) -> Result<Vec<BillLite>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, amount_cents, date, payers, bearer_ids, note
             FROM bills WHERE ledger_id = ?1 ORDER BY date ASC, rowid ASC",
        )
        .map_err(|e| format!("读取账目失败：{e}"))?;
    let rows = stmt
        .query_map([ledger_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .map_err(|e| format!("读取账目失败：{e}"))?;
    let mut bills = Vec::new();
    for row in rows {
        let (id, title, amount_cents, date, payers_raw, bearers_raw, note) =
            row.map_err(|e| format!("读取账目失败：{e}"))?;
        let payments: Vec<PaymentDetailStored> = parse_json_array(Some(&payers_raw));
        let bearers: Vec<BearerDetailStored> = parse_json_array(Some(&bearers_raw));
        bills.push(BillLite {
            id,
            title,
            amount_cents,
            date,
            note,
            payments,
            bearers,
        });
    }
    Ok(bills)
}

fn resolve_member(
    members: &[MemberInfo],
    input: &str,
    current_user_id: &str,
) -> Result<MemberInfo, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("成员名称不能为空".into());
    }
    let lower = raw.to_lowercase();
    if matches!(
        lower.as_str(),
        "我" | "自己" | "本人" | "me" | "myself" | "self"
    ) {
        return members
            .iter()
            .find(|m| m.user_id.as_deref() == Some(current_user_id))
            .map(|m| MemberInfo {
                id: m.id.clone(),
                name: m.name.clone(),
                user_id: m.user_id.clone(),
                is_current: true,
            })
            .ok_or_else(|| {
                "当前用户不是该账本成员，无法使用「我」；请直接指定成员姓名".to_string()
            });
    }
    if let Some(m) = members.iter().find(|m| m.id == raw) {
        return Ok(MemberInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            user_id: m.user_id.clone(),
            is_current: m.is_current,
        });
    }
    let target = normalize_name(raw);
    if let Some(m) = members.iter().find(|m| normalize_name(&m.name) == target) {
        return Ok(MemberInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            user_id: m.user_id.clone(),
            is_current: m.is_current,
        });
    }
    Err(format!(
        "成员「{}」不存在；可选成员：{}",
        raw,
        members
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join("、")
    ))
}

fn current_member_id(members: &[MemberInfo], user_id: &str) -> Option<MemberInfo> {
    members
        .iter()
        .find(|m| m.user_id.as_deref() == Some(user_id))
        .map(|m| MemberInfo {
            id: m.id.clone(),
            name: m.name.clone(),
            user_id: m.user_id.clone(),
            is_current: m.is_current,
        })
}

fn match_category(categories: &[CategoryInfo], input: &str) -> Option<CategoryInfo> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(c) = categories.iter().find(|c| c.id == raw) {
        return Some(c.clone());
    }
    let target = normalize_name(raw);
    if let Some(c) = categories
        .iter()
        .find(|c| normalize_name(&c.name) == target)
    {
        return Some(c.clone());
    }
    let partial: Vec<&CategoryInfo> = categories
        .iter()
        .filter(|c| {
            let name = normalize_name(&c.name);
            !name.is_empty() && (name.contains(&target) || target.contains(&name))
        })
        .collect();
    if partial.len() == 1 {
        return Some(partial[0].clone());
    }
    None
}

fn load_ledger_meta(
    conn: &Connection,
    ledger_id: &str,
    user_id: &str,
) -> Result<LedgerMeta, String> {
    let name: String = conn
        .query_row("SELECT name FROM ledgers WHERE id = ?1", [ledger_id], |r| {
            r.get(0)
        })
        .map_err(|_| "账本不存在".to_string())?;
    let mut members = load_members(conn, ledger_id)?;
    for member in &mut members {
        member.is_current = member.user_id.as_deref() == Some(user_id);
    }
    let categories = load_categories(conn, ledger_id)?;
    Ok(LedgerMeta {
        id: ledger_id.to_string(),
        name,
        members,
        categories,
    })
}

fn load_context(
    conn: &Connection,
    user: &PublicUser,
    ledger_id: Option<&str>,
) -> ApiResult<ChatContext> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.name FROM ledgers l
         JOIN ledger_members lm ON lm.ledger_id = l.id
         WHERE lm.user_id = ?1
         ORDER BY l.updated_at DESC, l.rowid DESC",
    )?;
    let ledgers: Vec<LedgerOption> = stmt
        .query_map([&user.id], |row| {
            Ok(LedgerOption {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let ledger = match ledger_id {
        Some(id) => {
            let access = require_ledger_read(conn, id, user)?;
            Some(
                load_ledger_meta(conn, &access.ledger.id, &user.id)
                    .map_err(|_| ApiError::internal())?,
            )
        }
        None => None,
    };
    Ok(ChatContext {
        ledger,
        ledgers,
        today: Local::now().format("%Y-%m-%d").to_string(),
    })
}

// ---------- 提示词与工具定义 ----------

fn system_prompt(ctx: &ChatContext) -> String {
    let mut prompt = String::new();
    prompt.push_str("你是 EikaBill 的账单整理助手。请用简洁的简体中文回答（用户使用其他语言时跟随用户语言）。\n");
    prompt.push_str("必须遵守：\n");
    prompt.push_str("1. 涉及账本金额、统计、明细、余额或重复账目时，必须先调用工具获取真实数据，绝不编造数字；所有计算以工具结果为准。\n");
    prompt.push_str("2. 用户要求记账、说「记一笔」或发送小票图片时，必须先调用 suggest_bill_draft 工具生成草稿卡片；不要用文字自己写草稿代替工具调用。工具返回成功后提醒用户核对并点击「确认记账」；草稿只有用户确认后才会保存，不要声称已经保存。\n");
    prompt
        .push_str("3. 信息不足时先询问用户（例如未说明账本、金额、成员或分摊方式），不要猜测。\n");
    prompt.push_str("4. 回答简短，可用列表；金额单位为元。\n");
    prompt.push_str(
        "5. 使用纯文本回答，不要输出 Markdown 标记（如 **、#、` 等）；列举时每行以「- 」开头。\n",
    );
    prompt.push_str(&format!("当前日期：{}。\n", ctx.today));
    if let Some(ledger) = &ctx.ledger {
        let members = ledger
            .members
            .iter()
            .map(|m| {
                format!(
                    "{}{}({})",
                    if m.is_current { "*" } else { "" },
                    m.name,
                    m.id
                )
            })
            .collect::<Vec<_>>()
            .join("、");
        let mut cats = String::new();
        for cat in &ledger.categories {
            let piece = if cats.is_empty() {
                format!("{}({})", cat.name, cat.id)
            } else {
                format!("、{}({})", cat.name, cat.id)
            };
            if cats.chars().count() + piece.chars().count() > 900 {
                cats.push_str(" 等");
                break;
            }
            cats.push_str(&piece);
        }
        prompt.push_str(&format!(
            "当前账本：{}({})。成员（* 为当前用户）：{}。分类：{}。\n",
            truncate_chars(&ledger.name, 60),
            ledger.id,
            members,
            cats
        ));
    } else {
        let list = ctx
            .ledgers
            .iter()
            .map(|l| format!("{}({})", l.name, l.id))
            .collect::<Vec<_>>()
            .join("、");
        prompt.push_str(&format!(
            "当前未指定账本。用户可访问的账本：{}。操作具体账本时需确认用户要处理哪个账本；若只有一个账本可直接使用。\n",
            if list.is_empty() { "（无）".to_string() } else { list }
        ));
    }
    prompt
}

fn tools_definition() -> Value {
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

fn resolve_ledger_id(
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

fn tool_get_ledger_overview(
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

fn tool_query_bills(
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

fn tool_category_stats(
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

fn tool_member_balances(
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

fn tool_find_duplicates(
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

fn tool_suggest_bill_draft(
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

fn run_tool(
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

fn validate_messages(req: &ChatReq, model_supports_vision: bool) -> ApiResult<()> {
    if req.messages.is_empty() {
        return Err(ApiError::validation("messages", "消息不能为空"));
    }
    if req.messages.len() > MAX_MESSAGES {
        return Err(ApiError::validation(
            "messages",
            "对话轮次过多，请刷新后重试",
        ));
    }
    let mut total_chars = 0usize;
    for message in &req.messages {
        if !matches!(message.role.as_str(), "user" | "assistant") {
            return Err(ApiError::validation("messages", "消息角色不合法"));
        }
        let chars = message.content.chars().count();
        if chars > MAX_MESSAGE_CHARS {
            return Err(ApiError::validation("messages", "单条消息最多 4000 个字符"));
        }
        total_chars += chars;
    }
    if total_chars > MAX_TOTAL_CHARS {
        return Err(ApiError::validation("messages", "对话内容过长，请新开对话"));
    }
    let last = req.messages.last().expect("非空已检查");
    if last.role != "user" {
        return Err(ApiError::validation("messages", "最后一条消息需由用户发送"));
    }
    if let Some(image) = &req.image {
        if !model_supports_vision {
            return Err(ApiError::new(
                400,
                "AI_VISION_UNSUPPORTED",
                "当前模型未开启视觉能力，无法识别图片",
            ));
        }
        validate_image(&image.data_url)?;
    } else if last.content.trim().is_empty() {
        return Err(ApiError::validation("messages", "消息内容不能为空"));
    }
    Ok(())
}

pub async fn chat(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ChatReq = parse_json(&body)?;

    let (model_row, ctx) = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let model_row = require_accessible_model(&conn, &user.id, &req.model_id)?;
        if !model_row.enabled {
            return Err(ApiError::new(400, "AI_MODEL_DISABLED", "该模型已停用"));
        }
        validate_messages(&req, model_row.supports_vision)?;
        let ctx = load_context(&conn, &user, req.ledger_id.as_deref())?;
        (model_row, ctx)
    };

    let extra_body = parse_extra_body(&model_row.extra_body).ok().flatten();
    let cfg = UpstreamModel {
        base_url: model_row.base_url.clone(),
        api_key: model_row.api_key.clone(),
        model: model_row.model.clone(),
        temperature: model_row.temperature,
        max_tokens: model_row.max_tokens,
        reasoning: model_row.reasoning,
        extra_body,
    };
    let client = build_client(CHAT_TIMEOUT_SECS)
        .map_err(|msg| ApiError::new(500, "AI_CLIENT_ERROR", msg))?;

    let system = system_prompt(&ctx);
    let mut upstream_messages: Vec<Value> = vec![json!({ "role": "system", "content": system })];
    let last_index = req.messages.len() - 1;
    for (index, message) in req.messages.iter().enumerate() {
        if index == last_index {
            if let Some(image) = &req.image {
                let text = if message.content.trim().is_empty() {
                    "请识别这张图片中的消费信息并帮我记账。".to_string()
                } else {
                    message.content.clone()
                };
                upstream_messages.push(json!({
                    "role": "user",
                    "content": [
                        { "type": "text", "text": text },
                        { "type": "image_url", "image_url": { "url": image.data_url } }
                    ]
                }));
                continue;
            }
        }
        upstream_messages.push(json!({ "role": message.role, "content": message.content }));
    }

    let tools = tools_definition();
    let supports_tools = model_row.supports_tools;
    let max_calls = if supports_tools { MAX_TOOL_CALLS } else { 1 };
    let mut cards: Vec<Value> = Vec::new();
    let mut reply = String::new();
    let (mut prompt_tokens, mut completion_tokens, mut total_tokens) = (0i64, 0i64, 0i64);

    for round in 0..max_calls {
        // 最后一轮不再提供工具，强制模型基于已有结果给出回答
        let allow_tools = supports_tools && round + 1 < max_calls;
        let completion = chat_completion(
            &client,
            &cfg,
            &upstream_messages,
            if allow_tools { Some(&tools) } else { None },
        )
        .await
        .map_err(|msg| {
            ApiError::new(502, "AI_UPSTREAM_ERROR", format!("模型服务调用失败：{msg}"))
        })?;
        if let Some(usage) = &completion.usage {
            prompt_tokens += usage
                .get("prompt_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            completion_tokens += usage
                .get("completion_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            total_tokens += usage
                .get("total_tokens")
                .and_then(Value::as_i64)
                .unwrap_or(0);
        }
        let message = completion.message;
        let content = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let tool_calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if tool_calls.is_empty() || !allow_tools {
            reply = content;
            break;
        }
        upstream_messages.push(json!({
            "role": "assistant",
            "content": content,
            "tool_calls": tool_calls,
        }));
        for call in &tool_calls {
            let call_id = call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = call
                .pointer("/function/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw_args = call
                .pointer("/function/arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}");
            let parsed_args: Result<Value, _> = if raw_args.trim().is_empty() {
                Ok(json!({}))
            } else {
                serde_json::from_str(raw_args)
            };
            let outcome = match parsed_args {
                Err(_) => Err("工具参数不是合法 JSON，请重新调用并传入合法 JSON 参数".to_string()),
                Ok(args) => {
                    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
                    run_tool(&conn, &user, &ctx, name, &args)
                }
            };
            let tool_content = match outcome {
                Ok(result) => {
                    if let Some(card) = result.card {
                        cards.push(card);
                    }
                    result.content
                }
                Err(msg) => json!({ "ok": false, "error": msg }),
            };
            upstream_messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": tool_content.to_string(),
            }));
        }
    }

    let usage = if total_tokens > 0 || prompt_tokens > 0 || completion_tokens > 0 {
        json!({
            "promptTokens": prompt_tokens,
            "completionTokens": completion_tokens,
            "totalTokens": total_tokens,
        })
    } else {
        Value::Null
    };
    Ok(json_response(
        200,
        &json!({
            "reply": reply.trim(),
            "cards": cards,
            "model": model_row.model,
            "usage": usage,
        }),
        None,
    ))
}
