use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::snowflake::SnowflakeGen;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    pub data_dir: Arc<PathBuf>,
    pub snowflake: Arc<Mutex<SnowflakeGen>>,
    pub cookie_secure: bool,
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
