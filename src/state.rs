use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::auth::LoginLimiter;
use crate::snowflake::SnowflakeGen;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub data_dir: Arc<PathBuf>,
    pub snowflake: Arc<Mutex<SnowflakeGen>>,
    pub cookie_secure: bool,
    /// 访问路径前缀（来自 `BASE_PATH`）：空串表示挂在根路径；否则形如 `/ebill`（无结尾 `/`）。
    pub base_path: Arc<String>,
    /// 登录失败限速（按用户名 + 客户端标识的滑动窗口）。
    pub login_limiter: Arc<LoginLimiter>,
}

impl AppState {
    pub fn uploads_dir(&self) -> PathBuf {
        self.data_dir.join("uploads")
    }

    pub fn next_id(&self) -> Result<String, crate::error::ApiError> {
        let mut gen = self.snowflake.lock().unwrap_or_else(|e| e.into_inner());
        gen.next_id()
    }
}
