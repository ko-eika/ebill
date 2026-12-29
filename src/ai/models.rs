//! AI 供应商与模型配置领域：
//! - 供应商（`ai_providers`）：接口地址 / 密钥 / 协议 / 可见性（私有 / 指定共享 / 公开）与启用状态；
//! - 模型（`ai_models`）：挂在供应商下，配置上下文窗口、最大输出、输入类型、工具能力、
//!   推理等级与推理参数映射、温度与额外请求参数；
//! - 权限判断、配置校验、共享关系、默认模型偏好与 JSON 输出（API Key 只写不读）。
//!
//! HTTP 处理器与连通性探针在 `crate::api::ai`。

use std::collections::HashSet;

use rusqlite::*;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::ai::client::parse_extra_body;
use crate::error::{ApiError, ApiResult};
use crate::util::iso_from_ms;

/// 供应商列（需配合别名 `p`）。
pub(crate) const PROVIDER_SELECT_COLUMNS: &str =
    "p.id, p.owner_id, p.name, p.protocol, p.base_url, p.api_key, p.enabled, p.visibility, p.created_at, p.updated_at";

/// 模型列（需配合别名 `m`）。
pub(crate) const MODEL_SELECT_COLUMNS: &str = "m.id, m.provider_id, m.name, m.model, m.context_window, m.max_output_tokens, m.input_types, m.reasoning_levels, m.reasoning_mapping, m.default_reasoning_level, m.supports_tools, m.temperature, m.extra_body, m.enabled, m.last_test_at, m.last_test_ok, m.last_test_message, m.created_at, m.updated_at";

const MODEL_COLUMN_COUNT: usize = 19;

/// 单模型可配置的推理等级数量与单个等级名称长度上限（等级为动态标签，不限定固定枚举）。
const MAX_REASONING_LEVELS: usize = 12;
const REASONING_LEVEL_MAX_CHARS: usize = 24;

/// 规范化输入类型。
pub(crate) const CANONICAL_INPUT_TYPES: [&str; 4] = ["text", "image", "audio", "video"];

pub(crate) const PROVIDER_NAME_MAX_CHARS: usize = 60;
pub(crate) const MODEL_NAME_MAX_CHARS: usize = 40;
pub(crate) const MODEL_ID_MAX_CHARS: usize = 120;
pub(crate) const CONTEXT_WINDOW_MIN: i64 = 1024;
pub(crate) const CONTEXT_WINDOW_MAX: i64 = 4_000_000;
pub(crate) const MAX_OUTPUT_MIN: i64 = 64;
pub(crate) const MAX_OUTPUT_MAX: i64 = 131_072;

#[derive(Debug, Clone)]
pub struct AiProviderRow {
    pub id: String,
    pub owner_id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub enabled: bool,
    pub visibility: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct AiModelRow {
    pub id: String,
    pub provider_id: String,
    pub name: String,
    pub model: String,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub input_types: String,
    pub reasoning_levels: String,
    pub reasoning_mapping: String,
    pub default_reasoning_level: String,
    pub supports_tools: bool,
    pub temperature: f64,
    pub extra_body: String,
    pub enabled: bool,
    pub last_test_at: Option<i64>,
    pub last_test_ok: Option<bool>,
    pub last_test_message: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 模型 + 所属供应商（访问控制按供应商判定）。
#[derive(Debug, Clone)]
pub(crate) struct AccessibleModel {
    pub model: AiModelRow,
    pub provider: AiProviderRow,
}

pub(crate) fn map_provider_row_at(row: &Row<'_>, offset: usize) -> rusqlite::Result<AiProviderRow> {
    Ok(AiProviderRow {
        id: row.get(offset)?,
        owner_id: row.get(offset + 1)?,
        name: row.get(offset + 2)?,
        protocol: row.get(offset + 3)?,
        base_url: row.get(offset + 4)?,
        api_key: row.get(offset + 5)?,
        enabled: row.get::<_, i64>(offset + 6)? != 0,
        visibility: row.get(offset + 7)?,
        created_at: row.get(offset + 8)?,
        updated_at: row.get(offset + 9)?,
    })
}

pub(crate) fn map_model_row_at(row: &Row<'_>, offset: usize) -> rusqlite::Result<AiModelRow> {
    Ok(AiModelRow {
        id: row.get(offset)?,
        provider_id: row.get(offset + 1)?,
        name: row.get(offset + 2)?,
        model: row.get(offset + 3)?,
        context_window: row.get(offset + 4)?,
        max_output_tokens: row.get(offset + 5)?,
        input_types: row.get(offset + 6)?,
        reasoning_levels: row.get(offset + 7)?,
        reasoning_mapping: row.get(offset + 8)?,
        default_reasoning_level: row.get(offset + 9)?,
        supports_tools: row.get::<_, i64>(offset + 10)? != 0,
        temperature: row.get(offset + 11)?,
        extra_body: row.get(offset + 12)?,
        enabled: row.get::<_, i64>(offset + 13)? != 0,
        last_test_at: row.get(offset + 14)?,
        last_test_ok: row.get::<_, Option<i64>>(offset + 15)?.map(|v| v != 0),
        last_test_message: row.get(offset + 16)?,
        created_at: row.get(offset + 17)?,
        updated_at: row.get(offset + 18)?,
    })
}

impl AiModelRow {
    pub(crate) fn input_types(&self) -> Vec<String> {
        // 输入类型理论上不能为空；非法或空值退回纯文本，避免旧数据导致模型不可用。
        let parsed: Result<Vec<String>, _> = serde_json::from_str(&self.input_types);
        match parsed {
            Ok(list) if !list.is_empty() => list,
            _ => vec!["text".to_string()],
        }
    }

    pub(crate) fn supports_vision(&self) -> bool {
        self.input_types().iter().any(|t| t == "image")
    }

    pub(crate) fn reasoning_levels(&self) -> Vec<String> {
        let parsed: Result<Vec<String>, _> = serde_json::from_str(&self.reasoning_levels);
        parsed.unwrap_or_default()
    }

    pub(crate) fn reasoning_mapping(&self) -> Value {
        let parsed: Result<Value, _> = serde_json::from_str(&self.reasoning_mapping);
        match parsed {
            Ok(value) if value.is_object() => value,
            _ => json!({}),
        }
    }
}

pub(crate) fn parse_reasoning_mapping(raw: &str) -> Map<String, Value> {
    let parsed: Result<Value, _> = serde_json::from_str(raw);
    match parsed {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// 模型的推理配置（等级列表、等级 → 请求体补丁映射、默认等级）及解析逻辑。
#[derive(Debug, Clone)]
pub(crate) struct ReasoningConfig {
    pub levels: Vec<String>,
    pub mapping: Map<String, Value>,
    pub default_level: String,
}

impl ReasoningConfig {
    pub(crate) fn from_row(model: &AiModelRow) -> Self {
        Self {
            levels: model.reasoning_levels(),
            mapping: parse_reasoning_mapping(&model.reasoning_mapping),
            default_level: model.default_reasoning_level.clone(),
        }
    }

    /// 解析本次对话实际使用的推理等级与请求体补丁。
    ///
    /// - 模型未配置任何推理等级：未指定等级时返回 `(None, None)`；显式指定则报错；
    /// - 已配置等级：未指定时使用默认等级（缺省回退首个等级），补丁为该等级映射的对象（缺失则空对象）。
    pub(crate) fn resolve(
        &self,
        requested: Option<&str>,
    ) -> Result<(Option<String>, Option<Value>), &'static str> {
        let requested = requested.map(str::trim).filter(|s| !s.is_empty());
        if self.levels.is_empty() {
            if requested.is_some() {
                return Err("该模型未配置推理等级");
            }
            return Ok((None, None));
        }
        let level = match requested {
            Some(level) => {
                if self.levels.iter().any(|l| l == level) {
                    level.to_string()
                } else {
                    return Err("该模型不支持所选推理等级");
                }
            }
            None => {
                if !self.default_level.is_empty()
                    && self.levels.iter().any(|l| l == &self.default_level)
                {
                    self.default_level.clone()
                } else {
                    self.levels[0].clone()
                }
            }
        };
        let patch = self
            .mapping
            .get(&level)
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        Ok((Some(level), Some(patch)))
    }
}

// ---------- 行查询与访问控制 ----------

pub(crate) fn get_provider_row(conn: &Connection, id: &str) -> ApiResult<Option<AiProviderRow>> {
    let sql = format!("SELECT {PROVIDER_SELECT_COLUMNS} FROM ai_providers p WHERE p.id = ?1");
    Ok(conn
        .query_row(&sql, [id], |row| map_provider_row_at(row, 0))
        .optional()?)
}

pub(crate) fn get_model_with_provider(
    conn: &Connection,
    id: &str,
) -> ApiResult<Option<AccessibleModel>> {
    let sql = format!(
        "SELECT {MODEL_SELECT_COLUMNS}, {PROVIDER_SELECT_COLUMNS}
         FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
         WHERE m.id = ?1"
    );
    Ok(conn
        .query_row(&sql, [id], |row| {
            let model = map_model_row_at(row, 0)?;
            let provider = map_provider_row_at(row, MODEL_COLUMN_COUNT)?;
            Ok(AccessibleModel { model, provider })
        })
        .optional()?)
}

/// 当前用户是否可使用 / 可见该供应商（所有者、公开、或被指定共享）。
pub(crate) fn can_access_provider(
    conn: &Connection,
    user_id: &str,
    provider: &AiProviderRow,
) -> ApiResult<bool> {
    if provider.owner_id == user_id {
        return Ok(true);
    }
    match provider.visibility.as_str() {
        "public" => Ok(true),
        "shared" => {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM ai_provider_shares WHERE provider_id = ?1 AND user_id = ?2",
                params![provider.id, user_id],
                |r| r.get(0),
            )?;
            Ok(count > 0)
        }
        _ => Ok(false),
    }
}

/// 仅所有者可管理供应商；非所有者统一按 404 处理。
pub(crate) fn require_owned_provider(
    conn: &Connection,
    user_id: &str,
    id: &str,
) -> ApiResult<AiProviderRow> {
    let row = get_provider_row(conn, id)?.ok_or_else(|| {
        ApiError::not_found("AI_PROVIDER_NOT_FOUND", "供应商不存在或你没有使用权")
    })?;
    if row.owner_id != user_id {
        return Err(ApiError::not_found(
            "AI_PROVIDER_NOT_FOUND",
            "供应商不存在或你没有使用权",
        ));
    }
    Ok(row)
}

/// 加载对当前用户可见的模型（按所属供应商判定可见性）。
pub(crate) fn require_accessible_model(
    conn: &Connection,
    user_id: &str,
    id: &str,
) -> ApiResult<AccessibleModel> {
    let Some(item) = get_model_with_provider(conn, id)? else {
        return Err(ApiError::not_found(
            "AI_MODEL_NOT_FOUND",
            "模型不存在或你没有使用权",
        ));
    };
    if !can_access_provider(conn, user_id, &item.provider).unwrap_or(false) {
        return Err(ApiError::not_found(
            "AI_MODEL_NOT_FOUND",
            "模型不存在或你没有使用权",
        ));
    }
    Ok(item)
}

/// 仅供应商所有者可管理其下的模型；非所有者统一按 404 处理。
pub(crate) fn require_owned_model(
    conn: &Connection,
    user_id: &str,
    id: &str,
) -> ApiResult<AccessibleModel> {
    let found = get_model_with_provider(conn, id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在或你没有使用权"))?;
    if found.provider.owner_id != user_id {
        return Err(ApiError::not_found(
            "AI_MODEL_NOT_FOUND",
            "模型不存在或你没有使用权",
        ));
    }
    Ok(found)
}

pub(crate) fn list_accessible_providers(
    conn: &Connection,
    user_id: &str,
) -> ApiResult<Vec<AiProviderRow>> {
    let sql = format!(
        "SELECT {PROVIDER_SELECT_COLUMNS} FROM ai_providers p
         WHERE p.owner_id = ?1 OR p.visibility = 'public'
            OR (p.visibility = 'shared' AND EXISTS (
                SELECT 1 FROM ai_provider_shares s WHERE s.provider_id = p.id AND s.user_id = ?1))
         ORDER BY CASE WHEN p.owner_id = ?1 THEN 0 ELSE 1 END, p.updated_at DESC, p.rowid DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([user_id], |row| map_provider_row_at(row, 0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn provider_model_rows(
    conn: &Connection,
    provider_id: &str,
) -> ApiResult<Vec<AiModelRow>> {
    let sql = format!(
        "SELECT {MODEL_SELECT_COLUMNS} FROM ai_models m
         WHERE m.provider_id = ?1
         ORDER BY m.created_at ASC, m.rowid ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([provider_id], |row| map_model_row_at(row, 0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn list_accessible_models(
    conn: &Connection,
    user_id: &str,
) -> ApiResult<Vec<AccessibleModel>> {
    let sql = format!(
        "SELECT {MODEL_SELECT_COLUMNS}, {PROVIDER_SELECT_COLUMNS}
         FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
         WHERE p.owner_id = ?1 OR p.visibility = 'public'
            OR (p.visibility = 'shared' AND EXISTS (
                SELECT 1 FROM ai_provider_shares s WHERE s.provider_id = p.id AND s.user_id = ?1))
         ORDER BY CASE WHEN p.owner_id = ?1 THEN 0 ELSE 1 END, p.updated_at DESC, p.rowid DESC,
                  m.created_at ASC, m.rowid ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([user_id], |row| {
            let model = map_model_row_at(row, 0)?;
            let provider = map_provider_row_at(row, MODEL_COLUMN_COUNT)?;
            Ok(AccessibleModel { model, provider })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn provider_shared_user_ids(
    conn: &Connection,
    provider_id: &str,
) -> ApiResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT user_id FROM ai_provider_shares WHERE provider_id = ?1 ORDER BY created_at ASC, user_id ASC",
    )?;
    let rows = stmt
        .query_map([provider_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn replace_provider_shares(
    conn: &Connection,
    provider_id: &str,
    visibility: &str,
    shared_user_ids: &[String],
    now: i64,
) -> ApiResult<()> {
    conn.execute(
        "DELETE FROM ai_provider_shares WHERE provider_id = ?1",
        [provider_id],
    )?;
    if visibility == "shared" {
        for user_id in shared_user_ids {
            conn.execute(
                "INSERT OR IGNORE INTO ai_provider_shares (provider_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                params![provider_id, user_id, now],
            )?;
        }
    }
    Ok(())
}

// ---------- JSON 输出 ----------

fn owner_display_name(conn: &Connection, owner_id: &str) -> ApiResult<String> {
    let name: Option<String> = conn
        .query_row(
            "SELECT display_name FROM users WHERE id = ?1",
            [owner_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(name.unwrap_or_default())
}

pub(crate) fn provider_json(
    conn: &Connection,
    provider: &AiProviderRow,
    viewer_id: &str,
) -> ApiResult<Value> {
    let is_owner = provider.owner_id == viewer_id;
    let owner_name = owner_display_name(conn, &provider.owner_id)?;
    let shares = if is_owner {
        provider_shared_user_ids(conn, &provider.id)?
    } else {
        Vec::new()
    };
    let model_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM ai_models WHERE provider_id = ?1",
        [&provider.id],
        |r| r.get(0),
    )?;
    Ok(json!({
        "id": provider.id,
        "name": provider.name,
        "protocol": provider.protocol,
        "baseUrl": if is_owner { Some(provider.base_url.as_str()) } else { None },
        "ownerId": provider.owner_id,
        "ownerName": owner_name,
        "isOwner": is_owner,
        "visibility": provider.visibility,
        "sharedUserIds": shares,
        "enabled": provider.enabled,
        "hasApiKey": !provider.api_key.is_empty(),
        "modelCount": model_count,
        "createdAt": iso_from_ms(provider.created_at),
        "updatedAt": iso_from_ms(provider.updated_at),
    }))
}

pub(crate) fn model_json(
    conn: &Connection,
    model: &AiModelRow,
    provider: &AiProviderRow,
    viewer_id: &str,
) -> ApiResult<Value> {
    let is_owner = provider.owner_id == viewer_id;
    let owner_name = owner_display_name(conn, &provider.owner_id)?;
    let shares = if is_owner {
        provider_shared_user_ids(conn, &provider.id)?
    } else {
        Vec::new()
    };
    let input_types = model.input_types();
    let supports_vision = input_types.iter().any(|t| t == "image");
    let reasoning_levels = model.reasoning_levels();
    let reasoning = reasoning_levels
        .iter()
        .any(|l| !l.eq_ignore_ascii_case("off") && !l.eq_ignore_ascii_case("none"));
    Ok(json!({
        "id": model.id,
        "providerId": provider.id,
        "providerName": provider.name,
        "providerProtocol": provider.protocol,
        "providerEnabled": provider.enabled,
        "name": model.name,
        "model": model.model,
        "baseUrl": if is_owner { Some(provider.base_url.as_str()) } else { None },
        "ownerId": provider.owner_id,
        "ownerName": owner_name,
        "isOwner": is_owner,
        "visibility": provider.visibility,
        "sharedUserIds": shares,
        // `enabled` 为生效状态（模型与供应商都启用）；`modelEnabled` 为模型自身开关
        "enabled": model.enabled && provider.enabled,
        "modelEnabled": model.enabled,
        "temperature": model.temperature,
        "maxTokens": model.max_output_tokens,
        "maxOutputTokens": model.max_output_tokens,
        "contextWindow": model.context_window,
        "inputTypes": input_types,
        "supportsTools": model.supports_tools,
        "supportsVision": supports_vision,
        "reasoning": reasoning,
        "reasoningLevels": reasoning_levels,
        "reasoningMapping": if is_owner { Some(model.reasoning_mapping()) } else { None },
        "defaultReasoningLevel": if model.default_reasoning_level.is_empty() {
            None
        } else {
            Some(model.default_reasoning_level.as_str())
        },
        "extraBody": if is_owner { Some(model.extra_body.as_str()) } else { None },
        "hasApiKey": !provider.api_key.is_empty(),
        "lastTestAt": model.last_test_at.map(iso_from_ms),
        "lastTestOk": model.last_test_ok,
        "lastTestMessage": model.last_test_message,
        "createdAt": iso_from_ms(model.created_at),
        "updatedAt": iso_from_ms(model.updated_at),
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
        if let Some(item) = get_model_with_provider(conn, &id)? {
            if item.model.enabled
                && item.provider.enabled
                && can_access_provider(conn, user_id, &item.provider)?
            {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}

// ---------- 请求体 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderWriteReq {
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) protocol: Option<String>,
    #[serde(default)]
    pub(crate) base_url: Option<String>,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(default)]
    pub(crate) clear_api_key: bool,
    #[serde(default)]
    pub(crate) enabled: Option<bool>,
    #[serde(default)]
    pub(crate) visibility: Option<String>,
    #[serde(default)]
    pub(crate) shared_user_ids: Option<Vec<String>>,
}

/// 模型写入请求：新接口按需传字段（更新时缺省 = 保持原值）；
/// 同时兼容旧版扁平接口（在模型请求里携带供应商字段 `baseUrl` / `apiKey` / `visibility` 等）。
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelWriteReq {
    #[serde(default)]
    pub(crate) provider_id: Option<String>,
    #[serde(default)]
    pub(crate) provider_name: Option<String>,
    #[serde(default)]
    pub(crate) base_url: Option<String>,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(default)]
    pub(crate) clear_api_key: bool,
    #[serde(default)]
    pub(crate) visibility: Option<String>,
    #[serde(default)]
    pub(crate) shared_user_ids: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) provider_enabled: Option<bool>,
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) model: Option<String>,
    #[serde(default)]
    pub(crate) context_window: Option<i64>,
    #[serde(default)]
    pub(crate) max_output_tokens: Option<i64>,
    /// 旧字段别名（等同 `maxOutputTokens`）。
    #[serde(default)]
    pub(crate) max_tokens: Option<i64>,
    #[serde(default)]
    pub(crate) input_types: Option<Vec<String>>,
    /// 旧字段别名：`true` → `["text","image"]`，`false` → `["text"]`。
    #[serde(default)]
    pub(crate) supports_vision: Option<bool>,
    #[serde(default)]
    pub(crate) supports_tools: Option<bool>,
    #[serde(default)]
    pub(crate) reasoning_levels: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) reasoning_mapping: Option<Value>,
    #[serde(default)]
    pub(crate) default_reasoning_level: Option<String>,
    /// 旧字段别名：`false` → 仅 `off`（映射 `reasoning_effort: none`）；`true` → 四级推理。
    #[serde(default)]
    pub(crate) reasoning: Option<bool>,
    #[serde(default)]
    pub(crate) temperature: Option<f64>,
    #[serde(default)]
    pub(crate) extra_body: Option<String>,
    #[serde(default)]
    pub(crate) enabled: Option<bool>,
}

impl ModelWriteReq {
    /// 是否携带供应商级字段（旧版扁平模型表单 / 兼容调用）。
    pub(crate) fn has_provider_fields(&self) -> bool {
        self.base_url.is_some()
            || self.api_key.is_some()
            || self.clear_api_key
            || self.visibility.is_some()
            || self.shared_user_ids.is_some()
            || self.provider_enabled.is_some()
            || self.provider_name.is_some()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestModelReq {
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) provider_id: Option<String>,
    #[serde(default)]
    pub(crate) base_url: Option<String>,
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(default)]
    pub(crate) model: Option<String>,
    #[serde(default)]
    pub(crate) supports_tools: Option<bool>,
    #[serde(default)]
    pub(crate) extra_body: Option<String>,
    #[serde(default)]
    pub(crate) max_tokens: Option<i64>,
    #[serde(default)]
    pub(crate) max_output_tokens: Option<i64>,
    #[serde(default)]
    pub(crate) temperature: Option<f64>,
    #[serde(default)]
    pub(crate) reasoning_levels: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) reasoning_mapping: Option<Value>,
    #[serde(default)]
    pub(crate) default_reasoning_level: Option<String>,
    /// 旧字段别名。
    #[serde(default)]
    pub(crate) reasoning: Option<bool>,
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

pub(crate) struct ValidatedProvider {
    pub(crate) name: String,
    pub(crate) protocol: String,
    pub(crate) base_url: String,
    pub(crate) key_change: ApiKeyChange,
    pub(crate) enabled: bool,
    pub(crate) visibility: String,
    pub(crate) shared_user_ids: Vec<String>,
}

pub(crate) struct ValidatedModelFields {
    pub(crate) name: String,
    pub(crate) model: String,
    pub(crate) context_window: i64,
    pub(crate) max_output_tokens: i64,
    pub(crate) input_types: String,
    pub(crate) reasoning_levels: String,
    pub(crate) reasoning_mapping: String,
    pub(crate) default_reasoning_level: String,
    pub(crate) supports_tools: bool,
    pub(crate) temperature: f64,
    pub(crate) extra_body: String,
    pub(crate) enabled: bool,
}

pub(crate) fn apply_key_change(key_change: &ApiKeyChange, current: &str) -> String {
    match key_change {
        ApiKeyChange::Keep => current.to_string(),
        ApiKeyChange::Clear => String::new(),
        ApiKeyChange::Set(key) => key.clone(),
    }
}

// ---------- 校验 ----------

fn key_change_from(api_key: Option<&str>, clear: bool) -> ApiResult<ApiKeyChange> {
    if clear {
        return Ok(ApiKeyChange::Clear);
    }
    match api_key.map(str::trim).filter(|s| !s.is_empty()) {
        Some(key) => {
            if key.chars().count() > 500 {
                return Err(ApiError::validation("apiKey", "API Key 最多 500 个字符"));
            }
            Ok(ApiKeyChange::Set(key.to_string()))
        }
        None => Ok(ApiKeyChange::Keep),
    }
}

pub(crate) fn validate_protocol(raw: Option<&str>) -> ApiResult<String> {
    let protocol = raw.unwrap_or("openai").trim();
    if protocol.is_empty() {
        return Ok("openai".to_string());
    }
    if protocol != "openai" {
        return Err(ApiError::validation(
            "protocol",
            "协议类型目前仅支持 openai（OpenAI 兼容 /chat/completions）",
        ));
    }
    Ok(protocol.to_string())
}

pub(crate) fn normalize_visibility(raw: Option<&str>) -> ApiResult<String> {
    let visibility = raw.unwrap_or("private").trim();
    if !matches!(visibility, "private" | "shared" | "public") {
        return Err(ApiError::validation(
            "visibility",
            "可见范围不合法（仅支持 private / shared / public）",
        ));
    }
    Ok(visibility.to_string())
}

fn validate_shared_user_ids(
    conn: &Connection,
    owner_id: &str,
    raw_ids: &[String],
) -> ApiResult<Vec<String>> {
    let mut shared_user_ids = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_ids {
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
    Ok(shared_user_ids)
}

fn validate_provider_name(raw: &str) -> ApiResult<String> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::validation("name", "供应商名称不能为空"));
    }
    if name.chars().count() > PROVIDER_NAME_MAX_CHARS {
        return Err(ApiError::validation(
            "name",
            format!("供应商名称最多 {PROVIDER_NAME_MAX_CHARS} 个字符"),
        ));
    }
    Ok(name)
}

pub(crate) fn validate_provider_create(
    conn: &Connection,
    owner_id: &str,
    req: &ProviderWriteReq,
) -> ApiResult<ValidatedProvider> {
    let name = validate_provider_name(req.name.as_deref().unwrap_or_default())?;
    let protocol = validate_protocol(req.protocol.as_deref())?;
    let base_url =
        crate::ai::client::normalize_base_url(req.base_url.as_deref().unwrap_or_default())
            .map_err(|msg| ApiError::validation("baseUrl", msg))?;
    let key_change = key_change_from(req.api_key.as_deref(), req.clear_api_key)?;
    let visibility = normalize_visibility(req.visibility.as_deref())?;
    let shared_user_ids = if visibility == "shared" {
        validate_shared_user_ids(
            conn,
            owner_id,
            req.shared_user_ids.as_deref().unwrap_or(&[]),
        )?
    } else {
        Vec::new()
    };
    Ok(ValidatedProvider {
        name,
        protocol,
        base_url,
        key_change,
        enabled: req.enabled.unwrap_or(true),
        visibility,
        shared_user_ids,
    })
}

pub(crate) fn validate_provider_update(
    conn: &Connection,
    owner_id: &str,
    existing: &AiProviderRow,
    req: &ProviderWriteReq,
) -> ApiResult<ValidatedProvider> {
    let name = validate_provider_name(req.name.as_deref().unwrap_or(&existing.name))?;
    let protocol = validate_protocol(Some(req.protocol.as_deref().unwrap_or(&existing.protocol)))?;
    let base_url = if let Some(raw) = &req.base_url {
        crate::ai::client::normalize_base_url(raw)
            .map_err(|msg| ApiError::validation("baseUrl", msg))?
    } else {
        existing.base_url.clone()
    };
    let key_change = key_change_from(req.api_key.as_deref(), req.clear_api_key)?;
    let enabled = req.enabled.unwrap_or(existing.enabled);
    let visibility = match &req.visibility {
        Some(raw) => normalize_visibility(Some(raw))?,
        None => existing.visibility.clone(),
    };
    let shared_user_ids = if visibility == "shared" {
        match &req.shared_user_ids {
            Some(ids) => validate_shared_user_ids(conn, owner_id, ids)?,
            None => provider_shared_user_ids(conn, &existing.id)?,
        }
    } else {
        Vec::new()
    };
    Ok(ValidatedProvider {
        name,
        protocol,
        base_url,
        key_change,
        enabled,
        visibility,
        shared_user_ids,
    })
}

fn validate_model_name(raw: &str) -> ApiResult<String> {
    let name = raw.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::validation("name", "模型名称不能为空"));
    }
    if name.chars().count() > MODEL_NAME_MAX_CHARS {
        return Err(ApiError::validation(
            "name",
            format!("模型名称最多 {MODEL_NAME_MAX_CHARS} 个字符"),
        ));
    }
    Ok(name)
}

fn validate_model_id(raw: &str) -> ApiResult<String> {
    let model = raw.trim().to_string();
    if model.is_empty() {
        return Err(ApiError::validation("model", "模型 ID 不能为空"));
    }
    if model.chars().count() > MODEL_ID_MAX_CHARS {
        return Err(ApiError::validation(
            "model",
            format!("模型 ID 最多 {MODEL_ID_MAX_CHARS} 个字符"),
        ));
    }
    Ok(model)
}

fn validate_context_window(value: i64) -> ApiResult<i64> {
    if !(CONTEXT_WINDOW_MIN..=CONTEXT_WINDOW_MAX).contains(&value) {
        return Err(ApiError::validation(
            "contextWindow",
            format!("上下文窗口需在 {CONTEXT_WINDOW_MIN} 到 {CONTEXT_WINDOW_MAX} 之间"),
        ));
    }
    Ok(value)
}

fn validate_max_output(value: i64, context_window: i64) -> ApiResult<i64> {
    if !(MAX_OUTPUT_MIN..=MAX_OUTPUT_MAX).contains(&value) {
        return Err(ApiError::validation(
            "maxOutputTokens",
            format!("最大输出 token 需在 {MAX_OUTPUT_MIN} 到 {MAX_OUTPUT_MAX} 之间"),
        ));
    }
    if value > context_window {
        return Err(ApiError::validation(
            "maxOutputTokens",
            "最大输出 token 不能超过上下文窗口",
        ));
    }
    Ok(value)
}

fn validate_temperature(value: f64) -> ApiResult<f64> {
    if !value.is_finite() || !(0.0..=2.0).contains(&value) {
        return Err(ApiError::validation("temperature", "温度需在 0 到 2 之间"));
    }
    Ok(value)
}

fn validate_extra_body(raw: &str) -> ApiResult<String> {
    parse_extra_body(raw).map_err(|msg| ApiError::validation("extraBody", msg))?;
    Ok(raw.trim().to_string())
}

/// 各推理等级的默认参数映射（按当前 OpenAI 兼容协议：`reasoning_effort`）。
/// 等级为动态标签：`off` / `none` 映射为 `reasoning_effort: "none"`，其余按等级名原样传递。
pub(crate) fn default_reasoning_patch(level: &str) -> Value {
    let normalized = level.trim();
    if normalized.eq_ignore_ascii_case("off") || normalized.eq_ignore_ascii_case("none") {
        json!({ "reasoning_effort": "none" })
    } else {
        json!({ "reasoning_effort": normalized })
    }
}

/// 旧模型 `reasoning` 开关到新推理配置的兼容映射。
fn legacy_reasoning(flag: bool) -> (Vec<String>, Value, String) {
    if flag {
        (
            vec![
                "off".to_string(),
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
            ],
            json!({
                "off": { "reasoning_effort": "none" },
                "low": { "reasoning_effort": "low" },
                "medium": { "reasoning_effort": "medium" },
                "high": { "reasoning_effort": "high" },
            }),
            "medium".to_string(),
        )
    } else {
        (
            vec!["off".to_string()],
            json!({ "off": { "reasoning_effort": "none" } }),
            "off".to_string(),
        )
    }
}

fn legacy_input_types(vision: bool) -> String {
    if vision {
        "[\"text\",\"image\"]".to_string()
    } else {
        "[\"text\"]".to_string()
    }
}

fn coerce_mapping(raw: Option<&Value>) -> ApiResult<Option<Value>> {
    match raw {
        None => Ok(None),
        Some(Value::Object(map)) => Ok(Some(Value::Object(map.clone()))),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(Some(json!({})));
            }
            if trimmed.chars().count() > 8000 {
                return Err(ApiError::validation(
                    "reasoningMapping",
                    "推理参数映射内容过长（最多 8000 个字符）",
                ));
            }
            let parsed: Value = serde_json::from_str(trimmed).map_err(|_| {
                ApiError::validation("reasoningMapping", "推理参数映射需为合法的 JSON 对象")
            })?;
            if !parsed.is_object() {
                return Err(ApiError::validation(
                    "reasoningMapping",
                    "推理参数映射需为 JSON 对象（等级 → 请求体片段）",
                ));
            }
            Ok(Some(parsed))
        }
        Some(Value::Null) => Ok(Some(json!({}))),
        Some(_) => Err(ApiError::validation(
            "reasoningMapping",
            "推理参数映射需为 JSON 对象（等级 → 请求体片段）",
        )),
    }
}

fn normalize_input_types(types_in: &[String]) -> ApiResult<String> {
    let mut types: Vec<String> = Vec::new();
    for raw in types_in {
        let item = raw.trim();
        if !CANONICAL_INPUT_TYPES.contains(&item) {
            return Err(ApiError::validation(
                "inputTypes",
                "输入类型仅支持 text / image / audio / video",
            ));
        }
        if !types.iter().any(|t| t == item) {
            types.push(item.to_string());
        }
    }
    if types.is_empty() {
        return Err(ApiError::validation("inputTypes", "至少选择一种输入类型"));
    }
    if !types.iter().any(|t| t == "text") {
        return Err(ApiError::validation(
            "inputTypes",
            "输入类型必须包含 text（纯文本）",
        ));
    }
    types.sort_by_key(|t| {
        CANONICAL_INPUT_TYPES
            .iter()
            .position(|x| x == t)
            .unwrap_or(usize::MAX)
    });
    Ok(serde_json::to_string(&types).unwrap_or_else(|_| "[\"text\"]".to_string()))
}

/// 校验单个推理等级标签：1~24 个字符，不能包含空白或控制字符。
fn validate_reasoning_level(raw: &str) -> ApiResult<String> {
    let level = raw.trim();
    if level.is_empty() {
        return Err(ApiError::validation(
            "reasoningLevels",
            "推理等级名称不能为空",
        ));
    }
    if level.chars().count() > REASONING_LEVEL_MAX_CHARS {
        return Err(ApiError::validation(
            "reasoningLevels",
            format!("推理等级名称最多 {REASONING_LEVEL_MAX_CHARS} 个字符"),
        ));
    }
    if level.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ApiError::validation(
            "reasoningLevels",
            "推理等级名称不能包含空白或控制字符",
        ));
    }
    Ok(level.to_string())
}

/// 规范化推理等级（保留用户输入顺序，去重；等级名称为动态标签而非固定枚举）。
fn normalize_reasoning(
    levels_in: &[String],
    mapping_in: &Value,
    default_in: &str,
) -> ApiResult<(String, String, String)> {
    let mut levels: Vec<String> = Vec::new();
    for raw in levels_in {
        let level = validate_reasoning_level(raw)?;
        if !levels.iter().any(|l| l == &level) {
            levels.push(level);
        }
    }
    if levels.len() > MAX_REASONING_LEVELS {
        return Err(ApiError::validation(
            "reasoningLevels",
            format!("最多配置 {MAX_REASONING_LEVELS} 个推理等级"),
        ));
    }
    if levels.is_empty() {
        return Ok(("[]".to_string(), "{}".to_string(), String::new()));
    }
    let mapping_obj = match mapping_in {
        Value::Object(obj) => obj,
        _ => {
            return Err(ApiError::validation(
                "reasoningMapping",
                "推理参数映射需为 JSON 对象（等级 → 请求体片段）",
            ));
        }
    };
    let mut out = Map::new();
    for level in &levels {
        let patch = match mapping_obj.get(level) {
            None | Some(Value::Null) => default_reasoning_patch(level),
            Some(Value::Object(obj)) => Value::Object(obj.clone()),
            Some(_) => {
                return Err(ApiError::validation(
                    "reasoningMapping",
                    format!(
                        "推理等级 {level} 的参数映射需为 JSON 对象，例如 {{\"reasoning_effort\":\"{level}\"}}"
                    ),
                ));
            }
        };
        if patch.to_string().chars().count() > 2000 {
            return Err(ApiError::validation(
                "reasoningMapping",
                "单个推理等级的参数映射最多 2000 个字符",
            ));
        }
        out.insert(level.clone(), patch);
    }
    let default_trim = default_in.trim();
    let default_level = if default_trim.is_empty() {
        levels
            .iter()
            .find(|l| l.eq_ignore_ascii_case("off") || l.eq_ignore_ascii_case("none"))
            .cloned()
            .unwrap_or_else(|| levels[0].clone())
    } else if levels.iter().any(|l| l == default_trim) {
        default_trim.to_string()
    } else {
        return Err(ApiError::validation(
            "defaultReasoningLevel",
            "默认推理等级必须包含在已启用的推理等级中",
        ));
    };
    Ok((
        serde_json::to_string(&levels).unwrap_or_else(|_| "[]".to_string()),
        serde_json::to_string(&Value::Object(out)).unwrap_or_else(|_| "{}".to_string()),
        default_level,
    ))
}

fn resolve_reasoning_fields(
    levels: Option<&Vec<String>>,
    mapping: Option<&Value>,
    default_level: Option<&str>,
    legacy_flag: Option<bool>,
) -> ApiResult<(String, String, String)> {
    if levels.is_some() || mapping.is_some() || default_level.is_some() {
        let levels_vec = levels.cloned().unwrap_or_default();
        let mapping_value = coerce_mapping(mapping)?.unwrap_or_else(|| json!({}));
        normalize_reasoning(&levels_vec, &mapping_value, default_level.unwrap_or(""))
    } else if let Some(flag) = legacy_flag {
        let (levels_vec, mapping_value, default) = legacy_reasoning(flag);
        normalize_reasoning(&levels_vec, &mapping_value, &default)
    } else {
        Ok(("[]".to_string(), "{}".to_string(), String::new()))
    }
}

pub(crate) fn create_model_fields(
    req: &ModelWriteReq,
    legacy: bool,
) -> ApiResult<ValidatedModelFields> {
    let name = validate_model_name(req.name.as_deref().unwrap_or_default())?;
    let model = validate_model_id(req.model.as_deref().unwrap_or_default())?;
    let context_window = validate_context_window(req.context_window.unwrap_or(32768))?;
    let raw_max_output = req
        .max_output_tokens
        .or(req.max_tokens)
        .unwrap_or(if legacy { 1024 } else { 4096 });
    let max_output_tokens = validate_max_output(raw_max_output, context_window)?;
    let input_types = if let Some(types) = &req.input_types {
        normalize_input_types(types)?
    } else if let Some(vision) = req.supports_vision {
        legacy_input_types(vision)
    } else if legacy {
        legacy_input_types(true)
    } else {
        normalize_input_types(&["text".to_string()])?
    };
    let (reasoning_levels, reasoning_mapping, default_reasoning_level) =
        if req.reasoning_levels.is_some()
            || req.reasoning_mapping.is_some()
            || req.default_reasoning_level.is_some()
        {
            resolve_reasoning_fields(
                req.reasoning_levels.as_ref(),
                req.reasoning_mapping.as_ref(),
                req.default_reasoning_level.as_deref(),
                None,
            )?
        } else if let Some(flag) = req.reasoning {
            resolve_reasoning_fields(None, None, None, Some(flag))?
        } else if legacy {
            resolve_reasoning_fields(None, None, None, Some(false))?
        } else {
            resolve_reasoning_fields(None, None, None, None)?
        };
    let supports_tools = req.supports_tools.unwrap_or(true);
    let temperature = validate_temperature(req.temperature.unwrap_or(0.2))?;
    let extra_body = validate_extra_body(req.extra_body.as_deref().unwrap_or_default())?;
    let enabled = req.enabled.unwrap_or(true);
    Ok(ValidatedModelFields {
        name,
        model,
        context_window,
        max_output_tokens,
        input_types,
        reasoning_levels,
        reasoning_mapping,
        default_reasoning_level,
        supports_tools,
        temperature,
        extra_body,
        enabled,
    })
}

pub(crate) fn update_model_fields(
    existing: &AiModelRow,
    req: &ModelWriteReq,
) -> ApiResult<ValidatedModelFields> {
    let name = validate_model_name(req.name.as_deref().unwrap_or(&existing.name))?;
    let model = validate_model_id(req.model.as_deref().unwrap_or(&existing.model))?;
    let context_window = match req.context_window {
        Some(value) => validate_context_window(value)?,
        None => existing.context_window,
    };
    let raw_max_output = req
        .max_output_tokens
        .or(req.max_tokens)
        .unwrap_or(existing.max_output_tokens);
    let max_output_tokens = validate_max_output(raw_max_output, context_window)?;
    let input_types = if let Some(types) = &req.input_types {
        normalize_input_types(types)?
    } else if let Some(vision) = req.supports_vision {
        legacy_input_types(vision)
    } else {
        normalize_input_types(&existing.input_types())?
    };
    let (reasoning_levels, reasoning_mapping, default_reasoning_level) =
        if req.reasoning_levels.is_some()
            || req.reasoning_mapping.is_some()
            || req.default_reasoning_level.is_some()
        {
            let levels = req
                .reasoning_levels
                .clone()
                .unwrap_or_else(|| existing.reasoning_levels());
            let mapping = match coerce_mapping(req.reasoning_mapping.as_ref())? {
                Some(value) => value,
                None => existing.reasoning_mapping(),
            };
            let default = req
                .default_reasoning_level
                .clone()
                .unwrap_or_else(|| existing.default_reasoning_level.clone());
            normalize_reasoning(&levels, &mapping, &default)?
        } else if let Some(flag) = req.reasoning {
            resolve_reasoning_fields(None, None, None, Some(flag))?
        } else {
            normalize_reasoning(
                &existing.reasoning_levels(),
                &existing.reasoning_mapping(),
                &existing.default_reasoning_level,
            )?
        };
    let supports_tools = req.supports_tools.unwrap_or(existing.supports_tools);
    let temperature = validate_temperature(req.temperature.unwrap_or(existing.temperature))?;
    let extra_body = match &req.extra_body {
        Some(raw) => validate_extra_body(raw)?,
        None => existing.extra_body.clone(),
    };
    let enabled = req.enabled.unwrap_or(existing.enabled);
    Ok(ValidatedModelFields {
        name,
        model,
        context_window,
        max_output_tokens,
        input_types,
        reasoning_levels,
        reasoning_mapping,
        default_reasoning_level,
        supports_tools,
        temperature,
        extra_body,
        enabled,
    })
}

/// 连通性测试时的推理配置解析：请求里带推理字段则按请求校验，否则复用已保存模型配置，都没有则按旧默认（关闭思考）。
pub(crate) fn resolve_probe_reasoning(
    levels: Option<&Vec<String>>,
    mapping: Option<&Value>,
    default_level: Option<&str>,
    legacy_flag: Option<bool>,
    stored: Option<&AiModelRow>,
) -> ApiResult<ReasoningConfig> {
    if levels.is_some() || mapping.is_some() || default_level.is_some() || legacy_flag.is_some() {
        let (levels_json, mapping_json, default_level) =
            resolve_reasoning_fields(levels, mapping, default_level, legacy_flag)?;
        Ok(ReasoningConfig {
            levels: serde_json::from_str(&levels_json).unwrap_or_default(),
            mapping: parse_reasoning_mapping(&mapping_json),
            default_level,
        })
    } else if let Some(model) = stored {
        Ok(ReasoningConfig::from_row(model))
    } else {
        let (levels_vec, mapping_value, default_level) = legacy_reasoning(false);
        let (levels_json, mapping_json, default_level) =
            normalize_reasoning(&levels_vec, &mapping_value, &default_level)?;
        Ok(ReasoningConfig {
            levels: serde_json::from_str(&levels_json).unwrap_or_default(),
            mapping: parse_reasoning_mapping(&mapping_json),
            default_level,
        })
    }
}

// ---------- 写入 ----------

pub(crate) fn insert_provider_row(
    conn: &Connection,
    id: &str,
    owner_id: &str,
    fields: &ValidatedProvider,
    now: i64,
) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO ai_providers (id, owner_id, name, protocol, base_url, api_key, enabled, visibility, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            owner_id,
            fields.name,
            fields.protocol,
            fields.base_url,
            apply_key_change(&fields.key_change, ""),
            fields.enabled as i64,
            fields.visibility,
            now,
            now
        ],
    )?;
    replace_provider_shares(conn, id, &fields.visibility, &fields.shared_user_ids, now)?;
    Ok(())
}

pub(crate) fn update_provider_row(
    conn: &Connection,
    id: &str,
    existing_key: &str,
    fields: &ValidatedProvider,
    now: i64,
) -> ApiResult<()> {
    let api_key = apply_key_change(&fields.key_change, existing_key);
    conn.execute(
        "UPDATE ai_providers SET name = ?1, protocol = ?2, base_url = ?3, api_key = ?4,
            enabled = ?5, visibility = ?6, updated_at = ?7
         WHERE id = ?8",
        params![
            fields.name,
            fields.protocol,
            fields.base_url,
            api_key,
            fields.enabled as i64,
            fields.visibility,
            now,
            id
        ],
    )?;
    replace_provider_shares(conn, id, &fields.visibility, &fields.shared_user_ids, now)?;
    Ok(())
}

pub(crate) fn insert_model_row(
    conn: &Connection,
    id: &str,
    provider_id: &str,
    fields: &ValidatedModelFields,
    now: i64,
) -> ApiResult<()> {
    conn.execute(
        "INSERT INTO ai_models (id, provider_id, name, model, context_window, max_output_tokens,
            input_types, reasoning_levels, reasoning_mapping, default_reasoning_level,
            supports_tools, temperature, extra_body, enabled, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            id,
            provider_id,
            fields.name,
            fields.model,
            fields.context_window,
            fields.max_output_tokens,
            fields.input_types,
            fields.reasoning_levels,
            fields.reasoning_mapping,
            fields.default_reasoning_level,
            fields.supports_tools as i64,
            fields.temperature,
            fields.extra_body,
            fields.enabled as i64,
            now,
            now
        ],
    )?;
    Ok(())
}

pub(crate) fn update_model_row(
    conn: &Connection,
    id: &str,
    provider_id: &str,
    fields: &ValidatedModelFields,
    now: i64,
) -> ApiResult<()> {
    conn.execute(
        "UPDATE ai_models SET provider_id = ?1, name = ?2, model = ?3, context_window = ?4,
            max_output_tokens = ?5, input_types = ?6, reasoning_levels = ?7, reasoning_mapping = ?8,
            default_reasoning_level = ?9, supports_tools = ?10, temperature = ?11, extra_body = ?12,
            enabled = ?13, updated_at = ?14
         WHERE id = ?15",
        params![
            provider_id,
            fields.name,
            fields.model,
            fields.context_window,
            fields.max_output_tokens,
            fields.input_types,
            fields.reasoning_levels,
            fields.reasoning_mapping,
            fields.default_reasoning_level,
            fields.supports_tools as i64,
            fields.temperature,
            fields.extra_body,
            fields.enabled as i64,
            now,
            id
        ],
    )?;
    Ok(())
}
