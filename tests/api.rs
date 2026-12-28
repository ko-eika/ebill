use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use eikabill_server::app::create_app;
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
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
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
    }
}

#[tokio::test]
async fn api_smoke_flow() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), ""));

    // 未登录访问受保护接口 -> 401 JSON
    let (status, _, body) = send(&app, Method::GET, "/api/ledgers", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "UNAUTHENTICATED");

    // 初始化管理员
    let (status, headers, body) = send(
        &app,
        Method::POST,
        "/api/auth/setup",
        Some(json_bytes(&json!({ "username": "tester", "displayName": "测试员", "password": "password123" }))),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set_cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    let cookie = set_cookie.split(';').next().unwrap().to_string();
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["user"]["username"], "tester");
    assert_eq!(v["user"]["role"], "admin");

    // 健康检查
    let (status, _, body) = send(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["status"], "ok");

    // 创建账本
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/api/ledgers",
        Some(json_bytes(&json!({ "name": "测试账本", "description": "", "color": "#2563eb" }))),
        Some(&cookie),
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
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "application/octet-stream");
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
        Some(json_bytes(&json!({ "username": "tester", "password": "wrong" }))),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "INVALID_CREDENTIALS");
}

#[tokio::test]
async fn base_path_mounts_api_and_patches_index() {
    let dir = tempfile::tempdir().unwrap();
    let app = create_app(make_state(dir.path(), "/ebill"));

    // 根路径保留健康检查（容器 HEALTHCHECK / 直连探活）
    let (status, _, body) = send(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["service"], "eikabill-server");

    // API 挂在前缀下
    let (status, _, body) = send(&app, Method::GET, "/ebill/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["status"], "ok");

    // 根路径不再暴露业务 API
    let (status, _, _) = send(&app, Method::GET, "/api/ledgers", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // `/` 跳转到前缀入口；SPA 回退页面注入 <base href="/ebill/">
    let (status, headers, _) = send(&app, Method::GET, "/", None, None).await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(headers.get(header::LOCATION).unwrap(), "/ebill/");
    let (status, _, body) = send(&app, Method::GET, "/ebill/login", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains("<base href=\"/ebill/\">"), "index 缺少 base 注入");

    // 子路径部署时 Cookie Path 跟随前缀
    let (status, headers, _) = send(
        &app,
        Method::POST,
        "/ebill/api/auth/setup",
        Some(json_bytes(&json!({ "username": "tester", "displayName": "测试员", "password": "password123" }))),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set_cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set_cookie.contains("Path=/ebill;"), "cookie 应限定在 /ebill：{set_cookie}");
    let cookie = set_cookie.split(';').next().unwrap().to_string();

    // 接口返回的附件地址带前缀
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/ebill/api/uploads",
        Some(json_bytes(&json!({ "name": "a.txt", "type": "text/plain", "data": "aGVsbG8=" }))),
        Some(&cookie),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let v: Value = serde_json::from_slice(&body).unwrap();
    let url = v["attachment"]["url"].as_str().unwrap();
    assert!(url.starts_with("/ebill/api/uploads/"), "附件地址应带前缀：{url}");
}
