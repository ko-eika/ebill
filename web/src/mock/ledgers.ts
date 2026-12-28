/**
 * 账本相关纯前端计算辅助（分摊、权限、分类树等）；接口契约类型统一在 api/types.ts。
 */

import type {
  LedgerPermission,
  LedgerMember,
  LedgerCategory,
  Bill,
  Ledger,
} from '@/api/types'

export type {
  LedgerMemberRole,
  LedgerPermission,
  LedgerMember,
  LedgerCategory,
  BillAttachment,
  BillPaymentDetail,
  BillBearerDetail,
  LedgerAttachment,
  AttachmentFolder,
  Bill,
  Settlement,
  Ledger,
  DirectoryUser,
} from '@/api/types'

/** 分类可选颜色（语义色，不随主题色变化） */
export const PALETTE_COLORS = [
  '#f97316',
  '#3b82f6',
  '#ec4899',
  '#8b5cf6',
  '#eab308',
  '#ef4444',
  '#14b8a6',
  '#64748b',
  '#10b981',
  '#06b6d4',
]

export const LEDGER_COLORS = [
  '#2563eb',
  '#0891b2',
  '#059669',
  '#d97706',
  '#dc2626',
  '#7c3aed',
  '#db2777',
  '#475569',
]

export const PERMISSION_OPTIONS: LedgerPermission[] = ['read', 'write', 'admin']

export function uid(prefix: string): string {
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`
}

function localDate(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

/** 本地时间 YYYY-MM-DD HH:mm */
export function nowDateTime(): string {
  const d = new Date()
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${localDate(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

// ---------- 查询辅助 ----------

export function memberOf(ledger: Ledger, memberId: string | null): LedgerMember | undefined {
  if (!memberId) return undefined
  return ledger.members.find((m) => m.id === memberId)
}

export function memberByUserId(ledger: Ledger, userId: string | undefined): LedgerMember | undefined {
  if (userId == null) return undefined
  return ledger.members.find((m) => m.userId === userId)
}

export function categoryOf(ledger: Ledger, categoryId: string): LedgerCategory | undefined {
  return ledger.categories.find((c) => c.id === categoryId)
}

export function categoryChildren(ledger: Ledger, parentId: string | null): LedgerCategory[] {
  return ledger.categories.filter((c) => c.parentId === parentId)
}

export function categoryHasChildren(ledger: Ledger, categoryId: string): boolean {
  return ledger.categories.some((c) => c.parentId === categoryId)
}

/** 多级分类按树形 DFS 展开（父级在前，同级保持录入顺序） */
export function flattenCategories(
  ledger: Ledger,
): Array<{ category: LedgerCategory; depth: number }> {
  const result: Array<{ category: LedgerCategory; depth: number }> = []
  const walk = (parentId: string | null, depth: number) => {
    for (const category of ledger.categories.filter((c) => c.parentId === parentId)) {
      result.push({ category, depth })
      walk(category.id, depth + 1)
    }
  }
  walk(null, 0)
  return result
}

/** 分类路径文本：餐饮 / 正餐 */
export function categoryPath(ledger: Ledger, categoryId: string): string {
  const parts: string[] = []
  let current = categoryOf(ledger, categoryId)
  let guard = 0
  while (current && guard < 10) {
    parts.unshift(current.name)
    current = current.parentId ? categoryOf(ledger, current.parentId) : undefined
    guard += 1
  }
  return parts.join(' / ')
}

export function categorySubtreeIds(ledger: Ledger, categoryId: string): string[] {
  const ids = [categoryId]
  const walk = (parentId: string) => {
    for (const child of ledger.categories.filter((c) => c.parentId === parentId)) {
      ids.push(child.id)
      walk(child.id)
    }
  }
  walk(categoryId)
  return ids
}

// ---------- 账目付款 / 分类 / 分摊辅助 ----------

export function billPaidCents(bill: Bill): number {
  return bill.paymentDetails.reduce(
    (sum, detail) =>
      sum + (detail.memberId ? Math.round(detail.amount * 100) : 0),
    0,
  )
}

export function billUnpaidCents(bill: Bill): number {
  return bill.paymentDetails.reduce(
    (sum, detail) =>
      sum + (!detail.memberId ? Math.round(detail.amount * 100) : 0),
    0,
  )
}

/** 账目付款状态：全部付款人已选 = paid；全为空 = unpaid；部分为空 = partial */
export function billPaymentStatus(bill: Bill): 'paid' | 'partial' | 'unpaid' {
  const paid = billPaidCents(bill)
  const unpaid = billUnpaidCents(bill)
  if (unpaid === 0 && paid > 0) return 'paid'
  if (paid === 0) return 'unpaid'
  return 'partial'
}

export function billHasUnpaid(bill: Bill): boolean {
  return billUnpaidCents(bill) > 0
}

/** 账目涉及的分类（去重，按付款明细顺序） */
export function billCategoryIds(bill: Bill): string[] {
  return Array.from(new Set(bill.paymentDetails.map((detail) => detail.categoryId)))
}

/** 按付款明细聚合各分类金额（元） */
export function billCategoryShares(
  bill: Bill,
): Array<{ categoryId: string; amount: number }> {
  const cents = new Map<string, number>()
  for (const detail of bill.paymentDetails) {
    const amount = Math.round(detail.amount * 100)
    cents.set(detail.categoryId, (cents.get(detail.categoryId) ?? 0) + amount)
  }
  return Array.from(cents.entries()).map(([categoryId, amount]) => ({
    categoryId,
    amount: amount / 100,
  }))
}

/**
 * 按权重把金额（分）分摊到各承担人，返回 memberId -> 分摊分额。
 * 采用最大余数法，保证分摊总额与 totalCents 精确相等。
 */
export function allocateCents(
  totalCents: number,
  bearers: Array<{ memberId: string; weight: number }>,
): Map<string, number> {
  const result = new Map<string, number>()
  if (bearers.length === 0) return result
  const totalWeight = bearers.reduce((sum, b) => sum + Math.max(0, b.weight), 0)
  if (totalWeight <= 0) {
    for (const b of bearers) result.set(b.memberId, 0)
    return result
  }
  let allocated = 0
  const remainders: Array<{ memberId: string; frac: number; index: number }> = []
  bearers.forEach((bearer, index) => {
    const exact = (totalCents * Math.max(0, bearer.weight)) / totalWeight
    const floor = Math.floor(exact + 1e-9)
    result.set(bearer.memberId, (result.get(bearer.memberId) ?? 0) + floor)
    allocated += floor
    remainders.push({ memberId: bearer.memberId, frac: exact - floor, index })
  })
  let leftover = totalCents - allocated
  remainders.sort((a, b) => b.frac - a.frac || a.index - b.index)
  let cursor = 0
  while (leftover > 0 && remainders.length > 0) {
    const target = remainders[cursor % remainders.length]!
    result.set(target.memberId, (result.get(target.memberId) ?? 0) + 1)
    leftover -= 1
    cursor += 1
  }
  return result
}

// ---------- 权限 ----------

export interface LedgerPermissions {
  /** 是否为账本所有者（所有权） */
  isOwner: boolean
  /** 是否为系统管理员（拥有全部权限，可修正所有者等） */
  isSystemAdmin: boolean
  /** 账目、转账记录的增删改 */
  canWrite: boolean
  /** 分类的增删改（所有者、系统管理员或「管理」权限） */
  canManageCategories: boolean
  /** 成员管理与添加成员（所有者或系统管理员） */
  canManageMembers: boolean
  /** 转让所有权（所有者或系统管理员） */
  canTransferOwnership: boolean
}

const NO_PERMISSIONS: LedgerPermissions = {
  isOwner: false,
  isSystemAdmin: false,
  canWrite: false,
  canManageCategories: false,
  canManageMembers: false,
  canTransferOwnership: false,
}

export function permissionsFor(
  ledger: Ledger | undefined,
  userId: string | undefined,
  isSystemAdmin = false,
): LedgerPermissions {
  const member = ledger ? memberByUserId(ledger, userId) : undefined
  const isOwner = member?.role === 'owner'
  // 系统管理员拥有全部权限（可修正所有者等操作）
  if (isSystemAdmin) {
    return {
      isOwner,
      isSystemAdmin: true,
      canWrite: true,
      canManageCategories: true,
      canManageMembers: true,
      canTransferOwnership: true,
    }
  }
  if (!member) return NO_PERMISSIONS
  if (isOwner) {
    return {
      isOwner: true,
      isSystemAdmin: false,
      canWrite: true,
      canManageCategories: true,
      canManageMembers: true,
      canTransferOwnership: true,
    }
  }
  return {
    isOwner: false,
    isSystemAdmin: false,
    canWrite: member.permission === 'write' || member.permission === 'admin',
    canManageCategories: member.permission === 'admin',
    canManageMembers: false,
    canTransferOwnership: false,
  }
}
