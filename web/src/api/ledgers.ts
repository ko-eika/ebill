import type {
  AttachmentFolder,
  BillAttachment,
  DirectoryUser,
  Ledger,
  LedgerAttachment,
  LedgerPermission,
} from './types'
import { http } from './http'

export interface LedgerPayload {
  name: string
  description: string
  color?: string
  defaultCategories?: Array<{ name: string; color: string }>
}

export interface MemberPayload {
  name: string
  userId?: string | null
  permission: LedgerPermission
}

export interface CategoryPayload {
  name: string
  color: string
  icon: string
  parentId: string | null
}

export interface BillPaymentDetailPayload {
  categoryId: string
  memberId: string | null
  amount: number
  paidAt: string | null
}

export interface BillBearerDetailPayload {
  memberId: string
  amount: number
}

export interface BillPayload {
  title: string
  amount: number
  date: string
  paymentDetails: BillPaymentDetailPayload[]
  bearerDetails: BillBearerDetailPayload[]
  note: string
  attachments: BillAttachment[]
}

export interface SettlementPayload {
  fromMemberId: string
  toMemberId: string
  amount: number
  date: string
  note: string
  attachments: BillAttachment[]
}

async function ledgerResponse(request: Promise<{ data: { ledger: Ledger } }>): Promise<Ledger> {
  const { data } = await request
  return data.ledger
}

// ---------- 账本 ----------

export async function fetchLedgers(): Promise<Ledger[]> {
  const { data } = await http.get<{ ledgers: Ledger[] }>('/ledgers')
  return data.ledgers
}

export function createLedger(input: LedgerPayload): Promise<Ledger> {
  return ledgerResponse(http.post('/ledgers', input))
}

export function updateLedger(ledgerId: string, input: LedgerPayload): Promise<Ledger> {
  return ledgerResponse(http.patch(`/ledgers/${ledgerId}`, input))
}

export async function deleteLedger(ledgerId: string): Promise<void> {
  await http.delete(`/ledgers/${ledgerId}`)
}

export interface EbillMemberInfo {
  id: string
  name: string
  role: 'owner' | 'member'
}

export interface EbillPreview {
  ledgerName: string
  formatVersion: number
  exportedAt: string
  members: EbillMemberInfo[]
  counts: {
    bills: number
    settlements: number
    members: number
    categories: number
    attachments: number
    totalAmount: number
  }
}

export type EbillImportMode = 'new' | 'replace' | 'merge'
export type ImportDecision = 'keep' | 'take' | 'drop'
export type ImportSectionKey =
  | 'bills'
  | 'settlements'
  | 'members'
  | 'categories'
  | 'attachmentFolders'
  | 'attachments'
export type ImportDecisions = Partial<Record<ImportSectionKey, Record<string, ImportDecision>>>

export interface ImportPlanItem {
  key: string
  decision: ImportDecision
  suggestedDecision: ImportDecision
  status: 'unchanged' | 'added' | 'modified' | 'removed' | 'conflict'
  existing?: Record<string, unknown>
  incoming?: Record<string, unknown>
  diffFields: string[]
}

export interface ImportEntityCount {
  bills: number
  settlements: number
  members: number
  categories: number
  attachmentFolders: number
  attachments: number
  totalAmountCents: number
}

export interface ImportPlan {
  source: { ledgerName: string; formatVersion: number; exportedAt: string; ledgerId: string }
  mode: EbillImportMode
  targetLedgerId?: string
  targetLedgerName?: string
  bindMemberId: string
  bindMemberOptions: Array<{ id: string; name: string; role: string }>
  targetLedgers: Array<{ id: string; name: string; updatedAt: number }>
  totals: { before: ImportEntityCount; after: ImportEntityCount; delta: ImportEntityCount }
  sections: Record<ImportSectionKey, ImportPlanItem[]>
  warnings: string[]
}

export interface EbillImportOptions {
  mode: EbillImportMode
  targetLedgerId?: string
  bindMemberId: string
  decisions?: ImportDecisions
}

/** 导出账本为 .ebill（ZIP）并触发浏览器下载 */
export async function exportLedger(ledgerId: string, ledgerName: string): Promise<void> {
  const { data } = await http.get<Blob>(`/ledgers/${ledgerId}/export`, {
    responseType: 'blob',
    timeout: 120_000,
  })
  const url = URL.createObjectURL(data)
  const a = document.createElement('a')
  a.href = url
  a.download = `${ledgerName}.ebill`
  document.body.appendChild(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 30_000)
}

function encodeDecisions(decisions?: ImportDecisions): string | undefined {
  if (!decisions || Object.keys(decisions).length === 0) return undefined
  // UTF-8 安全 base64
  return btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(decisions))))
}

/** 获取导入差异计划（含前后对比与逐条建议决策） */
export function fetchImportPlan(
  file: File,
  options: EbillImportOptions,
): Promise<ImportPlan> {
  const query = new URLSearchParams({ mode: options.mode, bindMemberId: options.bindMemberId })
  if (options.targetLedgerId) query.set('targetLedgerId', options.targetLedgerId)
  const header = encodeDecisions(options.decisions)
  return http
    .post<{ plan: ImportPlan }>(`/ledgers/import/plan?${query.toString()}`, file, {
      headers: {
        'Content-Type': 'application/octet-stream',
        ...(header ? { 'X-Ebill-Decisions': header } : {}),
      },
      timeout: 120_000,
    })
    .then(({ data }) => data.plan)
}

/** 导入 .ebill 文件 */
export function importLedger(file: File, options: EbillImportOptions): Promise<Ledger> {
  const query = new URLSearchParams({ mode: options.mode, bindMemberId: options.bindMemberId })
  if (options.targetLedgerId) query.set('targetLedgerId', options.targetLedgerId)
  const header = encodeDecisions(options.decisions)
  return ledgerResponse(
    http.post(`/ledgers/import?${query.toString()}`, file, {
      headers: {
        'Content-Type': 'application/octet-stream',
        ...(header ? { 'X-Ebill-Decisions': header } : {}),
      },
      timeout: 120_000,
    }),
  )
}

/** 从 .ebill 文件读取账本基本信息（轻量校验，供文件选择步骤展示） */
export async function previewEbillMembers(file: File): Promise<EbillPreview> {
  const { unzipSync, strFromU8 } = await import('fflate')
  const bytes = new Uint8Array(await file.arrayBuffer())
  const entries = unzipSync(bytes)
  if (!entries['manifest.json'] || !entries['ledger.json']) {
    throw new Error('INVALID_EBILL')
  }
  const manifest = JSON.parse(strFromU8(entries['manifest.json'])) as {
    format?: string
    ledgerName?: string
    formatVersion?: number
    exportedAt?: string
  }
  const data = JSON.parse(strFromU8(entries['ledger.json'])) as {
    ledger?: { name?: string }
    members?: EbillMemberInfo[]
    categories?: unknown[]
    bills?: Array<{ amount?: number; attachments?: string[] }>
    settlements?: Array<{ attachments?: string[] }>
    attachments?: unknown[]
  }
  if (manifest.format !== 'eikabill-ledger') throw new Error('INVALID_EBILL')
  const bills = data.bills ?? []
  const settlements = data.settlements ?? []
  return {
    ledgerName: manifest.ledgerName || data.ledger?.name || file.name,
    formatVersion: manifest.formatVersion ?? 1,
    exportedAt: manifest.exportedAt ?? '',
    members: data.members ?? [],
    counts: {
      bills: bills.length,
      settlements: settlements.length,
      members: data.members?.length ?? 0,
      categories: data.categories?.length ?? 0,
      attachments: data.attachments?.length ?? 0,
      totalAmount: bills.reduce((sum, b) => sum + (b.amount ?? 0), 0),
    },
  }
}

// ---------- 成员 ----------

export function addMember(ledgerId: string, input: MemberPayload): Promise<Ledger> {
  return ledgerResponse(http.post(`/ledgers/${ledgerId}/members`, input))
}

export function updateMember(
  ledgerId: string,
  memberId: string,
  input: MemberPayload,
): Promise<Ledger> {
  return ledgerResponse(http.patch(`/ledgers/${ledgerId}/members/${memberId}`, input))
}

export function removeMember(ledgerId: string, memberId: string): Promise<Ledger> {
  return ledgerResponse(http.delete(`/ledgers/${ledgerId}/members/${memberId}`))
}

export function transferOwnership(ledgerId: string, userId: string): Promise<Ledger> {
  return ledgerResponse(
    http.post(`/ledgers/${ledgerId}/transfer-ownership`, { userId }),
  )
}

// ---------- 分类 ----------

export function addCategory(ledgerId: string, input: CategoryPayload): Promise<Ledger> {
  return ledgerResponse(http.post(`/ledgers/${ledgerId}/categories`, input))
}

export function updateCategory(
  ledgerId: string,
  categoryId: string,
  input: CategoryPayload,
): Promise<Ledger> {
  return ledgerResponse(
    http.patch(`/ledgers/${ledgerId}/categories/${categoryId}`, input),
  )
}

export function deleteCategory(ledgerId: string, categoryId: string): Promise<Ledger> {
  return ledgerResponse(http.delete(`/ledgers/${ledgerId}/categories/${categoryId}`))
}

// ---------- 账目 ----------

export function addBill(ledgerId: string, input: BillPayload): Promise<Ledger> {
  return ledgerResponse(http.post(`/ledgers/${ledgerId}/bills`, input))
}

export function updateBill(
  ledgerId: string,
  billId: string,
  input: BillPayload,
): Promise<Ledger> {
  return ledgerResponse(http.patch(`/ledgers/${ledgerId}/bills/${billId}`, input))
}

export function deleteBill(ledgerId: string, billId: string): Promise<Ledger> {
  return ledgerResponse(http.delete(`/ledgers/${ledgerId}/bills/${billId}`))
}

// ---------- 转账记录 ----------

export function addSettlement(
  ledgerId: string,
  input: SettlementPayload,
): Promise<Ledger> {
  return ledgerResponse(http.post(`/ledgers/${ledgerId}/settlements`, input))
}

export function updateSettlement(
  ledgerId: string,
  settlementId: string,
  input: SettlementPayload,
): Promise<Ledger> {
  return ledgerResponse(
    http.patch(`/ledgers/${ledgerId}/settlements/${settlementId}`, input),
  )
}

export function deleteSettlement(
  ledgerId: string,
  settlementId: string,
): Promise<Ledger> {
  return ledgerResponse(
    http.delete(`/ledgers/${ledgerId}/settlements/${settlementId}`),
  )
}

// ---------- 附件与用户目录 ----------

export async function uploadFile(input: {
  name: string
  type: string
  data: string
}): Promise<BillAttachment> {
  const { data } = await http.post<{ attachment: BillAttachment }>('/uploads', input)
  return data.attachment
}

export async function fetchDirectory(): Promise<DirectoryUser[]> {
  const { data } = await http.get<{ users: DirectoryUser[] }>('/users/directory')
  return data.users
}


// ---------- 账本附件库 / 文件夹 ----------

export interface LedgerAttachmentsResult {
  folders: AttachmentFolder[]
  attachments: LedgerAttachment[]
}

export async function fetchLedgerAttachments(
  ledgerId: string,
): Promise<LedgerAttachmentsResult> {
  const { data } = await http.get<LedgerAttachmentsResult>(
    `/ledgers/${ledgerId}/attachments`,
  )
  return data
}

export async function uploadLedgerAttachment(
  ledgerId: string,
  input: {
    name: string
    type: string
    data: string
    folderId?: string | null
  },
): Promise<{ attachment: LedgerAttachment; duplicate: boolean }> {
  const { data } = await http.post<{
    attachment: LedgerAttachment
    duplicate: boolean
  }>(`/ledgers/${ledgerId}/attachments`, input)
  return data
}

export async function updateLedgerAttachment(
  ledgerId: string,
  attachmentId: string,
  input: { name?: string; folderId?: string | null },
): Promise<LedgerAttachment> {
  const { data } = await http.patch<{ attachment: LedgerAttachment }>(
    `/ledgers/${ledgerId}/attachments/${attachmentId}`,
    input,
  )
  return data.attachment
}

export async function deleteLedgerAttachment(
  ledgerId: string,
  attachmentId: string,
): Promise<void> {
  await http.delete(`/ledgers/${ledgerId}/attachments/${attachmentId}`)
}

export async function createAttachmentFolder(
  ledgerId: string,
  name: string,
): Promise<AttachmentFolder> {
  const { data } = await http.post<{ folder: AttachmentFolder }>(
    `/ledgers/${ledgerId}/attachment-folders`,
    { name },
  )
  return data.folder
}

export async function renameAttachmentFolder(
  ledgerId: string,
  folderId: string,
  name: string,
): Promise<AttachmentFolder> {
  const { data } = await http.patch<{ folder: AttachmentFolder }>(
    `/ledgers/${ledgerId}/attachment-folders/${folderId}`,
    { name },
  )
  return data.folder
}

export async function deleteAttachmentFolder(
  ledgerId: string,
  folderId: string,
): Promise<void> {
  await http.delete(`/ledgers/${ledgerId}/attachment-folders/${folderId}`)
}
