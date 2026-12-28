import { existsSync, mkdirSync, unlinkSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { db, dataDir } from '../db.js'
import { ApiError } from '../errors.js'
import { nextId } from '../snowflake.js'
import { buildLedgerJson, getLedgerRow, touchLedger } from './data.js'
import { buildImportPlan } from './ebillPlan.js'
import {
  IMPORT_SECTIONS,
  type EbillImportMode,
  type ImportDecision,
  type ImportDecisions,
  type ImportSectionKey,
  type ParsedEbill,
} from './ebillTypes.js'
import type { ImportPlan, PlanItem } from './ebillPlan.js'
import type { BillRow, CategoryRow, MemberRow, SettlementRow } from './types.js'

export interface EbillImportOptions {
  decisions?: ImportDecisions
  mode: EbillImportMode
  targetLedgerId?: string
  bindMemberId: string
  userId: string
}

function fail(code: string, message: string): never {
  throw new ApiError(400, code, message)
}

function toCents(amount: number): number {
  return Math.round(amount * 100)
}

function normalizeKey(value: string): string {
  return value.trim().replace(/\s+/g, ' ').toLowerCase()
}

function requireRef(value: string | undefined | null, label: string): string {
  if (!value) fail('INVALID_DECISION', `最终账本缺少引用的${label}，请调整决策`)
  return value
}

function parseArr<T>(raw: string | null | undefined): T[] {
  if (!raw) return []
  try {
    const parsed = JSON.parse(raw) as T[]
    return Array.isArray(parsed) ? parsed : []
  } catch {
    return []
  }
}

/** 把导入包写入数据库，返回新/更新后的账本 ID；decisions 决定每条记录的最终去留 */
export function importEbill(parsed: ParsedEbill, options: EbillImportOptions): string {
  const { data, files } = parsed
  const { mode, targetLedgerId, bindMemberId, userId, decisions } = options
  if (!data.members.some((m) => m.id === bindMemberId)) {
    fail('INVALID_BIND_MEMBER', '所选导入人绑定的成员不存在于文件中')
  }
  if (mode !== 'new' && mode !== 'replace' && mode !== 'merge') {
    fail('INVALID_IMPORT_MODE', '不支持的导入模式')
  }
  let ledgerId: string
  if (mode === 'new') {
    ledgerId = nextId()
  } else {
    if (!targetLedgerId) fail('INVALID_TARGET_LEDGER', '请选择目标账本')
    const existing = getLedgerRow(targetLedgerId)
    if (existing.created_by !== userId) {
      fail('FORBIDDEN', '只能覆盖或合并所有权属于当前用户的账本')
    }
    ledgerId = targetLedgerId
  }

  const now = Date.now()
  const uploadsDir = path.join(dataDir, 'uploads')
  mkdirSync(uploadsDir, { recursive: true })
  const writtenFiles: string[] = []
  const isNew = mode === 'new'

  // 读取目标账本现有数据（用于按决策删除 / 覆盖 / 复用）
  const existingBills = isNew
    ? []
    : (db.prepare('SELECT * FROM bills WHERE ledger_id = ? ORDER BY rowid ASC').all(ledgerId) as BillRow[])
  const existingSettlements = isNew
    ? []
    : (db.prepare('SELECT * FROM settlements WHERE ledger_id = ? ORDER BY rowid ASC').all(ledgerId) as SettlementRow[])
  const existingMembers = isNew
    ? []
    : (db.prepare('SELECT * FROM ledger_members WHERE ledger_id = ? ORDER BY rowid ASC').all(ledgerId) as MemberRow[])
  const existingCategories = isNew
    ? []
    : (db.prepare('SELECT * FROM ledger_categories WHERE ledger_id = ? ORDER BY rowid ASC').all(ledgerId) as CategoryRow[])
  const existingFolders = isNew
    ? []
    : (db
        .prepare('SELECT id, name, created_at FROM ledger_attachment_folders WHERE ledger_id = ? ORDER BY rowid ASC')
        .all(ledgerId) as Array<{ id: string; name: string; created_at: number }>)
  const existingUploads = isNew
    ? []
    : (db
        .prepare(
          `SELECT la.upload_id AS id, la.name, la.folder_id, la.created_at, la.updated_at,
                  u.type, u.size, u.sha256, u.path
           FROM ledger_attachments la JOIN uploads u ON u.id = la.upload_id
           WHERE la.ledger_id = ? ORDER BY la.rowid ASC`,
        )
        .all(ledgerId) as Array<{
        id: string
        name: string
        folder_id: string | null
        created_at: number
        updated_at: number
        type: string
        size: number
        sha256: string | null
        path: string
      }>)

  const plan: ImportPlan = buildImportPlan({
    parsed,
    mode,
    targetLedgerId: isNew ? undefined : ledgerId,
    targetLedger: isNew ? undefined : buildLedgerJson(ledgerId),
    targetFolders: existingFolders.map((f) => ({ id: f.id, name: f.name, createdAt: f.created_at })),
    targetAttachments: existingUploads.map((u) => ({
      id: u.id,
      name: u.name,
      type: u.type,
      size: u.size,
      sha256: u.sha256 ?? '',
      folderId: u.folder_id,
      file: '',
      createdAt: u.created_at,
      updatedAt: u.updated_at,
    })),
    bindMemberId,
    targetLedgers: [],
    decisions,
  })

  // 决策映射：matched 行的 existing 与 incoming 共享同一决策
  const decisionMap: Record<ImportSectionKey, Map<string, ImportDecision>> = {
    bills: new Map(),
    settlements: new Map(),
    members: new Map(),
    categories: new Map(),
    attachmentFolders: new Map(),
    attachments: new Map(),
  }
  for (const section of IMPORT_SECTIONS) {
    for (const item of plan.sections[section]) {
      decisionMap[section].set(item.key, item.decision)
      if (item.existing) {
        decisionMap[section].set(`existing:${String(item.existing.id)}`, item.decision)
      }
    }
  }
  const incomingDecision = (section: ImportSectionKey, index: number): ImportDecision =>
    decisionMap[section].get(`incoming:${index}`) ?? 'keep'
  const existingDecision = (section: ImportSectionKey, id: string): ImportDecision =>
    decisionMap[section].get(`existing:${id}`) ?? 'keep'
  const incomingItem = (section: ImportSectionKey, index: number): PlanItem | undefined =>
    plan.sections[section].find((item: PlanItem) => item.key === `incoming:${index}`)

  // ---------- 预校验（不写库） ----------
  const bindIndex = data.members.findIndex((m) => m.id === bindMemberId)
  if (bindIndex < 0) fail('INVALID_BIND_MEMBER', '所选导入人绑定的成员不存在于文件中')

  const droppedBillIds = new Set(existingBills.filter((b) => existingDecision('bills', b.id) === 'drop').map((b) => b.id))
  const overwrittenBillIds = new Set(
    plan.sections.bills
      .filter((i) => i.existing && i.incoming && i.decision === 'take')
      .map((i) => String(i.existing!.id)),
  )
  const droppedSettlementIds = new Set(
    existingSettlements.filter((s) => existingDecision('settlements', s.id) === 'drop').map((s) => s.id),
  )
  const overwrittenSettlementIds = new Set(
    plan.sections.settlements
      .filter((i) => i.existing && i.incoming && i.decision === 'take')
      .map((i) => String(i.existing!.id)),
  )
  const droppedMemberIds = new Set(
    existingMembers.filter((m) => existingDecision('members', m.id) === 'drop').map((m) => m.id),
  )
  const droppedCategoryIds = new Set(
    existingCategories.filter((c) => existingDecision('categories', c.id) === 'drop').map((c) => c.id),
  )
  const droppedFolderIds = new Set(
    existingFolders.filter((f) => existingDecision('attachmentFolders', f.id) === 'drop').map((f) => f.id),
  )
  const droppedAttachmentIds = new Set(
    existingUploads.filter((u) => existingDecision('attachments', u.id) === 'drop').map((u) => u.id),
  )

  const memberNameOf = (id: string) => existingMembers.find((m) => m.id === id)?.name ?? id
  const categoryNameOf = (id: string) => existingCategories.find((c) => c.id === id)?.name ?? id

  // 保留下来的现有账目 / 结算不能引用将被删除的成员、分类或附件
  const survivingBills = existingBills.filter(
    (b) => !droppedBillIds.has(b.id) && !overwrittenBillIds.has(b.id),
  )
  for (const b of survivingBills) {
    if (droppedCategoryIds.has(b.category_id)) {
      fail('INVALID_DECISION', `账目「${b.title}」引用的分类「${categoryNameOf(b.category_id)}」被删除，请保留该分类或删除账目`)
    }
    for (const payer of parseArr<{ categoryId?: string; memberId?: string | null }>(b.payers)) {
      if (payer.categoryId && droppedCategoryIds.has(payer.categoryId)) {
        fail('INVALID_DECISION', `账目「${b.title}」引用的分类「${categoryNameOf(payer.categoryId)}」被删除，请调整决策`)
      }
      if (payer.memberId && droppedMemberIds.has(payer.memberId)) {
        fail('INVALID_DECISION', `账目「${b.title}」的付款成员「${memberNameOf(payer.memberId)}」被删除，请调整决策`)
      }
    }
    for (const bearer of parseArr<{ memberId?: string }>(b.bearer_ids)) {
      if (bearer.memberId && droppedMemberIds.has(bearer.memberId)) {
        fail('INVALID_DECISION', `账目「${b.title}」的承担成员「${memberNameOf(bearer.memberId)}」被删除，请调整决策`)
      }
    }
    if (b.created_by && droppedMemberIds.has(b.created_by)) {
      fail('INVALID_DECISION', `账目「${b.title}」的记录人「${memberNameOf(b.created_by)}」被删除，请调整决策`)
    }
    for (const att of parseArr<{ id?: string }>(b.attachments)) {
      if (att.id && droppedAttachmentIds.has(att.id)) {
        fail('INVALID_DECISION', `账目「${b.title}」引用的附件被删除，请保留对应附件或删除账目`)
      }
    }
  }
  const survivingSettlements = existingSettlements.filter(
    (s) => !droppedSettlementIds.has(s.id) && !overwrittenSettlementIds.has(s.id),
  )
  for (const s of survivingSettlements) {
    for (const mid of [s.from_member_id, s.to_member_id, s.created_by]) {
      if (mid && droppedMemberIds.has(mid)) {
        fail('INVALID_DECISION', `结算记录引用的成员「${memberNameOf(mid)}」被删除，请调整决策`)
      }
    }
    for (const att of parseArr<{ id?: string }>(s.attachments)) {
      if (att.id && droppedAttachmentIds.has(att.id)) {
        fail('INVALID_DECISION', '结算记录引用的附件被删除，请保留对应附件或删除结算记录')
      }
    }
  }

  // 现有所有者成员不能被删除（replace 模式下由所选绑定成员接管所有权）
  const currentOwner = existingMembers.find((m) => m.role === 'owner')
  if (currentOwner && droppedMemberIds.has(currentOwner.id) && mode !== 'replace') {
    fail('INVALID_DECISION', `不能删除账本所有者成员「${currentOwner.name}」`)
  }

  // 导入人绑定校验：new/replace 下所选绑定成员必须被最终账本采用
  if (mode !== 'merge') {
    const bindMember = data.members[bindIndex]!
    const existingMatch = !isNew
      ? existingMembers.find((m) => normalizeKey(m.name) === normalizeKey(bindMember.name))
      : undefined
    const existingResolved = existingMatch ? existingDecision('members', existingMatch.id) !== 'drop' : false
    const incomingResolved = incomingDecision('members', bindIndex) === 'take'
    if (!existingResolved && !incomingResolved) {
      fail('INVALID_BIND_MEMBER', '导入人绑定的成员未被采用，无法完成导入')
    }
  }

  try {
    db.transaction(() => {
      // ---------- 1. 删除被 drop 的现有记录与被覆盖的账目 / 结算 ----------
      for (const b of existingBills) {
        if (droppedBillIds.has(b.id) || overwrittenBillIds.has(b.id)) {
          db.prepare('DELETE FROM bills WHERE id = ?').run(b.id)
        }
      }
      for (const s of existingSettlements) {
        if (droppedSettlementIds.has(s.id) || overwrittenSettlementIds.has(s.id)) {
          db.prepare('DELETE FROM settlements WHERE id = ?').run(s.id)
        }
      }
      for (const u of existingUploads) {
        if (!droppedAttachmentIds.has(u.id)) continue
        db.prepare('DELETE FROM ledger_attachments WHERE ledger_id = ? AND upload_id = ?').run(ledgerId, u.id)
        const used = db.prepare('SELECT COUNT(*) AS count FROM ledger_attachments WHERE upload_id = ?').get(u.id) as { count: number }
        if (used.count === 0) {
          db.prepare('DELETE FROM uploads WHERE id = ?').run(u.id)
          const file = path.join(uploadsDir, path.basename(u.path))
          if (existsSync(file)) {
            unlinkSync(file)
            writtenFiles.push(file)
          }
        }
      }
      for (const f of existingFolders) {
        if (!droppedFolderIds.has(f.id)) continue
        db.prepare('UPDATE ledger_attachments SET folder_id = NULL WHERE ledger_id = ? AND folder_id = ?').run(ledgerId, f.id)
        db.prepare('DELETE FROM ledger_attachment_folders WHERE id = ?').run(f.id)
      }
      // 分类自引用 parent_id 为 RESTRICT：只解除指向被删除分类的父子关系
      for (const c of existingCategories) {
        if (droppedCategoryIds.has(c.id)) {
          db.prepare('UPDATE ledger_categories SET parent_id = NULL WHERE ledger_id = ? AND parent_id = ?').run(ledgerId, c.id)
        }
      }
      for (const c of existingCategories) {
        if (droppedCategoryIds.has(c.id)) {
          db.prepare('DELETE FROM ledger_categories WHERE id = ?').run(c.id)
        }
      }
      for (const m of existingMembers) {
        if (droppedMemberIds.has(m.id)) {
          db.prepare('DELETE FROM ledger_members WHERE id = ?').run(m.id)
        }
      }

      // ---------- 2. 账本本身 ----------
      if (isNew) {
        db.prepare(
          `INSERT INTO ledgers (id, name, description, color, created_by, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?)`,
        ).run(ledgerId, data.ledger.name, data.ledger.description, data.ledger.color, userId, now, now)
      } else if (mode === 'replace') {
        db.prepare('UPDATE ledgers SET name = ?, description = ?, color = ?, updated_at = ? WHERE id = ?')
          .run(data.ledger.name, data.ledger.description, data.ledger.color, now, ledgerId)
      }

      // ---------- 3. 成员 ----------
      const memberMap = new Map<string, string>()
      const existingMemberByName = new Map(existingMembers.map((m) => [normalizeKey(m.name), m]))
      const insertMember = db.prepare(
        `INSERT INTO ledger_members (id, ledger_id, name, user_id, role, permission, joined_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)`,
      )
      const clearOwnerRole = db.prepare(
        "UPDATE ledger_members SET role = 'member' WHERE ledger_id = ? AND id != ? AND role = 'owner'",
      )
      const clearUserBinding = db.prepare(
        'UPDATE ledger_members SET user_id = NULL WHERE ledger_id = ? AND id != ? AND user_id = ?',
      )
      const setOwnerStmt = db.prepare(
        "UPDATE ledger_members SET user_id = ?, role = 'owner', permission = 'admin' WHERE id = ?",
      )
      const setLedgerOwner = db.prepare('UPDATE ledgers SET created_by = ? WHERE id = ?')
      const makeOwner = (memberId: string) => {
        clearOwnerRole.run(ledgerId, memberId)
        clearUserBinding.run(ledgerId, memberId, userId)
        setOwnerStmt.run(userId, memberId)
        setLedgerOwner.run(userId, ledgerId)
      }

      for (let i = 0; i < data.members.length; i++) {
        const m = data.members[i]!
        const decision = incomingDecision('members', i)
        const existing = !isNew ? existingMemberByName.get(normalizeKey(m.name)) : undefined
        if (existing) {
          const ed = existingDecision('members', existing.id)
          if (ed === 'drop') continue
          memberMap.set(m.id, existing.id)
          if (ed === 'take') {
            db.prepare('UPDATE ledger_members SET name = ?, permission = ? WHERE id = ?').run(
              m.name,
              m.permission,
              existing.id,
            )
          }
          if (mode !== 'merge' && m.id === bindMemberId) makeOwner(existing.id)
          continue
        }
        if (decision !== 'take') continue
        const targetId = nextId()
        insertMember.run(targetId, ledgerId, m.name, null, 'member', m.permission, m.joinedAt || now)
        if (mode !== 'merge' && m.id === bindMemberId) makeOwner(targetId)
        memberMap.set(m.id, targetId)
      }
      if (mode !== 'merge') {
        const ownerId = requireRef(memberMap.get(bindMemberId), '绑定成员')
        makeOwner(ownerId)
      }
      const ownerMemberId =
        (db.prepare("SELECT id FROM ledger_members WHERE ledger_id = ? AND role = 'owner' ORDER BY rowid LIMIT 1").get(ledgerId) as
          | { id: string }
          | undefined)?.id ??
        memberMap.get(bindMemberId) ??
        ''
      if (!ownerMemberId) fail('INVALID_DECISION', '最终账本缺少所有者成员')

      // ---------- 4. 分类（父级优先） ----------
      const categoryMap = new Map<string, string>()
      const sourceCategories = new Map(data.categories.map((c) => [c.id, c]))
      const categoryDepth = (id: string): number => {
        let depth = 0
        let cursor: string | null = id
        const seen = new Set<string>()
        while (cursor && !seen.has(cursor)) {
          seen.add(cursor)
          const c = sourceCategories.get(cursor)
          if (!c) break
          depth += 1
          cursor = c.parentId
        }
        return depth
      }
      const categoryOrder = data.categories
        .map((c, index) => ({ c, index, depth: categoryDepth(c.id) }))
        .sort((a, b) => a.depth - b.depth)
      const insertCategory = db.prepare(
        `INSERT INTO ledger_categories (id, ledger_id, name, color, icon, parent_id)
         VALUES (?, ?, ?, ?, ?, ?)`,
      )
      for (const { c, index } of categoryOrder) {
        const item = incomingItem('categories', index)
        const existingId = item?.existing ? String(item.existing.id) : null
        const existingAlive = !!existingId && !droppedCategoryIds.has(existingId)
        if (existingAlive) {
          categoryMap.set(c.id, existingId!)
          continue
        }
        if (incomingDecision('categories', index) !== 'take') continue
        const targetId = nextId()
        const parentId = c.parentId ? (categoryMap.get(c.parentId) ?? null) : null
        insertCategory.run(targetId, ledgerId, c.name, c.color, c.icon ?? '', parentId)
        categoryMap.set(c.id, targetId)
      }
      // 被采用（覆盖或新建）的分类统一更新字段与父级
      for (const { c, index } of categoryOrder) {
        if (incomingDecision('categories', index) !== 'take') continue
        const targetId = categoryMap.get(c.id)
        if (!targetId) continue
        const parentId = c.parentId ? (categoryMap.get(c.parentId) ?? null) : null
        db.prepare('UPDATE ledger_categories SET name = ?, color = ?, icon = ?, parent_id = ? WHERE id = ?').run(
          c.name,
          c.color,
          c.icon ?? '',
          parentId,
          targetId,
        )
      }

      // ---------- 5. 附件夹 ----------
      const folderMap = new Map<string, string>()
      const insertFolder = db.prepare(
        `INSERT INTO ledger_attachment_folders (id, ledger_id, name, created_at) VALUES (?, ?, ?, ?)`,
      )
      for (let i = 0; i < data.attachmentFolders.length; i++) {
        const f = data.attachmentFolders[i]!
        const item = incomingItem('attachmentFolders', i)
        const existingId = item?.existing ? String(item.existing.id) : null
        const existingAlive = !!existingId && !droppedFolderIds.has(existingId)
        const decision = incomingDecision('attachmentFolders', i)
        if (existingAlive) {
          if (decision === 'drop') continue
          folderMap.set(f.id, existingId!)
          if (decision === 'take') {
            db.prepare('UPDATE ledger_attachment_folders SET name = ? WHERE id = ?').run(f.name, existingId)
          }
          continue
        }
        if (decision !== 'take') continue
        const targetId = nextId()
        insertFolder.run(targetId, ledgerId, f.name, f.createdAt || now)
        folderMap.set(f.id, targetId)
      }

      // ---------- 6. 附件 ----------
      const attachmentMap = new Map<string, string>()
      const insertUpload = db.prepare(
        `INSERT INTO uploads (id, name, type, size, path, uploaded_by, created_at, sha256)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      const insertLa = db.prepare(
        `INSERT OR IGNORE INTO ledger_attachments (ledger_id, upload_id, name, folder_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)`,
      )
      const updateLa = db.prepare(
        `UPDATE ledger_attachments SET name = ?, folder_id = ?, updated_at = ?
         WHERE ledger_id = ? AND upload_id = ?`,
      )
      const shaToUpload = new Map<string, string>()
      for (const u of existingUploads) {
        if (u.sha256 && !droppedAttachmentIds.has(u.id)) shaToUpload.set(u.sha256, u.id)
      }
      for (let i = 0; i < data.attachments.length; i++) {
        const a = data.attachments[i]!
        const decision = incomingDecision('attachments', i)
        const item = incomingItem('attachments', i)
        const existingId = item?.existing ? String(item.existing.id) : null
        const existingAlive = !!existingId && !droppedAttachmentIds.has(existingId)
        const folderId = a.folderId ? (folderMap.get(a.folderId) ?? null) : null
        if (existingAlive) {
          if (decision === 'drop') continue
          attachmentMap.set(a.id, existingId!)
          if (decision === 'take') {
            updateLa.run(a.name, folderId, a.updatedAt || now, ledgerId, existingId)
          }
          continue
        }
        if (decision !== 'take') continue
        const bytes = files.get(a.file)
        if (!bytes) fail('INVALID_EBILL', `缺少附件文件：${a.file}`)
        let uploadId = shaToUpload.get(a.sha256)
        if (!uploadId) {
          uploadId = nextId()
          const filePath = path.join(uploadsDir, uploadId)
          writeFileSync(filePath, bytes)
          writtenFiles.push(filePath)
          insertUpload.run(
            uploadId,
            a.name,
            a.type || 'application/octet-stream',
            bytes.length,
            uploadId,
            userId,
            a.createdAt || now,
            a.sha256,
          )
          shaToUpload.set(a.sha256, uploadId)
        }
        attachmentMap.set(a.id, uploadId)
        insertLa.run(ledgerId, uploadId, a.name, folderId, a.createdAt || now, a.updatedAt || now)
      }

      // ---------- 7. 账目（采用导入：覆盖匹配项或新增） ----------
      const insertBill = db.prepare(
        `INSERT INTO bills (
           id, ledger_id, title, amount_cents, category_id, date, payer_id, paid_at,
           bearer_ids, bearer_weights, note, attachments, created_by, created_at, updated_at,
           payer_ids, payer_weights, payers
         ) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, ?, NULL, ?, ?, ?, ?, ?, '[]', NULL, ?)`,
      )
      for (let i = 0; i < data.bills.length; i++) {
        if (incomingDecision('bills', i) !== 'take') continue
        const b = data.bills[i]!
        const item = incomingItem('bills', i)
        const billId = item?.existing ? String(item.existing.id) : nextId()
        const paymentDetails = b.paymentDetails.map((p) => ({
          id: nextId(),
          categoryId: requireRef(categoryMap.get(p.categoryId), `分类 ${p.categoryId}`),
          memberId: p.memberId ? requireRef(memberMap.get(p.memberId), `成员 ${p.memberId}`) : null,
          amountCents: toCents(p.amount),
          paidAt: p.paidAt ?? null,
        }))
        const bearerDetails = b.bearerDetails.map((d) => ({
          memberId: requireRef(memberMap.get(d.memberId), `成员 ${d.memberId}`),
          amountCents: toCents(d.amount),
        }))
        const billAttachments = (b.attachments ?? []).map((id) => ({
          id: requireRef(attachmentMap.get(id), `附件 ${id}`),
        }))
        insertBill.run(
          billId,
          ledgerId,
          b.title,
          toCents(b.amount),
          paymentDetails[0]?.categoryId ?? '',
          b.date,
          JSON.stringify(bearerDetails),
          b.note ?? '',
          JSON.stringify(billAttachments),
          memberMap.get(b.createdBy) ?? memberMap.get(bindMemberId) ?? ownerMemberId,
          b.createdAt || now,
          b.updatedAt || now,
          JSON.stringify(paymentDetails),
        )
      }

      // ---------- 8. 结算 ----------
      const insertSettlement = db.prepare(
        `INSERT INTO settlements (
           id, ledger_id, from_member_id, to_member_id, amount_cents, date,
           note, attachments, created_by, created_at, updated_at
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      for (let i = 0; i < data.settlements.length; i++) {
        if (incomingDecision('settlements', i) !== 'take') continue
        const s = data.settlements[i]!
        const item = incomingItem('settlements', i)
        const settlementId = item?.existing ? String(item.existing.id) : nextId()
        const attachments = (s.attachments ?? []).map((id) => ({
          id: requireRef(attachmentMap.get(id), `附件 ${id}`),
        }))
        insertSettlement.run(
          settlementId,
          ledgerId,
          requireRef(memberMap.get(s.fromMemberId), `成员 ${s.fromMemberId}`),
          requireRef(memberMap.get(s.toMemberId), `成员 ${s.toMemberId}`),
          toCents(s.amount),
          s.date,
          s.note ?? '',
          JSON.stringify(attachments),
          memberMap.get(s.createdBy) ?? memberMap.get(bindMemberId) ?? ownerMemberId,
          s.createdAt || now,
          s.updatedAt || now,
        )
      }

      touchLedger(ledgerId, now)
    })()
  } catch (error) {
    // 事务回滚后清理本次新写入的磁盘文件
    for (const file of writtenFiles) {
      if (existsSync(file)) unlinkSync(file)
    }
    if (error instanceof ApiError) throw error
    throw new ApiError(400, 'INVALID_DECISION', `导入失败：${error instanceof Error ? error.message : '决策存在冲突'}`)
  }

  return ledgerId
}
