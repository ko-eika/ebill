//! OpenAI 兼容上游客户端（聊天补全）。
//!
//! 只接受 http/https 的 OpenAI 兼容 `/chat/completions` 接口：
//! LM Studio / vLLM / Ollama / 云端兼容端点共用同一套请求格式。
//! 不启用系统代理（`no_proxy`），避免本机 / 局域网模型请求被环境变量代理拦截。

use std::collections::BTreeMap;
use std::sync::Once;
use std::time::Duration;

use serde_json::{json, Map, Value};

pub const PROBE_TIMEOUT_SECS: u64 = 90;
pub const CHAT_TIMEOUT_SECS: u64 = 180;

/// 安装进程级 rustls 加密后端（ring）；reqwest 用 `rustls-no-provider`，必须在使用前调用一次。
pub fn init_crypto() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
    });
}

/// 把错误及其 source 链拼成一行，便于定位网络 / TLS 问题（不含请求头与密钥）。
pub fn describe_error(err: &dyn std::error::Error) -> String {
    let mut out = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        out.push('：');
        out.push_str(&cause.to_string());
        source = cause.source();
    }
    out
}

/// 规范化模型接口地址：必须为 http/https，不允许内嵌用户名密码、查询串或片段；
/// 去掉末尾 `/`，并容忍用户粘贴了完整的 `/chat/completions`。
pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("接口地址不能为空".into());
    }
    if trimmed.chars().count() > 300 {
        return Err("接口地址过长".into());
    }
    let url = reqwest::Url::parse(trimmed)
        .map_err(|_| "接口地址格式不正确（需以 http:// 或 https:// 开头）".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("接口地址仅支持 http / https".into());
    }
    if url.host_str().map(|h| h.is_empty()).unwrap_or(true) {
        return Err("接口地址缺少主机名".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("接口地址不能包含用户名或密码".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("接口地址不能包含查询参数或片段".into());
    }
    let mut normalized = url.as_str().trim_end_matches('/').to_string();
    if let Some(stripped) = normalized.strip_suffix("/chat/completions") {
        normalized = stripped.trim_end_matches('/').to_string();
    }
    Ok(normalized)
}

/// 上游模型调用配置（已校验）。
#[derive(Debug, Clone)]
pub struct UpstreamModel {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f64,
    pub max_tokens: i64,
    /// 本次对话解析出的推理等级对应的请求体顶层补丁（例如 `{"reasoning_effort":"high"}`）；
    /// 由模型配置的「推理等级 / 推理参数映射」生成，`None` 表示不注入任何推理参数。
    pub reasoning_patch: Option<Value>,
    pub extra_body: Option<Value>,
}

/// 一次 chat completion 的结果（返回 `choices[0].message` 与 usage）。
#[derive(Debug, Clone)]
pub struct Completion {
    pub message: Value,
    pub usage: Option<Value>,
}

pub fn build_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    init_crypto();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(timeout_secs))
        .no_proxy()
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败：{}", describe_error(&e)))
}

fn build_body(
    cfg: &UpstreamModel,
    messages: &[Value],
    tools: Option<&Value>,
    stream: bool,
) -> Value {
    let mut body = Map::new();
    body.insert("model".to_string(), json!(cfg.model));
    body.insert("messages".to_string(), Value::Array(messages.to_vec()));
    body.insert("temperature".to_string(), json!(cfg.temperature));
    body.insert("max_tokens".to_string(), json!(cfg.max_tokens));
    body.insert("stream".to_string(), json!(stream));
    if let Some(tools) = tools {
        body.insert("tools".to_string(), tools.clone());
        body.insert("tool_choice".to_string(), json!("auto"));
    }
    if let Some(Value::Object(patch)) = &cfg.reasoning_patch {
        for (key, value) in patch {
            body.insert(key.clone(), value.clone());
        }
    }
    if let Some(Value::Object(extra)) = &cfg.extra_body {
        for (key, value) in extra {
            body.insert(key.clone(), value.clone());
        }
    }
    Value::Object(body)
}

/// 流式增量：正文或模型推理内容。
#[derive(Debug, Clone)]
pub enum StreamDelta {
    Content(String),
    Reasoning(String),
}

struct ToolCallAccum {
    id: String,
    name: String,
    arguments: String,
}

fn parse_sse_event(event: &[u8]) -> (Option<Value>, bool) {
    let text = String::from_utf8_lossy(event);
    let mut data_lines: Vec<&str> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("data:") {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            if rest.trim() == "[DONE]" {
                return (None, true);
            }
            data_lines.push(rest);
        }
    }
    if data_lines.is_empty() {
        return (None, false);
    }
    let data = data_lines.join("\n");
    (serde_json::from_str(&data).ok(), false)
}

fn take_sse_event(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    let mut found: Option<(usize, usize)> = None;
    for (pattern, plen) in [
        (b"\r\n\r\n".as_slice(), 4usize),
        (b"\n\n".as_slice(), 2usize),
    ] {
        if let Some(pos) = buffer.windows(plen).position(|w| w == pattern) {
            if found.map(|(p, _)| pos < p).unwrap_or(true) {
                found = Some((pos, plen));
            }
        }
    }
    let (pos, plen) = found?;
    let event = buffer[..pos].to_vec();
    buffer.drain(..pos + plen);
    Some(event)
}

/// 调用 OpenAI 兼容的 `/chat/completions`，返回第一条 choice 的 message。
///
/// 请求体合并顺序：基础字段（model / messages / temperature / max_tokens / stream / tools）
/// → 推理等级映射补丁 `reasoning_patch` → `extra_body` 顶层覆盖。
/// 因此模型配置里的「推理参数映射」可按当前协议注入不同厂商的推理字段
/// （如 `reasoning_effort`、`chat_template_kwargs.enable_thinking` 等），`extra_body` 始终拥有最高优先级。
/// 错误信息不回显任何请求头与密钥。
pub async fn chat_completion(
    client: &reqwest::Client,
    cfg: &UpstreamModel,
    messages: &[Value],
    tools: Option<&Value>,
) -> Result<Completion, String> {
    let body = build_body(cfg, messages, tools, false);
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let mut request = client.post(&url).json(&body);
    let key = cfg.api_key.trim();
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("无法连接模型服务（{url}）：{}", describe_error(&e)))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| format!("读取模型服务响应失败：{}", describe_error(&e)))?;
    if !status.is_success() {
        let snippet: String = text.trim().chars().take(300).collect();
        return Err(format!(
            "模型服务返回 HTTP {}：{}",
            status.as_u16(),
            snippet
        ));
    }
    let data: Value =
        serde_json::from_str(&text).map_err(|_| "模型服务返回了无法解析的响应".to_string())?;
    let message = data
        .pointer("/choices/0/message")
        .cloned()
        .ok_or_else(|| "模型服务响应缺少 choices[0].message".to_string())?;
    Ok(Completion {
        message,
        usage: data.get("usage").cloned(),
    })
}

/// 流式调用 OpenAI 兼容 `/chat/completions`：逐段回调正文 / 推理增量，最后返回完整 message 与 usage。
/// 回调返回 `false` 表示客户端已断开，应立即终止读取。
pub async fn chat_completion_stream(
    client: &reqwest::Client,
    cfg: &UpstreamModel,
    messages: &[Value],
    tools: Option<&Value>,
    on_delta: &mut (dyn FnMut(StreamDelta) -> bool + Send),
) -> Result<Completion, String> {
    let body = build_body(cfg, messages, tools, true);
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let mut request = client.post(&url).json(&body);
    let key = cfg.api_key.trim();
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let mut response = request
        .send()
        .await
        .map_err(|e| format!("无法连接模型服务（{url}）：{}", describe_error(&e)))?;
    let status = response.status();
    if !status.is_success() {
        let text = response
            .text()
            .await
            .map_err(|e| format!("读取模型服务响应失败：{}", describe_error(&e)))?;
        let snippet: String = text.trim().chars().take(300).collect();
        return Err(format!(
            "模型服务返回 HTTP {}：{}",
            status.as_u16(),
            snippet
        ));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !content_type.contains("text/event-stream") {
        // 兼容不支持 stream 的兼容服务：按普通 JSON 处理，并一次性发出增量
        let text = response
            .text()
            .await
            .map_err(|e| format!("读取模型服务响应失败：{}", describe_error(&e)))?;
        let data: Value =
            serde_json::from_str(&text).map_err(|_| "模型服务返回了无法解析的响应".to_string())?;
        let message = data
            .pointer("/choices/0/message")
            .cloned()
            .ok_or_else(|| "模型服务响应缺少 choices[0].message".to_string())?;
        if let Some(reasoning) = message
            .get("reasoning_content")
            .or_else(|| message.get("reasoning"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if !on_delta(StreamDelta::Reasoning(reasoning.to_string())) {
                return Err("CLIENT_CLOSED".to_string());
            }
        }
        if let Some(content) = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if !on_delta(StreamDelta::Content(content.to_string())) {
                return Err("CLIENT_CLOSED".to_string());
            }
        }
        return Ok(Completion {
            message,
            usage: data.get("usage").cloned(),
        });
    }

    let mut buffer: Vec<u8> = Vec::new();
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls: BTreeMap<usize, ToolCallAccum> = BTreeMap::new();
    let mut usage: Option<Value> = None;
    let mut done = false;
    while !done {
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("读取模型流式响应失败：{}", describe_error(&e)))?
        else {
            break;
        };
        buffer.extend_from_slice(&chunk);
        while let Some(event) = take_sse_event(&mut buffer) {
            let (value, event_done) = parse_sse_event(&event);
            if event_done {
                done = true;
                break;
            }
            let Some(value) = value else { continue };
            if let Some(u) = value.get("usage") {
                usage = Some(u.clone());
            }
            let Some(delta) = value.pointer("/choices/0/delta") else {
                continue;
            };
            if let Some(reason) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                reasoning.push_str(reason);
                if !on_delta(StreamDelta::Reasoning(reason.to_string())) {
                    return Err("CLIENT_CLOSED".to_string());
                }
            }
            if let Some(text) = delta
                .get("content")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                content.push_str(text);
                if !on_delta(StreamDelta::Content(text.to_string())) {
                    return Err("CLIENT_CLOSED".to_string());
                }
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for (fallback_idx, call) in calls.iter().enumerate() {
                    let idx = call
                        .get("index")
                        .and_then(Value::as_u64)
                        .unwrap_or(fallback_idx as u64) as usize;
                    let entry = tool_calls.entry(idx).or_insert_with(|| ToolCallAccum {
                        id: String::new(),
                        name: String::new(),
                        arguments: String::new(),
                    });
                    if let Some(id) = call.get("id").and_then(Value::as_str) {
                        if !id.is_empty() {
                            entry.id = id.to_string();
                        }
                    }
                    if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str)
                    {
                        entry.arguments.push_str(args);
                    }
                }
            }
        }
    }
    if !done && !buffer.is_empty() {
        let (value, _) = parse_sse_event(&buffer);
        if let Some(value) = value {
            if let Some(delta) = value.pointer("/choices/0/delta") {
                if let Some(text) = delta
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    content.push_str(text);
                    if !on_delta(StreamDelta::Content(text.to_string())) {
                        return Err("CLIENT_CLOSED".to_string());
                    }
                }
            }
        }
    }

    let mut message = Map::new();
    message.insert("role".to_string(), json!("assistant"));
    message.insert("content".to_string(), json!(content));
    if !reasoning.is_empty() {
        message.insert("reasoning_content".to_string(), json!(reasoning));
    }
    if !tool_calls.is_empty() {
        let calls: Vec<Value> = tool_calls
            .into_values()
            .map(|call| {
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments }
                })
            })
            .collect();
        message.insert("tool_calls".to_string(), Value::Array(calls));
    }
    Ok(Completion {
        message: Value::Object(message),
        usage,
    })
}

/// 解析 `extra_body` 文本为 JSON 对象；空串表示未设置。
pub fn parse_extra_body(raw: &str) -> Result<Option<Value>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > 4000 {
        return Err("额外请求参数最多 4000 个字符".into());
    }
    let value: Value = serde_json::from_str(trimmed)
        .map_err(|_| "额外请求参数需为合法的 JSON 对象".to_string())?;
    if !value.is_object() {
        return Err("额外请求参数需为 JSON 对象（如 {\"top_p\": 0.9}）".into());
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_base_url() {
        assert_eq!(
            normalize_base_url(" http://192.168.1.20:1234/v1/ ").unwrap(),
            "http://192.168.1.20:1234/v1"
        );
        assert_eq!(
            normalize_base_url("https://api.example.com/v1/chat/completions").unwrap(),
            "https://api.example.com/v1"
        );
        assert_eq!(
            normalize_base_url("http://localhost:11434/v1").unwrap(),
            "http://localhost:11434/v1"
        );
        for bad in [
            "",
            "ftp://host/v1",
            "localhost:1234/v1",
            "http://user:pass@host/v1",
            "http://host/v1?x=1",
            "http://host/v1#frag",
        ] {
            assert!(normalize_base_url(bad).is_err(), "应当拒绝 {bad:?}");
        }
    }

    #[test]
    fn parses_extra_body() {
        assert!(parse_extra_body("  ").unwrap().is_none());
        assert!(parse_extra_body("{\"top_p\":0.9}").unwrap().is_some());
        assert!(parse_extra_body("[1,2]").is_err());
        assert!(parse_extra_body("not json").is_err());
    }
}
