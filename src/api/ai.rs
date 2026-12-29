//! AI 模型管理与账单助手 HTTP 处理器（`/api/ai/*`）。

use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::Extension;
use rusqlite::*;
use serde_json::{json, Value};

use super::json_response;
use crate::ai::chat::run_ai_chat;
use crate::ai::client::*;
use crate::ai::context::ChatReq;
use crate::ai::models::*;
use crate::auth::*;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util::now_ms;
use crate::validation::*;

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

/// AI 对话：鉴权并解析请求后交给 `crate::ai::chat::run_ai_chat`，统一包装为 JSON 响应。
pub(crate) async fn chat(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ChatReq = parse_json(&body)?;
    let payload = run_ai_chat(&state, &user, req).await?;
    Ok(json_response(200, &payload, None))
}
