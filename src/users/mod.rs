//! 用户领域：用户行映射（按 `SELECT * FROM users` 列序）与用户查询辅助。

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{ApiError, ApiResult};
use crate::models::UserRow;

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

pub(crate) fn get_user_row(conn: &Connection, id: &str) -> ApiResult<UserRow> {
    conn.query_row(
        "SELECT * FROM users WHERE id = ?1",
        params![id],
        map_user_row_full,
    )
    .optional()?
    .ok_or_else(|| ApiError::not_found("USER_NOT_FOUND", "用户不存在"))
}

pub(crate) fn count_active_admins(conn: &Connection) -> ApiResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM users WHERE role = 'admin' AND is_active = 1",
        [],
        |r| r.get(0),
    )?)
}

pub(crate) fn is_unique_violation(err: &rusqlite::Error) -> bool {
    match err {
        rusqlite::Error::SqliteFailure(e, _) => e.code == rusqlite::ErrorCode::ConstraintViolation,
        _ => false,
    }
}
