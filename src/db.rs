use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection};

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

/// 一条编号迁移：`version` 是应用该迁移后写入 `PRAGMA user_version` 的目标版本。
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

/// 编号迁移列表，**只增不改**：已发布的迁移文件不得修改，修正只能追加新文件。
///
/// - 第一条必须是 v9 基线（`0001_baseline_v9.sql`）。
/// - `version` 必须严格递增；每条迁移在独立事务里执行 SQL、写 `user_version`、写迁移记录。
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 9,
        name: "0001_baseline_v9",
        sql: include_str!("../migrations/0001_baseline_v9.sql"),
    },
    Migration {
        version: 10,
        name: "0002_ai",
        sql: include_str!("../migrations/0002_ai.sql"),
    },
    Migration {
        version: 11,
        name: "0003_ai_providers",
        sql: include_str!("../migrations/0003_ai_providers.sql"),
    },
];

/// 基线结构版本：低于该版本的库不做自动升级，直接拒绝启动。
pub const BASELINE_VERSION: i64 = 9;

/// 当前程序支持的最新结构版本。
pub fn latest_schema_version() -> i64 {
    MIGRATIONS
        .last()
        .map(|m| m.version)
        .unwrap_or(BASELINE_VERSION)
}

const MIGRATION_TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
  version INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  checksum TEXT NOT NULL,
  applied_at INTEGER NOT NULL
);";

fn checksum_of(sql: &str) -> String {
    crate::util::sha256_hex(sql.as_bytes())
}

fn user_version(conn: &Connection) -> Result<i64, String> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| format!("读取 user_version 失败：{e}"))
}

pub fn open_db(data_dir: &Path) -> Result<Connection, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败：{e}"))?;
    let db_path = data_dir.join("eika-bill.db");
    let mut conn = Connection::open(&db_path).map_err(|e| format!("打开数据库失败：{e}"))?;
    conn.busy_timeout(Duration::from_millis(5000))
        .map_err(|e| e.to_string())?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|e| e.to_string())?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| e.to_string())?;
    migrate(&mut conn, MIGRATIONS)?;
    let now = crate::util::now_ms();
    let _ = conn.execute("DELETE FROM sessions WHERE expires_at <= ?1", [now]);
    Ok(conn)
}

/// 按编号顺序把未应用的迁移应用到 `conn`（幂等：重复调用不产生任何结构或记录变化）。
///
/// 版本策略：
/// - `user_version == 0`：全新库，应用基线迁移。
/// - `基线 <= user_version <= 最新`：把已处于该版本的迁移补记为已应用（**不重跑 SQL**），
///   再按序应用 `version > user_version` 的待应用迁移。
/// - `user_version < 基线` 或 `> 最新`：拒绝启动且不写入任何内容。
pub fn migrate(conn: &mut Connection, migrations: &[Migration]) -> Result<(), String> {
    // 结构重建类迁移（如 v11 拆分 ai_models）需要在关闭外键约束下重建表；
    // `PRAGMA foreign_keys` 在事务内无效，因此先在事务外切换，迁移完成后再做完整性校验并恢复。
    let fk_was_on: i64 = conn
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .unwrap_or(0);
    if fk_was_on != 0 {
        conn.pragma_update(None, "foreign_keys", "OFF")
            .map_err(|e| format!("临时关闭外键检查失败：{e}"))?;
    }
    let result = migrate_inner(conn, migrations);
    if fk_was_on != 0 {
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|e| match &result {
                Ok(()) => format!("恢复外键检查失败：{e}"),
                Err(err) => format!("{err}；恢复外键检查失败：{e}"),
            })?;
    }
    result?;
    if fk_was_on != 0 {
        check_foreign_keys(conn)?;
    }
    Ok(())
}

/// 迁移后的外键完整性检查：任何悬空引用都视为迁移失败，避免留下损坏的库。
fn check_foreign_keys(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("PRAGMA foreign_key_check")
        .map_err(|e| format!("执行外键检查失败：{e}"))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("执行外键检查失败：{e}"))?;
    if let Some(row) = rows
        .next()
        .map_err(|e| format!("读取外键检查结果失败：{e}"))?
    {
        let table: String = row.get(0).unwrap_or_default();
        let parent: String = row.get(2).unwrap_or_default();
        return Err(format!(
            "迁移后外键检查失败：表 {table} 引用了父表 {parent} 中不存在的记录"
        ));
    }
    Ok(())
}

fn migrate_inner(conn: &mut Connection, migrations: &[Migration]) -> Result<(), String> {
    let baseline = migrations
        .first()
        .ok_or_else(|| "迁移列表为空".to_string())?
        .version;
    let latest = migrations.last().map(|m| m.version).unwrap_or(baseline);
    for pair in migrations.windows(2) {
        if pair[1].version <= pair[0].version {
            return Err(format!(
                "迁移编号必须严格递增：{} (v{}) 出现在 {} (v{}) 之后",
                pair[1].name, pair[1].version, pair[0].name, pair[0].version
            ));
        }
    }

    let version = user_version(conn)?;
    if version != 0 && version < baseline {
        return Err(format!(
            "数据库结构版本为 {version}，当前 Rust 后端仅支持 v{baseline} 及以上；请先使用旧版 Node 服务完成迁移或恢复备份"
        ));
    }
    if version > latest {
        return Err(format!(
            "数据库结构版本为 {version}，高于当前程序支持的 v{latest}；请升级到匹配的 EikaBill 版本或恢复备份"
        ));
    }

    conn.execute_batch(MIGRATION_TABLE_SQL)
        .map_err(|e| format!("创建迁移记录表失败：{e}"))?;

    if version == 0 {
        // 基线 SQL 全部使用 IF NOT EXISTS，重复执行不会破坏既有对象
        let objects: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get(0))
            .map_err(|e| format!("检查库内对象失败：{e}"))?;
        if objects > 0 {
            tracing::warn!(objects, "user_version=0 但库中已有对象，按基线幂等补齐结构");
        }
        apply_migration(conn, &migrations[0])?;
    } else {
        backfill_applied(conn, migrations, version)?;
    }

    warn_on_checksum_drift(conn, migrations)?;

    let current = user_version(conn)?;
    for m in migrations.iter().filter(|m| m.version > current) {
        tracing::info!(migration = m.name, version = m.version, "应用数据库迁移");
        apply_migration(conn, m)?;
    }
    Ok(())
}

/// 在单个事务内执行迁移 SQL、写 `user_version` 与迁移记录；任一步失败整体回滚。
fn apply_migration(conn: &mut Connection, m: &Migration) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("开启迁移事务失败（{}）：{e}", m.name))?;
    tx.execute_batch(m.sql)
        .map_err(|e| format!("应用迁移 {} (v{}) 失败：{e}", m.name, m.version))?;
    tx.pragma_update(None, "user_version", m.version)
        .map_err(|e| format!("写入 user_version 失败（{}）：{e}", m.name))?;
    tx.execute(
        "INSERT INTO schema_migrations (version, name, checksum, applied_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(version) DO UPDATE SET
           name = excluded.name,
           checksum = excluded.checksum,
           applied_at = excluded.applied_at",
        params![m.version, m.name, checksum_of(m.sql), crate::util::now_ms()],
    )
    .map_err(|e| format!("写入迁移记录失败（{}）：{e}", m.name))?;
    tx.commit()
        .map_err(|e| format!("提交迁移事务失败（{}）：{e}", m.name))?;
    Ok(())
}

/// 库已处于 `current_version`：把 `version <= current_version` 的迁移补记为已应用。
/// 只写记录、不重跑 SQL，避免对生产库做无谓的结构操作。
fn backfill_applied(
    conn: &Connection,
    migrations: &[Migration],
    current_version: i64,
) -> Result<(), String> {
    for m in migrations.iter().filter(|m| m.version <= current_version) {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
                [m.version],
                |r| r.get(0),
            )
            .map_err(|e| format!("读取迁移记录失败（{}）：{e}", m.name))?;
        if exists == 0 {
            tracing::info!(
                migration = m.name,
                version = m.version,
                "库已处于该版本，补记迁移记录（不重跑 SQL）"
            );
            conn.execute(
                "INSERT INTO schema_migrations (version, name, checksum, applied_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![m.version, m.name, checksum_of(m.sql), crate::util::now_ms()],
            )
            .map_err(|e| format!("补记迁移记录失败（{}）：{e}", m.name))?;
        }
    }
    Ok(())
}

/// 已应用迁移的校验和与当前文件不一致时只告警，不阻塞启动
/// （已发布迁移不得修改，出现漂移应追加新迁移修正）。
fn warn_on_checksum_drift(conn: &Connection, migrations: &[Migration]) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT version, name, checksum FROM schema_migrations ORDER BY version")
        .map_err(|e| format!("读取迁移记录失败：{e}"))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| format!("读取迁移记录失败：{e}"))?;
    for row in rows {
        let (version, name, checksum) = row.map_err(|e| format!("读取迁移记录失败：{e}"))?;
        match migrations.iter().find(|m| m.version == version) {
            Some(m) if checksum_of(m.sql) != checksum => tracing::warn!(
                migration = %name,
                version,
                "已应用迁移的校验和与当前文件不一致；已发布迁移不得修改，请追加新迁移修正"
            ),
            Some(_) => {}
            None => tracing::warn!(
                migration = %name,
                version,
                "迁移记录表中的迁移不在当前程序列表中"
            ),
        }
    }
    Ok(())
}
