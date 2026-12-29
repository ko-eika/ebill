//! AI 模型配置：用户自建模型（可私有 / 指定共享给部分用户 / 公开给所有人）、
//! 默认模型偏好与连通性测试。
//!
//! 安全约束：
//! - API Key 只写不读：响应只返回 `hasApiKey`，永不回显明文；
//! - 模型配置归创建者所有，只有所有者可编辑 / 删除 / 测试，管理员不自动获得他人模型权限；
//! - 可见性：私有（仅所有者）、指定共享（`ai_model_shares`）、公开（所有登录用户可用）；
//! - 全局管理员同样通过本方式添加自己的模型，没有例外通道。

use std::collections::HashSet;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::Extension;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::ai_client::{
    build_client, chat_completion, normalize_base_url, parse_extra_body, UpstreamModel,
    PROBE_TIMEOUT_SECS,
};
use crate::auth::{json_response, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util::{iso_from_ms, now_ms};
use crate::validation::parse_json;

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

fn require_owned_model(conn: &Connection, user_id: &str, id: &str) -> ApiResult<AiModelRow> {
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

fn shared_user_ids(conn: &Connection, model_id: &str) -> ApiResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT user_id FROM ai_model_shares WHERE model_id = ?1 ORDER BY created_at ASC, user_id ASC",
    )?;
    let rows = stmt
        .query_map([model_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn model_json(conn: &Connection, row: &AiModelRow, viewer_id: &str) -> ApiResult<Value> {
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

fn load_default_model_id(conn: &Connection, user_id: &str) -> ApiResult<Option<String>> {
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
struct ModelWriteReq {
    name: String,
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    clear_api_key: bool,
    model: String,
    #[serde(default)]
    temperature: Option<f64>,
    #[serde(default)]
    max_tokens: Option<i64>,
    #[serde(default)]
    reasoning: Option<bool>,
    #[serde(default)]
    supports_tools: Option<bool>,
    #[serde(default)]
    supports_vision: Option<bool>,
    #[serde(default)]
    extra_body: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    shared_user_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestModelReq {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    model: String,
    #[serde(default)]
    reasoning: Option<bool>,
    #[serde(default)]
    supports_tools: Option<bool>,
    #[serde(default)]
    extra_body: Option<String>,
    #[serde(default)]
    max_tokens: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrefsReq {
    #[serde(default)]
    default_model_id: Option<String>,
}

enum ApiKeyChange {
    Keep,
    Clear,
    Set(String),
}

struct ValidatedModel {
    name: String,
    base_url: String,
    key_change: ApiKeyChange,
    model: String,
    temperature: f64,
    max_tokens: i64,
    reasoning: bool,
    supports_tools: bool,
    supports_vision: bool,
    extra_body: String,
    enabled: bool,
    visibility: String,
    shared_user_ids: Vec<String>,
}

fn validate_model_req(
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

fn apply_key_change(key_change: &ApiKeyChange, current: &str) -> String {
    match key_change {
        ApiKeyChange::Keep => current.to_string(),
        ApiKeyChange::Clear => String::new(),
        ApiKeyChange::Set(key) => key.clone(),
    }
}

fn replace_shares(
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

pub async fn list_models(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let sql = format!(
        "SELECT {MODEL_SELECT_COLUMNS} FROM ai_models m
         WHERE m.owner_id = ?1 OR m.visibility = 'public'
            OR (m.visibility = 'shared' AND EXISTS (
                SELECT 1 FROM ai_model_shares s WHERE s.model_id = m.id AND s.user_id = ?1))
         ORDER BY CASE WHEN m.owner_id = ?1 THEN 0 ELSE 1 END, m.updated_at DESC, m.rowid DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows: Vec<AiModelRow> = stmt
        .query_map([&user.id], map_model_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut models = Vec::with_capacity(rows.len());
    for row in &rows {
        models.push(model_json(&conn, row, &user.id)?);
    }
    let default_model_id = load_default_model_id(&conn, &user.id)?;
    Ok(json_response(
        200,
        &json!({ "models": models, "defaultModelId": default_model_id }),
        None,
    ))
}

pub async fn create_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ModelWriteReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let input = validate_model_req(&conn, &user.id, req)?;
    let id = state.next_id()?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "INSERT INTO ai_models (id, owner_id, name, base_url, api_key, model, temperature,
                max_tokens, reasoning, supports_tools, supports_vision, extra_body, enabled,
                visibility, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                id,
                user.id,
                input.name,
                input.base_url,
                apply_key_change(&input.key_change, ""),
                input.model,
                input.temperature,
                input.max_tokens,
                input.reasoning as i64,
                input.supports_tools as i64,
                input.supports_vision as i64,
                input.extra_body,
                input.enabled as i64,
                input.visibility,
                now,
                now
            ],
        )?;
        replace_shares(&conn, &id, &input.visibility, &input.shared_user_ids, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    let row = get_model_row(&conn, &id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在"))?;
    Ok(json_response(
        201,
        &json!({ "model": model_json(&conn, &row, &user.id)? }),
        None,
    ))
}

pub async fn update_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ModelWriteReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let existing = require_owned_model(&conn, &user.id, &id)?;
    let input = validate_model_req(&conn, &user.id, req)?;
    let now = now_ms();
    let api_key = apply_key_change(&input.key_change, &existing.api_key);
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        conn.execute(
            "UPDATE ai_models SET name = ?1, base_url = ?2, api_key = ?3, model = ?4,
                temperature = ?5, max_tokens = ?6, reasoning = ?7, supports_tools = ?8,
                supports_vision = ?9, extra_body = ?10, enabled = ?11, visibility = ?12,
                updated_at = ?13
             WHERE id = ?14 AND owner_id = ?15",
            params![
                input.name,
                input.base_url,
                api_key,
                input.model,
                input.temperature,
                input.max_tokens,
                input.reasoning as i64,
                input.supports_tools as i64,
                input.supports_vision as i64,
                input.extra_body,
                input.enabled as i64,
                input.visibility,
                now,
                id,
                user.id
            ],
        )?;
        replace_shares(&conn, &id, &input.visibility, &input.shared_user_ids, now)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    let row = get_model_row(&conn, &id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在"))?;
    Ok(json_response(
        200,
        &json!({ "model": model_json(&conn, &row, &user.id)? }),
        None,
    ))
}

pub async fn delete_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    require_owned_model(&conn, &user.id, &id)?;
    conn.execute(
        "DELETE FROM ai_models WHERE id = ?1 AND owner_id = ?2",
        params![id, user.id],
    )?;
    Ok(json_response(200, &json!({ "ok": true }), None))
}

pub async fn get_prefs(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let default_model_id = load_default_model_id(&conn, &user.id)?;
    Ok(json_response(
        200,
        &json!({ "defaultModelId": default_model_id }),
        None,
    ))
}

pub async fn update_prefs(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: PrefsReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let model_id = req
        .default_model_id
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    if let Some(id) = &model_id {
        let row = require_accessible_model(&conn, &user.id, id)?;
        if !row.enabled {
            return Err(ApiError::validation("defaultModelId", "该模型已停用"));
        }
    }
    let now = now_ms();
    conn.execute(
        "INSERT INTO ai_user_prefs (user_id, default_model_id, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(user_id) DO UPDATE SET default_model_id = excluded.default_model_id, updated_at = excluded.updated_at",
        params![user.id, model_id, now],
    )?;
    let saved = load_default_model_id(&conn, &user.id)?;
    Ok(json_response(
        200,
        &json!({ "defaultModelId": saved }),
        None,
    ))
}

/// 连通性测试：基础对话 +（如声明支持工具）工具调用探针。
/// 支持测试未保存的草稿配置；带 `id` 时空白密钥复用已保存的 Key。
pub async fn test_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: TestModelReq = parse_json(&body)?;
    let stored = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        match &req.id {
            Some(id) => Some(require_owned_model(&conn, &user.id, id)?),
            None => None,
        }
    };
    let raw_base = if req.base_url.trim().is_empty() {
        stored
            .as_ref()
            .map(|m| m.base_url.clone())
            .unwrap_or_default()
    } else {
        req.base_url.clone()
    };
    let base_url =
        normalize_base_url(&raw_base).map_err(|msg| ApiError::validation("baseUrl", msg))?;
    let model_name = if req.model.trim().is_empty() {
        stored.as_ref().map(|m| m.model.clone()).unwrap_or_default()
    } else {
        req.model.trim().to_string()
    };
    if model_name.is_empty() {
        return Err(ApiError::validation("model", "模型 ID 不能为空"));
    }
    let api_key = req
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| stored.as_ref().map(|m| m.api_key.clone()))
        .unwrap_or_default();
    let reasoning = req
        .reasoning
        .unwrap_or_else(|| stored.as_ref().map(|m| m.reasoning).unwrap_or(false));
    let supports_tools = req
        .supports_tools
        .unwrap_or_else(|| stored.as_ref().map(|m| m.supports_tools).unwrap_or(true));
    let extra_body_raw = req.extra_body.unwrap_or_else(|| {
        stored
            .as_ref()
            .map(|m| m.extra_body.clone())
            .unwrap_or_default()
    });
    let extra_body =
        parse_extra_body(&extra_body_raw).map_err(|msg| ApiError::validation("extraBody", msg))?;
    let max_tokens = req
        .max_tokens
        .unwrap_or_else(|| stored.as_ref().map(|m| m.max_tokens).unwrap_or(1024))
        .clamp(64, 8192);

    let started = Instant::now();
    let mut checks: Vec<Value> = Vec::new();
    let client = build_client(PROBE_TIMEOUT_SECS);
    let (mut chat_ok, mut tools_ok, mut tools_tested) = (false, true, false);
    match client {
        Err(msg) => {
            checks.push(json!({ "key": "chat", "ok": false, "ms": 0, "message": msg }));
        }
        Ok(client) => {
            let cfg = UpstreamModel {
                base_url: base_url.clone(),
                api_key,
                model: model_name.clone(),
                temperature: 0.0,
                max_tokens: max_tokens.min(256),
                reasoning,
                extra_body: extra_body.clone(),
            };
            let chat_started = Instant::now();
            let chat_messages = vec![json!({ "role": "user", "content": "请只回复两个字：正常" })];
            match chat_completion(&client, &cfg, &chat_messages, None).await {
                Ok(completion) => {
                    let content = completion
                        .message
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let has_reply =
                        !content.is_empty() || completion.message.get("tool_calls").is_some();
                    chat_ok = has_reply;
                    checks.push(json!({
                        "key": "chat",
                        "ok": has_reply,
                        "ms": chat_started.elapsed().as_millis() as u64,
                        "message": if has_reply { "基础对话正常".to_string() } else { "模型返回了空回复".to_string() },
                    }));
                }
                Err(msg) => {
                    checks.push(json!({
                        "key": "chat",
                        "ok": false,
                        "ms": chat_started.elapsed().as_millis() as u64,
                        "message": msg,
                    }));
                }
            }
            if supports_tools && chat_ok {
                tools_tested = true;
                let tool_started = Instant::now();
                let tools = json!([{
                    "type": "function",
                    "function": {
                        "name": "ping",
                        "description": "连通性测试工具，回传 text 参数",
                        "parameters": {
                            "type": "object",
                            "properties": { "text": { "type": "string", "description": "要回传的文本" } },
                            "required": ["text"]
                        }
                    }
                }]);
                let probe_cfg = UpstreamModel {
                    max_tokens: max_tokens.min(256),
                    ..cfg.clone()
                };
                let messages = vec![json!({
                    "role": "user",
                    "content": "请调用 ping 工具，参数 text 为 ok。只调用工具，不要直接回答。"
                })];
                match chat_completion(&client, &probe_cfg, &messages, Some(&tools)).await {
                    Ok(completion) => {
                        let called = completion
                            .message
                            .get("tool_calls")
                            .and_then(Value::as_array)
                            .map(|calls| {
                                calls.iter().any(|call| {
                                    call.pointer("/function/name")
                                        .and_then(Value::as_str)
                                        .map(|name| name == "ping")
                                        .unwrap_or(false)
                                })
                            })
                            .unwrap_or(false);
                        tools_ok = called;
                        checks.push(json!({
                            "key": "tools",
                            "ok": called,
                            "ms": tool_started.elapsed().as_millis() as u64,
                            "message": if called { "工具调用正常".to_string() } else { "模型未按预期发起工具调用（检查推理引擎是否启用 tool parser / tools 支持）".to_string() },
                        }));
                    }
                    Err(msg) => {
                        tools_ok = false;
                        checks.push(json!({
                            "key": "tools",
                            "ok": false,
                            "ms": tool_started.elapsed().as_millis() as u64,
                            "message": msg,
                        }));
                    }
                }
            }
        }
    }
    let ok = chat_ok && (!tools_tested || tools_ok);
    let message = if ok {
        if tools_tested {
            "连接成功，基础对话与工具调用均正常".to_string()
        } else {
            "连接成功".to_string()
        }
    } else {
        checks
            .iter()
            .find(|c| !c["ok"].as_bool().unwrap_or(false))
            .and_then(|c| c["message"].as_str())
            .unwrap_or("连接测试未通过")
            .to_string()
    };
    if let Some(id) = &req.id {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = conn.execute(
            "UPDATE ai_models SET last_test_at = ?1, last_test_ok = ?2, last_test_message = ?3
             WHERE id = ?4 AND owner_id = ?5",
            params![
                now_ms(),
                ok as i64,
                message.chars().take(500).collect::<String>(),
                id,
                user.id
            ],
        );
    }
    Ok(json_response(
        200,
        &json!({
            "ok": ok,
            "latencyMs": started.elapsed().as_millis() as u64,
            "message": message,
            "checks": checks,
        }),
        None,
    ))
}
