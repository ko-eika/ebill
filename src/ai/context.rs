//! 对话上下文：请求/消息类型、账本上下文加载（成员、分类、账目摘要）与成员/分类匹配辅助。

use base64::Engine as _;
use chrono::{Local, NaiveDate};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::Value;

use crate::error::{ApiError, ApiResult};
use crate::models::*;
use crate::permissions::*;
use crate::util::*;

pub(crate) const MAX_MESSAGES: usize = 20;

pub(crate) const MAX_MESSAGE_CHARS: usize = 4000;

/// 上下文预算的下限 / 上限（字符数；按 1 token ≈ 1 字符保守估算）。
pub(crate) const MIN_INPUT_CHARS: usize = 2000;
pub(crate) const MAX_INPUT_CHARS: usize = 60_000;

/// 按模型配置的上下文窗口与最大输出计算历史消息可用的字符预算。
/// 至少保留 2000 字符，最多 60000 字符（避免异常配置放大请求体）。
pub(crate) fn max_input_chars(context_window: i64, max_output_tokens: i64) -> usize {
    let budget = context_window.saturating_sub(max_output_tokens).max(0);
    (budget as usize).clamp(MIN_INPUT_CHARS, MAX_INPUT_CHARS)
}

pub(crate) const MAX_IMAGE_BYTES: usize = 8_000_000;

pub(crate) const MAX_TOOL_CALLS: usize = 5;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatReq {
    pub(crate) model_id: String,
    #[serde(default)]
    pub(crate) ledger_id: Option<String>,
    pub(crate) messages: Vec<ChatMessage>,
    #[serde(default)]
    pub(crate) image: Option<ChatImage>,
    /// 本次对话使用的推理等级（需在模型配置的推理等级中）；缺省使用模型默认等级。
    #[serde(default)]
    pub(crate) reasoning_level: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ChatMessage {
    pub(crate) role: String,
    pub(crate) content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChatImage {
    pub(crate) data_url: String,
}

#[derive(Clone)]
pub(crate) struct MemberInfo {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) user_id: Option<String>,
    pub(crate) is_current: bool,
}

#[derive(Clone)]
pub(crate) struct CategoryInfo {
    pub(crate) id: String,
    pub(crate) name: String,
}

pub(crate) struct LedgerMeta {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) members: Vec<MemberInfo>,
    pub(crate) categories: Vec<CategoryInfo>,
}

pub(crate) struct LedgerOption {
    pub(crate) id: String,
    pub(crate) name: String,
}

pub(crate) struct ChatContext {
    pub(crate) ledger: Option<LedgerMeta>,
    pub(crate) ledgers: Vec<LedgerOption>,
    pub(crate) today: String,
}

pub(crate) struct BillLite {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) amount_cents: i64,
    pub(crate) date: String,
    pub(crate) note: String,
    pub(crate) payments: Vec<PaymentDetailStored>,
    pub(crate) bearers: Vec<BearerDetailStored>,
}

pub(crate) struct ToolResult {
    pub(crate) content: Value,
    pub(crate) card: Option<Value>,
}

// ---------- 通用校验 / 解析 ----------

pub(crate) fn valid_date(s: &str) -> bool {
    s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

pub(crate) fn validate_image(data_url: &str) -> ApiResult<()> {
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

pub(crate) fn truncate_chars(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

pub(crate) fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("")
        .to_lowercase()
}

pub(crate) fn opt_date_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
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

pub(crate) fn in_date_range(date: &str, from: Option<&str>, to: Option<&str>) -> bool {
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

pub(crate) fn load_members(conn: &Connection, ledger_id: &str) -> Result<Vec<MemberInfo>, String> {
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

pub(crate) fn load_categories(
    conn: &Connection,
    ledger_id: &str,
) -> Result<Vec<CategoryInfo>, String> {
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

pub(crate) fn load_bills(conn: &Connection, ledger_id: &str) -> Result<Vec<BillLite>, String> {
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

pub(crate) fn resolve_member(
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

pub(crate) fn current_member_id(members: &[MemberInfo], user_id: &str) -> Option<MemberInfo> {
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

pub(crate) fn match_category(categories: &[CategoryInfo], input: &str) -> Option<CategoryInfo> {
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

pub(crate) fn load_ledger_meta(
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

pub(crate) fn load_context(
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
