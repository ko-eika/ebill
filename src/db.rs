use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;

pub fn data_dir_from_env() -> PathBuf {
    if let Ok(dir) = std::env::var("DATA_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            return if p.is_absolute() {
                p
            } else {
                std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join(p)
            };
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()));
    let mut candidates = vec![
        cwd.join("data"),
        exe_dir
            .as_ref()
            .map(|d| d.join("../../data"))
            .unwrap_or_else(|| PathBuf::from("data")),
    ];
    candidates.dedup();
    for c in &candidates {
        if c.exists() {
            return c.clone();
        }
    }
    cwd.join("data")
}

const SCHEMA_V9: &str = include_str!("../migrations/0001_baseline_v9.sql");

pub fn open_db(data_dir: &Path) -> Result<Connection, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败：{e}"))?;
    let db_path = data_dir.join("eika-bill.db");
    let conn = Connection::open(&db_path).map_err(|e| format!("打开数据库失败：{e}"))?;
    conn.busy_timeout(Duration::from_millis(5000))
        .map_err(|e| e.to_string())?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|e| e.to_string())?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| e.to_string())?;
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if version == 0 {
        conn.execute_batch(SCHEMA_V9)
            .map_err(|e| format!("初始化数据库失败：{e}"))?;
        conn.pragma_update(None, "user_version", 9)
            .map_err(|e| e.to_string())?;
    } else if version != 9 {
        return Err(format!(
            "数据库结构版本为 {version}，当前 Rust 后端仅支持 v9；请先使用旧版 Node 服务完成迁移或恢复备份"
        ));
    }
    let now = crate::util::now_ms();
    let _ = conn.execute("DELETE FROM sessions WHERE expires_at <= ?1", [now]);
    Ok(conn)
}
