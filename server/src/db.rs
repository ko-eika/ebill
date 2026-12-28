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
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(p)
            };
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()));
    let mut candidates = vec![
        cwd.join("server/data"),
        exe_dir
            .as_ref()
            .map(|d| d.join("../../data"))
            .unwrap_or_else(|| PathBuf::from("server/data")),
        exe_dir
            .as_ref()
            .map(|d| d.join("../../../server/data"))
            .unwrap_or_else(|| PathBuf::from("server/data")),
        cwd.join("data"),
    ];
    candidates.dedup();
    for c in &candidates {
        if c.exists() {
            return c.clone();
        }
    }
    cwd.join("server/data")
}

const SCHEMA_V9: &str = r#"
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL COLLATE NOCASE UNIQUE,
  display_name TEXT NOT NULL,
  password_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  role TEXT NOT NULL DEFAULT 'user',
  is_active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions(user_id);
CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);

CREATE TABLE IF NOT EXISTS ledgers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL,
  created_by TEXT NULL REFERENCES users(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS ledger_members (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  user_id TEXT NULL REFERENCES users(id) ON DELETE SET NULL,
  role TEXT NOT NULL DEFAULT 'member',
  permission TEXT NOT NULL DEFAULT 'write',
  joined_at INTEGER NOT NULL,
  UNIQUE (ledger_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_ledger_members_ledger ON ledger_members(ledger_id);
CREATE INDEX IF NOT EXISTS idx_ledger_members_user ON ledger_members(user_id);

CREATE TABLE IF NOT EXISTS ledger_categories (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  color TEXT NOT NULL,
  icon TEXT NOT NULL DEFAULT '',
  parent_id TEXT NULL REFERENCES ledger_categories(id) ON DELETE RESTRICT
);
CREATE INDEX IF NOT EXISTS idx_ledger_categories_ledger ON ledger_categories(ledger_id);

CREATE TABLE IF NOT EXISTS bills (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  title TEXT NOT NULL,
  amount_cents INTEGER NOT NULL,
  category_id TEXT NOT NULL REFERENCES ledger_categories(id) ON DELETE RESTRICT,
  date TEXT NOT NULL,
  payer_id TEXT NULL REFERENCES ledger_members(id) ON DELETE SET NULL,
  paid_at TEXT NULL,
  bearer_ids TEXT NOT NULL,
  bearer_weights TEXT NULL,
  note TEXT NOT NULL DEFAULT '',
  attachments TEXT NOT NULL DEFAULT '[]',
  created_by TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  payer_ids TEXT NOT NULL DEFAULT '[]',
  payer_weights TEXT NULL,
  payers TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS idx_bills_ledger ON bills(ledger_id);

CREATE TABLE IF NOT EXISTS settlements (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  from_member_id TEXT NOT NULL REFERENCES ledger_members(id) ON DELETE CASCADE,
  to_member_id TEXT NOT NULL REFERENCES ledger_members(id) ON DELETE CASCADE,
  amount_cents INTEGER NOT NULL,
  date TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT '',
  attachments TEXT NOT NULL DEFAULT '[]',
  created_by TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_settlements_ledger ON settlements(ledger_id);

CREATE TABLE IF NOT EXISTS uploads (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  type TEXT NOT NULL,
  size INTEGER NOT NULL,
  path TEXT NOT NULL,
  uploaded_by TEXT NULL REFERENCES users(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  sha256 TEXT NULL
);
CREATE INDEX IF NOT EXISTS idx_uploads_sha256 ON uploads(sha256);

CREATE TABLE IF NOT EXISTS ledger_attachment_folders (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  UNIQUE (ledger_id, name)
);
CREATE INDEX IF NOT EXISTS idx_attachment_folders_ledger ON ledger_attachment_folders(ledger_id);

CREATE TABLE IF NOT EXISTS ledger_attachments (
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  upload_id TEXT NOT NULL REFERENCES uploads(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  folder_id TEXT NULL REFERENCES ledger_attachment_folders(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (ledger_id, upload_id)
);
CREATE INDEX IF NOT EXISTS idx_ledger_attachments_ledger ON ledger_attachments(ledger_id);
CREATE INDEX IF NOT EXISTS idx_ledger_attachments_folder ON ledger_attachments(folder_id);
"#;

pub fn open_db(data_dir: &Path) -> Result<Connection, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败：{e}"))?;
    let db_path = data_dir.join("eika-bill.db");
    let conn = Connection::open(&db_path).map_err(|e| format!("打开数据库失败：{e}"))?;
    conn.busy_timeout(Duration::from_millis(5000)).map_err(|e| e.to_string())?;
    conn.pragma_update(None, "journal_mode", "WAL").map_err(|e| e.to_string())?;
    conn.pragma_update(None, "foreign_keys", "ON").map_err(|e| e.to_string())?;
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if version == 0 {
        conn.execute_batch(SCHEMA_V9).map_err(|e| format!("初始化数据库失败：{e}"))?;
        conn.pragma_update(None, "user_version", 9).map_err(|e| e.to_string())?;
    } else if version != 9 {
        return Err(format!(
            "数据库结构版本为 {version}，当前 Rust 后端仅支持 v9；请先使用旧版 Node 服务完成迁移或恢复备份"
        ));
    }
    let now = crate::util::now_ms();
    let _ = conn.execute("DELETE FROM sessions WHERE expires_at <= ?1", [now]);
    Ok(conn)
}
