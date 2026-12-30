//! AI 供应商与模型管理、连通性探针与账单助手 HTTP 处理器（`/api/ai/*`）。

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Instant;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::Extension;
use futures_core::Stream;
use rusqlite::*;
use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::json_response;
use crate::ai::chat::{prepare_chat, run_ai_chat, run_ai_chat_stream};
use crate::ai::client::*;
use crate::ai::context::ChatReq;
use crate::ai::models::*;
use crate::auth::*;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util::now_ms;
use crate::validation::*;

// ---------- 供应商 ----------

pub async fn list_providers(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let rows = list_accessible_providers(&conn, &user.id)?;
    let mut providers = Vec::with_capacity(rows.len());
    for provider in &rows {
        let mut value = provider_json(&conn, provider, &user.id)?;
        let models = provider_model_rows(&conn, &provider.id)?;
        let mut model_values = Vec::with_capacity(models.len());
        for model in &models {
            model_values.push(model_json(&conn, model, provider, &user.id)?);
        }
        if let Some(obj) = value.as_object_mut() {
            obj.insert("models".to_string(), Value::Array(model_values));
        }
        providers.push(value);
    }
    Ok(json_response(200, &json!({ "providers": providers }), None))
}

pub async fn create_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ProviderWriteReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let input = validate_provider_create(&conn, &user.id, &req)?;
    let id = state.next_id()?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = insert_provider_row(&conn, &id, &user.id, &input, now);
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    let row = get_provider_row(&conn, &id)?
        .ok_or_else(|| ApiError::not_found("AI_PROVIDER_NOT_FOUND", "供应商不存在"))?;
    Ok(json_response(
        201,
        &json!({ "provider": provider_json(&conn, &row, &user.id)? }),
        None,
    ))
}

pub async fn update_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ProviderWriteReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let existing = require_owned_provider(&conn, &user.id, &id)?;
    let input = validate_provider_update(&conn, &user.id, &existing, &req)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = update_provider_row(&conn, &existing.id, &existing.api_key, &input, now);
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    let row = get_provider_row(&conn, &id)?
        .ok_or_else(|| ApiError::not_found("AI_PROVIDER_NOT_FOUND", "供应商不存在"))?;
    Ok(json_response(
        200,
        &json!({ "provider": provider_json(&conn, &row, &user.id)? }),
        None,
    ))
}

pub async fn delete_provider(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    require_owned_provider(&conn, &user.id, &id)?;
    conn.execute("DELETE FROM ai_providers WHERE id = ?1", [&id])?;
    Ok(json_response(200, &json!({ "ok": true }), None))
}

// ---------- 模型 ----------

pub async fn list_models(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let rows = list_accessible_models(&conn, &user.id)?;
    let mut models = Vec::with_capacity(rows.len());
    for item in &rows {
        models.push(model_json(&conn, &item.model, &item.provider, &user.id)?);
    }
    let default_model_id = load_default_model_id(&conn, &user.id)?;
    Ok(json_response(
        200,
        &json!({ "models": models, "defaultModelId": default_model_id }),
        None,
    ))
}

fn provider_req_from_model_req(req: &ModelWriteReq) -> ProviderWriteReq {
    ProviderWriteReq {
        name: req.provider_name.clone(),
        protocol: None,
        base_url: req.base_url.clone(),
        api_key: req.api_key.clone(),
        clear_api_key: req.clear_api_key,
        enabled: req.provider_enabled,
        visibility: req.visibility.clone(),
        shared_user_ids: req.shared_user_ids.clone(),
    }
}

/// `POST /api/ai/models`：
/// - 带 `providerId`：在该供应商下新建模型（新接口）；
/// - 不带 `providerId`：兼容旧版扁平接口（请求同时携带供应商连接字段），自动创建供应商后再建模型。
pub async fn create_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ModelWriteReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    let provider_id_opt = req
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let model_id = if let Some(provider_id) = provider_id_opt {
        require_owned_provider(&conn, &user.id, provider_id)?;
        let fields = create_model_fields(&req, false)?;
        let id = state.next_id()?;
        conn.execute("BEGIN", [])?;
        let result = insert_model_row(&conn, &id, provider_id, &fields, now);
        match result {
            Ok(()) => {
                conn.execute("COMMIT", [])?;
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(e);
            }
        }
        id
    } else {
        // 旧版扁平接口兼容：供应商名缺省沿用模型名
        let mut provider_req = provider_req_from_model_req(&req);
        if provider_req
            .name
            .as_deref()
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
        {
            provider_req.name = req.name.clone();
        }
        let provider_fields = validate_provider_create(&conn, &user.id, &provider_req)?;
        let fields = create_model_fields(&req, true)?;
        let provider_id = state.next_id()?;
        let model_id = state.next_id()?;
        conn.execute("BEGIN", [])?;
        let result = (|| -> ApiResult<()> {
            insert_provider_row(&conn, &provider_id, &user.id, &provider_fields, now)?;
            insert_model_row(&conn, &model_id, &provider_id, &fields, now)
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
        model_id
    };

    let saved = get_model_with_provider(&conn, &model_id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在"))?;
    Ok(json_response(
        201,
        &json!({ "model": model_json(&conn, &saved.model, &saved.provider, &user.id)? }),
        None,
    ))
}

/// `POST /api/ai/providers/{id}/models`：在指定供应商下新建模型。
pub async fn create_provider_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(provider_id): Path<String>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ModelWriteReq = parse_json(&body)?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    require_owned_provider(&conn, &user.id, &provider_id)?;
    let fields = create_model_fields(&req, false)?;
    let id = state.next_id()?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = insert_model_row(&conn, &id, &provider_id, &fields, now);
    match result {
        Ok(()) => {
            conn.execute("COMMIT", [])?;
        }
        Err(e) => {
            let _ = conn.execute("ROLLBACK", []);
            return Err(e);
        }
    }
    let saved = get_model_with_provider(&conn, &id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在"))?;
    Ok(json_response(
        201,
        &json!({ "model": model_json(&conn, &saved.model, &saved.provider, &user.id)? }),
        None,
    ))
}

/// `PATCH /api/ai/models/{id}`：按需更新模型字段（缺省保持原值）；
/// 兼容旧版扁平表单：请求里带供应商字段（baseUrl / apiKey / visibility / sharedUserIds 等）时一并更新所属供应商。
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
    let provider_input = if req.has_provider_fields() {
        let provider_req = provider_req_from_model_req(&req);
        Some(validate_provider_update(
            &conn,
            &user.id,
            &existing.provider,
            &provider_req,
        )?)
    } else {
        None
    };
    let new_provider_id = match req
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(pid) if pid != existing.model.provider_id => {
            require_owned_provider(&conn, &user.id, pid)?;
            pid.to_string()
        }
        _ => existing.model.provider_id.clone(),
    };
    let fields = update_model_fields(&existing.model, &req)?;
    let now = now_ms();
    conn.execute("BEGIN", [])?;
    let result = (|| -> ApiResult<()> {
        if let Some(input) = &provider_input {
            update_provider_row(
                &conn,
                &existing.provider.id,
                &existing.provider.api_key,
                input,
                now,
            )?;
        }
        update_model_row(&conn, &id, &new_provider_id, &fields, now)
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
    let saved = get_model_with_provider(&conn, &id)?
        .ok_or_else(|| ApiError::not_found("AI_MODEL_NOT_FOUND", "模型不存在"))?;
    Ok(json_response(
        200,
        &json!({ "model": model_json(&conn, &saved.model, &saved.provider, &user.id)? }),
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
    conn.execute("DELETE FROM ai_models WHERE id = ?1", [&id])?;
    Ok(json_response(200, &json!({ "ok": true }), None))
}

// ---------- 默认模型偏好 ----------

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
        let item = require_accessible_model(&conn, &user.id, id)?;
        if !item.model.enabled || !item.provider.enabled {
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

// ---------- 连通性测试 ----------

/// 连通性测试：基础对话 +（如声明支持工具）工具调用探针。
/// 支持测试未保存的草稿配置：
/// - 带 `id`：以已保存模型为基线，请求里给出的字段覆盖基线、空白密钥复用所属供应商的 Key；
/// - 带 `providerId`：使用已保存供应商的接口地址与 Key 测试草稿模型；
/// - 什么都不带：完全按请求里的扁平配置测试（旧版兼容）。
pub async fn test_model(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: TestModelReq = parse_json(&body)?;
    let (stored_model, stored_provider) = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let model = match req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Some(require_owned_model(&conn, &user.id, id)?),
            None => None,
        };
        let provider = match (
            &model,
            req.provider_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) {
            (Some(item), _) => Some(item.provider.clone()),
            (None, Some(pid)) => Some(require_owned_provider(&conn, &user.id, pid)?),
            (None, None) => None,
        };
        (model.map(|item| item.model), provider)
    };

    let raw_base = match req
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(value) => value.to_string(),
        None => stored_provider
            .as_ref()
            .map(|p| p.base_url.clone())
            .unwrap_or_default(),
    };
    let base_url =
        normalize_base_url(&raw_base).map_err(|msg| ApiError::validation("baseUrl", msg))?;
    let model_name = match req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(value) => value.to_string(),
        None => stored_model
            .as_ref()
            .map(|m| m.model.clone())
            .unwrap_or_default(),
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
        .or_else(|| stored_provider.as_ref().map(|p| p.api_key.clone()))
        .unwrap_or_default();
    let supports_tools = req
        .supports_tools
        .or_else(|| stored_model.as_ref().map(|m| m.supports_tools))
        .unwrap_or(true);
    let extra_body_raw = req
        .extra_body
        .clone()
        .or_else(|| stored_model.as_ref().map(|m| m.extra_body.clone()))
        .unwrap_or_default();
    let extra_body =
        parse_extra_body(&extra_body_raw).map_err(|msg| ApiError::validation("extraBody", msg))?;
    let max_output = req
        .max_output_tokens
        .or(req.max_tokens)
        .or_else(|| stored_model.as_ref().map(|m| m.max_output_tokens))
        .unwrap_or(1024)
        .clamp(MAX_OUTPUT_MIN, MAX_OUTPUT_MAX);
    let temperature = req.temperature.unwrap_or(0.0);
    if !temperature.is_finite() || !(0.0..=2.0).contains(&temperature) {
        return Err(ApiError::validation("temperature", "温度需在 0 到 2 之间"));
    }
    let reasoning_cfg = resolve_probe_reasoning(
        req.reasoning_levels.as_ref(),
        req.reasoning_mapping.as_ref(),
        req.default_reasoning_level.as_deref(),
        req.reasoning,
        stored_model.as_ref(),
    )?;
    let (_level, reasoning_patch) = reasoning_cfg
        .resolve(None)
        .map_err(|msg| ApiError::validation("reasoningLevel", msg))?;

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
                temperature,
                max_tokens: max_output.min(256),
                reasoning_patch: reasoning_patch.clone(),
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
                let messages = vec![json!({
                    "role": "user",
                    "content": "请调用 ping 工具，参数 text 为 ok。只调用工具，不要直接回答。"
                })];
                match chat_completion(&client, &cfg, &messages, Some(&tools)).await {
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
    if let Some(id) = req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = conn.execute(
            "UPDATE ai_models SET last_test_at = ?1, last_test_ok = ?2, last_test_message = ?3
             WHERE id = ?4",
            params![
                now_ms(),
                ok as i64,
                message.chars().take(500).collect::<String>(),
                id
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

struct SseStream {
    rx: UnboundedReceiver<Value>,
}

impl Stream for SseStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match this.rx.poll_recv(cx) {
            Poll::Ready(Some(event)) => {
                let name = event
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("message")
                    .to_string();
                let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".to_string());
                Poll::Ready(Some(Ok(Bytes::from(format!(
                    "event: {name}\ndata: {data}\n\n"
                )))))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// AI 流式对话：校验通过后以 SSE 推送 `meta / reasoning / delta / tool_start / tool_done / card / done / error` 事件。
pub(crate) async fn chat_stream(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let req: ChatReq = parse_json(&body)?;
    let prepared = prepare_chat(&state, &user, &req)?;
    let (tx, rx) = unbounded_channel();
    let state2 = state.clone();
    let user2 = user.clone();
    tokio::spawn(async move {
        run_ai_chat_stream(&state2, &user2, prepared, tx).await;
    });
    let stream = SseStream { rx };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(stream))
        .map_err(|_| ApiError::internal())
}
