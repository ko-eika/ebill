/**
 * 接口契约类型（唯一来源）：实体 View / 枚举联合。
 * 与后端 Rust 结构体（camelCase JSON）逐字段一致；`mock/ledgers.ts` 只保留计算辅助并从此处再导出。
 */

export type LedgerMemberRole = 'owner' | 'member'

/** 绑定用户的成员权限：只读 / 读写 / 管理（分类管理） */
export type LedgerPermission = 'read' | 'write' | 'admin'

export interface LedgerMember {
  /** 账本内成员 id（账单、转账均引用它，未绑定用户也有） */
  id: string
  name: string
  /** 绑定用户的用户名（未绑定则无） */
  username?: string
  /** 绑定的系统用户 id（未绑定则无） */
  userId?: string
  /** owner = 账本创建者 */
  role: LedgerMemberRole
  /** 非创建者成员的权限；创建者恒为全部权限 */
  permission: LedgerPermission
  joinedAt: number
}

export interface LedgerCategory {
  id: string
  name: string
  /** 分类色（用于列表圆点、统计条等） */
  color: string
  /** 分类图标 key（见 components/categoryIcons.ts，空字符串表示无图标） */
  icon: string
  /** 多级分类：父分类 id，null 表示顶级 */
  parentId: string | null
}

export interface BillAttachment {
  id: string
  name: string
  size: number
  type: string
  /** 文件访问地址（由服务端 /api/uploads/:id 提供，需登录会话） */
  url: string
}

/** 一条付款明细：金额 + 分类 + 付款人（null = 先记录未付款）+ 付款日期 */
export interface BillPaymentDetail {
  id: string
  categoryId: string
  memberId: string | null
  amount: number
  /** 付款日期 YYYY-MM-DD HH:mm；未付款时为 null */
  paidAt: string | null
}

/** 一条承担明细：承担人 + 承担金额 */
export interface BillBearerDetail {
  memberId: string
  amount: number
}

/** 账本附件库中的附件（附件 id 与 upload id 相同，同账本内按内容去重） */
export interface LedgerAttachment extends BillAttachment {
  folderId: string | null
  createdAt: number
  updatedAt: number
  /** 被账目 / 转账记录引用的次数 */
  usageCount: number
}

export interface AttachmentFolder {
  id: string
  name: string
  createdAt: number
}

export interface Bill {
  id: string
  ledgerId: string
  /** 账目名称 */
  title: string
  amount: number
  /** 账目日期 YYYY-MM-DD */
  date: string
  /**
   * 付款明细：每条含金额、分类、付款人（null = 未付款）、付款日期；
   * 多条明细可把一条大账目按分类拆开统计。
   */
  paymentDetails: BillPaymentDetail[]
  /** 承担明细：每位承担人的金额 */
  bearerDetails: BillBearerDetail[]
  /** 多行备注 */
  note: string
  attachments: BillAttachment[]
  /** 记录人（成员 id） */
  createdBy: string
  createdAt: number
  updatedAt: number
}

/** 成员之间的转账记录（结算用） */
export interface Settlement {
  id: string
  ledgerId: string
  /** 转出方（付款成员 id） */
  fromMemberId: string
  /** 转入方（收款成员 id） */
  toMemberId: string
  amount: number
  /** 转账日期 YYYY-MM-DD */
  date: string
  note: string
  attachments: BillAttachment[]
  createdBy: string
  createdAt: number
  updatedAt: number
}

export interface Ledger {
  id: string
  name: string
  description: string
  /** 账本标识色（卡片 / 详情页徽标） */
  color: string
  members: LedgerMember[]
  categories: LedgerCategory[]
  bills: Bill[]
  settlements: Settlement[]
  createdAt: number
  updatedAt: number
}

/** 可被绑定为账本成员的用户目录（来自 GET /api/users/directory） */
export interface DirectoryUser {
  id: string
  username: string
  displayName: string
}
