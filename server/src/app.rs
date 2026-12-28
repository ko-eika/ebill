use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path as AxPath, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde_json::json;
use tower_http::cors::CorsLayer;

use crate::attachments;
use crate::auth;
use crate::ebill;
use crate::embedded;
use crate::ledgers_routes;
use crate::state::AppState;
use crate::users;
use crate::util::now_iso;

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

fn redirect_found(location: &'static str) -> Response {
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn embedded_response(asset: &'static embedded::EmbeddedAsset) -> Response {
    let mut response = Response::new(Body::from(asset.data));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(asset.content_type));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(embedded::cache_control(asset.path)));
    response
}

async fn serve_index() -> Response {
    embedded_response(embedded::index())
}

async fn serve_spa(AxPath(path): AxPath<String>) -> Response {
    match embedded::find(&path) {
        Some(asset) => embedded_response(asset),
        None => embedded_response(embedded::index()),
    }
}

pub fn create_app(state: AppState) -> Router {
    let import_limit = 100 * 1024 * 1024usize;
    let api = Router::new()
        .route("/health", get(health))
        .route("/auth/status", get(auth::auth_status))
        .route("/auth/setup", post(auth::auth_setup))
        .route("/auth/login", post(auth::auth_login))
        .route("/auth/logout", post(auth::auth_logout))
        .route("/auth/me", get(auth::auth_me).patch(auth::auth_update_me))
        .route("/auth/change-password", post(auth::auth_change_password))
        .route("/users/directory", get(users::directory))
        .route("/users", get(users::list_users).post(users::create_user))
        .route("/users/{id}", patch(users::update_user).delete(users::delete_user))
        .route("/users/{id}/reset-password", post(users::reset_password))
        .route("/ledgers", get(ledgers_routes::list_ledgers).post(ledgers_routes::create_ledger))
        .route("/ledgers/import/plan", post(ebill::import_plan).layer(DefaultBodyLimit::max(import_limit)))
        .route("/ledgers/import", post(ebill::import).layer(DefaultBodyLimit::max(import_limit)))
        .route("/ledgers/{id}", patch(ledgers_routes::update_ledger).delete(ledgers_routes::delete_ledger))
        .route("/ledgers/{id}/export", get(ebill::export))
        .route("/ledgers/{id}/members", post(ledgers_routes::add_member))
        .route("/ledgers/{id}/members/{member_id}", patch(ledgers_routes::update_member).delete(ledgers_routes::remove_member))
        .route("/ledgers/{id}/transfer-ownership", post(ledgers_routes::transfer_ownership))
        .route("/ledgers/{id}/categories", post(ledgers_routes::add_category))
        .route("/ledgers/{id}/categories/{category_id}", patch(ledgers_routes::update_category).delete(ledgers_routes::delete_category))
        .route("/ledgers/{id}/bills", post(ledgers_routes::add_bill))
        .route("/ledgers/{id}/bills/{bill_id}", patch(ledgers_routes::update_bill).delete(ledgers_routes::delete_bill))
        .route("/ledgers/{id}/settlements", post(ledgers_routes::add_settlement))
        .route("/ledgers/{id}/settlements/{settlement_id}", patch(ledgers_routes::update_settlement).delete(ledgers_routes::delete_settlement))
        .route("/ledgers/{id}/attachments", get(attachments::list_attachments).post(attachments::upload_attachment))
        .route("/ledgers/{id}/attachments/{attachment_id}", patch(attachments::update_attachment).delete(attachments::delete_attachment))
        .route("/ledgers/{id}/attachment-folders", post(attachments::create_folder))
        .route("/ledgers/{id}/attachment-folders/{folder_id}", patch(attachments::rename_folder).delete(attachments::delete_folder))
        .route("/uploads", post(attachments::legacy_upload))
        .route("/uploads/{id}", get(attachments::get_upload))
        .fallback(api_not_found)
        .layer(DefaultBodyLimit::max(12 * 1024 * 1024))
        .layer(CorsLayer::permissive())
        .layer(middleware::from_fn_with_state(state.clone(), auth::attach_user));

    Router::new()
        .nest("/api", api)
        .with_state(state)
        .route("/", get(|| async { redirect_found("/ebill/") }))
        .route("/ebill", get(|| async { redirect_found("/ebill/") }))
        .route("/ebill/", get(serve_index))
        .route("/ebill/{*path}", get(serve_spa))
}
