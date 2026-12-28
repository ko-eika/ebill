import type { LedgerJson } from './types.js'
import {
  type EbillAttachment,
  type EbillBill,
  type EbillImportMode,
  type EbillMember,
  type EbillSettlement,
  type ImportDecision,
  type ImportDecisions,
  type ImportSectionKey,
  type ParsedEbill,
} from './ebillTypes.js'

export type PlanStatus = 'unchanged' | 'added' | 'modified' | 'removed' | 'conflict'

export interface PlanItem {
  key: string
  decision: ImportDecision
  suggestedDecision: ImportDecision
  status: PlanStatus
  existing?: Record<string, unknown>
  incoming?: Record<string, unknown>
  diffFields: string[]
}

export interface EntityCount {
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
  totals: { before: EntityCount; after: EntityCount; delta: EntityCount }
  sections: Record<ImportSectionKey, PlanItem[]>
  warnings: string[]
}

function normalize(value: string | undefined | null): string {
  return (value ?? '').trim().replace(/\s+/g, ' ').toLowerCase()
}

function toCents(amount: number): number {
  return Math.round(amount * 100)
}

const billKey = (b: { title: string; amount: number; date: string }) =>
  `${normalize(b.date)}|${toCents(b.amount)}|${normalize(b.title)}`

const settlementKey = (s: {
  date: string
  amount: number
  fromMemberId: string
  toMemberId: string
}, names: (id: string) => string) =>
  `${normalize(s.date)}|${toCents(s.amount)}|${normalize(names(s.fromMemberId))}|${normalize(names(s.toMemberId))}`

const categoryPath = <T extends { id: string; name: string; parentId: string | null }>(
  item: T,
  byId: Map<string, T>,
): string => {
  const parts: string[] = []
  let cursor: string | null = item.id
  const seen = new Set<string>()
  while (cursor && !seen.has(cursor)) {
    seen.add(cursor)
    const c = byId.get(cursor)
    if (!c) break
    parts.unshift(normalize(c.name))
    cursor = c.parentId
  }
  return parts.join('\u0000')
}

const IGNORED_DIFF_FIELDS = new Set(['id', 'boundUser', 'createdByName', 'createdBy'])

function diffFieldsOf(
  existing: Record<string, unknown> | undefined,
  incoming: Record<string, unknown> | undefined,
): string[] {
  if (!existing || !incoming) return []
  const keys = new Set([...Object.keys(existing), ...Object.keys(incoming)])
  keys.forEach((k) => { if (IGNORED_DIFF_FIELDS.has(k)) keys.delete(k) })
  const fields: string[] = []
  for (const key of keys) {
    const a = JSON.stringify(existing[key] ?? null)
    const b = JSON.stringify(incoming[key] ?? null)
    if (a !== b) fields.push(key)
  }
  return fields
}

function sameContent(
  existing: Record<string, unknown> | undefined,
  incoming: Record<string, unknown> | undefined,
): boolean {
  return diffFieldsOf(existing, incoming).length === 0
}

function emptyCount(): EntityCount {
  return {
    bills: 0,
    settlements: 0,
    members: 0,
    categories: 0,
    attachmentFolders: 0,
    attachments: 0,
    totalAmountCents: 0,
  }
}

function countFromLedger(ledger: LedgerJson): EntityCount {
  return {
    bills: ledger.bills.length,
    settlements: ledger.settlements.length,
    members: ledger.members.length,
    categories: ledger.categories.length,
    attachmentFolders: 0,
    attachments: ledger.bills.reduce((n, b) => n + b.attachments.length, 0) +
      ledger.settlements.reduce((n, s) => n + s.attachments.length, 0),
    totalAmountCents: ledger.bills.reduce((n, b) => n + toCents(b.amount), 0),
  }
}

export interface PlanInput {
  parsed: ParsedEbill
  mode: EbillImportMode
  targetLedgerId?: string
  targetLedger?: LedgerJson
  targetFolders?: Array<{ id: string; name: string; createdAt: number }>
  targetAttachments?: EbillAttachment[]
  targetLedgerName?: string
  bindMemberId: string
  targetLedgers: Array<{ id: string; name: string; updatedAt: number }>
  decisions?: ImportDecisions
}

/** 计算导入计划；不写数据库，纯函数 */
export function buildImportPlan(input: PlanInput): ImportPlan {
  const { parsed, mode, targetLedger, targetFolders, targetLedgerName, bindMemberId, targetLedgers } = input
  const data = parsed.data
  const override = input.decisions ?? {}
  const isNew = mode === 'new' || !targetLedger
  // replace 模式默认最终状态与文件一致：仅现有记录默认删除；merge 默认保留
  const existingOnlySuggested: ImportDecision = mode === 'replace' ? 'drop' : 'keep'

  const targetMembers = targetLedger?.members ?? []
  const memberNames = (id: string) =>
    targetMembers.find((m) => m.id === id)?.name ??
    data.members.find((m) => m.id === id)?.name ??
    ''
  const existingLedgerAttachments = input.targetAttachments ?? []
  const incomingMemberNames = (id: string) => data.members.find((m) => m.id === id)?.name ?? ''
  const incomingAttachmentNames = (ids: string[]) => ids.map((id) => data.attachments.find((a) => a.id === id)?.name ?? id).join(', ')
  const existingAttachmentNames = (ids: string[]) => ids.map((id) => existingLedgerAttachments.find((a) => a.id === id)?.name ?? id).join(', ')
  const billSummary = (b: EbillBill, names: (id: string) => string, attachmentNames: (ids: string[]) => string): Record<string, unknown> => ({
    id: b.id,
    title: b.title,
    amount: b.amount,
    date: b.date,
    note: b.note,
    paymentDetails: b.paymentDetails.map((p) => ({
      categoryId: p.categoryId,
      memberId: p.memberId,
      amount: p.amount,
      paidAt: p.paidAt,
    })),
    bearerDetails: b.bearerDetails,
    attachments: b.attachments,
    attachmentNames: attachmentNames(b.attachments),
    createdBy: b.createdBy,
    createdByName: names(b.createdBy),
  })
  const settlementSummary = (s: EbillSettlement, names: (id: string) => string, attachmentNames: (ids: string[]) => string): Record<string, unknown> => ({
    id: s.id,
    fromMemberId: s.fromMemberId,
    fromMemberName: names(s.fromMemberId),
    toMemberId: s.toMemberId,
    toMemberName: names(s.toMemberId),
    amount: s.amount,
    date: s.date,
    note: s.note,
    attachments: s.attachments,
    attachmentNames: attachmentNames(s.attachments),
  })

  const sections: Record<ImportSectionKey, PlanItem[]> = {
    bills: [],
    settlements: [],
    members: [],
    categories: [],
    attachmentFolders: [],
    attachments: [],
  }
  const warnings: string[] = []

  
  const makeItem = (
    section: ImportSectionKey,
    key: string,
    suggested: ImportDecision,
    existing: Record<string, unknown> | undefined,
    incoming: Record<string, unknown> | undefined,
  ): PlanItem => {
    const decision = override[section]?.[key] ?? suggested
    const diffFields = diffFieldsOf(existing, incoming)
    let status: PlanStatus
    if (existing && incoming) {
      status = sameContent(existing, incoming)
        ? 'unchanged'
        : decision === 'drop'
          ? 'removed'
          : 'conflict'
    } else if (incoming) {
      status = decision === 'keep' ? 'unchanged' : 'added'
    } else {
      status = decision === 'drop' ? 'removed' : 'unchanged'
    }
    return { key, decision, suggestedDecision: suggested, status, existing, incoming, diffFields }
  }

  const decisionOf = (item: PlanItem): ImportDecision => item.decision

  // ---------- 账目 ----------
  const existingBillByKey = new Map<string, EbillBill>()
  for (const b of targetLedger?.bills ?? []) {
    existingBillByKey.set(billKey(b), {
      id: b.id,
      title: b.title,
      amount: b.amount,
      date: b.date,
      paymentDetails: b.paymentDetails.map((p) => ({
        id: p.id,
        categoryId: p.categoryId,
        memberId: p.memberId,
        amount: p.amount,
        paidAt: p.paidAt,
      })),
      bearerDetails: b.bearerDetails,
      note: b.note,
      attachments: b.attachments.map((a) => a.id),
      createdBy: b.createdBy,
      createdAt: b.createdAt,
      updatedAt: b.updatedAt,
    })
  }
  const matchedBills = new Set<string>()
  for (let i = 0; i < data.bills.length; i++) {
    const incoming = data.bills[i]!
    const key = billKey(incoming)
    const existing = existingBillByKey.get(key)
    const inSummary = billSummary(incoming, incomingMemberNames, incomingAttachmentNames)
    const exSummary = existing ? billSummary(existing, memberNames, existingAttachmentNames) : undefined
    const same = sameContent(exSummary, inSummary)
    const suggested: ImportDecision = isNew ? 'take' : existing ? (same ? 'keep' : 'take') : 'take'
    const item = makeItem('bills', `incoming:${i}`, suggested, exSummary, inSummary)
    if (existing && !matchedBills.has(existing.id)) {
      matchedBills.add(existing.id)
      // matched existing displayed in the same row via existing/incoming
    }
    sections.bills.push(item)
  }
  if (!isNew) {
    for (const b of targetLedger?.bills ?? []) {
      if (matchedBills.has(b.id)) continue
      sections.bills.push(
        makeItem(
          'bills',
          `existing:${b.id}`,
          existingOnlySuggested,
          billSummary(
            {
              ...b,
              attachments: b.attachments.map((a) => a.id),
            },
            memberNames,
            existingAttachmentNames,
          ),
          undefined,
        ),
      )
    }
  }

  // ---------- 结算 ----------
  const existingSettlementByKey = new Map<string, EbillSettlement>()
  for (const s of targetLedger?.settlements ?? []) {
    existingSettlementByKey.set(settlementKey(s, memberNames), {
      id: s.id,
      fromMemberId: s.fromMemberId,
      toMemberId: s.toMemberId,
      amount: s.amount,
      date: s.date,
      note: s.note,
      attachments: s.attachments.map((a) => a.id),
      createdBy: s.createdBy,
      createdAt: s.createdAt,
      updatedAt: s.updatedAt,
    })
  }
  const matchedSettlements = new Set<string>()
  for (let i = 0; i < data.settlements.length; i++) {
    const incoming = data.settlements[i]!
    const key = settlementKey(incoming, incomingMemberNames)
    const existing = existingSettlementByKey.get(key)
    const inSummary = settlementSummary(incoming, incomingMemberNames, incomingAttachmentNames)
    const exSummary = existing ? settlementSummary(existing, memberNames, existingAttachmentNames) : undefined
    const same = sameContent(exSummary, inSummary)
    const suggested: ImportDecision = isNew ? 'take' : existing ? (same ? 'keep' : 'take') : 'take'
    if (existing) matchedSettlements.add(existing.id)
    sections.settlements.push(
      makeItem('settlements', `incoming:${i}`, suggested, exSummary, inSummary),
    )
  }
  if (!isNew) {
    for (const s of targetLedger?.settlements ?? []) {
      if (matchedSettlements.has(s.id)) continue
      sections.settlements.push(
        makeItem(
          'settlements',
          `existing:${s.id}`,
          existingOnlySuggested,
          settlementSummary(
            {
              id: s.id,
              fromMemberId: s.fromMemberId,
              toMemberId: s.toMemberId,
              amount: s.amount,
              date: s.date,
              note: s.note,
              attachments: s.attachments.map((a) => a.id),
              createdBy: s.createdBy,
              createdAt: s.createdAt,
              updatedAt: s.updatedAt,
            },
            memberNames,
            existingAttachmentNames,
          ),
          undefined,
        ),
      )
    }
  }

  // ---------- 成员 ----------
  const existingMemberByName = new Map<string, string>()
  for (const m of targetMembers) existingMemberByName.set(normalize(m.name), m.id)
  const matchedMembers = new Set<string>()
  for (let i = 0; i < data.members.length; i++) {
    const m = data.members[i]!
    const existingId = existingMemberByName.get(normalize(m.name))
    const existing = targetMembers.find((x) => x.id === existingId)
    const suggested: ImportDecision = isNew ? 'take' : existing ? 'keep' : 'take'
    if (existing) matchedMembers.add(existing.id)
    sections.members.push(
      makeItem(
        'members',
        `incoming:${i}`,
        suggested,
        existing ? { id: existing.id, name: existing.name, role: existing.role, permission: existing.permission } : undefined,
        { id: m.id, name: m.name, role: m.role, permission: m.permission, boundUser: m.boundUser ?? null },
      ),
    )
  }
  if (!isNew) {
    for (const m of targetMembers) {
      if (matchedMembers.has(m.id)) continue
      sections.members.push(
        makeItem('members', `existing:${m.id}`, existingOnlySuggested, {
          id: m.id,
          name: m.name,
          role: m.role,
          permission: m.permission,
        }, undefined),
      )
    }
  }

  // ---------- 分类 ----------
  const existingCategoryById = new Map(
    (targetLedger?.categories ?? []).map((c) => [c.id, c]),
  )
  const existingCategoryByPath = new Map<string, string>()
  for (const c of targetLedger?.categories ?? []) {
    existingCategoryByPath.set(categoryPath(c, existingCategoryById), c.id)
  }
  const incomingCategoryById = new Map(data.categories.map((c) => [c.id, c]))
  const matchedCategories = new Set<string>()
  for (let i = 0; i < data.categories.length; i++) {
    const c = data.categories[i]!
    const path = categoryPath(c, incomingCategoryById)
    const existingId = existingCategoryByPath.get(path)
    const existing = existingId ? existingCategoryById.get(existingId) : undefined
    const suggested: ImportDecision = isNew ? 'take' : existing ? 'keep' : 'take'
    if (existing) matchedCategories.add(existing.id)
    sections.categories.push(
      makeItem(
        'categories',
        `incoming:${i}`,
        suggested,
        existing ? { id: existing.id, name: existing.name, color: existing.color, icon: existing.icon } : undefined,
        { id: c.id, name: c.name, color: c.color, icon: c.icon },
      ),
    )
  }
  if (!isNew) {
    for (const c of targetLedger?.categories ?? []) {
      if (matchedCategories.has(c.id)) continue
      sections.categories.push(
        makeItem('categories', `existing:${c.id}`, existingOnlySuggested, {
          id: c.id,
          name: c.name,
          color: c.color,
          icon: c.icon,
        }, undefined),
      )
    }
  }

  // ---------- 附件夹 ----------
  const existingFolders = targetFolders ?? []
  const folderByName = new Map<string, (typeof existingFolders)[number]>()
  for (const f of existingFolders) folderByName.set(normalize(f.name), f)
  const matchedFolders = new Set<string>()
  for (let i = 0; i < data.attachmentFolders.length; i++) {
    const f = data.attachmentFolders[i]!
    const existing = folderByName.get(normalize(f.name))
    const suggested: ImportDecision = isNew ? 'take' : existing ? 'keep' : 'take'
    if (existing) matchedFolders.add(existing.id)
    sections.attachmentFolders.push(
      makeItem(
        'attachmentFolders',
        `incoming:${i}`,
        suggested,
        existing ? { id: existing.id, name: existing.name } : undefined,
        { id: f.id, name: f.name },
      ),
    )
  }
  if (!isNew) {
    for (const f of existingFolders) {
      if (matchedFolders.has(f.id)) continue
      sections.attachmentFolders.push(
        makeItem('attachmentFolders', `existing:${f.id}`, existingOnlySuggested, { id: f.id, name: f.name }, undefined),
      )
    }
  }

  // ---------- 附件 ----------
  const existingAttachmentBySha = new Map<string, EbillAttachment>()
  for (const a of existingLedgerAttachments) {
    if (a.sha256) existingAttachmentBySha.set(a.sha256, a)
  }
  const matchedAttachments = new Set<string>()
  for (let i = 0; i < data.attachments.length; i++) {
    const a = data.attachments[i]!
    const existing = existingAttachmentBySha.get(a.sha256)
    const suggested: ImportDecision = isNew ? 'take' : existing ? 'keep' : 'take'
    if (existing) matchedAttachments.add(existing.id)
    sections.attachments.push(
      makeItem(
        'attachments',
        `incoming:${i}`,
        suggested,
        existing ? { id: existing.id, name: existing.name, size: existing.size, sha256: existing.sha256 } : undefined,
        { id: a.id, name: a.name, size: a.size, sha256: a.sha256 },
      ),
    )
  }
  if (!isNew) {
    for (const a of existingLedgerAttachments) {
      if (matchedAttachments.has(a.id)) continue
      sections.attachments.push(
        makeItem('attachments', `existing:${a.id}`, existingOnlySuggested, {
          id: a.id,
          name: a.name,
          size: a.size,
        }, undefined),
      )
    }
  }

  // ---------- 汇总与警告 ----------
  const before = targetLedger
    ? { ...countFromLedger(targetLedger), attachmentFolders: existingFolders.length, attachments: existingLedgerAttachments.length }
    : emptyCount()
  const after = countFromLedger({
    id: '',
    name: '',
    description: '',
    color: '',
    members: [],
    categories: [],
    settlements: [],
    bills: [],
    createdAt: 0,
    updatedAt: 0,
  })
  // 按最终决策精确统计 after
  const billById = new Map<string, number>()
  for (const item of sections.bills) {
    const d = decisionOf(item)
    if (d === 'drop') continue
    if (item.existing && item.incoming) {
      billById.set(String(item.existing.id), d === 'take' ? Number(item.incoming.amount) : Number(item.existing.amount))
    } else if (item.existing) {
      billById.set(String(item.existing.id), Number(item.existing.amount))
    } else if (item.incoming && d === 'take') {
      billById.set(String(item.incoming.id), Number(item.incoming.amount))
    }
  }
  after.bills = billById.size
  after.totalAmountCents = Array.from(billById.values()).reduce((s, a) => s + toCents(a), 0)
  after.settlements = sections.settlements.filter((i) => i.decision !== 'drop').length
  after.members = sections.members.filter((i) => i.decision !== 'drop').length
  after.categories = sections.categories.filter((i) => i.decision !== 'drop').length
  after.attachmentFolders = sections.attachmentFolders.filter((i) => i.decision !== 'drop').length
  after.attachments = sections.attachments.filter((i) => i.decision !== 'drop').length

  const delta: EntityCount = {
    bills: after.bills - before.bills,
    settlements: after.settlements - before.settlements,
    members: after.members - before.members,
    categories: after.categories - before.categories,
    attachmentFolders: after.attachmentFolders - before.attachmentFolders,
    attachments: after.attachments - before.attachments,
    totalAmountCents: after.totalAmountCents - before.totalAmountCents,
  }

  // 绑定成员若被 drop 或不存在
  const bindItem = sections.members.find((i) =>
    String(i.incoming?.id ?? '') === bindMemberId,
  )
  if (!bindItem || bindItem.decision === 'drop') {
    warnings.push('bind_member_dropped')
  }
  if (isNew && !data.members.some((m) => m.id === bindMemberId)) {
    warnings.push('bind_member_invalid')
  }

  return {
    source: {
      ledgerName: parsed.manifest.ledgerName,
      formatVersion: parsed.manifest.formatVersion,
      exportedAt: parsed.manifest.exportedAt,
      ledgerId: parsed.manifest.ledgerId,
    },
    mode,
    targetLedgerId: input.targetLedgerId,
    targetLedgerName,
    bindMemberId,
    bindMemberOptions: data.members.map((m: EbillMember) => ({
      id: m.id,
      name: m.name,
      role: m.role,
    })),
    targetLedgers,
    totals: { before, after, delta },
    sections,
    warnings,
  }
}
