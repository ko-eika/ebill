import { randomUUID } from 'node:crypto'
import { Router } from 'express'
import { db } from '../db.js'
import { ApiError } from '../errors.js'
import { requireAuth } from '../auth/session.js'
import type { UserRole } from '../auth/types.js'
import {
  DEFAULT_CATEGORIES,
  LEDGER_COLORS,
  buildLedgerJson,
  currentMemberId,
  findMemberByUserId,
  getLedgerMemberIds,
  getMemberRow,
  parseJson,
  resolveAttachments,
  toCents,
  touchLedger,
} from './data.js'
import { assertPermission, requireLedgerRead } from './permissions.js'
import { allocateCents } from './money.js'
import {
  billSchema,
  categoryCreateSchema,
  categoryUpdateSchema,
  ledgerCreateSchema,
  ledgerUpdateSchema,
  memberCreateSchema,
  memberUpdateSchema,
  settlementSchema,
  transferOwnershipSchema,
} from './validation.js'
import type {
  BillBearerDetailStored,
  BillPaymentDetailStored,
  BillRow,
  CategoryRow,
  MemberRow,
  SettlementRow,
} from './types.js'

export const ledgersRouter = Router()

ledgersRouter.use(requireAuth)

interface UserMini {
  id: number
  username: string
  display_name: string
  role: UserRole
  is_active: number
}

function getActiveUserRow(userId: number): UserMini {
  const row = db.prepare('SELECT * FROM users WHERE id = ?').get(userId) as
    | UserMini
    | undefined
  if (!row || row.is_active !== 1) {
    throw new ApiError(400, 'USER_NOT_FOUND', '用户不存在或已停用')
  }
  return row
}

function ledgerResponse(ledgerId: string) {
  return { ledger: buildLedgerJson(ledgerId) }
}

function getOwnerMember(ledgerId: string): MemberRow {
  const row = db
    .prepare(
      "SELECT * FROM ledger_members WHERE ledger_id = ? AND role = 'owner' LIMIT 1",
    )
    .get(ledgerId) as MemberRow | undefined
  if (!row) {
    throw new ApiError(400, 'NO_OWNER', '账本缺少所有者')
  }
  return row
}

function getCategoryRow(ledgerId: string, categoryId: string): CategoryRow {
  const row = db
    .prepare('SELECT * FROM ledger_categories WHERE ledger_id = ? AND id = ?')
    .get(ledgerId, categoryId) as CategoryRow | undefined
  if (!row) {
    throw new ApiError(404, 'CATEGORY_NOT_FOUND', '分类不存在')
  }
  return row
}

function getBillRow(ledgerId: string, billId: string): BillRow {
  const row = db
    .prepare('SELECT * FROM bills WHERE ledger_id = ? AND id = ?')
    .get(ledgerId, billId) as BillRow | undefined
  if (!row) {
    throw new ApiError(404, 'BILL_NOT_FOUND', '账目不存在')
  }
  return row
}

function getSettlementRow(ledgerId: string, settlementId: string): SettlementRow {
  const row = db
    .prepare('SELECT * FROM settlements WHERE ledger_id = ? AND id = ?')
    .get(ledgerId, settlementId) as SettlementRow | undefined
  if (!row) {
    throw new ApiError(404, 'SETTLEMENT_NOT_FOUND', '转账记录不存在')
  }
  return row
}

// ======================= 账本 =======================

ledgersRouter.get('/', (req, res) => {
  const user = req.user!
  let rows: Array<{ id: string }>
  if (user.role === 'admin') {
    rows = db
      .prepare('SELECT id FROM ledgers ORDER BY updated_at DESC, rowid DESC')
      .all() as Array<{ id: string }>
  } else {
    rows = db
      .prepare(
        `SELECT DISTINCT l.id AS id
         FROM ledgers l
         JOIN ledger_members lm ON lm.ledger_id = l.id
         WHERE lm.user_id = ?
         ORDER BY l.updated_at DESC, l.rowid DESC`,
      )
      .all(user.id) as Array<{ id: string }>
  }
  res.json({ ledgers: rows.map((row) => buildLedgerJson(row.id)) })
})

ledgersRouter.post('/', (req, res) => {
  const user = req.user!
  const input = ledgerCreateSchema.parse(req.body)
  const now = Date.now()
  const ledgerId = randomUUID()
  const count = (
    db.prepare('SELECT COUNT(*) AS count FROM ledgers').get() as { count: number }
  ).count
  const color = input.color ?? LEDGER_COLORS[count % LEDGER_COLORS.length]!

  db.transaction(() => {
    db.prepare(
      'INSERT INTO ledgers (id, name, description, color, created_by, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)',
    ).run(ledgerId, input.name, input.description, color, user.id, now, now)
    db.prepare(
      "INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at) VALUES (?, ?, ?, ?, 'owner', 'admin', ?)",
    ).run(randomUUID(), ledgerId, user.displayName, user.id, now)
    const categories = input.defaultCategories?.length
      ? input.defaultCategories
      : DEFAULT_CATEGORIES
    for (const category of categories) {
      db.prepare(
        'INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id) VALUES (?, ?, ?, ?, ?, NULL)',
      ).run(randomUUID(), ledgerId, category.name, category.color, category.icon ?? '')
    }
  })()

  res.status(201).json(ledgerResponse(ledgerId))
})

ledgersRouter.patch('/:id', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法编辑账本信息')
  const input = ledgerUpdateSchema.parse(req.body)
  const now = Date.now()
  db.prepare(
    'UPDATE ledgers SET name = ?, description = ?, color = COALESCE(?, color), updated_at = ? WHERE id = ?',
  ).run(input.name, input.description, input.color ?? null, now, access.ledger.id)
  res.json(ledgerResponse(access.ledger.id))
})

ledgersRouter.delete('/:id', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canDeleteLedger, '只有账本所有者或系统管理员可以删除账本')
  const ledgerId = access.ledger.id
  db.transaction(() => {
    db.prepare('DELETE FROM bills WHERE ledger_id = ?').run(ledgerId)
    db.prepare('DELETE FROM settlements WHERE ledger_id = ?').run(ledgerId)
    // 先清空父级引用，避免自引用外键 RESTRICT 阻止删除
    db.prepare('UPDATE ledger_categories SET parent_id = NULL WHERE ledger_id = ?').run(
      ledgerId,
    )
    db.prepare('DELETE FROM ledger_categories WHERE ledger_id = ?').run(ledgerId)
    db.prepare('DELETE FROM ledger_members WHERE ledger_id = ?').run(ledgerId)
    db.prepare('DELETE FROM ledgers WHERE id = ?').run(ledgerId)
  })()
  res.json({ ok: true })
})

// ======================= 成员 =======================

ledgersRouter.post('/:id/members', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canManageMembers, '只有账本所有者或系统管理员可以管理成员')
  const ledgerId = access.ledger.id
  const input = memberCreateSchema.parse(req.body)

  let boundUser: UserMini | undefined
  if (input.userId != null) {
    boundUser = getActiveUserRow(input.userId)
    if (findMemberByUserId(ledgerId, boundUser.id)) {
      throw new ApiError(409, 'USER_ALREADY_MEMBER', '该用户已绑定为账本成员')
    }
  }

  const name = input.name.trim() || boundUser?.display_name || ''
  if (!name) {
    throw new ApiError(400, 'INVALID_INPUT', '请输入成员名称')
  }

  const now = Date.now()
  const memberId = randomUUID()
  const permission = boundUser ? input.permission : 'write'
  db.transaction(() => {
    db.prepare(
      `INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at)
       VALUES (?, ?, ?, ?, 'member', ?, ?)`,
    ).run(memberId, ledgerId, name, boundUser?.id ?? null, permission, now)
    touchLedger(ledgerId, now)
  })()

  res.status(201).json(ledgerResponse(ledgerId))
})

ledgersRouter.patch('/:id/members/:memberId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canManageMembers, '只有账本所有者或系统管理员可以管理成员')
  const ledgerId = access.ledger.id
  const input = memberUpdateSchema.parse(req.body)
  const member = getMemberRow(ledgerId, String(req.params.memberId))

  if (member.role === 'owner') {
    const name = input.name?.trim()
    if (!name) {
      throw new ApiError(400, 'INVALID_INPUT', '请输入成员名称')
    }
    // 所有者只允许改名
    db.prepare('UPDATE ledger_members SET name = ? WHERE id = ?').run(name, member.id)
    touchLedger(ledgerId)
    res.json(ledgerResponse(ledgerId))
    return
  }

  const name = input.name === undefined ? member.name : input.name.trim()
  if (!name) {
    throw new ApiError(400, 'INVALID_INPUT', '请输入成员名称')
  }

  let nextUserId: number | null = member.user_id
  if (input.userId === null) {
    nextUserId = null
  } else if (input.userId !== undefined) {
    const boundUser = getActiveUserRow(input.userId)
    const existing = findMemberByUserId(ledgerId, boundUser.id)
    if (existing && existing.id !== member.id) {
      throw new ApiError(409, 'USER_ALREADY_MEMBER', '该用户已绑定为账本成员')
    }
    nextUserId = boundUser.id
  }

  const permission =
    nextUserId === null ? 'write' : (input.permission ?? member.permission)

  db.transaction(() => {
    db.prepare(
      'UPDATE ledger_members SET name = ?, user_id = ?, permission = ? WHERE id = ?',
    ).run(name, nextUserId, permission, member.id)
    touchLedger(ledgerId)
  })()

  res.json(ledgerResponse(ledgerId))
})

ledgersRouter.delete('/:id/members/:memberId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canManageMembers, '只有账本所有者或系统管理员可以管理成员')
  const ledgerId = access.ledger.id
  const member = getMemberRow(ledgerId, String(req.params.memberId))
  if (member.role === 'owner') {
    throw new ApiError(400, 'CANNOT_REMOVE_OWNER', '不能移除账本所有者')
  }
  const owner = getOwnerMember(ledgerId)
  const now = Date.now()

  db.transaction(() => {
    db.prepare(
      'DELETE FROM settlements WHERE ledger_id = ? AND (from_member_id = ? OR to_member_id = ?)',
    ).run(ledgerId, member.id, member.id)

    const bills = db
      .prepare('SELECT * FROM bills WHERE ledger_id = ?')
      .all(ledgerId) as BillRow[]
    for (const bill of bills) {
      let changed = false
      const oldBearers = parseJson<BillBearerDetailStored[]>(bill.bearer_ids, [])
      let bearers = oldBearers.filter((entry) => entry.memberId !== member.id)
      if (bearers.length !== oldBearers.length) {
        changed = true
        if (bearers.length === 0) {
          bearers = [{ memberId: owner.id, amountCents: bill.amount_cents }]
        } else {
          const shares = allocateCents(
            bill.amount_cents,
            bearers.map((entry) => entry.amountCents),
          )
          bearers = bearers.map((entry, index) => ({
            ...entry,
            amountCents: shares[index] ?? 0,
          }))
        }
      }
      const oldPayments = parseJson<BillPaymentDetailStored[]>(bill.payers, [])
      let payments = oldPayments
      if (oldPayments.some((entry) => entry.memberId === member.id)) {
        changed = true
        payments = oldPayments.map((entry) =>
          entry.memberId === member.id
            ? { ...entry, memberId: null, paidAt: null }
            : entry,
        )
      }
      if (!changed) continue
      db.prepare(
        `UPDATE bills
         SET bearer_ids = ?, payers = ?, bearer_weights = NULL, updated_at = ?
         WHERE id = ?`,
      ).run(
        JSON.stringify(bearers),
        JSON.stringify(payments),
        now,
        bill.id,
      )
    }

    db.prepare('DELETE FROM ledger_members WHERE id = ?').run(member.id)
    touchLedger(ledgerId, now)
  })()

  res.json(ledgerResponse(ledgerId))
})

ledgersRouter.post('/:id/transfer-ownership', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(
    access.canTransferOwnership,
    '只有账本所有者或系统管理员可以转让所有权',
  )
  const ledgerId = access.ledger.id
  const input = transferOwnershipSchema.parse(req.body)
  const targetUser = getActiveUserRow(input.userId)
  const owner = getOwnerMember(ledgerId)
  if (owner.user_id === targetUser.id) {
    throw new ApiError(400, 'ALREADY_OWNER', '该用户已经是账本所有者')
  }
  const now = Date.now()

  db.transaction(() => {
    let target = findMemberByUserId(ledgerId, targetUser.id)
    if (!target) {
      const targetId = randomUUID()
      db.prepare(
        `INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at)
         VALUES (?, ?, ?, ?, 'member', 'admin', ?)`,
      ).run(targetId, ledgerId, targetUser.display_name, targetUser.id, now)
      target = db
        .prepare('SELECT * FROM ledger_members WHERE id = ?')
        .get(targetId) as MemberRow
    }
    db.prepare(
      "UPDATE ledger_members SET role = 'member', permission = 'admin' WHERE id = ?",
    ).run(owner.id)
    db.prepare(
      "UPDATE ledger_members SET role = 'owner', permission = 'admin' WHERE id = ?",
    ).run(target.id)
    touchLedger(ledgerId, now)
  })()

  res.json(ledgerResponse(ledgerId))
})

// ======================= 分类（多级） =======================

function assertSiblingNameFree(
  ledgerId: string,
  parentId: string | null,
  name: string,
  excludeId?: string,
): void {
  const row =
    parentId === null
      ? (db
          .prepare(
            'SELECT id FROM ledger_categories WHERE ledger_id = ? AND parent_id IS NULL AND name = ?',
          )
          .get(ledgerId, name) as { id: string } | undefined)
      : (db
          .prepare(
            'SELECT id FROM ledger_categories WHERE ledger_id = ? AND parent_id = ? AND name = ?',
          )
          .get(ledgerId, parentId, name) as { id: string } | undefined)
  if (row && row.id !== excludeId) {
    throw new ApiError(400, 'CATEGORY_NAME_EXISTS', '同级下已存在同名分类')
  }
}

ledgersRouter.post('/:id/categories', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(
    access.canManageCategories,
    '当前权限不足，无法管理分类',
  )
  const ledgerId = access.ledger.id
  const input = categoryCreateSchema.parse(req.body)
  const parentId = input.parentId ?? null
  if (parentId !== null) {
    getCategoryRow(ledgerId, parentId)
  }
  assertSiblingNameFree(ledgerId, parentId, input.name)

  const categoryId = randomUUID()
  db.transaction(() => {
    db.prepare(
      'INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id) VALUES (?, ?, ?, ?, ?, ?)',
    ).run(categoryId, ledgerId, input.name, input.color, input.icon, parentId)
    touchLedger(ledgerId)
  })()

  res.status(201).json(ledgerResponse(ledgerId))
})

ledgersRouter.patch('/:id/categories/:categoryId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(
    access.canManageCategories,
    '当前权限不足，无法管理分类',
  )
  const ledgerId = access.ledger.id
  const input = categoryUpdateSchema.parse(req.body)
  const category = getCategoryRow(ledgerId, String(req.params.categoryId))
  const parentId = input.parentId === undefined ? category.parent_id : input.parentId

  if (parentId !== null) {
    getCategoryRow(ledgerId, parentId)
    // 不能把父级设为自身或自己的后代
    let cursor: string | null = parentId
    while (cursor) {
      if (cursor === category.id) {
        throw new ApiError(400, 'CATEGORY_CYCLE', '不能将分类移动到自身或其子分类下')
      }
      const parent = db
        .prepare(
          'SELECT parent_id FROM ledger_categories WHERE ledger_id = ? AND id = ?',
        )
        .get(ledgerId, cursor) as { parent_id: string | null } | undefined
      cursor = parent?.parent_id ?? null
    }
  }
  assertSiblingNameFree(ledgerId, parentId, input.name, category.id)

  db.transaction(() => {
    db.prepare(
      'UPDATE ledger_categories SET name = ?, color = ?, icon = ?, parent_id = ? WHERE id = ?',
    ).run(input.name, input.color, input.icon, parentId, category.id)
    touchLedger(ledgerId)
  })()

  res.json(ledgerResponse(ledgerId))
})

ledgersRouter.delete('/:id/categories/:categoryId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(
    access.canManageCategories,
    '当前权限不足，无法管理分类',
  )
  const ledgerId = access.ledger.id
  const category = getCategoryRow(ledgerId, String(req.params.categoryId))

  const child = db
    .prepare('SELECT id FROM ledger_categories WHERE parent_id = ? LIMIT 1')
    .get(category.id) as { id: string } | undefined
  const billRows = db
    .prepare('SELECT payers FROM bills WHERE ledger_id = ?')
    .all(ledgerId) as Array<{ payers: string }>
  const used = billRows.some((row) =>
    parseJson<BillPaymentDetailStored[]>(row.payers, []).some(
      (entry) => entry.categoryId === category.id,
    ),
  )
  if (child || used) {
    throw new ApiError(
      400,
      'CATEGORY_IN_USE',
      '该分类下还有账目或子分类，无法删除',
    )
  }

  db.transaction(() => {
    db.prepare('DELETE FROM ledger_categories WHERE id = ?').run(category.id)
    touchLedger(ledgerId)
  })()

  res.json(ledgerResponse(ledgerId))
})

// ======================= 账目 =======================

function buildBillFields(
  ledgerId: string,
  input: import('zod').z.infer<typeof billSchema>,
) {
  const amountCents = toCents(input.amount)
  const memberIds = getLedgerMemberIds(ledgerId)
  const paymentDetails: BillPaymentDetailStored[] = input.paymentDetails.map((entry) => {
    getCategoryRow(ledgerId, entry.categoryId)
    if (entry.memberId != null && !memberIds.has(entry.memberId)) {
      throw new ApiError(400, 'INVALID_MEMBER', '付款人不存在')
    }
    if (entry.memberId != null && !entry.paidAt) {
      throw new ApiError(400, 'INVALID_INPUT', '请填写付款日期')
    }
    return {
      id: randomUUID(),
      categoryId: entry.categoryId,
      memberId: entry.memberId ?? null,
      amountCents: toCents(entry.amount),
      paidAt: entry.memberId != null ? (entry.paidAt ?? null) : null,
    }
  })
  const paymentTotal = paymentDetails.reduce((sum, entry) => sum + entry.amountCents, 0)
  if (paymentTotal !== amountCents) {
    throw new ApiError(400, 'INVALID_INPUT', '付款明细金额合计需等于账目金额')
  }

  const bearerSeen = new Set<string>()
  const bearerDetails: BillBearerDetailStored[] = input.bearerDetails.map((entry) => {
    if (!memberIds.has(entry.memberId)) {
      throw new ApiError(400, 'INVALID_MEMBER', '承担人不存在')
    }
    if (bearerSeen.has(entry.memberId)) {
      throw new ApiError(400, 'INVALID_MEMBER', '承担人不能重复')
    }
    bearerSeen.add(entry.memberId)
    return { memberId: entry.memberId, amountCents: toCents(entry.amount) }
  })
  const bearerTotal = bearerDetails.reduce((sum, entry) => sum + entry.amountCents, 0)
  if (bearerTotal !== amountCents) {
    throw new ApiError(400, 'INVALID_INPUT', '承担明细金额合计需等于账目金额')
  }

  return {
    title: input.title,
    amountCents,
    categoryId: paymentDetails[0]!.categoryId,
    date: input.date,
    paymentDetails,
    bearerDetails,
    note: input.note.trim(),
    attachments: resolveAttachments(ledgerId, input.attachments),
  }
}

ledgersRouter.post('/:id/bills', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理账目')
  const ledgerId = access.ledger.id
  const input = billSchema.parse(req.body)
  const fields = buildBillFields(ledgerId, input)
  const now = Date.now()
  const billId = randomUUID()
  const createdBy = currentMemberId(ledgerId, req.user!)

  db.transaction(() => {
    db.prepare(
      `INSERT INTO bills
        (id, ledger_id, title, amount_cents, category_id, date, payers,
         bearer_ids, bearer_weights, note, attachments, created_by, created_at, updated_at)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    ).run(
      billId,
      ledgerId,
      fields.title,
      fields.amountCents,
      fields.categoryId,
      fields.date,
      JSON.stringify(fields.paymentDetails),
      JSON.stringify(fields.bearerDetails),
      null,
      fields.note,
      JSON.stringify(fields.attachments),
      createdBy,
      now,
      now,
    )
    touchLedger(ledgerId, now)
  })()

  res.status(201).json(ledgerResponse(ledgerId))
})

ledgersRouter.patch('/:id/bills/:billId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理账目')
  const ledgerId = access.ledger.id
  const input = billSchema.parse(req.body)
  const bill = getBillRow(ledgerId, String(req.params.billId))
  const fields = buildBillFields(ledgerId, input)
  const now = Date.now()

  db.transaction(() => {
    db.prepare(
      `UPDATE bills SET
         title = ?, amount_cents = ?, category_id = ?, date = ?, payers = ?,
         bearer_ids = ?, bearer_weights = ?, note = ?, attachments = ?, updated_at = ?
       WHERE id = ?`,
    ).run(
      fields.title,
      fields.amountCents,
      fields.categoryId,
      fields.date,
      JSON.stringify(fields.paymentDetails),
      JSON.stringify(fields.bearerDetails),
      null,
      fields.note,
      JSON.stringify(fields.attachments),
      now,
      bill.id,
    )
    touchLedger(ledgerId, now)
  })()

  res.json(ledgerResponse(ledgerId))
})

ledgersRouter.delete('/:id/bills/:billId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理账目')
  const ledgerId = access.ledger.id
  const bill = getBillRow(ledgerId, String(req.params.billId))
  db.transaction(() => {
    db.prepare('DELETE FROM bills WHERE id = ?').run(bill.id)
    touchLedger(ledgerId)
  })()
  res.json(ledgerResponse(ledgerId))
})

// ======================= 转账记录（结算） =======================

function buildSettlementFields(
  ledgerId: string,
  input: import('zod').z.infer<typeof settlementSchema>,
) {
  if (input.fromMemberId === input.toMemberId) {
    throw new ApiError(400, 'INVALID_SETTLEMENT', '转账人与收款人不能是同一成员')
  }
  getMemberRow(ledgerId, input.fromMemberId)
  getMemberRow(ledgerId, input.toMemberId)
  return {
    fromMemberId: input.fromMemberId,
    toMemberId: input.toMemberId,
    amountCents: toCents(input.amount),
    date: input.date,
    note: input.note.trim(),
    attachments: resolveAttachments(ledgerId, input.attachments),
  }
}

ledgersRouter.post('/:id/settlements', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理转账记录')
  const ledgerId = access.ledger.id
  const input = settlementSchema.parse(req.body)
  const fields = buildSettlementFields(ledgerId, input)
  const now = Date.now()
  const settlementId = randomUUID()
  const createdBy = currentMemberId(ledgerId, req.user!)

  db.transaction(() => {
    db.prepare(
      `INSERT INTO settlements
        (id, ledger_id, from_member_id, to_member_id, amount_cents, date, note, attachments,
         created_by, created_at, updated_at)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    ).run(
      settlementId,
      ledgerId,
      fields.fromMemberId,
      fields.toMemberId,
      fields.amountCents,
      fields.date,
      fields.note,
      JSON.stringify(fields.attachments),
      createdBy,
      now,
      now,
    )
    touchLedger(ledgerId, now)
  })()

  res.status(201).json(ledgerResponse(ledgerId))
})

ledgersRouter.patch('/:id/settlements/:settlementId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理转账记录')
  const ledgerId = access.ledger.id
  const input = settlementSchema.parse(req.body)
  const settlement = getSettlementRow(ledgerId, String(req.params.settlementId))
  const fields = buildSettlementFields(ledgerId, input)
  const now = Date.now()

  db.transaction(() => {
    db.prepare(
      `UPDATE settlements SET
         from_member_id = ?, to_member_id = ?, amount_cents = ?, date = ?, note = ?,
         attachments = ?, updated_at = ?
       WHERE id = ?`,
    ).run(
      fields.fromMemberId,
      fields.toMemberId,
      fields.amountCents,
      fields.date,
      fields.note,
      JSON.stringify(fields.attachments),
      now,
      settlement.id,
    )
    touchLedger(ledgerId, now)
  })()

  res.json(ledgerResponse(ledgerId))
})

ledgersRouter.delete('/:id/settlements/:settlementId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理转账记录')
  const ledgerId = access.ledger.id
  const settlement = getSettlementRow(ledgerId, String(req.params.settlementId))
  db.transaction(() => {
    db.prepare('DELETE FROM settlements WHERE id = ?').run(settlement.id)
    touchLedger(ledgerId)
  })()
  res.json(ledgerResponse(ledgerId))
})
