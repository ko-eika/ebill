use std::collections::HashMap;
use std::sync::Mutex;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Extension;
use base64::Engine as _;
use rand::Rng;
use rusqlite::{params, Connection, OptionalExtension};
use scrypt::{scrypt, Params};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{ApiError, ApiResult};
use crate::models::{PublicUser, UserRow};
use crate::state::AppState;
use crate::util::{hex_encode, iso_from_ms, now_ms, sha256_hex};

pub const SESSION_COOKIE: &str = "eikabill_session";
/// 非安全方法（非 GET/HEAD/OPTIONS）必须携带的 CSRF 请求头。
pub const CSRF_HEADER: &str = "x-csrf-token";
const SESSION_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// 登录失败限速：同一「用户名 + 客户端标识」在窗口内最多失败 5 次。
const LOGIN_WINDOW_MS: i64 = 15 * 60 * 1000;
const LOGIN_MAX_FAILURES: usize = 5;

#[derive(Default)]
pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, Vec<i64>>>,
}

impl LoginLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// 已触发限速时返回建议等待秒数（`Retry-After`），否则返回 `None`。
    pub fn retry_after_secs(&self, key: &str) -> Option<u64> {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_ms();
        let list = map.entry(key.to_string()).or_default();
        list.retain(|t| now - *t < LOGIN_WINDOW_MS);
        if list.len() >= LOGIN_MAX_FAILURES {
            let oldest = list.iter().min().copied().unwrap_or(now);
            let wait_ms = (oldest + LOGIN_WINDOW_MS - now).max(1000);
            Some(((wait_ms + 999) / 1000) as u64)
        } else {
            None
        }
    }

    pub fn record_failure(&self, key: &str) {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_ms();
        // 顺带清理过期条目，避免长期运行后表无限增长。
        map.retain(|_, list| {
            list.retain(|t| now - *t < LOGIN_WINDOW_MS);
            !list.is_empty()
        });
        map.entry(key.to_string()).or_default().push(now);
    }

    pub fn reset(&self, key: &str) {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(key);
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// 由会话令牌派生 CSRF token：不随机会话泄露给脚本（会话在 HttpOnly Cookie 里），
/// 绑定当前会话，换会话即失效。
pub fn csrf_token_for(session_token: &str) -> String {
    sha256_hex(format!("eikabill-csrf:{session_token}").as_bytes())
}

/// 登录限速的客户端标识：优先反向代理传入的 `X-Real-IP` / `X-Forwarded-For` 首项。
fn client_key(username: &str, headers: &HeaderMap) -> String {
    let ip = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(',').next())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_string());
    format!("{}|{}", username.to_lowercase(), ip)
}

fn csrf_rejected() -> Response {
    ApiError::new(403, "CSRF_INVALID", "CSRF 校验失败，请刷新页面后重试").into_response()
}

#[derive(Debug, Clone)]
pub struct AuthUser(pub Option<PublicUser>);

impl AuthUser {
    pub fn require(&self) -> ApiResult<PublicUser> {
        self.0.clone().ok_or_else(ApiError::unauthorized)
    }

    pub fn require_admin(&self) -> ApiResult<PublicUser> {
        let user = self.require()?;
        if user.role != "admin" {
            return Err(ApiError::forbidden("需要管理员权限"));
        }
        Ok(user)
    }
}

pub async fn attach_user(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let token = read_session_token(req.headers());
    let user = token.as_deref().and_then(|t| {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        resolve_session(&conn, t)
    });
    // 已登录会话的非安全方法必须携带与会话绑定的 X-CSRF-Token（常量时间比较）。
    let is_safe = matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if !is_safe {
        if let (Some(token), Some(_)) = (token.as_deref(), user.as_ref()) {
            let expected = csrf_token_for(token);
            let provided = req
                .headers()
                .get(CSRF_HEADER)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
                return csrf_rejected();
            }
        }
    }
    req.extensions_mut().insert(AuthUser(user));
    next.run(req).await
}

pub fn read_session_token(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::COOKIE).iter() {
        if let Ok(raw) = value.to_str() {
            for part in raw.split(';') {
                if let Some((k, v)) = part.trim().split_once('=') {
                    if k.trim() == SESSION_COOKIE {
                        return Some(v.trim().to_string());
                    }
                }
            }
        }
    }
    None
}

/// 会话 Cookie 的 `Path`：根路径部署用 `/`，子路径部署（`BASE_PATH`）用前缀本身，
/// 避免与同一域名下其它应用共享会话 Cookie。
pub fn cookie_path(base_path: &str) -> &str {
    if base_path.is_empty() {
        "/"
    } else {
        base_path
    }
}

fn cookie_attrs(secure: bool, base_path: &str) -> String {
    let mut attrs = format!("Path={}; HttpOnly; SameSite=Lax", cookie_path(base_path));
    if secure {
        attrs.push_str("; Secure");
    }
    attrs
}

pub struct CreatedSession {
    pub cookie: String,
    pub csrf_token: String,
}

pub fn create_session(
    conn: &Connection,
    user_id: &str,
    secure: bool,
    base_path: &str,
) -> ApiResult<CreatedSession> {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let now = now_ms();
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![sha256_hex(token.as_bytes()), user_id, now, now + SESSION_TTL_MS],
    )?;
    let csrf_token = csrf_token_for(&token);
    Ok(CreatedSession {
        cookie: format!(
            "{SESSION_COOKIE}={token}; Max-Age={}; {}",
            SESSION_TTL_MS / 1000,
            cookie_attrs(secure, base_path)
        ),
        csrf_token,
    })
}

pub fn clear_session(
    conn: &Connection,
    headers: &HeaderMap,
    secure: bool,
    base_path: &str,
) -> ApiResult<String> {
    if let Some(token) = read_session_token(headers) {
        let _ = conn.execute(
            "DELETE FROM sessions WHERE token_hash = ?1",
            params![sha256_hex(token.as_bytes())],
        );
    }
    Ok(format!(
        "{SESSION_COOKIE}=; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT; {}",
        cookie_attrs(secure, base_path)
    ))
}

pub fn resolve_session(conn: &Connection, token: &str) -> Option<PublicUser> {
    let token_hash = sha256_hex(token.as_bytes());
    let row = conn
        .query_row(
            "SELECT u.id, u.username, u.display_name, u.password_hash, u.role, u.is_active, u.created_at, s.expires_at
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND u.is_active = 1",
            params![token_hash],
            |row| {
                Ok((
                    UserRow {
                        id: row.get(0)?,
                        username: row.get(1)?,
                        display_name: row.get(2)?,
                        password_hash: row.get(3)?,
                        role: row.get(4)?,
                        is_active: row.get(5)?,
                        created_at: row.get(6)?,
                    },
                    row.get::<_, i64>(7)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten();
    match row {
        Some((user, expires_at)) => {
            if expires_at <= now_ms() {
                let _ = conn.execute(
                    "DELETE FROM sessions WHERE token_hash = ?1",
                    params![token_hash],
                );
                None
            } else {
                Some(user.to_public())
            }
        }
        None => None,
    }
}

// ---------- 密码哈希 ----------
//
// - 新哈希：argon2id（PHC 字符串 `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>`），
//   校验时兼容 Spring Security 风格 `{argon2}` 前缀。
// - 旧哈希：`scrypt$<salt>$<hash>`（与 Node crypto.scrypt 参数一致），**只保留校验**；
//   用户下次成功登录时机会式升级为 argon2id（见 `needs_rehash` 与 `auth_login`）。

/// Spring Security 风格编码前缀，校验时剥离。
const ARGON2_PREFIX: &str = "{argon2}";

fn scrypt_params() -> Params {
    Params::new(14, 8, 1).expect("valid scrypt params")
}

/// 新密码（初始化 / 改密 / 管理员新建与重置）一律使用 argon2id 默认参数。
pub fn hash_password(password: &str) -> ApiResult<String> {
    let mut salt = [0u8; 16];
    rand::rng().fill_bytes(&mut salt);
    let salt = SaltString::encode_b64(&salt).map_err(|_| ApiError::internal())?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| ApiError::internal())
}

/// 校验密码：同时支持 argon2id（可带 `{argon2}` 前缀）与旧 `scrypt$...` 格式。
pub fn verify_password(password: &str, stored: &str) -> bool {
    let raw = stored.strip_prefix(ARGON2_PREFIX).unwrap_or(stored);
    if raw.starts_with("$argon2") {
        return match PasswordHash::new(raw) {
            Ok(parsed) => Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok(),
            Err(_) => false,
        };
    }
    verify_scrypt_password(password, raw)
}

/// 存量哈希（非 argon2id）需要在下次成功登录时重新哈希。
pub fn needs_rehash(stored: &str) -> bool {
    let raw = stored.strip_prefix(ARGON2_PREFIX).unwrap_or(stored);
    !raw.starts_with("$argon2id$")
}

/// 旧 Node 版 scrypt 格式校验（`scrypt$<salt base64url>$<hash base64url>`）。
fn verify_scrypt_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() < 3 || parts[0] != "scrypt" {
        return false;
    }
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let salt = match engine.decode(parts[1]) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let expected = match engine.decode(parts[2]) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if expected.is_empty() {
        return false;
    }
    let mut out = vec![0u8; expected.len()];
    if scrypt(password.as_bytes(), &salt, &scrypt_params(), &mut out).is_err() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in out.iter().zip(expected.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

pub fn json_response(status: u16, body: &Value, set_cookie: Option<String>) -> Response {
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

pub fn iso_now_header() -> String {
    crate::util::now_iso()
}

// ---------- 请求体 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetupReq {
    username: String,
    display_name: Option<String>,
    password: String,
}

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileReq {
    display_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordReq {
    current_password: String,
    new_password: String,
}

// ---------- 路由处理 ----------

pub async fn auth_status(State(state): State<AppState>) -> ApiResult<Response> {
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    Ok(json_response(
        200,
        &json!({ "initialized": count > 0 }),
        None,
    ))
}

pub async fn auth_setup(State(state): State<AppState>, body: Bytes) -> ApiResult<Response> {
    let input: SetupReq = crate::validation::parse_json(&body)?;
    let username = crate::validation::validate_username(&input.username)?;
    let password = input.password;
    crate::validation::validate_password(&password, "password")?;
    let display_name = match input.display_name {
        Some(name) => crate::validation::validate_display_name(&name, "displayName")?,
        None => username.clone(),
    };
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| ApiError::internal())??;
    let now = now_ms();
    let id = state.next_id()?;
    let session;
    {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        if count > 0 {
            return Err(ApiError::new(
                409,
                "ALREADY_INITIALIZED",
                "账号已创建，请直接登录",
            ));
        }
        conn.execute(
            "INSERT INTO users (id, username, display_name, password_hash, role, is_active, created_at)
             VALUES (?1, ?2, ?3, ?4, 'admin', 1, ?5)",
            params![id, username, display_name, password_hash, now],
        )?;
        session = create_session(&conn, &id, state.cookie_secure, &state.base_path)?;
    }
    let user = UserRow {
        id,
        username,
        display_name,
        password_hash: String::new(),
        role: "admin".to_string(),
        is_active: 1,
        created_at: now,
    };
    Ok(json_response(
        201,
        &json!({ "user": user.to_public(), "csrfToken": session.csrf_token }),
        Some(session.cookie),
    ))
}

pub async fn auth_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let input: LoginReq = crate::validation::parse_json(&body)?;
    let username = input.username.trim().to_string();
    if username.is_empty() {
        return Err(ApiError::validation("username", "请输入用户名"));
    }
    if input.password.is_empty() {
        return Err(ApiError::validation("password", "请输入密码"));
    }
    let limiter_key = client_key(&username, &headers);
    if let Some(retry_after) = state.login_limiter.retry_after_secs(&limiter_key) {
        return Err(
            ApiError::new(429, "TOO_MANY_REQUESTS", "登录尝试过于频繁，请稍后再试")
                .with_retry_after(retry_after),
        );
    }
    let user = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT id, username, display_name, password_hash, role, is_active, created_at FROM users WHERE username = ?1",
            params![username],
            map_user_row,
        )
        .optional()?
    };
    let password = input.password;
    let valid = match &user {
        Some(u) => {
            let hash = u.password_hash.clone();
            let candidate = password.clone();
            tokio::task::spawn_blocking(move || verify_password(&candidate, &hash))
                .await
                .map_err(|_| ApiError::internal())?
        }
        None => false,
    };
    let user = match user {
        Some(u) if valid => u,
        _ => {
            state.login_limiter.record_failure(&limiter_key);
            return Err(ApiError::new(
                401,
                "INVALID_CREDENTIALS",
                "用户名或密码错误",
            ));
        }
    };
    if user.is_active != 1 {
        state.login_limiter.record_failure(&limiter_key);
        return Err(ApiError::new(
            403,
            "ACCOUNT_DISABLED",
            "账号已停用，请联系管理员",
        ));
    }
    state.login_limiter.reset(&limiter_key);
    let session = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        create_session(&conn, &user.id, state.cookie_secure, &state.base_path)?
    };
    // 机会式升级：旧 scrypt 哈希在**成功登录后**重写为 argon2id（失败登录不会触发）。
    // 升级失败只告警、不影响本次登录；写回时带原哈希条件，避免覆盖并发修改。
    if needs_rehash(&user.password_hash) {
        let pwd = password.clone();
        match tokio::task::spawn_blocking(move || hash_password(&pwd)).await {
            Ok(Ok(upgraded)) => {
                let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
                match conn.execute(
                    "UPDATE users SET password_hash = ?1 WHERE id = ?2 AND password_hash = ?3",
                    params![upgraded, user.id, user.password_hash],
                ) {
                    Ok(changed) => tracing::info!(
                        user_id = %user.id,
                        changed,
                        "登录成功后把密码哈希升级为 argon2id"
                    ),
                    Err(err) => tracing::warn!(
                        user_id = %user.id,
                        error = %err,
                        "升级密码哈希失败，保留旧哈希"
                    ),
                }
            }
            Ok(Err(err)) => tracing::warn!(
                user_id = %user.id,
                error = ?err,
                "生成 argon2id 哈希失败，保留旧哈希"
            ),
            Err(_) => tracing::warn!(user_id = %user.id, "密码哈希升级任务异常，保留旧哈希"),
        }
    }
    Ok(json_response(
        200,
        &json!({ "user": user.to_public(), "csrfToken": session.csrf_token }),
        Some(session.cookie),
    ))
}

pub async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    let cookie = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        clear_session(&conn, &headers, state.cookie_secure, &state.base_path)?
    };
    Ok(json_response(200, &json!({ "ok": true }), Some(cookie)))
}

pub async fn auth_me(
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let csrf_token = read_session_token(&headers)
        .map(|t| csrf_token_for(&t))
        .unwrap_or_default();
    Ok(json_response(
        200,
        &json!({ "user": user, "csrfToken": csrf_token }),
        None,
    ))
}

pub async fn auth_update_me(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: ProfileReq = crate::validation::parse_json(&body)?;
    let display_name =
        crate::validation::validate_display_name(&input.display_name, "displayName")?;
    let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
    conn.execute(
        "UPDATE users SET display_name = ?1 WHERE id = ?2",
        params![display_name, user.id],
    )?;
    let row = conn.query_row(
        "SELECT id, username, display_name, password_hash, role, is_active, created_at FROM users WHERE id = ?1",
        params![user.id],
        map_user_row,
    )?;
    Ok(json_response(
        200,
        &json!({ "user": row.to_public() }),
        None,
    ))
}

pub async fn auth_change_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Response> {
    let user = auth.require()?;
    let input: ChangePasswordReq = crate::validation::parse_json(&body)?;
    if input.current_password.is_empty() {
        return Err(ApiError::validation("currentPassword", "请输入当前密码"));
    }
    crate::validation::validate_password(&input.new_password, "newPassword")?;
    let row = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row(
            "SELECT id, username, display_name, password_hash, role, is_active, created_at FROM users WHERE id = ?1",
            params![user.id],
            map_user_row,
        )?
    };
    let current = input.current_password.clone();
    let stored = row.password_hash.clone();
    let valid = tokio::task::spawn_blocking(move || verify_password(&current, &stored))
        .await
        .map_err(|_| ApiError::internal())?;
    if !valid {
        return Err(ApiError::new(
            400,
            "INVALID_CURRENT_PASSWORD",
            "当前密码不正确",
        ));
    }
    let new_password = input.new_password;
    let new_hash = tokio::task::spawn_blocking(move || hash_password(&new_password))
        .await
        .map_err(|_| ApiError::internal())??;
    let session = {
        let conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![new_hash, user.id],
        )?;
        conn.execute("DELETE FROM sessions WHERE user_id = ?1", params![user.id])?;
        create_session(&conn, &user.id, state.cookie_secure, &state.base_path)?
    };
    let _ = headers;
    Ok(json_response(
        200,
        &json!({ "ok": true, "csrfToken": session.csrf_token }),
        Some(session.cookie),
    ))
}

pub fn map_user_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<UserRow> {
    Ok(UserRow {
        id: row.get(0)?,
        username: row.get(1)?,
        display_name: row.get(2)?,
        password_hash: row.get(3)?,
        role: row.get(4)?,
        is_active: row.get(5)?,
        created_at: row.get(6)?,
    })
}

pub fn map_user_row_full(row: &rusqlite::Row<'_>) -> rusqlite::Result<UserRow> {
    // SELECT * FROM users 列顺序：id, username, display_name, password_hash, created_at, role, is_active
    Ok(UserRow {
        id: row.get(0)?,
        username: row.get(1)?,
        display_name: row.get(2)?,
        password_hash: row.get(3)?,
        created_at: row.get(4)?,
        role: row.get(5)?,
        is_active: row.get(6)?,
    })
}

#[allow(dead_code)]
pub fn user_public_simple(u: &UserRow) -> PublicUser {
    let mut p = u.to_public();
    p.created_at = iso_from_ms(u.created_at);
    p
}

#[allow(dead_code)]
fn _unused_hex() -> String {
    hex_encode(&[])
}

#[cfg(test)]
mod cookie_tests {
    use super::*;

    #[test]
    fn cookie_path_follows_base_path() {
        assert_eq!(cookie_path(""), "/");
        assert_eq!(cookie_path("/ebill"), "/ebill");
        let root = cookie_attrs(false, "");
        assert!(root.contains("Path=/;"));
        let scoped = cookie_attrs(true, "/ebill");
        assert!(scoped.contains("Path=/ebill;"));
        assert!(scoped.contains("; Secure"));
    }
}
