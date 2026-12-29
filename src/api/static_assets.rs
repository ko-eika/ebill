//! 内嵌前端静态资源、SPA 回退与 `<base href>` 注入。

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::embedded;
use crate::state::AppState;

use super::api_not_found;

pub(crate) fn redirect_found(location: &str) -> Response {
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub(crate) fn embedded_response(asset: &'static embedded::EmbeddedAsset) -> Response {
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

pub(crate) async fn serve_index(State(state): State<AppState>) -> Response {
    index_response(&state)
}

pub(crate) async fn serve_spa(State(state): State<AppState>, uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    match embedded::find(path) {
        Some(asset) if asset.path != "index.html" => embedded_response(asset),
        _ => index_response(&state),
    }
}

pub(crate) fn index_response(state: &AppState) -> Response {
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
pub(crate) fn patch_index(data: &[u8], base_path: &str) -> Vec<u8> {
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

pub(crate) async fn redirect_to_base(State(state): State<AppState>) -> Response {
    let base = state.base_path.as_str();
    if base.is_empty() {
        return redirect_found("/");
    }
    redirect_found(&format!("{base}/"))
}

pub(crate) async fn root_not_found(request: axum::extract::Request) -> Response {
    if request.uri().path().starts_with("/api/") {
        return api_not_found().await;
    }
    (StatusCode::NOT_FOUND, "Not Found").into_response()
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
