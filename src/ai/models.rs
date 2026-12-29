//! AI 模型配置领域：模型行读写、可见性与权限判断、配置校验、共享关系与默认模型偏好。
//! HTTP 处理器与连通性探针在 `crate::api::ai`。

use std::collections::HashSet;

use rusqlite::*;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::ai::client::*;
use crate::error::{ApiError, ApiResult};
use crate::util::*;

pub const MODEL_SELECT_COLUMNS: &str = "id, owner_id, name, base_url, api_key, model, temperature, max_tokens, reasoning, supports_tools, supports_vision, extra_body, enabled, visibility, last_test_at, last_test_ok, last_test_message, created_at, updated_at";

#[derive(Debug, Clone)]
pub struct AiModelRow {
    pub id: String,
    pub owner_id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f64,
    pub max_tokens: i64,
    pub reasoning: bool,
    pub supports_tools: bool,
    pub supports_vision: bool,
    pub extra_body: String,
    pub enabled: bool,
    pub visibility: String,
    pub last_test_at: Option<i64>,
    pub last_test_ok: Option<bool>,
    pub last_test_message: String,
    pub created_at: i64,
    pub updated_at: i64,
}

pub fn map_model_row(row: &Row<'_>) -> rusqlite::Result<AiModelRow> {
    Ok(AiModelRow {
        id: row.get(0)?,
        owner_id: row.get(1)?,
        name: row.get(2)?,
        base_url: row.get(3)?,
        api_key: row.get(4)?,
        model: row.get(5)?,
        temperature: row.get(6)?,
        max_tokens: row.get(7)?,
        reasoning: row.get::<_, i64>(8)? != 0,
        supports_tools: row.get::<_, i64>(9)? != 0,
        supports_vision: row.get::<_, i64>(10)? != 0,
        extra_body: row.get(11)?,
        enabled: row.get::<_, i64>(12)? != 0,
        visibility: row.get(13)?,
        last_test_at: row.get(14)?,
        last_test_ok: row.get::<_, Option<i64>>(15)?.map(|v| v != 0),
        last_test_message: row.get(16)?,
        created_at: row.get(17)?,
        updated_at: row.get(18)?,
    })
}

pub fn get_model_row(conn: &Connection, id: &str) -> ApiResult<Option<AiModelRow>> {
    let sql = format!("SELECT {MODEL_SELECT_COLUMNS} FROM ai_models WHERE id = ?1");
    Ok(conn.query_row(&sql, [id], map_model_row).optional()?)
}

/// 当前用户是否可使用 / 可见该模型（所有者、公开、或被指定共享）。
pub fn can_access_model(conn: &Connection, user_id: &str, row: &AiModelRow) -> ApiResult<bool> {
    if row.owner_id == user_id {
        return Ok(true);
    }
    match row.visibility.as_str() {
        "public" => Ok(true),
        "shared" => {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM ai_model_shares WHERE model_id = ?1 AND user_id = ?2",
                params![row.id, user_id],
                |r| r.get(0),
            )?;
            Ok(count > 0)
        }
        _ => Ok(false),
    }
}

/// 加载对当前用户可见的模型；不可见 / 不存在统一返回 404（不泄露存在性）。
pub fn require_accessible_model(
    conn: &Connection,
    user_id: &str,
    id: &str,
) -> ApiResult<AiModelRow> {
    let row = get_model_row(conn, id)?
        .filter(|row| can_access_model(conn, user_id, row).unwrap_or(false))
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在或你没有使用权"))?;
    Ok(row)
}

pub(crate) fn require_owned_model(
    conn: &Connection,
    user_id: &str,
    id: &str,
) -> ApiResult<AiModelRow> {
    let row = get_model_row(conn, id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在或你没有使用权"))?;
    if row.owner_id != user_id {
        return Err(ApiError::not_found(
            "AI_MODEL_NOT_FOUND",
            "模型不存在或你没有使用权",
        ));
    }
    Ok(row)
}

pub(crate) fn shared_user_ids(conn: &Connection, model_id: &str) -> ApiResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT user_id FROM ai_model_shares WHERE model_id = ?1 ORDER BY created_at ASC, user_id ASC",
    )?;
    let rows = stmt
        .query_map([model_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn model_json(conn: &Connection, row: &AiModelRow, viewer_id: &str) -> ApiResult<Value> {
    let is_owner = row.owner_id == viewer_id;
    let owner_name: String = conn
        .query_row(
            "SELECT display_name FROM users WHERE id = ?1",
            [&row.owner_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();
    let shares = if is_owner {
        shared_user_ids(conn, &row.id)?
    } else {
        Vec::new()
    };
    Ok(json!({
        "id": row.id,
        "name": row.name,
        "model": row.model,
        "baseUrl": if is_owner { Some(row.base_url.as_str()) } else { None },
        "ownerId": row.owner_id,
        "ownerName": owner_name,
        "isOwner": is_owner,
        "visibility": row.visibility,
        "sharedUserIds": shares,
        "enabled": row.enabled,
        "temperature": row.temperature,
        "maxTokens": row.max_tokens,
        "reasoning": row.reasoning,
        "supportsTools": row.supports_tools,
        "supportsVision": row.supports_vision,
        "extraBody": if is_owner { Some(row.extra_body.as_str()) } else { None },
        "hasApiKey": !row.api_key.is_empty(),
        "lastTestAt": row.last_test_at.map(iso_from_ms),
        "lastTestOk": row.last_test_ok,
        "lastTestMessage": row.last_test_message,
        "createdAt": iso_from_ms(row.created_at),
        "updatedAt": iso_from_ms(row.updated_at),
    }))
}

pub(crate) fn load_default_model_id(conn: &Connection, user_id: &str) -> ApiResult<Option<String>> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT default_model_id FROM ai_user_prefs WHERE user_id = ?1",
            [user_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if let Some(id) = stored {
        if let Some(row) = get_model_row(conn, &id)? {
            if row.enabled && can_access_model(conn, user_id, &row)? {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}

// ---------- 请求体 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelWriteReq {
    pub(crate) name: String,
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(default)]
    pub(crate) clear_api_key: bool,
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) temperature: Option<f64>,
    #[serde(default)]
    pub(crate) max_tokens: Option<i64>,
    #[serde(default)]
    pub(crate) reasoning: Option<bool>,
    #[serde(default)]
    pub(crate) supports_tools: Option<bool>,
    #[serde(default)]
    pub(crate) supports_vision: Option<bool>,
    #[serde(default)]
    pub(crate) extra_body: Option<String>,
    #[serde(default)]
    pub(crate) enabled: Option<bool>,
    #[serde(default)]
    pub(crate) visibility: Option<String>,
    #[serde(default)]
    pub(crate) shared_user_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestModelReq {
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(default)]
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) reasoning: Option<bool>,
    #[serde(default)]
    pub(crate) supports_tools: Option<bool>,
    #[serde(default)]
    pub(crate) extra_body: Option<String>,
    #[serde(default)]
    pub(crate) max_tokens: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrefsReq {
    #[serde(default)]
    pub(crate) default_model_id: Option<String>,
}

pub(crate) enum ApiKeyChange {
    Keep,
    Clear,
    Set(String),
}

pub(crate) struct ValidatedModel {
    pub(crate) name: String,
    pub(crate) base_url: String,
    pub(crate) key_change: ApiKeyChange,
    pub(crate) model: String,
    pub(crate) temperature: f64,
    pub(crate) max_tokens: i64,
    pub(crate) reasoning: bool,
    pub(crate) supports_tools: bool,
    pub(crate) supports_vision: bool,
    pub(crate) extra_body: String,
    pub(crate) enabled: bool,
    pub(crate) visibility: String,
    pub(crate) shared_user_ids: Vec<String>,
}

pub(crate) fn validate_model_req(
    conn: &Connection,
    owner_id: &str,
    req: ModelWriteReq,
) -> ApiResult<ValidatedModel> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::validation("name", "模型名称不能为空"));
    }
    if name.chars().count() > 40 {
        return Err(ApiError::validation("name", "模型名称最多 40 个字符"));
    }
    let base_url =
        normalize_base_url(&req.base_url).map_err(|msg| ApiError::validation("baseUrl", msg))?;
    let model = req.model.trim().to_string();
    if model.is_empty() {
        return Err(ApiError::validation("model", "模型 ID 不能为空"));
    }
    if model.chars().count() > 120 {
        return Err(ApiError::validation("model", "模型 ID 最多 120 个字符"));
    }
    let key_change = if req.clear_api_key {
        ApiKeyChange::Clear
    } else {
        match req
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(key) => {
                if key.chars().count() > 500 {
                    return Err(ApiError::validation("apiKey", "API Key 最多 500 个字符"));
                }
                ApiKeyChange::Set(key.to_string())
            }
            None => ApiKeyChange::Keep,
        }
    };
    let temperature = req.temperature.unwrap_or(0.2);
    if !temperature.is_finite() || !(0.0..=2.0).contains(&temperature) {
        return Err(ApiError::validation("temperature", "温度需在 0 到 2 之间"));
    }
    let max_tokens = req.max_tokens.unwrap_or(1024);
    if !(64..=8192).contains(&max_tokens) {
        return Err(ApiError::validation(
            "maxTokens",
            "最大输出 token 需在 64 到 8192 之间",
        ));
    }
    let extra_body_raw = req.extra_body.unwrap_or_default();
    parse_extra_body(&extra_body_raw).map_err(|msg| ApiError::validation("extraBody", msg))?;
    let extra_body = extra_body_raw.trim().to_string();
    let visibility = req
        .visibility
        .unwrap_or_else(|| "private".to_string())
        .trim()
        .to_string();
    if !matches!(visibility.as_str(), "private" | "shared" | "public") {
        return Err(ApiError::validation(
            "visibility",
            "可见范围不合法（仅支持 private / shared / public）",
        ));
    }
    let mut shared_user_ids = Vec::new();
    if visibility == "shared" {
        let mut seen = HashSet::new();
        for raw in req.shared_user_ids.unwrap_or_default() {
            let id = raw.trim().to_string();
            if id.is_empty() || id == owner_id || !seen.insert(id.clone()) {
                continue;
            }
            let exists: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM users WHERE id = ?1 AND is_active = 1",
                    [&id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if exists == 0 {
                return Err(ApiError::validation(
                    "sharedUserIds",
                    "共享用户不存在或已停用",
                ));
            }
            if shared_user_ids.len() >= 100 {
                return Err(ApiError::validation("sharedUserIds", "共享用户数量过多"));
            }
            shared_user_ids.push(id);
        }
    }
    Ok(ValidatedModel {
        name,
        base_url,
        key_change,
        model,
        temperature,
        max_tokens,
        reasoning: req.reasoning.unwrap_or(false),
        supports_tools: req.supports_tools.unwrap_or(true),
        supports_vision: req.supports_vision.unwrap_or(true),
        extra_body,
        enabled: req.enabled.unwrap_or(true),
        visibility,
        shared_user_ids,
    })
}

pub(crate) fn apply_key_change(key_change: &ApiKeyChange, current: &str) -> String {
    match key_change {
        ApiKeyChange::Keep => current.to_string(),
        ApiKeyChange::Clear => String::new(),
        ApiKeyChange::Set(key) => key.clone(),
    }
}

pub(crate) fn replace_shares(
    conn: &Connection,
    model_id: &str,
    visibility: &str,
    shared_user_ids: &[String],
    now: i64,
) -> ApiResult<()> {
    conn.execute(
        "DELETE FROM ai_model_shares WHERE model_id = ?1",
        [model_id],
    )?;
    if visibility == "shared" {
        for user_id in shared_user_ids {
            conn.execute(
                "INSERT OR IGNORE INTO ai_model_shares (model_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                params![model_id, user_id, now],
            )?;
        }
    }
    Ok(())
}

// ---------- 处理器 ----------
