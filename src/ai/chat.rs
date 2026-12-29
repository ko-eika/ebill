//! 助手对话循环：校验请求、调用 OpenAI 兼容模型、执行工具并汇总回答与草稿卡片。

use serde_json::{json, Value};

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

pub(crate) async fn run_ai_chat(
    state: &AppState,
    user: &PublicUser,
    req: ChatReq,
) -> ApiResult<Value> {
    let (access, ctx) = {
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
        validate_messages(&req, &access.model)?;
        let ctx = load_context(&conn, user, req.ledger_id.as_deref())?;
        (access, ctx)
    };
    let model_row = &access.model;
    let provider = &access.provider;
    let (reasoning_level, reasoning_patch) = ReasoningConfig::from_row(model_row)
        .resolve(req.reasoning_level.as_deref())
        .map_err(|msg| ApiError::validation("reasoningLevel", msg))?;

    let extra_body = parse_extra_body(&model_row.extra_body).ok().flatten();
    let cfg = UpstreamModel {
        base_url: provider.base_url.clone(),
        api_key: provider.api_key.clone(),
        model: model_row.model.clone(),
        temperature: model_row.temperature,
        max_tokens: model_row.max_output_tokens,
        reasoning_patch,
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
                    run_tool(&conn, user, &ctx, name, &args)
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
    Ok(json!({
        "reply": reply.trim(),
        "cards": cards,
        "model": model_row.model,
        "reasoningLevel": reasoning_level,
        "usage": usage,
    }))
}
