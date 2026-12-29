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

    // 管理员可下载；附件响应允许站内同源嵌入预览（PDF iframe），禁止第三方页面嵌入
    let (status, headers, _) = send(
        &app,
        Method::GET,
        &upload_url,
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get("x-frame-options").unwrap(),
        "SAMEORIGIN",
        "附件响应应允许同源 iframe 预览"
    );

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

#[tokio::test]
async fn export_skips_missing_attachment_refs_and_imports() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));
    let (cookie, csrf) = setup_admin(&app, "").await;

    // 创建账本与第二个成员
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json_bytes(&json!({
            "name": "导出测试账本",
            "description": "",
            "color": "#2563eb"
        }))),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let ledger_id = v["ledger"]["id"].as_str().unwrap().to_string();
    let owner_member_id = v["ledger"]["members"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/members"),
        Some(json_bytes(&json!({ "name": "乙", "permission": "write" }))),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let other_member_id = v["ledger"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "乙")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 上传附件并创建引用它的转账记录
    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        Some(json_bytes(&json!({
            "name": "missing.txt",
            "type": "text/plain",
            "data": "aGVsbG8=",
            "folderId": null
        }))),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let upload_id = v["attachment"]["id"].as_str().unwrap().to_string();

    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/settlements"),
        Some(json_bytes(&json!({
            "fromMemberId": owner_member_id,
            "toMemberId": other_member_id,
            "amount": 10,
            "date": "2026-12-29",
            "note": "missing ref",
            "attachments": [{ "id": upload_id }]
        }))),
        Some(&cookie),
        Some(&csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 删除磁盘文件，模拟本地附件缺失
    std::fs::remove_file(dir.path().join("uploads").join(&upload_id)).unwrap();

    // 导出应成功并过滤掉缺失附件的引用
    let req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/ledgers/{ledger_id}/export"))
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let ebill = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    assert!(ebill.starts_with(b"PK"));

    let import_req = |uri: String, body: Vec<u8>| {
        Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(header::COOKIE, &cookie)
            .header("X-CSRF-Token", &csrf)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(body))
            .unwrap()
    };

    // 导入差异计划应成功且不再引用缺失附件
    let res = app
        .clone()
        .oneshot(import_req(
            format!("/api/ledgers/import/plan?mode=new&bindMemberId={owner_member_id}"),
            ebill.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    let plan: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(plan["plan"]["totals"]["after"]["settlements"], 1);
    assert_eq!(plan["plan"]["totals"]["after"]["attachments"], 0);

    // 实际导入新账本应成功，转账记录不再包含缺失附件
    let res = app
        .clone()
        .oneshot(import_req(
            format!("/api/ledgers/import?mode=new&bindMemberId={owner_member_id}"),
            ebill,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    let imported: Value = serde_json::from_slice(&body).unwrap();
    let settlements = imported["ledger"]["settlements"].as_array().unwrap();
    assert_eq!(settlements.len(), 1);
    assert_eq!(settlements[0]["attachments"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn system_admin_has_no_implicit_ledger_access() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));
    let (admin_cookie, admin_csrf) = setup_admin(&app, "").await;
    let (_, _, me_body) = send(
        &app,
        Method::GET,
        "/api/auth/me",
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    let me: Value = serde_json::from_slice(&me_body).unwrap();
    let admin_id = me["user"]["id"].as_str().unwrap().to_string();

    // 管理员创建普通用户 bob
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

    // Bob 登录并创建自己的账本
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

    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json_bytes(
            &json!({ "name": "Bob 的私密账本", "description": "", "color": "#2563eb" }),
        )),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let ledger_id = v["ledger"]["id"].as_str().unwrap().to_string();

    // Bob 上传一个附件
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
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let upload_url = v["attachment"]["url"].as_str().unwrap().to_string();

    // 全局管理员不是成员：列表不可见，接口访问/修改/删除/导出/附件全部不可访问
    let (status, _, body) = send(
        &app,
        Method::GET,
        "/api/ledgers",
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        !v["ledgers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == ledger_id.as_str()),
        "管理员不应看到非成员账本"
    );

    let (status, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/ledgers/{ledger_id}/export"),
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ledgers/{ledger_id}"),
        Some(json_bytes(
            &json!({ "name": "被管理员篡改", "description": "", "color": "#2563eb" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/ledgers/{ledger_id}"),
        None,
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = send(
        &app,
        Method::GET,
        &upload_url,
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 所有者把管理员绑定为只读成员后：管理员可按只读权限查看，但仍不能修改/管理
    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/members"),
        Some(json_bytes(&json!({
            "name": "管理员",
            "userId": admin_id,
            "permission": "read"
        }))),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _, body) = send(
        &app,
        Method::GET,
        "/api/ledgers",
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        v["ledgers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["id"] == ledger_id.as_str()),
        "成为成员后管理员应可见账本"
    );

    let (status, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        None,
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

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

    // 只读成员不能管理附件库
    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        Some(json_bytes(&json!({
            "name": "admin-read.txt",
            "type": "text/plain",
            "data": "aGVsbG8=",
            "folderId": null
        }))),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ledgers/{ledger_id}"),
        Some(json_bytes(
            &json!({ "name": "只读成员不能改", "description": "", "color": "#2563eb" }),
        )),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/members"),
        Some(json_bytes(&json!({ "name": "新成员" }))),
        Some(&admin_cookie),
        Some(&admin_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 账本所有者仍拥有最高权限（删除账本）
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/ledgers/{ledger_id}"),
        None,
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn attachment_library_requires_manager_permission() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));
    let (admin_cookie, admin_csrf) = setup_admin(&app, "").await;

    // 管理员创建 bob / carol 两个普通用户
    for (username, display_name, password) in [
        ("bob", "Bob", "password456"),
        ("carol", "Carol", "password789"),
    ] {
        let (status, _, _) = send(
            &app,
            Method::POST,
            "/api/users",
            Some(json_bytes(&json!({
                "username": username,
                "displayName": display_name,
                "password": password,
                "role": "user"
            }))),
            Some(&admin_cookie),
            Some(&admin_csrf),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    async fn login(app: &axum::Router, username: &str, password: &str) -> (String, String, String) {
        let (status, headers, body) = send(
            app,
            Method::POST,
            "/api/auth/login",
            Some(json_bytes(
                &json!({ "username": username, "password": password }),
            )),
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
        let v: Value = serde_json::from_slice(&body).unwrap();
        (
            cookie,
            v["csrfToken"].as_str().unwrap().to_string(),
            v["user"]["id"].as_str().unwrap().to_string(),
        )
    }

    let (bob_cookie, bob_csrf, _) = login(&app, "bob", "password456").await;
    let (carol_cookie, carol_csrf, carol_id) = login(&app, "carol", "password789").await;

    // Bob 创建账本，并把 Carol 加入为「读写」成员
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json_bytes(
            &json!({ "name": "附件权限账本", "description": "", "color": "#2563eb" }),
        )),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let ledger_id = v["ledger"]["id"].as_str().unwrap().to_string();
    let owner_member_id = v["ledger"]["members"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let category_id = v["ledger"]["categories"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/members"),
        Some(json_bytes(&json!({
            "name": "Carol",
            "userId": carol_id,
            "permission": "write"
        }))),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 读写成员可浏览附件库、可上传附件，但不能建文件夹
    let (status, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        None,
        Some(&carol_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        Some(json_bytes(&json!({
            "name": "carol.txt",
            "type": "text/plain",
            "data": "aGVsbG8=",
            "folderId": null
        }))),
        Some(&carol_cookie),
        Some(&carol_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let carol_attachment_id = v["attachment"]["id"].as_str().unwrap().to_string();
    assert!(!carol_attachment_id.is_empty());

    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/attachment-folders"),
        Some(json_bytes(&json!({ "name": "文件夹" }))),
        Some(&carol_cookie),
        Some(&carol_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 所有者上传附件，读写成员可读取但不能改名/删除
    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/attachments"),
        Some(json_bytes(&json!({
            "name": "receipt.txt",
            "type": "text/plain",
            "data": "aGVsbG8h",
            "folderId": null
        }))),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let attachment_id = v["attachment"]["id"].as_str().unwrap().to_string();
    let upload_url = v["attachment"]["url"].as_str().unwrap().to_string();

    let (status, _, _) = send(
        &app,
        Method::GET,
        &upload_url,
        None,
        Some(&carol_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ledgers/{ledger_id}/attachments/{attachment_id}"),
        Some(json_bytes(&json!({ "name": "renamed.txt" }))),
        Some(&carol_cookie),
        Some(&carol_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/ledgers/{ledger_id}/attachments/{attachment_id}"),
        None,
        Some(&carol_cookie),
        Some(&carol_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 读写成员可以把账本已有附件关联到账目
    let bill = |attachments: Vec<Value>| {
        json_bytes(&json!({
            "title": "Carol 的账目",
            "amount": 10,
            "date": "2026-12-29",
            "paymentDetails": [{
                "categoryId": category_id,
                "memberId": owner_member_id,
                "amount": 10,
                "paidAt": "2026-12-29 12:00"
            }],
            "bearerDetails": [{ "memberId": owner_member_id, "amount": 10 }],
            "note": "",
            "attachments": attachments
        }))
    };
    let (status, _, body) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/bills"),
        Some(bill(vec![json!({ "id": attachment_id })])),
        Some(&carol_cookie),
        Some(&carol_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        v["ledger"]["bills"][0]["attachments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 读写成员不能借账目引用其他用户未入本账本库的 upload
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/uploads",
        Some(json_bytes(&json!({
            "name": "outside.txt",
            "type": "text/plain",
            "data": "aGVsbG8="
        }))),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let outside_id = v["attachment"]["id"].as_str().unwrap().to_string();
    let (status, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/ledgers/{ledger_id}/bills"),
        Some(bill(vec![json!({ "id": outside_id })])),
        Some(&carol_cookie),
        Some(&carol_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 所有者可管理附件（改名）
    let (status, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/ledgers/{ledger_id}/attachments/{attachment_id}"),
        Some(json_bytes(&json!({ "name": "renamed-by-owner.txt" }))),
        Some(&bob_cookie),
        Some(&bob_csrf),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// 由 Node 版 crypto.scrypt 生成的兼容性夹具（密码 parity-pass-123）。
const LEGACY_SCRYPT_HASH: &str = "scrypt$8jOTL805AU6Jn3nc_Yfl-Q$CNlXMvZeroH8fttk3KOT51LtIXV65fJYYuo030L4T8ocs9kzCf32jFAYN5b5yrgJeUGKc10OKlbbfQKVj1bb1A";

fn stored_hash(dir: &std::path::Path, user_id: &str) -> String {
    let conn = open_db(dir).unwrap();
    conn.query_row(
        "SELECT password_hash FROM users WHERE id = ?1",
        [user_id],
        |r| r.get(0),
    )
    .unwrap()
}

#[tokio::test]
async fn login_upgrades_legacy_scrypt_hash() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = open_db(dir.path()).unwrap();
        conn.execute(
            "INSERT INTO users (id, username, display_name, password_hash, role, is_active, created_at)
             VALUES ('u-legacy', 'legacy', 'Legacy', ?1, 'user', 1, 1)",
            [LEGACY_SCRYPT_HASH],
        )
        .unwrap();
    }
    let app = create_app(make_state(dir.path(), ""));

    // 失败登录不升级哈希
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json_bytes(
            &json!({ "username": "legacy", "password": "wrong-pass" }),
        )),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        stored_hash(dir.path(), "u-legacy"),
        LEGACY_SCRYPT_HASH,
        "失败登录不应升级哈希"
    );

    // 成功登录后升级为 argon2id
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json_bytes(
            &json!({ "username": "legacy", "password": "parity-pass-123" }),
        )),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let upgraded = stored_hash(dir.path(), "u-legacy");
    assert!(upgraded.starts_with("$argon2id$"), "{upgraded}");
    assert_ne!(upgraded, LEGACY_SCRYPT_HASH);

    // 升级后仍可用新哈希登录，且不再重复升级
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        Some(json_bytes(
            &json!({ "username": "legacy", "password": "parity-pass-123" }),
        )),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stored_hash(dir.path(), "u-legacy"), upgraded);
}
