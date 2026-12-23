import { db } from '../db.js'
import { ApiError } from '../errors.js'
import type { PublicUser } from '../auth/types.js'
import type {
  AttachmentJson,
  BillBearerDetailStored,
  BillJson,
  BillPaymentDetailStored,
  BillRow,
  CategoryJson,
  CategoryRow,
  LedgerJson,
  LedgerPermission,
  LedgerRow,
  MemberJson,
  MemberRow,
  MemberRowWithUser,
  SettlementJson,
  SettlementRow,
  UploadRow,
} from './types.js'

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

export const DEFAULT_CATEGORIES: Array<{ name: string; color: string; icon: string }> = [
  { name: '餐饮', color: '#f97316', icon: 'food' },
  { name: '交通', color: '#3b82f6', icon: 'transport' },
  { name: '购物', color: '#ec4899', icon: 'shopping' },
  { name: '其他', color: '#64748b', icon: 'other' },
]

export function toCents(amount: number): number {
  return Math.round(amount * 100)
}

export function parseJson<T>(raw: string | null, fallback: T): T {
  if (!raw) return fallback
  try {
    return JSON.parse(raw) as T
  } catch {
    return fallback
  }
}

export function getLedgerRow(ledgerId: string): LedgerRow {
  const row = db.prepare('SELECT * FROM ledgers WHERE id = ?').get(ledgerId) as
    | LedgerRow
    | undefined
  if (!row) {
    throw new ApiError(404, 'LEDGER_NOT_FOUND', '账本不存在或你没有访问权限')
  }
  return row
}

export function getMemberRow(ledgerId: string, memberId: string): MemberRow {
  const row = db
    .prepare('SELECT * FROM ledger_members WHERE ledger_id = ? AND id = ?')
    .get(ledgerId, memberId) as MemberRow | undefined
  if (!row) {
    throw new ApiError(400, 'INVALID_MEMBER', '成员不存在')
  }
  return row
}

export function getLedgerMemberIds(ledgerId: string): Set<string> {
  const rows = db
    .prepare('SELECT id FROM ledger_members WHERE ledger_id = ?')
    .all(ledgerId) as Array<{ id: string }>
  return new Set(rows.map((r) => r.id))
}

export interface LedgerAttachmentRow {
  ledger_id: string
  upload_id: string
  name: string
  folder_id: string | null
  created_at: number
  updated_at: number
}

export interface LedgerAttachmentJoined extends LedgerAttachmentRow {
  upload_name: string
  upload_type: string
  upload_size: number
  upload_path: string
  upload_uploaded_by: number | null
  upload_created_at: number
  upload_sha256: string | null
}

/** 读取账本附件库中的附件并附带 uploads 元信息 */
export function getLedgerAttachmentWithUpload(
  ledgerId: string,
  uploadId: string,
): LedgerAttachmentJoined | undefined {
  return db
    .prepare(
      `SELECT la.*, u.name AS upload_name, u.type AS upload_type, u.size AS upload_size,
              u.path AS upload_path, u.uploaded_by AS upload_uploaded_by,
              u.created_at AS upload_created_at, u.sha256 AS upload_sha256
       FROM ledger_attachments la
       JOIN uploads u ON u.id = la.upload_id
       WHERE la.ledger_id = ? AND la.upload_id = ?`,
    )
    .get(ledgerId, uploadId) as LedgerAttachmentJoined | undefined
}

/** 确保 uploads 记录已加入账本附件库（同账本同一 upload 只保留一份） */
export function ensureLedgerAttachment(
  ledgerId: string,
  uploadId: string,
  fallbackName?: string,
): LedgerAttachmentJoined {
  const upload = db
    .prepare('SELECT * FROM uploads WHERE id = ?')
    .get(uploadId) as UploadRow | undefined
  if (!upload) {
    throw new ApiError(400, 'INVALID_ATTACHMENT', '附件不存在或已失效')
  }
  let row = getLedgerAttachmentWithUpload(ledgerId, uploadId)
  if (!row) {
    const now = Date.now()
    db.prepare(
      `INSERT OR IGNORE INTO ledger_attachments
        (ledger_id, upload_id, name, folder_id, created_at, updated_at)
       VALUES (?, ?, ?, NULL, ?, ?)`,
    ).run(ledgerId, upload.id, fallbackName?.trim() || upload.name, now, now)
    row = getLedgerAttachmentWithUpload(ledgerId, uploadId)!
  }
  return row
}

/** 校验并解析附件：只接受已上传的 uploads 记录；账本附件库中不存在时自动收编（去重） */
export function resolveAttachments(
  ledgerId: string,
  attachments: Array<{ id: string }>,
): AttachmentJson[] {
  const result: AttachmentJson[] = []
  const seen = new Set<string>()
  for (const item of attachments) {
    if (seen.has(item.id)) continue
    seen.add(item.id)
    const row = ensureLedgerAttachment(ledgerId, item.id)
    result.push({
      id: row.upload_id,
      name: row.name,
      size: row.upload_size,
      type: row.upload_type,
      url: `/api/uploads/${row.upload_id}`,
    })
  }
  return result
}

/** 按账本附件库动态解析账目 / 转账记录中保存的附件 id（重命名后各处同步生效） */
export function hydrateAttachments(
  ledgerId: string,
  raw: string | null,
): AttachmentJson[] {
  const parsed = parseJson<Array<{ id?: string }>>(raw, [])
  if (!Array.isArray(parsed)) return []
  const result: AttachmentJson[] = []
  const seen = new Set<string>()
  for (const item of parsed) {
    if (!item || typeof item.id !== 'string' || seen.has(item.id)) continue
    seen.add(item.id)
    const row = getLedgerAttachmentWithUpload(ledgerId, item.id)
    if (row) {
      result.push({
        id: row.upload_id,
        name: row.name,
        size: row.upload_size,
        type: row.upload_type,
        url: `/api/uploads/${row.upload_id}`,
      })
      continue
    }
    const upload = db
      .prepare('SELECT * FROM uploads WHERE id = ?')
      .get(item.id) as UploadRow | undefined
    if (upload) {
      result.push({
        id: upload.id,
        name: upload.name,
        size: upload.size,
        type: upload.type,
        url: `/api/uploads/${upload.id}`,
      })
    }
  }
  return result
}

export function memberToJson(member: MemberRowWithUser): MemberJson {
  const json: MemberJson = {
    id: member.id,
    name: member.name,
    role: member.role,
    permission: member.permission,
    joinedAt: member.joined_at,
  }
  if (member.user_id != null) {
    json.userId = member.user_id
    if (member.username) json.username = member.username
  }
  return json
}

function categoryToJson(row: CategoryRow): CategoryJson {
  return { id: row.id, name: row.name, color: row.color, icon: row.icon, parentId: row.parent_id }
}

function billToJson(row: BillRow): BillJson {
  const paymentDetails = parseJson<BillPaymentDetailStored[]>(row.payers, []).map(
    (entry) => ({
      id: entry.id,
      categoryId: entry.categoryId,
      memberId: entry.memberId ?? null,
      amount: entry.amountCents / 100,
      paidAt: entry.paidAt ?? null,
    }),
  )
  const bearerDetails = parseJson<BillBearerDetailStored[]>(row.bearer_ids, []).map(
    (entry) => ({
      memberId: entry.memberId,
      amount: entry.amountCents / 100,
    }),
  )
  return {
    id: row.id,
    ledgerId: row.ledger_id,
    title: row.title,
    amount: row.amount_cents / 100,
    date: row.date,
    paymentDetails,
    bearerDetails,
    note: row.note,
    attachments: hydrateAttachments(row.ledger_id, row.attachments),
    createdBy: row.created_by,
    createdAt: row.created_at,
    updatedAt: row.updated_at,
  }
}

function settlementToJson(row: SettlementRow): SettlementJson {
  return {
    id: row.id,
    ledgerId: row.ledger_id,
    fromMemberId: row.from_member_id,
    toMemberId: row.to_member_id,
    amount: row.amount_cents / 100,
    date: row.date,
    note: row.note,
    attachments: hydrateAttachments(row.ledger_id, row.attachments),
    createdBy: row.created_by,
    createdAt: row.created_at,
    updatedAt: row.updated_at,
  }
}

/** 组装账本完整 JSON（成员 / 分类 / 账目 / 转账） */
export function buildLedgerJson(ledgerId: string): LedgerJson {
  const ledger = getLedgerRow(ledgerId)
  const members = db
    .prepare(
      `SELECT lm.*, u.username AS username
       FROM ledger_members lm
       LEFT JOIN users u ON u.id = lm.user_id
       WHERE lm.ledger_id = ?
       ORDER BY lm.rowid ASC`,
    )
    .all(ledgerId) as MemberRowWithUser[]
  const categories = db
    .prepare('SELECT * FROM ledger_categories WHERE ledger_id = ? ORDER BY rowid ASC')
    .all(ledgerId) as CategoryRow[]
  const bills = db
    .prepare('SELECT * FROM bills WHERE ledger_id = ? ORDER BY rowid ASC')
    .all(ledgerId) as BillRow[]
  const settlements = db
    .prepare('SELECT * FROM settlements WHERE ledger_id = ? ORDER BY rowid ASC')
    .all(ledgerId) as SettlementRow[]

  return {
    id: ledger.id,
    name: ledger.name,
    description: ledger.description,
    color: ledger.color,
    members: members.map(memberToJson),
    categories: categories.map(categoryToJson),
    bills: bills.map(billToJson),
    settlements: settlements.map(settlementToJson),
    createdAt: ledger.created_at,
    updatedAt: ledger.updated_at,
  }
}

/** 当前用户（登录账号）在系统中的角色 */
export function isSystemAdmin(user: PublicUser): boolean {
  return user.role === 'admin'
}

export function findMemberByUserId(
  ledgerId: string,
  userId: number,
): MemberRow | undefined {
  return db
    .prepare('SELECT * FROM ledger_members WHERE ledger_id = ? AND user_id = ?')
    .get(ledgerId, userId) as MemberRow | undefined
}

/** 记录人：当前用户对应的成员 id；系统管理员非成员时回退为账本所有者 */
export function currentMemberId(ledgerId: string, user: PublicUser): string {
  const member = findMemberByUserId(ledgerId, user.id)
  if (member) return member.id
  const owner = db
    .prepare(
      "SELECT id FROM ledger_members WHERE ledger_id = ? AND role = 'owner' LIMIT 1",
    )
    .get(ledgerId) as { id: string } | undefined
  if (!owner) {
    throw new ApiError(400, 'NO_OWNER', '账本缺少所有者')
  }
  return owner.id
}

export function touchLedger(ledgerId: string, at = Date.now()): void {
  db.prepare('UPDATE ledgers SET updated_at = ? WHERE id = ?').run(at, ledgerId)
}

export type { LedgerPermission }
