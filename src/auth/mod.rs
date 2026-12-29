//! 认证领域：密码哈希（argon2id，兼容旧 scrypt 登录后升级）、会话签发与校验、
//! CSRF 令牌派生与校验、登录失败限速与 Cookie 属性。
//! HTTP 处理器与用户态中间件在 `crate::api::auth`。

use std::collections::HashMap;
use std::sync::Mutex;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::http::{header, HeaderMap};
use base64::Engine as _;
use rand::Rng;
use rusqlite::{params, Connection, OptionalExtension};
use scrypt::{scrypt, Params};

use crate::error::{ApiError, ApiResult};
use crate::models::{PublicUser, UserRow};
use crate::util::{now_ms, sha256_hex};

pub const SESSION_COOKIE: &str = "eikabill_session";

/// 非安全方法（非 GET/HEAD/OPTIONS）必须携带的 CSRF 请求头。
pub const CSRF_HEADER: &str = "x-csrf-token";

pub(crate) const SESSION_TTL_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// 登录失败限速：同一「用户名 + 客户端标识」在窗口内最多失败 5 次。
pub(crate) const LOGIN_WINDOW_MS: i64 = 15 * 60 * 1000;

pub(crate) const LOGIN_MAX_FAILURES: usize = 5;

#[derive(Default)]
pub struct LoginLimiter {
    pub(crate) attempts: Mutex<HashMap<String, Vec<i64>>>,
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

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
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
pub(crate) fn client_key(username: &str, headers: &HeaderMap) -> String {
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

pub(crate) fn cookie_attrs(secure: bool, base_path: &str) -> String {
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
pub(crate) const ARGON2_PREFIX: &str = "{argon2}";

pub(crate) fn scrypt_params() -> Params {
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
pub(crate) fn verify_scrypt_password(password: &str, stored: &str) -> bool {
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
