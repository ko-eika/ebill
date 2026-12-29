use std::time::Instant;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde_json::json;

use crate::ai_chat;
use crate::ai_models;
use crate::attachments;
use crate::auth;
use crate::ebill;
use crate::embedded;
use crate::ledgers_routes;
use crate::state::AppState;
use crate::users;
use crate::util::now_iso;

/// 基础安全响应头：禁止内容嗅探、禁止被嵌入框架、不向外部来源泄漏 Referer。
async fn security_headers(req: Request, next: Next) -> Response {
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
async fn request_log(req: Request, next: Next) -> Response {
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

async fn health(State(state): State<AppState>) -> Response {
    let sqlite_version: String = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))
            .unwrap_or_else(|_| String::new())
    };
    auth::json_response(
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

async fn api_not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": { "code": "NOT_FOUND", "message": "接口不存在" } })),
    )
        .into_response()
}

fn redirect_found(location: &str) -> Response {
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn embedded_response(asset: &'static embedded::EmbeddedAsset) -> Response {
    let mut response = Response::new(Body::from(asset.data));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(asset.content_type),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(embedded::cache_control(asset.path)),
    );
    response
}

async fn serve_index(State(state): State<AppState>) -> Response {
    index_response(&state)
}

async fn serve_spa(State(state): State<AppState>, uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    match embedded::find(path) {
        Some(asset) if asset.path != "index.html" => embedded_response(asset),
        _ => index_response(&state),
    }
}

fn index_response(state: &AppState) -> Response {
    let asset = embedded::index();
    let base_path = state.base_path.as_str();
    if base_path.is_empty() {
        return embedded_response(asset);
    }
    let html = patch_index(asset.data, base_path);
    let mut response = Response::new(Body::from(html));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(asset.content_type),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(embedded::cache_control(asset.path)),
    );
    response
}

/// 给 `index.html` 注入 / 替换 `<base href="/前缀/">`（前缀已由 `normalize_base_path` 校验）。
fn patch_index(data: &[u8], base_path: &str) -> Vec<u8> {
    let html = String::from_utf8_lossy(data).into_owned();
    let tag = format!("<base href=\"{base_path}/\">");
    let patched = if let Some(start) = html.find("<base ") {
        let end = html[start..]
            .find('>')
            .map(|offset| start + offset + 1)
            .unwrap_or(start);
        format!("{}{}{}", &html[..start], tag, &html[end..])
    } else if let Some(head) = html.find("<head>") {
        let at = head + "<head>".len();
        format!("{}\n    {}{}", &html[..at], tag, &html[at..])
    } else {
        format!("{tag}{html}")
    };
    patched.into_bytes()
}

async fn redirect_to_base(State(state): State<AppState>) -> Response {
    let base = state.base_path.as_str();
    if base.is_empty() {
        return redirect_found("/");
    }
    redirect_found(&format!("{base}/"))
}

async fn root_not_found(request: axum::extract::Request) -> Response {
    if request.uri().path().starts_with("/api/") {
        return api_not_found().await;
    }
    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn api_router(state: AppState) -> Router<AppState> {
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
            get(ledgers_routes::list_ledgers).post(ledgers_routes::create_ledger),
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
            patch(ledgers_routes::update_ledger).delete(ledgers_routes::delete_ledger),
        )
        .route("/ledgers/{id}/export", get(ebill::export))
        .route("/ledgers/{id}/members", post(ledgers_routes::add_member))
        .route(
            "/ledgers/{id}/members/{member_id}",
            patch(ledgers_routes::update_member).delete(ledgers_routes::remove_member),
        )
        .route(
            "/ledgers/{id}/transfer-ownership",
            post(ledgers_routes::transfer_ownership),
        )
        .route(
            "/ledgers/{id}/categories",
            post(ledgers_routes::add_category),
        )
        .route(
            "/ledgers/{id}/categories/{category_id}",
            patch(ledgers_routes::update_category).delete(ledgers_routes::delete_category),
        )
        .route("/ledgers/{id}/bills", post(ledgers_routes::add_bill))
        .route(
            "/ledgers/{id}/bills/{bill_id}",
            patch(ledgers_routes::update_bill).delete(ledgers_routes::delete_bill),
        )
        .route(
            "/ledgers/{id}/settlements",
            post(ledgers_routes::add_settlement),
        )
        .route(
            "/ledgers/{id}/settlements/{settlement_id}",
            patch(ledgers_routes::update_settlement).delete(ledgers_routes::delete_settlement),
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
            "/ai/models",
            get(ai_models::list_models).post(ai_models::create_model),
        )
        .route("/ai/models/test", post(ai_models::test_model))
        .route(
            "/ai/models/{id}",
            patch(ai_models::update_model).delete(ai_models::delete_model),
        )
        .route(
            "/ai/prefs",
            get(ai_models::get_prefs).put(ai_models::update_prefs),
        )
        .route("/ai/chat", post(ai_chat::chat))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_existing_base_href() {
        let html = b"<!doctype html><html><head><base href=\"/\" /><title>x</title></head><body></body></html>";
        let patched = String::from_utf8(patch_index(html, "/ebill")).unwrap();
        assert!(patched.contains("<base href=\"/ebill/\">"));
        assert!(!patched.contains("<base href=\"/\" />"));
        assert!(patched.contains("<title>x</title>"));
    }

    #[test]
    fn inserts_base_when_missing() {
        let html = b"<html><head><title>x</title></head></html>";
        let patched = String::from_utf8(patch_index(html, "/bills")).unwrap();
        assert!(patched.contains("<head>\n    <base href=\"/bills/\">"));
    }
}
