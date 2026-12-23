export type LedgerRole = 'owner' | 'member'
export type LedgerPermission = 'read' | 'write' | 'admin'

export interface LedgerRow {
  id: string
  name: string
  description: string
  color: string
  created_by: number | null
  created_at: number
  updated_at: number
}

export interface MemberRow {
  id: string
  ledger_id: string
  name: string
  user_id: number | null
  role: LedgerRole
  permission: LedgerPermission
  joined_at: number
}

export interface MemberRowWithUser extends MemberRow {
  username: string | null
}

export interface CategoryRow {
  id: string
  ledger_id: string
  name: string
  color: string
  icon: string
  parent_id: string | null
}

export interface BillRow {
  id: string
  ledger_id: string
  title: string
  amount_cents: number
  category_id: string
  date: string
  payers: string
  bearer_ids: string
  bearer_weights: string | null
  note: string
  attachments: string
  created_by: string
  created_at: number
  updated_at: number
}

export interface SettlementRow {
  id: string
  ledger_id: string
  from_member_id: string
  to_member_id: string
  amount_cents: number
  date: string
  note: string
  attachments: string
  created_by: string
  created_at: number
  updated_at: number
}

export interface UploadRow {
  id: string
  name: string
  type: string
  size: number
  path: string
  uploaded_by: number | null
  created_at: number
}

export interface AttachmentJson {
  id: string
  name: string
  size: number
  type: string
  url: string
}

export interface MemberJson {
  id: string
  name: string
  username?: string
  userId?: number
  role: LedgerRole
  permission: LedgerPermission
  joinedAt: number
}

export interface CategoryJson {
  id: string
  name: string
  color: string
  icon: string
  parentId: string | null
}

/** 数据库 bills.payers 列中保存的付款明细 */
export interface BillPaymentDetailStored {
  id: string
  categoryId: string
  memberId: string | null
  amountCents: number
  paidAt: string | null
}

/** 数据库 bills.bearer_ids 列中保存的承担明细 */
export interface BillBearerDetailStored {
  memberId: string
  amountCents: number
}

/** API 返回的付款明细：金额（元）、分类、付款人（null = 未付款）、付款日期 */
export interface BillPaymentDetailJson {
  id: string
  categoryId: string
  memberId: string | null
  amount: number
  paidAt: string | null
}

/** API 返回的承担明细：承担人 + 金额（元） */
export interface BillBearerDetailJson {
  memberId: string
  amount: number
}

export interface BillJson {
  id: string
  ledgerId: string
  title: string
  amount: number
  date: string
  paymentDetails: BillPaymentDetailJson[]
  bearerDetails: BillBearerDetailJson[]
  note: string
  attachments: AttachmentJson[]
  createdBy: string
  createdAt: number
  updatedAt: number
}

export interface SettlementJson {
  id: string
  ledgerId: string
  fromMemberId: string
  toMemberId: string
  amount: number
  date: string
  note: string
  attachments: AttachmentJson[]
  createdBy: string
  createdAt: number
  updatedAt: number
}

export interface LedgerJson {
  id: string
  name: string
  description: string
  color: string
  members: MemberJson[]
  categories: CategoryJson[]
  bills: BillJson[]
  settlements: SettlementJson[]
  createdAt: number
  updatedAt: number
}
