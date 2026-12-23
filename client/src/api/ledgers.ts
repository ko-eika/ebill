import type {
  AttachmentFolder,
  BillAttachment,
  DirectoryUser,
  Ledger,
  LedgerAttachment,
  LedgerPermission,
} from '@/mock/ledgers'
import { http } from './http'

export interface LedgerPayload {
  name: string
  description: string
  color?: string
  defaultCategories?: Array<{ name: string; color: string }>
}

export interface MemberPayload {
  name: string
  userId?: number | null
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

export function transferOwnership(ledgerId: string, userId: number): Promise<Ledger> {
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
