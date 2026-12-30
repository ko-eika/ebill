//! HTTP 层：路由装配、全局中间件与基础响应工具。
//!
//! 处理器（`api::*`）只做：提取参数 → 调用领域模块 → 映射错误 → 返回 JSON；
//! 业务规则、校验与 SQL 在 `crate::{auth, users, ledgers, attachments, ebill, ai}` 中。

pub mod ai;
pub mod attachments;
pub mod auth;
pub mod ebill;
pub mod ledgers;
pub mod static_assets;
pub mod users;

use std::time::Instant;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;
use crate::util::now_iso;

use static_assets::{redirect_to_base, root_not_found, serve_index, serve_spa};

/// 统一 JSON 响应：可选附带 `Set-Cookie`。
pub(crate) fn json_response(status: u16, body: &Value, set_cookie: Option<String>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::from_u16(status).unwrap_or(StatusCode::OK))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = set_cookie {
        builder = builder.header(header::SET_COOKIE, cookie);
    }
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    builder
        .body(axum::body::Body::from(payload))
        .unwrap_or_else(|_| ApiError::internal().into_response())
}

/// 基础安全响应头：禁止内容嗅探、禁止被嵌入框架、不向外部来源泄漏 Referer。
pub(crate) async fn security_headers(req: Request, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // 默认禁止被第三方页面嵌入；附件下载/预览接口可在处理器内覆盖为 SAMEORIGIN。
    if !headers.contains_key(header::X_FRAME_OPTIONS) {
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

/// 访问日志：只记录方法、路径（不含查询串）与状态码 / 耗时，不落 Cookie 或请求体。
pub(crate) async fn request_log(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let started = Instant::now();
    let response = next.run(req).await;
    let status = response.status().as_u16();
    tracing::info!(
        method = %method,
        path = %path,
        status,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "http_request"
    );
    response
}

pub(crate) async fn health(State(state): State<AppState>) -> Response {
    let sqlite_version: String = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))
            .unwrap_or_else(|_| String::new())
    };
    json_response(
        200,
        &json!({
            "status": "ok",
            "service": "eikabill-server",
            "time": now_iso(),
            "sqliteVersion": sqlite_version,
        }),
        None,
    )
}

pub(crate) async fn api_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": { "code": "NOT_FOUND", "message": "接口不存在" } })),
    )
        .into_response()
}

pub(crate) fn api_router(state: AppState) -> Router<AppState> {
    let import_limit = 100 * 1024 * 1024usize;
    Router::new()
        .route("/health", get(health))
        .route("/auth/status", get(auth::auth_status))
        .route("/auth/setup", post(auth::auth_setup))
        .route("/auth/login", post(auth::auth_login))
        .route("/auth/logout", post(auth::auth_logout))
        .route("/auth/me", get(auth::auth_me).patch(auth::auth_update_me))
        .route("/auth/change-password", post(auth::auth_change_password))
        .route("/users/directory", get(users::directory))
        .route("/users", get(users::list_users).post(users::create_user))
        .route(
            "/users/{id}",
            patch(users::update_user).delete(users::delete_user),
        )
        .route("/users/{id}/reset-password", post(users::reset_password))
        .route(
            "/ledgers",
            get(ledgers::list_ledgers).post(ledgers::create_ledger),
        )
        .route(
            "/ledgers/import/plan",
            post(ebill::import_plan).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route(
            "/ledgers/import",
            post(ebill::import).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route(
            "/ledgers/{id}",
            patch(ledgers::update_ledger).delete(ledgers::delete_ledger),
        )
        .route("/ledgers/{id}/export", get(ebill::export))
        .route("/ledgers/{id}/members", post(ledgers::add_member))
        .route(
            "/ledgers/{id}/members/{member_id}",
            patch(ledgers::update_member).delete(ledgers::remove_member),
        )
        .route(
            "/ledgers/{id}/transfer-ownership",
            post(ledgers::transfer_ownership),
        )
        .route("/ledgers/{id}/categories", post(ledgers::add_category))
        .route(
            "/ledgers/{id}/categories/{category_id}",
            patch(ledgers::update_category).delete(ledgers::delete_category),
        )
        .route("/ledgers/{id}/bills", post(ledgers::add_bill))
        .route(
            "/ledgers/{id}/bills/{bill_id}",
            patch(ledgers::update_bill).delete(ledgers::delete_bill),
        )
        .route("/ledgers/{id}/settlements", post(ledgers::add_settlement))
        .route(
            "/ledgers/{id}/settlements/{settlement_id}",
            patch(ledgers::update_settlement).delete(ledgers::delete_settlement),
        )
        .route(
            "/ledgers/{id}/attachments",
            get(attachments::list_attachments).post(attachments::upload_attachment),
        )
        .route(
            "/ledgers/{id}/attachments/{attachment_id}",
            patch(attachments::update_attachment).delete(attachments::delete_attachment),
        )
        .route(
            "/ledgers/{id}/attachment-folders",
            post(attachments::create_folder),
        )
        .route(
            "/ledgers/{id}/attachment-folders/{folder_id}",
            patch(attachments::rename_folder).delete(attachments::delete_folder),
        )
        .route("/uploads", post(attachments::legacy_upload))
        .route("/uploads/{id}", get(attachments::get_upload))
        .route(
            "/ai/providers",
            get(ai::list_providers).post(ai::create_provider),
        )
        .route(
            "/ai/providers/{id}",
            patch(ai::update_provider).delete(ai::delete_provider),
        )
        .route("/ai/providers/{id}/models", post(ai::create_provider_model))
        .route("/ai/models", get(ai::list_models).post(ai::create_model))
        .route("/ai/models/test", post(ai::test_model))
        .route(
            "/ai/models/{id}",
            patch(ai::update_model).delete(ai::delete_model),
        )
        .route("/ai/prefs", get(ai::get_prefs).put(ai::update_prefs))
        .route("/ai/chat", post(ai::chat))
        .route("/ai/chat/stream", post(ai::chat_stream))
        .fallback(api_not_found)
        .layer(DefaultBodyLimit::max(12 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state, auth::attach_user))
}

pub fn create_app(state: AppState) -> Router {
    let base_path = state.base_path.clone();
    let inner = Router::new()
        .nest("/api", api_router(state.clone()))
        .route("/", get(serve_index))
        .fallback(serve_spa)
        .with_state(state.clone());

    let router = if base_path.is_empty() {
        inner
    } else {
        // 子路径部署（默认 `BASE_PATH=/ebill`）：API 与内嵌前端整体挂到前缀下，
        // index.html 注入 `<base href="/ebill/">`，前端资源、路由与接口都按前缀解析。
        // 根路径只保留 `/api/health` 供容器健康检查与直连探活；`/` 跳到面板入口。
        // 必须用 `nest_service`（`nest` 会丢掉内层 fallback，前端 SPA 回退依赖它）。
        Router::new()
            .route("/api/health", get(health))
            .route("/", get(redirect_to_base))
            .nest_service(base_path.as_str(), inner)
            .fallback(root_not_found)
            .with_state(state)
    };
    router
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(request_log))
}
