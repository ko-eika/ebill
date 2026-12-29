//! AI 模型配置（私有 / 共享 / 公开、密钥只写不读）与 AI 助手对话（模拟上游）集成测试。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use eikabill_server::api::create_app;
use eikabill_server::auth::LoginLimiter;
use eikabill_server::db::open_db;
use eikabill_server::snowflake::SnowflakeGen;
use eikabill_server::state::AppState;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

// ---------- HTTP 测试辅助 ----------

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    cookie: Option<&str>,
    csrf: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    if let Some(csrf) = csrf {
        builder = builder.header("X-CSRF-Token", csrf);
    }
    let req = match body {
        Some(value) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&value).unwrap()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

fn parse(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or(Value::Null)
}

fn make_app(dir: &std::path::Path) -> Router {
    let conn = open_db(dir).unwrap();
    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        data_dir: Arc::new(dir.to_path_buf()),
        snowflake: Arc::new(Mutex::new(SnowflakeGen::new(0).unwrap())),
        cookie_secure: false,
        base_path: Arc::new(String::new()),
        login_limiter: Arc::new(LoginLimiter::new()),
    };
    create_app(state)
}

async fn setup_admin(app: &Router) -> (String, String, String) {
    let (status, headers, body) = send(
        app,
        Method::POST,
        "/api/auth/setup",
        Some(json!({ "username": "tester", "displayName": "测试员", "password": "password123" })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let cookie = headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let v = parse(&body);
    (
        cookie,
        v["csrfToken"].as_str().unwrap().to_string(),
        v["user"]["id"].as_str().unwrap().to_string(),
    )
}

async fn create_user(app: &Router, admin_cookie: &str, admin_csrf: &str, username: &str) -> String {
    let (status, _, body) = send(
        app,
        Method::POST,
        "/api/users",
        Some(json!({
            "username": username,
            "displayName": username,
            "password": "password456",
            "role": "user"
        })),
        Some(admin_cookie),
        Some(admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    parse(&body)["user"]["id"].as_str().unwrap().to_string()
}

async fn login(app: &Router, username: &str, password: &str) -> (String, String, String) {
    let (status, headers, body) = send(
        app,
        Method::POST,
        "/api/auth/login",
        Some(json!({ "username": username, "password": password })),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let v = parse(&body);
    (
        cookie,
        v["csrfToken"].as_str().unwrap().to_string(),
        v["user"]["id"].as_str().unwrap().to_string(),
    )
}

fn model_payload(base_url: &str, extra: Value) -> Value {
    let mut base = json!({
        "name": "本地 Qwen",
        "baseUrl": base_url,
        "apiKey": "",
        "model": "qwen/qwen3.5-9b",
        "temperature": 0.2,
        "maxTokens": 1024,
        "reasoning": false,
        "supportsTools": true,
        "supportsVision": true,
        "extraBody": "",
        "enabled": true,
        "visibility": "private",
        "sharedUserIds": []
    });
    if let (Some(obj), Some(patch)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in patch {
            obj.insert(k.clone(), v.clone());
        }
    }
    base
}

// ---------- 模拟上游 ----------

#[derive(Clone)]
struct MockState {
    inner: Arc<Mutex<MockInner>>,
}

struct MockInner {
    requests: Vec<RecordedRequest>,
    queue: VecDeque<(u16, Value)>,
}

#[derive(Debug, Clone)]
struct RecordedRequest {
    body: Value,
    auth: Option<String>,
}

impl MockState {
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MockInner {
                requests: Vec::new(),
                queue: VecDeque::new(),
            })),
        }
    }

    fn push_reply(&self, status: u16, body: Value) {
        self.inner.lock().unwrap().queue.push_back((status, body));
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.inner.lock().unwrap().requests.clone()
    }
}

async fn mock_chat(State(state): State<MockState>, headers: HeaderMap, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let reply = {
        let mut inner = state.inner.lock().unwrap();
        inner.requests.push(RecordedRequest { body: parsed, auth });
        inner.queue.pop_front()
    };
    match reply {
        Some((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(body),
        )
            .into_response(),
        None => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": { "message": "mock 未准备回复" } })),
        )
            .into_response(),
    }
}

async fn start_mock() -> (String, MockState) {
    let state = MockState::new();
    let app = Router::new()
        .route("/v1/chat/completions", post(mock_chat))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/v1"), state)
}

fn text_reply(content: &str) -> Value {
    json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18 }
    })
}

fn tool_reply(calls: Vec<(&str, &str, Value)>) -> Value {
    let tool_calls: Vec<Value> = calls
        .into_iter()
        .enumerate()
        .map(|(i, (id, name, args))| {
            json!({
                "id": id,
                "type": "function",
                "function": { "name": name, "arguments": args.to_string() }
            })
            .tap_index(i)
        })
        .collect();
    json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": "", "tool_calls": tool_calls }, "finish_reason": "tool_calls" }],
        "usage": { "prompt_tokens": 20, "completion_tokens": 9, "total_tokens": 29 }
    })
}

trait TapIndex {
    fn tap_index(self, index: usize) -> Self;
}

impl TapIndex for Value {
    fn tap_index(mut self, index: usize) -> Self {
        if let Some(obj) = self.as_object_mut() {
            obj.insert("index".to_string(), json!(index));
        }
        self
    }
}

// ---------- 用例：模型配置可见性、共享与密钥只写不读 ----------

#[tokio::test]
async fn ai_models_sharing_visibility_and_key_write_only() {
    let dir = tempfile::tempdir().unwrap();
    let app = make_app(dir.path());
    let (admin_cookie, admin_csrf, _admin_id) = setup_admin(&app).await;
    let bob_id = create_user(&app, &admin_cookie, &admin_csrf, "bob").await;
    let (bob_cookie, bob_csrf, _) = login(&app, "bob", "password456").await;

    // 未登录
    let (status, _, body) = send(&app, Method::GET, "/api/ai/models", None, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(parse(&body)["error"]["code"], "UNAUTHENTICATED");

    // 管理员创建私有模型；密钥不回显
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            "http://127.0.0.1:1234/v1/",
            json!({ "apiKey": "secret-A-key", "name": "管理员模型" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let text = String::from_utf8_lossy(&body).to_string();
    assert!(!text.contains("secret-A-key"), "响应不得回显密钥");
    assert!(!text.contains("apiKey\""), "响应不应包含 apiKey 字段");
    let v = parse(&body);
    let model_id = v["model"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["model"]["baseUrl"], "http://127.0.0.1:1234/v1");
    assert_eq!(v["model"]["hasApiKey"], true);
    assert_eq!(v["model"]["isOwner"], true);
    assert_eq!(v["model"]["visibility"], "private");

    // 私有模型：其他用户完全不可见、不可改、不可删、不可测试
    let (status, _, body) = send(
        &app,
        Method::GET,
        "/api/ai/models",
        None,
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&body)["models"].as_array().unwrap().len(), 0);
    for (method, uri, body_opt) in [
        (
            Method::PATCH,
            format!("/api/ai/models/{model_id}"),
            Some(model_payload("http://127.0.0.1:1234/v1", json!({}))),
        ),
        (Method::DELETE, format!("/api/ai/models/{model_id}"), None),
        (
            Method::POST,
            "/api/ai/models/test".to_string(),
            Some(
                json!({ "id": model_id, "baseUrl": "http://127.0.0.1:1234/v1", "model": "qwen/qwen3.5-9b" }),
            ),
        ),
    ] {
        let (status, _, _) = send(
            &app,
            method,
            &uri,
            body_opt,
            Some(&bob_cookie),
            Some(&bob_csrf),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "非所有者访问 {uri} 应 404");
    }

    // 共享给 bob（不重传密钥 → 保留原密钥）
    let (status, _, body) = send(
        &app,
        Method::PATCH,
        &format!("/api/ai/models/{model_id}"),
        Some(model_payload(
            "http://127.0.0.1:1234/v1",
            json!({ "name": "管理员模型", "visibility": "shared", "sharedUserIds": [bob_id] }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let text = String::from_utf8_lossy(&body).to_string();
    assert!(!text.contains("secret-A-key"));
    let v = parse(&body);
    assert_eq!(v["model"]["hasApiKey"], true, "未填写 apiKey 应保留原密钥");
    assert_eq!(v["model"]["visibility"], "shared");
    assert_eq!(v["model"]["sharedUserIds"], json!([bob_id]));

    let (status, _, body) = send(
        &app,
        Method::GET,
        "/api/ai/models",
        None,
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let v = parse(&body);
    assert_eq!(v["models"].as_array().unwrap().len(), 1);
    assert_eq!(v["models"][0]["id"], model_id.as_str());
    assert_eq!(v["models"][0]["isOwner"], false);
    assert_eq!(v["models"][0]["hasApiKey"], true);
    assert!(
        v["models"][0]["baseUrl"].is_null(),
        "共享用户不应看到接口地址"
    );
    assert!(v["models"][0]["extraBody"].is_null());
    assert_eq!(v["models"][0]["sharedUserIds"], json!([]));

    // bob 设为默认模型
    let (status, _, body) = send(
        &app,
        Method::PUT,
        "/api/ai/prefs",
        Some(json!({ "defaultModelId": model_id })),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&body)["defaultModelId"], model_id.as_str());
    let (_, _, body) = send(
        &app,
        Method::GET,
        "/api/ai/prefs",
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert!(parse(&body)["defaultModelId"].is_null());

    // 视为公开后所有人都能看到
    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ai/models/{model_id}"),
        Some(model_payload(
            "http://127.0.0.1:1234/v1",
            json!({ "name": "管理员模型", "visibility": "public" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // bob 创建自己的公开模型；管理员能看到但不可修改
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            "http://127.0.0.1:1234/v1",
            json!({ "apiKey": "secret-B-key", "name": "Bob 的公开模型", "visibility": "public" }),
        )),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let bob_model_id = parse(&body)["model"]["id"].as_str().unwrap().to_string();
    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ai/models/{bob_model_id}"),
        Some(model_payload("http://127.0.0.1:1234/v1", json!({}))),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "管理员也不自动管理他人模型");

    // 管理员删除自己的模型 → bob 的默认模型失效为 null
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/ai/models/{model_id}"),
        None,
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, body) = send(
        &app,
        Method::GET,
        "/api/ai/prefs",
        None,
        Some(&bob_cookie),
        None,
    )
    .await;
    assert!(parse(&body)["defaultModelId"].is_null());

    // 校验与 CSRF
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload("ftp://bad", json!({}))),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(parse(&body)["error"]["code"], "INVALID_INPUT");
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            "http://127.0.0.1:1234/v1",
            json!({ "extraBody": "[1,2]" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload("http://127.0.0.1:1234/v1", json!({}))),
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(parse(&body)["error"]["code"], "CSRF_INVALID");
}

// ---------- 用例：连通性测试探针 ----------

#[tokio::test]
async fn ai_model_probe_uses_tools_and_stores_result() {
    let dir = tempfile::tempdir().unwrap();
    let app = make_app(dir.path());
    let (admin_cookie, admin_csrf, _) = setup_admin(&app).await;
    let (base_url, mock) = start_mock().await;

    // 草稿配置直接测试（不落库）
    mock.push_reply(200, text_reply("正常"));
    mock.push_reply(
        200,
        tool_reply(vec![("call-ping", "ping", json!({ "text": "ok" }))]),
    );
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models/test",
        Some(json!({
            "baseUrl": base_url,
            "apiKey": "draft-secret",
            "model": "qwen/qwen3.5-9b",
            "reasoning": false,
            "supportsTools": true
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let text = String::from_utf8_lossy(&body).to_string();
    assert!(!text.contains("draft-secret"));
    let v = parse(&body);
    assert_eq!(v["ok"], true);
    let checks = v["checks"].as_array().unwrap();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0]["key"], "chat");
    assert_eq!(checks[0]["ok"], true);
    assert_eq!(checks[1]["key"], "tools");
    assert_eq!(checks[1]["ok"], true);
    let requests = mock.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].auth.as_deref(), Some("Bearer draft-secret"));
    assert_eq!(requests[0].body["reasoning_effort"], "none");
    assert!(requests[0].body.get("tools").is_none());
    assert!(requests[1].body.get("tools").is_some());
    assert_eq!(requests[1].body["tool_choice"], "auto");

    // 已保存模型：空 apiKey 复用已存密钥，并回写最近测试结果
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            &base_url,
            json!({ "apiKey": "saved-secret", "name": "已保存模型" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let model_id = parse(&body)["model"]["id"].as_str().unwrap().to_string();
    let before = mock.requests().len();
    mock.push_reply(200, text_reply("正常"));
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models/test",
        Some(json!({
            "id": model_id,
            "baseUrl": base_url,
            "apiKey": "",
            "model": "qwen/qwen3.5-9b",
            "supportsTools": false
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let v = parse(&body);
    assert_eq!(v["ok"], true);
    assert_eq!(
        v["checks"].as_array().unwrap().len(),
        1,
        "关闭工具能力时只测对话"
    );
    let requests = mock.requests();
    assert_eq!(requests.len(), before + 1);
    assert_eq!(
        requests.last().unwrap().auth.as_deref(),
        Some("Bearer saved-secret")
    );
    let (_, _, body) = send(
        &app,
        Method::GET,
        "/api/ai/models",
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    let v = parse(&body);
    let model = v["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == model_id.as_str())
        .unwrap();
    assert_eq!(model["lastTestOk"], true);
    assert!(model["lastTestMessage"]
        .as_str()
        .unwrap()
        .contains("连接成功"));
    assert!(model["lastTestAt"].is_string());

    // 上游失败：返回 ok=false 的结构化结果，不回显密钥
    mock.push_reply(401, json!({ "error": { "message": "invalid api key" } }));
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models/test",
        Some(json!({
            "baseUrl": base_url,
            "apiKey": "bad-secret-value",
            "model": "qwen/qwen3.5-9b",
            "supportsTools": false
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8_lossy(&body).to_string();
    assert!(!text.contains("bad-secret-value"));
    let v = parse(&body);
    assert_eq!(v["ok"], false);
    assert_eq!(v["checks"][0]["ok"], false);
    assert!(v["checks"][0]["message"]
        .as_str()
        .unwrap()
        .contains("HTTP 401"));
}

// ---------- 用例：对话工具循环、草稿卡片与权限 ----------

#[tokio::test]
async fn ai_chat_runs_tool_loop_and_returns_draft_card() {
    let dir = tempfile::tempdir().unwrap();
    let app = make_app(dir.path());
    let (admin_cookie, admin_csrf, _) = setup_admin(&app).await;
    let (base_url, mock) = start_mock().await;

    // 创建账本（默认 4 个分类）并添加本地成员「小李」
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json!({ "name": "家庭账本", "description": "", "color": "#2563eb" })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v = parse(&body);
    let ledger_id = v["ledger"]["id"].as_str().unwrap().to_string();
    let owner_member_id = v["ledger"]["members"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/members"),
        Some(json!({ "name": "小李", "permission": "write" })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 创建模型（指向 mock 上游）
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            &base_url,
            json!({ "apiKey": "chat-secret", "name": "助手模型" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let model_id = parse(&body)["model"]["id"].as_str().unwrap().to_string();

    // 上游第 1 轮返回 suggest_bill_draft 工具调用，第 2 轮给出最终回复
    mock.push_reply(
        200,
        tool_reply(vec![(
            "call-draft",
            "suggest_bill_draft",
            json!({
                "title": "午餐",
                "amount": 42,
                "date": "2026-12-29",
                "category": "餐饮",
                "payer": "我",
                "bearers": ["我", "小李"],
                "note": "AA"
            }),
        )]),
    );
    mock.push_reply(
        200,
        text_reply("已生成「午餐」的账目草稿，请核对后点击确认保存。"),
    );

    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "今天中午和小李吃饭花了42，我付的，AA，记一下" }]
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let text = String::from_utf8_lossy(&body).to_string();
    assert!(!text.contains("chat-secret"));
    let v = parse(&body);
    assert!(v["reply"].as_str().unwrap().contains("草稿"));
    assert_eq!(v["model"], "qwen/qwen3.5-9b");
    assert_eq!(v["usage"]["totalTokens"], 47);
    let cards = v["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 1);
    let card = &cards[0];
    assert_eq!(card["type"], "bill_draft");
    assert_eq!(card["ledgerId"], ledger_id.as_str());
    assert_eq!(card["title"], "午餐");
    assert_eq!(card["amount"], 42.0);
    assert_eq!(card["date"], "2026-12-29");
    assert_eq!(card["categoryName"], "餐饮");
    assert!(card["categoryId"].is_string());
    assert_eq!(card["payerId"], owner_member_id.as_str());
    assert_eq!(card["payerName"], "测试员");
    let bearers = card["bearers"].as_array().unwrap();
    assert_eq!(bearers.len(), 2);
    assert_eq!(bearers[0]["name"], "测试员");
    assert_eq!(bearers[1]["name"], "小李");
    assert_eq!(bearers[0]["amount"], 21.0);
    assert_eq!(bearers[1]["amount"], 21.0);
    assert_eq!(card["note"], "AA");

    // 上游请求：第 1 轮带工具与账本上下文；第 2 轮带工具结果
    let requests = mock.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].auth.as_deref(), Some("Bearer chat-secret"));
    assert_eq!(requests[0].body["model"], "qwen/qwen3.5-9b");
    assert_eq!(requests[0].body["reasoning_effort"], "none");
    assert_eq!(requests[0].body["tools"].as_array().unwrap().len(), 6);
    let system = requests[0].body["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("家庭账本"), "系统提示应包含账本名");
    assert!(system.contains("小李"));
    assert!(system.contains("餐饮"));
    let second = &requests[1].body["messages"];
    let tool_msg = second
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .expect("第二轮回传工具结果");
    assert_eq!(tool_msg["tool_call_id"], "call-draft");
    assert!(tool_msg["content"].as_str().unwrap().contains("草稿"));

    // 多轮追问可继续读取只读工具（模拟返回概览数值，校验后转述）
    mock.push_reply(
        200,
        tool_reply(vec![(
            "call-overview",
            "get_ledger_overview",
            json!({ "from": "2026-12-01", "to": "2026-12-31" }),
        )]),
    );
    mock.push_reply(200, text_reply("本月共 1 笔，支出 42 元。"));
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": ledger_id,
            "messages": [
                { "role": "user", "content": "今天中午和小李吃饭花了42，我付的，AA，记一下" },
                { "role": "assistant", "content": "已生成「午餐」的账目草稿，请核对后点击确认保存。" },
                { "role": "user", "content": "这个月一共花了多少？" }
            ]
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let v = parse(&body);
    assert_eq!(v["cards"].as_array().unwrap().len(), 0);
    let requests = mock.requests();
    let tool_reply_msg = requests.last().unwrap().body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap();
    let overview: Value =
        serde_json::from_str(tool_reply_msg["content"].as_str().unwrap()).unwrap();
    assert_eq!(overview["billCount"], 0, "尚未确认草稿，账本里还没有账目");
    assert_eq!(overview["totalSpent"], 0.0);
    assert_eq!(overview["ledgerName"], "家庭账本");
}

#[tokio::test]
async fn ai_chat_vision_permissions_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let app = make_app(dir.path());
    let (admin_cookie, admin_csrf, _) = setup_admin(&app).await;
    let bob_id = create_user(&app, &admin_cookie, &admin_csrf, "bob").await;
    let (bob_cookie, bob_csrf, _) = login(&app, "bob", "password456").await;
    let (base_url, mock) = start_mock().await;

    // 管理员账本：bob 只读成员
    let (_, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json!({ "name": "管理员账本", "description": "", "color": "#2563eb" })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    let ledger_id = parse(&body)["ledger"]["id"].as_str().unwrap().to_string();
    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/members"),
        Some(json!({ "name": "bob", "userId": bob_id, "permission": "read" })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 模型 A：支持视觉 + 工具，私有
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            &base_url,
            json!({ "apiKey": "k1", "name": "视觉模型" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let model_id = parse(&body)["model"]["id"].as_str().unwrap().to_string();

    // 未授权用户使用他人私有模型 → 404
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "花了多少" }]
        })),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(parse(&body)["error"]["code"], "AI_MODEL_NOT_FOUND");

    // 公开后 bob 可用模型；访问未加入的账本 → 404，不泄露账本是否存在
    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ai/models/{model_id}"),
        Some(model_payload(
            &base_url,
            json!({ "name": "视觉模型", "visibility": "public" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json!({ "name": "未共享账本", "description": "", "color": "#dc2626" })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    let hidden_ledger_id = parse(&body)["ledger"]["id"].as_str().unwrap().to_string();
    let before = mock.requests().len();
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": hidden_ledger_id,
            "messages": [{ "role": "user", "content": "花了多少" }]
        })),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(parse(&body)["error"]["code"], "LEDGER_NOT_FOUND");
    assert_eq!(mock.requests().len(), before, "无权限账本不得调用上游");

    // 图片输入：发给上游的消息为图文数组
    let data_url = "data:image/png;base64,iVBORw0KGgo=";
    mock.push_reply(200, text_reply("已识别小票。"));
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "帮我看这张小票" }],
            "image": { "dataUrl": data_url, "name": "receipt.png" }
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let req = mock.requests().pop().unwrap();
    let last_message = req.body["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last_message["role"], "user");
    let parts = last_message["content"].as_array().unwrap();
    assert_eq!(parts[0]["type"], "text");
    assert_eq!(parts[1]["type"], "image_url");
    assert_eq!(parts[1]["image_url"]["url"], data_url);

    // 不支持视觉的模型收到图片 → 400，不调用上游
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/models",
        Some(model_payload(
            &base_url,
            json!({ "name": "纯文本模型", "supportsVision": false }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let text_model_id = parse(&body)["model"]["id"].as_str().unwrap().to_string();
    let before = mock.requests().len();
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": text_model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "看小票" }],
            "image": { "dataUrl": data_url }
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(parse(&body)["error"]["code"], "AI_VISION_UNSUPPORTED");
    assert_eq!(mock.requests().len(), before);

    // 只读成员请求草稿：工具返回权限错误，不产生卡片
    mock.push_reply(
        200,
        tool_reply(vec![(
            "call-readonly",
            "suggest_bill_draft",
            json!({ "title": "午餐", "amount": 20 }),
        )]),
    );
    mock.push_reply(200, text_reply("当前是只读权限，无法记账。"));
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "帮我记一笔 20 元午餐" }]
        })),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let v = parse(&body);
    assert_eq!(v["cards"].as_array().unwrap().len(), 0);
    let last = mock.requests().pop().unwrap();
    let tool_msg = last.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap();
    let tool_value: Value = serde_json::from_str(tool_msg["content"].as_str().unwrap()).unwrap();
    assert_eq!(tool_value["ok"], false);
    assert!(tool_value["error"].as_str().unwrap().contains("只读权限"));

    // 停用模型 → 400 AI_MODEL_DISABLED
    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ai/models/{model_id}"),
        Some(model_payload(
            &base_url,
            json!({ "name": "视觉模型", "visibility": "public", "enabled": false }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "在吗" }]
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(parse(&body)["error"]["code"], "AI_MODEL_DISABLED");

    // 上游报错 → 502 AI_UPSTREAM_ERROR，不回显密钥
    mock.push_reply(500, json!({ "error": { "message": "boom" } }));
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ai/chat",
        Some(json!({
            "modelId": text_model_id,
            "ledgerId": ledger_id,
            "messages": [{ "role": "user", "content": "在吗" }]
        })),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(parse(&body)["error"]["code"], "AI_UPSTREAM_ERROR");
    assert!(text.contains("模型服务调用失败"));
    assert!(!text.contains("k1"));
}
