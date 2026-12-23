import type { PublicUser } from '../auth/types.js'
import { ApiError } from '../errors.js'
import { findMemberByUserId, getLedgerRow, isSystemAdmin } from './data.js'
import type { LedgerRow, MemberRow } from './types.js'

export interface LedgerAccess {
  ledger: LedgerRow
  member: MemberRow | undefined
  isSystemAdmin: boolean
  isOwner: boolean
  canRead: boolean
  canWrite: boolean
  canManageCategories: boolean
  canManageMembers: boolean
  canTransferOwnership: boolean
  canDeleteLedger: boolean
}

/**
 * 计算当前用户在账本内的权限（与前端 permissionsFor 规则一致）：
 * - 系统管理员：全部权限，可访问全部账本
 * - 所有者：全部权限，可管理成员 / 转让所有权 / 删除账本
 * - 绑定成员：只读（仅查看）/ 读写（账目与转账）/ 管理（额外管理分类）
 */
export function getAccess(ledgerId: string, user: PublicUser): LedgerAccess | null {
  const ledger = dbGetLedger(ledgerId)
  if (!ledger) return null
  return buildAccess(ledger, user)
}

function dbGetLedger(ledgerId: string): LedgerRow | null {
  try {
    return getLedgerRow(ledgerId)
  } catch {
    return null
  }
}

export function buildAccess(ledger: LedgerRow, user: PublicUser): LedgerAccess {
  const member = findMemberByUserId(ledger.id, user.id)
  const admin = isSystemAdmin(user)
  const isOwner = member?.role === 'owner'
  const memberCanWrite =
    member != null &&
    (member.role === 'owner' ||
      member.permission === 'write' ||
      member.permission === 'admin')
  const memberCanManageCategories =
    member != null &&
    (member.role === 'owner' || member.permission === 'admin')
  return {
    ledger,
    member,
    isSystemAdmin: admin,
    isOwner,
    canRead: member != null || admin,
    canWrite: admin || memberCanWrite,
    canManageCategories: admin || memberCanManageCategories,
    canManageMembers: admin || isOwner,
    canTransferOwnership: admin || isOwner,
    canDeleteLedger: admin || isOwner,
  }
}

/** 校验账本存在且当前用户可读（非成员返回 404，不暴露账本存在性） */
export function requireLedgerRead(ledgerId: string, user: PublicUser): LedgerAccess {
  const access = getAccess(ledgerId, user)
  if (!access || !access.canRead) {
    throw new ApiError(404, 'LEDGER_NOT_FOUND', '账本不存在或你没有访问权限')
  }
  return access
}

export function assertPermission(ok: boolean, message = '当前权限不足'): void {
  if (!ok) {
    throw new ApiError(403, 'FORBIDDEN', message)
  }
}
