use rusqlite::Connection;

use crate::error::{ApiError, ApiResult};
use crate::ledgers::data::{find_member_by_user_id, get_ledger_row};
use crate::models::{LedgerRow, MemberRow, PublicUser};

#[derive(Debug, Clone)]
pub struct LedgerAccess {
    pub ledger: LedgerRow,
    pub member: Option<MemberRow>,
    pub is_owner: bool,
    pub can_read: bool,
    pub can_write: bool,
    pub can_manage_categories: bool,
    pub can_manage_attachments: bool,
    pub can_manage_members: bool,
    pub can_transfer_ownership: bool,
    pub can_delete_ledger: bool,
}

pub fn build_access(
    conn: &Connection,
    ledger: LedgerRow,
    user: &PublicUser,
) -> ApiResult<LedgerAccess> {
    // 全局管理员角色只负责账号管理，不自动拥有任何账本数据权限；
    // 账本权限完全由账本成员绑定与成员权限决定，所有者拥有最高权限。
    let member = find_member_by_user_id(conn, &ledger.id, &user.id)?;
    let can_read = member.is_some();
    let is_owner = member.as_ref().map(|m| m.role == "owner").unwrap_or(false);
    let member_can_write = member
        .as_ref()
        .map(|m| m.role == "owner" || m.permission == "write" || m.permission == "admin")
        .unwrap_or(false);
    let member_can_manage_categories = member
        .as_ref()
        .map(|m| m.role == "owner" || m.permission == "admin")
        .unwrap_or(false);
    let member_can_manage_attachments = member_can_manage_categories;
    Ok(LedgerAccess {
        ledger,
        member,
        is_owner,
        can_read,
        can_write: member_can_write,
        can_manage_categories: member_can_manage_categories,
        can_manage_attachments: member_can_manage_attachments,
        can_manage_members: is_owner,
        can_transfer_ownership: is_owner,
        can_delete_ledger: is_owner,
    })
}

pub fn get_access(
    conn: &Connection,
    ledger_id: &str,
    user: &PublicUser,
) -> ApiResult<Option<LedgerAccess>> {
    let ledger = match get_ledger_row(conn, ledger_id) {
        Ok(l) => l,
        Err(_) => return Ok(None),
    };
    Ok(Some(build_access(conn, ledger, user)?))
}

pub fn require_ledger_read(
    conn: &Connection,
    ledger_id: &str,
    user: &PublicUser,
) -> ApiResult<LedgerAccess> {
    match get_access(conn, ledger_id, user)? {
        Some(access) if access.can_read => Ok(access),
        _ => Err(ApiError::not_found(
            "LEDGER_NOT_FOUND",
            "账本不存在或你没有访问权限",
        )),
    }
}

pub fn assert_permission(ok: bool, message: &str) -> ApiResult<()> {
    if !ok {
        return Err(ApiError::forbidden(message));
    }
    Ok(())
}
