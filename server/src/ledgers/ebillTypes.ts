export const EBILL_FORMAT = 'eikabill-ledger'
export const EBILL_FORMAT_VERSION = 1
export const EBILL_APP_VERSION = '0.1.0'
export const EBILL_MAX_ARCHIVE_BYTES = 100 * 1024 * 1024

export interface EbillManifestFile {
  path: string
  sha256: string
  size: number
}

export interface EbillManifest {
  format: string
  formatVersion: number
  appVersion: string
  exportedAt: string
  idAlgorithm: string
  ledgerId: string
  ledgerName: string
  ledgerSha256: string
  files: EbillManifestFile[]
}

export interface EbillMember {
  id: string
  name: string
  role: 'owner' | 'member'
  permission: 'read' | 'write' | 'admin'
  joinedAt: number
  boundUser?: { userId: string; username: string }
}

export interface EbillCategory {
  id: string
  name: string
  color: string
  icon: string
  parentId: string | null
}

export interface EbillPaymentDetail {
  id: string
  categoryId: string
  memberId: string | null
  amount: number
  paidAt: string | null
}

export interface EbillBearerDetail {
  memberId: string
  amount: number
}

export interface EbillBill {
  id: string
  title: string
  amount: number
  date: string
  paymentDetails: EbillPaymentDetail[]
  bearerDetails: EbillBearerDetail[]
  note: string
  attachments: string[]
  createdBy: string
  createdAt: number
  updatedAt: number
}

export interface EbillSettlement {
  id: string
  fromMemberId: string
  toMemberId: string
  amount: number
  date: string
  note: string
  attachments: string[]
  createdBy: string
  createdAt: number
  updatedAt: number
}

export interface EbillAttachmentFolder {
  id: string
  name: string
  createdAt: number
}

export interface EbillAttachment {
  id: string
  name: string
  type: string
  size: number
  sha256: string
  folderId: string | null
  file: string
  createdAt: number
  updatedAt: number
}

export interface EbillLedger {
  ledger: {
    name: string
    description: string
    color: string
    createdAt: number
    updatedAt: number
  }
  members: EbillMember[]
  categories: EbillCategory[]
  bills: EbillBill[]
  settlements: EbillSettlement[]
  attachmentFolders: EbillAttachmentFolder[]
  attachments: EbillAttachment[]
}

export interface ParsedEbill {
  manifest: EbillManifest
  data: EbillLedger
  files: Map<string, Uint8Array>
}

export type EbillImportMode = 'new' | 'replace' | 'merge'

/** 按最终账本状态选择：keep=保留现有/不导入，take=采用导入（新增或覆盖），drop=删除现有 */
export type ImportDecision = 'keep' | 'take' | 'drop'

export type ImportSectionKey =
  | 'bills'
  | 'settlements'
  | 'members'
  | 'categories'
  | 'attachmentFolders'
  | 'attachments'

export type ImportDecisions = Partial<Record<ImportSectionKey, Record<string, ImportDecision>>>

export const IMPORT_SECTIONS: ImportSectionKey[] = [
  'bills',
  'settlements',
  'members',
  'categories',
  'attachmentFolders',
  'attachments',
]
