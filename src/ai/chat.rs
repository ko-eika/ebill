//! 助手对话循环：校验请求、调用 OpenAI 兼容模型、执行工具并汇总回答与草稿卡片。

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use super::context::*;
use crate::ai::client::*;
use crate::ai::models::{require_accessible_model, AiModelRow, ReasoningConfig};
use crate::ai::prompt::system_prompt;
use crate::ai::tools::{run_tool, tools_definition};
use crate::error::{ApiError, ApiResult};
use crate::models::PublicUser;
use crate::state::AppState;

pub(crate) fn validate_messages(req: &ChatReq, model: &AiModelRow) -> ApiResult<()> {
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
    let budget = max_input_chars(model.context_window, model.max_output_tokens);
    if total_chars > budget {
        return Err(ApiError::validation(
            "messages",
            format!("对话内容过长（超出当前模型上下文容量约 {budget} 字符），请新开对话或缩短输入"),
        ));
    }
    let last = req.messages.last().expect("非空已检查");
    if last.role != "user" {
        return Err(ApiError::validation("messages", "最后一条消息需由用户发送"));
    }
    if let Some(image) = &req.image {
        if !model.supports_vision() {
            return Err(ApiError::new(
                400,
                "AI_VISION_UNSUPPORTED",
                "当前模型未配置图片输入能力，无法识别图片",
            ));
        }
        validate_image(&image.data_url)?;
    } else if last.content.trim().is_empty() {
        return Err(ApiError::validation("messages", "消息内容不能为空"));
    }
    Ok(())
}

pub(crate) struct PreparedChat {
    pub(crate) client: reqwest::Client,
    pub(crate) cfg: UpstreamModel,
    pub(crate) upstream_messages: Vec<Value>,
    pub(crate) tools: Value,
    pub(crate) supports_tools: bool,
    pub(crate) max_calls: usize,
    pub(crate) model_name: String,
    pub(crate) reasoning_level: Option<String>,
    pub(crate) ctx: ChatContext,
}

pub(crate) fn prepare_chat(
    state: &AppState,
    user: &PublicUser,
    req: &ChatReq,
) -> ApiResult<PreparedChat> {
    let (cfg, supports_tools, model_name, reasoning_level, ctx) = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let access = require_accessible_model(&conn, &user.id, &req.model_id)?;
        if !access.model.enabled {
            return Err(ApiError::new(400, "AI_MODEL_DISABLED", "该模型已停用"));
        }
        if !access.provider.enabled {
            return Err(ApiError::new(
                400,
                "AI_PROVIDER_DISABLED",
                "该模型所属供应商已停用",
            ));
        }
        validate_messages(req, &access.model)?;
        let ctx = load_context(&conn, user, req.ledger_id.as_deref())?;
        let (reasoning_level, reasoning_patch) = ReasoningConfig::from_row(&access.model)
            .resolve(req.reasoning_level.as_deref())
            .map_err(|msg| ApiError::validation("reasoningLevel", msg))?;
        let extra_body = parse_extra_body(&access.model.extra_body).ok().flatten();
        let cfg = UpstreamModel {
            base_url: access.provider.base_url.clone(),
            api_key: access.provider.api_key.clone(),
            model: access.model.model.clone(),
            temperature: access.model.temperature,
            max_tokens: access.model.max_output_tokens,
            reasoning_patch,
            extra_body,
        };
        (
            cfg,
            access.model.supports_tools,
            access.model.model.clone(),
            reasoning_level,
            ctx,
        )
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
    let max_calls = if supports_tools { MAX_TOOL_CALLS } else { 1 };
    Ok(PreparedChat {
        client,
        cfg,
        upstream_messages,
        tools,
        supports_tools,
        max_calls,
        model_name,
        reasoning_level,
        ctx,
    })
}

fn usage_json(prompt_tokens: i64, completion_tokens: i64, total_tokens: i64) -> Value {
    if total_tokens > 0 || prompt_tokens > 0 || completion_tokens > 0 {
        json!({
            "promptTokens": prompt_tokens,
            "completionTokens": completion_tokens,
            "totalTokens": total_tokens,
        })
    } else {
        Value::Null
    }
}

fn add_usage(acc: &mut (i64, i64, i64), usage: &Option<Value>) {
    if let Some(usage) = usage {
        acc.0 += usage
            .get("prompt_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        acc.1 += usage
            .get("completion_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        acc.2 += usage
            .get("total_tokens")
            .and_then(Value::as_i64)
            .unwrap_or(0);
    }
}

fn execute_tool_call(
    state: &AppState,
    user: &PublicUser,
    ctx: &ChatContext,
    call: &Value,
) -> (String, bool, Value, Option<Value>) {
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
            run_tool(&conn, user, ctx, name, &args)
        }
    };
    match outcome {
        Ok(result) => (call_id, true, result.content, result.card),
        Err(msg) => (call_id, false, json!({ "ok": false, "error": msg }), None),
    }
}

pub(crate) async fn run_ai_chat(
    state: &AppState,
    user: &PublicUser,
    req: ChatReq,
) -> ApiResult<Value> {
    let PreparedChat {
        client,
        cfg,
        mut upstream_messages,
        tools,
        supports_tools,
        max_calls,
        model_name,
        reasoning_level,
        ctx,
    } = prepare_chat(state, user, &req)?;

    let mut cards: Vec<Value> = Vec::new();
    let mut reply = String::new();
    let mut usage_acc = (0i64, 0i64, 0i64);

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
        add_usage(&mut usage_acc, &completion.usage);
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
            let (call_id, ok, tool_content, card) = execute_tool_call(state, user, &ctx, call);
            if let Some(card) = card {
                cards.push(card);
            }
            let _ = ok;
            upstream_messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": tool_content.to_string(),
            }));
        }
    }

    let usage = usage_json(usage_acc.0, usage_acc.1, usage_acc.2);
    Ok(json!({
        "reply": reply.trim(),
        "cards": cards,
        "model": model_name,
        "reasoningLevel": reasoning_level,
        "usage": usage,
    }))
}

/// 流式对话：通过 `tx` 发送 `meta / reasoning / delta / tool_start / tool_done / card / done / error` 事件。
pub(crate) async fn run_ai_chat_stream(
    state: &AppState,
    user: &PublicUser,
    mut prepared: PreparedChat,
    tx: UnboundedSender<Value>,
) {
    if tx
        .send(json!({
            "type": "meta",
            "model": prepared.model_name,
            "reasoningLevel": prepared.reasoning_level,
        }))
        .is_err()
    {
        return;
    }

    let mut reply = String::new();
    let mut reasoning_all = String::new();
    let mut usage_acc = (0i64, 0i64, 0i64);

    for round in 0..prepared.max_calls {
        let allow_tools = prepared.supports_tools && round + 1 < prepared.max_calls;
        let mut closed = false;
        let completion_result = {
            let tx_ref = &tx;
            let reasoning_ref = &mut reasoning_all;
            chat_completion_stream(
                &prepared.client,
                &prepared.cfg,
                &prepared.upstream_messages,
                if allow_tools {
                    Some(&prepared.tools)
                } else {
                    None
                },
                &mut |delta| {
                    let event = match delta {
                        StreamDelta::Content(text) => json!({ "type": "delta", "delta": text }),
                        StreamDelta::Reasoning(text) => {
                            reasoning_ref.push_str(&text);
                            json!({ "type": "reasoning", "delta": text })
                        }
                    };
                    if tx_ref.send(event).is_ok() {
                        true
                    } else {
                        closed = true;
                        false
                    }
                },
            )
            .await
        };
        if closed || tx.is_closed() {
            return;
        }
        let completion = match completion_result {
            Ok(completion) => completion,
            Err(msg) => {
                let _ = tx.send(json!({
                    "type": "error",
                    "code": "AI_UPSTREAM_ERROR",
                    "message": format!("模型服务调用失败：{msg}"),
                }));
                return;
            }
        };
        add_usage(&mut usage_acc, &completion.usage);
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
        prepared.upstream_messages.push(json!({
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
                .unwrap_or("")
                .to_string();
            if tx
                .send(json!({
                    "type": "tool_start",
                    "id": call_id,
                    "name": name,
                }))
                .is_err()
            {
                return;
            }
            let (call_id, ok, tool_content, card) =
                execute_tool_call(state, user, &prepared.ctx, call);
            if let Some(card) = card {
                if tx.send(json!({ "type": "card", "card": card })).is_err() {
                    return;
                }
            }
            if tx
                .send(json!({
                    "type": "tool_done",
                    "id": call_id,
                    "name": name,
                    "ok": ok,
                }))
                .is_err()
            {
                return;
            }
            prepared.upstream_messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": tool_content.to_string(),
            }));
        }
    }

    let _ = tx.send(json!({
        "type": "done",
        "reply": reply.trim(),
        "reasoning": reasoning_all,
        "model": prepared.model_name,
        "reasoningLevel": prepared.reasoning_level,
        "usage": usage_json(usage_acc.0, usage_acc.1, usage_acc.2),
    }));
}
