use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use eikabill_server::app::create_app;
use eikabill_server::auth::LoginLimiter;
use eikabill_server::db::open_db;
use eikabill_server::snowflake::SnowflakeGen;
use eikabill_server::state::AppState;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn send(
    app: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Vec<u8>>,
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
        Some(bytes) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, headers, bytes)
}

fn json_bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn make_state(dir: &std::path::Path, base_path: &str) -> AppState {
    let conn = open_db(dir).unwrap();
    AppState {
        db: Arc::new(Mutex::new(conn)),
        data_dir: Arc::new(dir.to_path_buf()),
        snowflake: Arc::new(Mutex::new(SnowflakeGen::new(0).unwrap())),
        cookie_secure: false,
        base_path: Arc::new(base_path.to_string()),
        login_limiter: Arc::new(LoginLimiter::new()),
    }
}

/// 初始化管理员并返回 (cookie, csrfToken)。
async fn setup_admin(app: &axum::Router, prefix: &str) -> (String, String) {
    let (status, headers, body) = send(
        app,
        Method::POST,
        &format!("{prefix}/api/auth/setup"),
        Some(json_bytes(&json!({
            "username": "tester",
            "displayName": "测试员",
            "password": "password123"
        }))),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set_cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    let cookie = set_cookie.split(';').next().unwrap().to_string();
    let v: Value = serde_json::from_slice(&body).unwrap();
    let csrf = v["csrfToken"]
        .as_str()
        .expect("登录响应应返回 csrfToken")
        .to_string();
    assert!(!csrf.is_empty());
    (cookie, csrf)
}

#[tokio::test]
async fn api_smoke_flow() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));

    // 未登录访问受保护接口 -> 401 JSON
    let (status, _, body) = send(&app, Method::GET, "/api/ledgers", None, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "UNAUTHENTICATED");

    // 初始化管理员
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/auth/setup",
        Some(json_bytes(&json!({
            "username": "tester",
            "displayName": "测试员",
            "password": "password123"
        }))),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set_cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    let cookie = set_cookie.split(';').next().unwrap().to_string();
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["user"]["username"], "tester");
    assert_eq!(v["user"]["role"], "admin");
    let csrf = v["csrfToken"].as_str().unwrap().to_string();

    // 健康检查
    let (status, _, body) = send(&app, Method::GET, "/api/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["status"], "ok");

    // 创建账本
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json_bytes(&json!({
            "name": "测试账本",
            "description": "",
            "color": "#2563eb"
        }))),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let ledger = &v["ledger"];
    let ledger_id = ledger["id"].as_str().unwrap().to_string();
    let owner_member = ledger["members"][0]["id"].as_str().unwrap().to_string();
    let category_id = ledger["categories"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(ledger["categories"].as_array().unwrap().len(), 4);

    // 新增账目
    let bill = json!({
        "title": "测试账目",
        "amount": 12.34,
        "date": "2026-12-28",
        "paymentDetails": [{ "categoryId": category_id, "memberId": owner_member, "amount": 12.34, "paidAt": "2026-12-28 10:00" }],
        "bearerDetails": [{ "memberId": owner_member, "amount": 12.34 }],
        "note": "备注",
        "attachments": []
    });
    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/bills"),
        Some(json_bytes(&bill)),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["ledger"]["bills"].as_array().unwrap().len(), 1);
    assert_eq!(v["ledger"]["bills"][0]["amount"], 12.34);

    // 导出 .ebill（二进制）
    let req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/ledgers/{ledger_id}/export"))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let headers = res.headers().clone();
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/octet-stream"
    );
    assert!(headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains(".ebill"));
    let ebill = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    assert!(ebill.starts_with(b"PK"));

    // 覆盖模式导入同一份文件（无变更，保持 1 笔账目）
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/api/ledgers/import?mode=replace&targetLedgerId={ledger_id}&bindMemberId={owner_member}"
        ))
        .header(header::COOKIE, &cookie)
        .header("X-CSRF-Token", &csrf)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(ebill))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["ledger"]["id"], ledger_id.as_str());
    assert_eq!(v["ledger"]["bills"].as_array().unwrap().len(), 1);

    // 无效登录
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json_bytes(
            &json!({ "username": "tester", "password": "wrong" }),
        )),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "INVALID_CREDENTIALS");
}

#[tokio::test]
async fn csrf_required_for_mutations() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));
    let (cookie, csrf) = setup_admin(&app, "").await;

    // 缺少 X-CSRF-Token -> 403 CSRF_INVALID
    let body = json_bytes(&json!({ "name": "账本", "description": "", "color": "#2563eb" }));
    let (status, _, resp) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(body.clone()),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let v: Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["error"]["code"], "CSRF_INVALID");

    // 错误的 X-CSRF-Token -> 403
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(body.clone()),
        Some(&cookie),
        Some("wrong-token"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 正确的 X-CSRF-Token -> 201
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(body),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // GET 请求不需要 CSRF
    let (status, _, body) =
        send(&app, Method::GET, "/api/auth/me", None, Some(&cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        v["csrfToken"],
        csrf.as_str(),
        "/auth/me 应返回与会话一致的 csrfToken"
    );
}

#[tokio::test]
async fn upload_download_requires_ledger_access() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));
    let (admin_cookie, admin_csrf) = setup_admin(&app, "").await;

    // 管理员创建第二个用户
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/users",
        Some(json_bytes(&json!({
            "username": "bob",
            "displayName": "Bob",
            "password": "password456",
            "role": "user"
        }))),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Bob 登录
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json_bytes(
            &json!({ "username": "bob", "password": "password456" }),
        )),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let bob_cookie = headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let v: Value = serde_json::from_slice(&body).unwrap();
    let bob_csrf = v["csrfToken"].as_str().unwrap().to_string();

    // 管理员创建账本并上传附件（仅管理员是该账本成员）
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json_bytes(
            &json!({ "name": "管理员账本", "description": "", "color": "#2563eb" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let ledger_id = v["ledger"]["id"].as_str().unwrap().to_string();

    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        Some(json_bytes(&json!({
            "name": "secret.txt",
            "type": "text/plain",
            "data": "aGVsbG8=",
            "folderId": null
        }))),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let upload_url = v["attachment"]["url"].as_str().unwrap().to_string();

    // 管理员可下载
    let (status, _, _) = send(
        &app,
        Method::GET,
        &upload_url,
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 非成员 Bob 下载 -> 404（不泄漏文件是否存在）
    let (status, _, body) = send(
        &app,
        Method::GET,
        &upload_url,
        None,
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "FILE_NOT_FOUND");

    // 未登录 -> 401
    let (status, _, _) = send(&app, Method::GET, &upload_url, None, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Bob 自己通过旧版上传接口上传的文件可下载
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/uploads",
        Some(json_bytes(
            &json!({ "name": "mine.txt", "type": "text/plain", "data": "aGVsbG8=" }),
        )),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let own_url = v["attachment"]["url"].as_str().unwrap().to_string();
    let (status, _, _) = send(&app, Method::GET, &own_url, None, Some(&bob_cookie), None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn login_is_rate_limited() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));
    setup_admin(&app, "").await;

    for _ in 0..5 {
        let (status, _, _) = send(
            &app,
            Method::POST,
            "/api/auth/login",
            Some(json_bytes(
                &json!({ "username": "tester", "password": "wrong" }),
            )),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    // 第 6 次即使密码正确也被限速，并返回 Retry-After
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json_bytes(
            &json!({ "username": "tester", "password": "password123" }),
        )),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.get("retry-after").is_some(), "429 应带 Retry-After");
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "TOO_MANY_REQUESTS");
}

#[tokio::test]
async fn security_headers_and_no_permissive_cors() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));

    let (status, headers, _) = send(&app, Method::GET, "/api/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
    assert_eq!(headers.get("referrer-policy").unwrap(), "no-referrer");

    // 跨域预检不再返回 allow-origin（不放开 CORS）
    let req = Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/health")
        .header(header::ORIGIN, "https://evil.example")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert!(res.headers().get("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn base_path_mounts_api_and_patches_index() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), "/ebill"));

    // 根路径保留健康检查（容器 HEALTHCHECK / 直连探活）
    let (status, _, body) = send(&app, Method::GET, "/api/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["service"], "eikabill-server");

    // API 挂在前缀下
    let (status, _, body) = send(&app, Method::GET, "/ebill/api/health", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["status"], "ok");

    // 根路径不再暴露业务 API
    let (status, _, _) = send(&app, Method::GET, "/api/ledgers", None, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // `/` 跳转到前缀入口；SPA 回退页面注入 <base href="/ebill/">
    let (status, headers, _) = send(&app, Method::GET, "/", None, None, None).await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(headers.get(header::LOCATION).unwrap(), "/ebill/");
    let (status, _, body) = send(&app, Method::GET, "/ebill/login", None, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let html = String::from_utf8(body).unwrap();
    assert!(
        html.contains("<base href=\"/ebill/\">"),
        "index 缺少 base 注入"
    );

    // 子路径部署时 Cookie Path 跟随前缀
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/ebill/api/auth/setup",
        Some(json_bytes(&json!({
            "username": "tester",
            "displayName": "测试员",
            "password": "password123"
        }))),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set_cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(
        set_cookie.contains("Path=/ebill;"),
        "cookie 应限定在 /ebill：{set_cookie}"
    );
    let cookie = set_cookie.split(';').next().unwrap().to_string();
    let v: Value = serde_json::from_slice(&body).unwrap();
    let csrf = v["csrfToken"].as_str().unwrap().to_string();

    // 接口返回的附件地址带前缀
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/ebill/api/uploads",
        Some(json_bytes(
            &json!({ "name": "a.txt", "type": "text/plain", "data": "aGVsbG8=" }),
        )),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let url = v["attachment"]["url"].as_str().unwrap();
    assert!(
        url.starts_with("/ebill/api/uploads/"),
        "附件地址应带前缀：{url}"
    );
}
