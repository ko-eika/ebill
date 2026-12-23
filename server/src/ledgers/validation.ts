import { z } from 'zod'

const idSchema = z.string().trim().min(1).max(64)
const colorSchema = z.string().trim().min(1, '颜色不能为空').max(20)
const dateSchema = z
  .string()
  .regex(/^\d{4}-\d{2}-\d{2}$/, '日期格式不正确（应为 YYYY-MM-DD）')
const paidAtSchema = z
  .string()
  .regex(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/, '付款时间格式不正确（应为 YYYY-MM-DD HH:mm）')
  .nullable()
  .optional()
const permissionSchema = z.enum(['read', 'write', 'admin'])

const amountSchema = z
  .number()
  .finite('金额不合法')
  .positive('金额需大于 0')
  .max(1_000_000_000, '金额过大')

const noteSchema = z.string().max(500, '备注最多 500 个字符')
const attachmentSchema = z.object({ id: idSchema }).strip()
const attachmentsSchema = z.array(attachmentSchema).max(20, '附件最多 20 个')

// ---------- 账本 ----------

export const ledgerCreateSchema = z.object({
  name: z.string().trim().min(1, '请输入账本名称').max(30, '账本名称最多 30 个字符'),
  description: z.string().trim().max(120, '说明最多 120 个字符').optional().default(''),
  color: colorSchema.optional(),
  // 可选：前端传入按当前界面语言本地化的默认分类
  defaultCategories: z
    .array(
      z.object({
        name: z.string().trim().min(1, '请输入分类名称').max(20, '分类名称最多 20 个字符'),
        color: colorSchema,
        icon: z.string().trim().max(32).optional(),
      }),
    )
    .max(20)
    .optional(),
})

export const ledgerUpdateSchema = z.object({
  name: z.string().trim().min(1, '请输入账本名称').max(30, '账本名称最多 30 个字符'),
  description: z.string().trim().max(120, '说明最多 120 个字符').optional().default(''),
  color: colorSchema.optional(),
})

// ---------- 成员 ----------

export const memberCreateSchema = z.object({
  name: z.string().trim().max(20, '成员名称最多 20 个字符').optional().default(''),
  userId: z.number().int().positive().nullable().optional(),
  permission: permissionSchema.optional().default('write'),
})

export const memberUpdateSchema = z.object({
  name: z.string().trim().max(20, '成员名称最多 20 个字符').optional(),
  userId: z.number().int().positive().nullable().optional(),
  permission: permissionSchema.optional(),
})

export const transferOwnershipSchema = z.object({
  userId: z.number().int().positive('请选择用户'),
})

// ---------- 分类 ----------

export const categoryCreateSchema = z.object({
  name: z.string().trim().min(1, '请输入分类名称').max(20, '分类名称最多 20 个字符'),
  color: colorSchema,
  icon: z.string().trim().max(32).optional().default(''),
  parentId: idSchema.nullable().optional().default(null),
})

export const categoryUpdateSchema = z.object({
  name: z.string().trim().min(1, '请输入分类名称').max(20, '分类名称最多 20 个字符'),
  color: colorSchema,
  icon: z.string().trim().max(32).optional().default(''),
  parentId: idSchema.nullable().optional(),
})

// ---------- 账目 ----------

const paymentDetailSchema = z.object({
  categoryId: idSchema,
  memberId: idSchema.nullable().optional().default(null),
  amount: amountSchema,
  paidAt: paidAtSchema,
})

const bearerDetailSchema = z.object({
  memberId: idSchema,
  amount: amountSchema,
})

export const billSchema = z.object({
  title: z.string().trim().min(1, '请输入名称').max(60, '名称最多 60 个字符'),
  amount: amountSchema,
  date: dateSchema,
  paymentDetails: z
    .array(paymentDetailSchema)
    .min(1, '请至少添加一条付款明细')
    .max(200, '付款明细过多'),
  bearerDetails: z
    .array(bearerDetailSchema)
    .min(1, '请至少添加一条承担明细')
    .max(200, '承担明细过多'),
  note: noteSchema.optional().default(''),
  attachments: attachmentsSchema.optional().default([]),
})

// ---------- 转账记录 ----------

export const settlementSchema = z.object({
  fromMemberId: idSchema,
  toMemberId: idSchema,
  amount: amountSchema,
  date: dateSchema,
  note: noteSchema.optional().default(''),
  attachments: attachmentsSchema.optional().default([]),
})
