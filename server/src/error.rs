use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct FieldError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub details: Option<Vec<FieldError>>,
}

impl ApiError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            details: None,
        }
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(400, "INVALID_INPUT", message)
    }

    pub fn validation(path: &str, message: impl Into<String>) -> Self {
        Self {
            status: 400,
            code: "INVALID_INPUT".to_string(),
            message: "请求参数不合法".to_string(),
            details: Some(vec![FieldError {
                path: path.to_string(),
                message: message.into(),
            }]),
        }
    }

    pub fn field_message(path: &str, message: impl Into<String>) -> Self {
        Self::validation(path, message)
    }

    pub fn unauthorized() -> Self {
        Self::new(401, "UNAUTHENTICATED", "请先登录")
    }

    pub fn forbidden(message: &str) -> Self {
        Self::new(403, "FORBIDDEN", message)
    }

    pub fn not_found(code: &str, message: &str) -> Self {
        Self::new(404, code, message)
    }

    pub fn internal() -> Self {
        Self::new(500, "INTERNAL_ERROR", "服务器内部错误")
    }
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<&'a Vec<FieldError>>,
}

#[derive(Serialize)]
struct ErrorEnvelope<'a> {
    error: ErrorBody<'a>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = ErrorEnvelope {
            error: ErrorBody {
                code: &self.code,
                message: &self.message,
                details: self.details.as_ref(),
            },
        };
        (status, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

impl From<rusqlite::Error> for ApiError {
    fn from(err: rusqlite::Error) -> Self {
        eprintln!("SQLite error: {err}");
        ApiError::internal()
    }
}

impl From<std::io::Error> for ApiError {
    fn from(err: std::io::Error) -> Self {
        eprintln!("IO error: {err}");
        ApiError::internal()
    }
}

pub fn sqlite_error_code(err: &rusqlite::Error) -> Option<String> {
    match err {
        rusqlite::Error::SqliteFailure(e, _) => Some(format!("{:?}", e.code)),
        _ => None,
    }
}
