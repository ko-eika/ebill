import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import path from 'node:path'
import express, { Router } from 'express'
import { strFromU8, strToU8, unzipSync, zipSync } from 'fflate'
import { db, dataDir } from '../db.js'
import { ApiError } from '../errors.js'
import { requireAuth } from '../auth/session.js'
import { buildLedgerJson, getLedgerRow } from './data.js'
import { requireLedgerRead } from './permissions.js'

export const ebillRouter = Router()

import {
  EBILL_APP_VERSION,
  EBILL_FORMAT,
  EBILL_FORMAT_VERSION,
  EBILL_MAX_ARCHIVE_BYTES,
  type EbillAttachment,
  type EbillImportMode,
  type EbillLedger,
  type EbillManifest,
  type EbillManifestFile,
  type ImportDecisions,
  type ParsedEbill,
} from './ebillTypes.js'
import { buildImportPlan } from './ebillPlan.js'
import { importEbill } from './ebillImport.js'
export { importEbill } from './ebillImport.js'
export type { EbillImportOptions } from './ebillImport.js'

export type { ParsedEbill, EbillImportMode, ImportDecisions } from './ebillTypes.js'
export type { ImportPlan } from './ebillPlan.js'
export { buildImportPlan }

function sha256(buffer: Uint8Array): string {
  return createHash('sha256').update(buffer).digest('hex')
}

function toCents(amount: number): number {
  return Math.round(amount * 100)
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function fail(code: string, message: string): never {
  throw new ApiError(400, code, message)
}

/** 导出账本为 .ebill（ZIP）二进制内容 */
export function exportEbill(ledgerId: string): Buffer {
  const ledgerJson = buildLedgerJson(ledgerId)
  const folders = db
    .prepare('SELECT id, name, created_at FROM ledger_attachment_folders WHERE ledger_id = ? ORDER BY rowid ASC')
    .all(ledgerId) as Array<{ id: string; name: string; created_at: number }>
  const attachments = db
    .prepare(
      `SELECT la.upload_id, la.name, la.folder_id, la.created_at, la.updated_at,
              u.type, u.size, u.sha256, u.path
       FROM ledger_attachments la
       JOIN uploads u ON u.id = la.upload_id
       WHERE la.ledger_id = ?
       ORDER BY la.rowid ASC`,
    )
    .all(ledgerId) as Array<{
    upload_id: string
    name: string
    folder_id: string | null
    created_at: number
    updated_at: number
    type: string
    size: number
    sha256: string | null
    path: string
  }>

  const uploadsDir = path.join(dataDir, 'uploads')
  const entries: Record<string, Uint8Array> = {}
  const manifestFiles: EbillManifestFile[] = []
  const ebillAttachments: EbillAttachment[] = []
  const emittedPaths = new Set<string>()

  for (const row of attachments) {
    const filePath = path.join(uploadsDir, path.basename(row.path))
    if (!existsSync(filePath)) continue
    const bytes = readFileSync(filePath)
    const hash = sha256(bytes)
    const entryPath = `files/${hash}`
    if (!emittedPaths.has(entryPath)) {
      emittedPaths.add(entryPath)
      entries[entryPath] = new Uint8Array(bytes)
      manifestFiles.push({ path: entryPath, sha256: hash, size: bytes.length })
    }
    ebillAttachments.push({
      id: row.upload_id,
      name: row.name,
      type: row.type,
      size: bytes.length,
      sha256: hash,
      folderId: row.folder_id,
      file: entryPath,
      createdAt: row.created_at,
      updatedAt: row.updated_at,
    })
  }

  const data: EbillLedger = {
    ledger: {
      name: ledgerJson.name,
      description: ledgerJson.description,
      color: ledgerJson.color,
      createdAt: ledgerJson.createdAt,
      updatedAt: ledgerJson.updatedAt,
    },
    members: ledgerJson.members.map((m) => ({
      id: m.id,
      name: m.name,
      role: m.role,
      permission: m.permission,
      joinedAt: m.joinedAt,
      ...(m.userId && m.username ? { boundUser: { userId: m.userId, username: m.username } } : {}),
    })),
    categories: ledgerJson.categories.map((c) => ({
      id: c.id,
      name: c.name,
      color: c.color,
      icon: c.icon,
      parentId: c.parentId,
    })),
    bills: ledgerJson.bills.map((b) => ({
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
      bearerDetails: b.bearerDetails.map((d) => ({ memberId: d.memberId, amount: d.amount })),
      note: b.note,
      attachments: b.attachments.map((a) => a.id),
      createdBy: b.createdBy,
      createdAt: b.createdAt,
      updatedAt: b.updatedAt,
    })),
    settlements: ledgerJson.settlements.map((s) => ({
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
    })),
    attachmentFolders: folders.map((f) => ({
      id: f.id,
      name: f.name,
      createdAt: f.created_at,
    })),
    attachments: ebillAttachments,
  }

  const ledgerBytes = strToU8(JSON.stringify(data, null, 2))
  const manifest: EbillManifest = {
    format: EBILL_FORMAT,
    formatVersion: EBILL_FORMAT_VERSION,
    appVersion: EBILL_APP_VERSION,
    exportedAt: new Date().toISOString(),
    idAlgorithm: 'snowflake-2020',
    ledgerId: ledgerJson.id,
    ledgerName: ledgerJson.name,
    ledgerSha256: sha256(ledgerBytes),
    files: manifestFiles,
  }
  entries['manifest.json'] = strToU8(JSON.stringify(manifest, null, 2))
  entries['ledger.json'] = ledgerBytes

  return Buffer.from(zipSync(entries, { level: 6 }))
}

/** 解析并完整校验 .ebill 归档 */
export function parseEbill(buffer: Buffer): ParsedEbill {
  if (buffer.length === 0 || buffer.length > EBILL_MAX_ARCHIVE_BYTES) {
    fail('INVALID_EBILL', '文件内容为空或超过 100MB 上限')
  }
  let entries: Record<string, Uint8Array>
  try {
    entries = unzipSync(new Uint8Array(buffer))
  } catch {
    fail('INVALID_EBILL', '不是有效的 .ebill（ZIP）文件')
  }
  if (!entries['manifest.json'] || !entries['ledger.json']) {
    fail('INVALID_EBILL', '缺少 manifest.json 或 ledger.json')
  }

  let manifest: EbillManifest
  let data: EbillLedger
  try {
    manifest = JSON.parse(strFromU8(entries['manifest.json'])) as EbillManifest
    data = JSON.parse(strFromU8(entries['ledger.json'])) as EbillLedger
  } catch {
    fail('INVALID_EBILL', 'manifest.json 或 ledger.json 不是合法 JSON')
  }

  if (!isRecord(manifest as unknown) || manifest.format !== EBILL_FORMAT) {
    fail('INVALID_EBILL', '不是 EikaBill 账本文件格式')
  }
  if (manifest.formatVersion !== EBILL_FORMAT_VERSION) {
    fail('UNSUPPORTED_EBILL_VERSION', `不支持的 .ebill 版本：${String(manifest.formatVersion)}`)
  }
  if (!Array.isArray(manifest.files) || typeof manifest.ledgerSha256 !== 'string') {
    fail('INVALID_EBILL', 'manifest.json 结构不完整')
  }
  if (sha256(entries['ledger.json']) !== manifest.ledgerSha256) {
    fail('EBILL_CHECKSUM_MISMATCH', 'ledger.json 校验失败，文件可能已损坏')
  }

  const files = new Map<string, Uint8Array>()
  for (const file of manifest.files) {
    const bytes = entries[file.path]
    if (!bytes) fail('EBILL_MISSING_FILE', `缺少附件文件：${file.path}`)
    if (bytes.length !== file.size || sha256(bytes) !== file.sha256) {
      fail('EBILL_CHECKSUM_MISMATCH', `附件校验失败：${file.path}`)
    }
    files.set(file.path, bytes)
  }

  if (!isRecord(data as unknown) || !isRecord(data.ledger) || typeof data.ledger.name !== 'string') {
    fail('INVALID_EBILL', 'ledger.json 结构不完整')
  }
  for (const key of ['members', 'categories', 'bills', 'settlements', 'attachmentFolders', 'attachments'] as const) {
    if (!Array.isArray(data[key])) fail('INVALID_EBILL', `ledger.json 缺少 ${key} 数组`)
  }

  // 引用完整性与金额约束校验
  const memberIds = new Set(data.members.map((m) => m.id))
  const categoryIds = new Set(data.categories.map((c) => c.id))
  const folderIds = new Set(data.attachmentFolders.map((f) => f.id))
  const attachmentIds = new Set<string>()
  const filePaths = new Set(manifest.files.map((f) => f.path))

  for (const a of data.attachments) {
    if (!a.id || !a.file || !filePaths.has(a.file)) {
      fail('INVALID_EBILL', `附件 ${a.name ?? ''} 引用的文件不存在`)
    }
    if (a.folderId != null && !folderIds.has(a.folderId)) {
      fail('INVALID_EBILL', `附件 ${a.name ?? ''} 引用的文件夹不存在`)
    }
    if (attachmentIds.has(a.id)) fail('INVALID_EBILL', '附件 ID 重复')
    attachmentIds.add(a.id)
  }
  for (const c of data.categories) {
    if (c.parentId != null && !categoryIds.has(c.parentId)) {
      fail('INVALID_EBILL', `分类 ${c.name} 引用的父级分类不存在`)
    }
  }
  for (const b of data.bills) {
    if (!Array.isArray(b.paymentDetails) || b.paymentDetails.length === 0) {
      fail('INVALID_EBILL', `账目 ${b.title} 缺少付款明细`)
    }
    if (!Array.isArray(b.bearerDetails) || b.bearerDetails.length === 0) {
      fail('INVALID_EBILL', `账目 ${b.title} 缺少承担明细`)
    }
    if (
      toCents(b.amount) !== b.paymentDetails.reduce((sum, p) => sum + toCents(p.amount), 0) ||
      toCents(b.amount) !== b.bearerDetails.reduce((sum, d) => sum + toCents(d.amount), 0)
    ) {
      fail('INVALID_EBILL', `账目 ${b.title} 的明细金额合计不等于总额`)
    }
    for (const p of b.paymentDetails) {
      if (!categoryIds.has(p.categoryId)) fail('INVALID_EBILL', `账目 ${b.title} 的付款分类不存在`)
      if (p.memberId != null && !memberIds.has(p.memberId)) {
        fail('INVALID_EBILL', `账目 ${b.title} 的付款人不存在`)
      }
    }
    for (const d of b.bearerDetails) {
      if (!memberIds.has(d.memberId)) fail('INVALID_EBILL', `账目 ${b.title} 的承担人不存在`)
    }
    for (const id of b.attachments ?? []) {
      if (!attachmentIds.has(id)) fail('INVALID_EBILL', `账目 ${b.title} 引用了不存在的附件`)
    }
    if (b.createdBy && !memberIds.has(b.createdBy)) {
      fail('INVALID_EBILL', `账目 ${b.title} 的记录人不存在`)
    }
  }
  for (const s of data.settlements) {
    if (!memberIds.has(s.fromMemberId) || !memberIds.has(s.toMemberId)) {
      fail('INVALID_EBILL', `转账记录 ${s.id} 引用了不存在的成员`)
    }
    for (const id of s.attachments ?? []) {
      if (!attachmentIds.has(id)) fail('INVALID_EBILL', `转账记录 ${s.id} 引用了不存在的附件`)
    }
    if (s.createdBy && !memberIds.has(s.createdBy)) {
      fail('INVALID_EBILL', `转账记录 ${s.id} 的记录人不存在`)
    }
  }

  return { manifest, data, files }
}

// ---------- 路由 ----------

ebillRouter.use(requireAuth)
ebillRouter.post('/import/plan', express.raw({ type: '*/*', limit: '100mb' }))
ebillRouter.post('/import', express.raw({ type: '*/*', limit: '100mb' }))

ebillRouter.get('/:id/export', (req, res) => {
  const ledgerId = String(req.params.id)
  requireLedgerRead(ledgerId, req.user!)
  const ledger = getLedgerRow(ledgerId)
  const bytes = exportEbill(ledgerId)
  const fileName = encodeURIComponent(`${ledger.name}.ebill`)
  res.setHeader('Content-Type', 'application/octet-stream')
  res.setHeader('Content-Disposition', `attachment; filename="ledger.ebill"; filename*=UTF-8''${fileName}`)
  res.setHeader('Content-Length', String(bytes.length))
  res.send(bytes)
})

function readDecisions(req: import('express').Request): ImportDecisions | undefined {
  const header = req.header('X-Ebill-Decisions')
  if (!header) return undefined
  try {
    return JSON.parse(Buffer.from(header, 'base64').toString('utf8')) as ImportDecisions
  } catch {
    fail('INVALID_DECISION', '决策参数格式错误')
  }
}

function targetLedgersFor(userId: string): Array<{ id: string; name: string; updatedAt: number }> {
  return db
    .prepare(
      `SELECT l.id, l.name, l.updated_at AS updatedAt FROM ledgers l
       WHERE l.created_by = ? ORDER BY l.updated_at DESC`,
    )
    .all(userId) as Array<{ id: string; name: string; updatedAt: number }>
}

ebillRouter.post(
  '/import/plan',
  (req, res) => {
    const mode = String(req.query.mode ?? 'new') as EbillImportMode
    if (mode !== 'new' && mode !== 'replace' && mode !== 'merge') {
      fail('INVALID_IMPORT_MODE', '不支持的导入模式')
    }
    const bindMemberId = String(req.query.bindMemberId ?? '')
    const buffer = Buffer.isBuffer(req.body) ? req.body : Buffer.alloc(0)
    const parsed = parseEbill(buffer)
    const targetLedgerId = req.query.targetLedgerId ? String(req.query.targetLedgerId) : undefined
    let targetLedger: ReturnType<typeof buildLedgerJson> | undefined
    let targetFolders: Array<{ id: string; name: string; createdAt: number }> = []
    let targetAttachments: EbillAttachment[] = []
    if (mode !== 'new' && targetLedgerId) {
      const existing = getLedgerRow(targetLedgerId)
      if (existing.created_by !== req.user!.id) {
        fail('FORBIDDEN', '只能覆盖或合并所有权属于当前用户的账本')
      }
      targetLedger = buildLedgerJson(targetLedgerId)
      targetFolders = (
        db.prepare('SELECT id, name, created_at AS createdAt FROM ledger_attachment_folders WHERE ledger_id = ?').all(targetLedgerId) as Array<{ id: string; name: string; createdAt: number }>
      )
      targetAttachments = (
        db.prepare(
          `SELECT la.upload_id AS id, la.name, u.type, u.size, u.sha256, la.folder_id,
                  la.created_at AS createdAt, la.updated_at AS updatedAt
           FROM ledger_attachments la JOIN uploads u ON u.id = la.upload_id
           WHERE la.ledger_id = ?`,
        ).all(targetLedgerId) as Array<{ id: string; name: string; type: string; size: number; sha256: string | null; folder_id: string | null; createdAt: number; updatedAt: number }>
      ).map((r) => ({ id: r.id, name: r.name, type: r.type, size: r.size, sha256: r.sha256 ?? '', folderId: r.folder_id, file: '', createdAt: r.createdAt, updatedAt: r.updatedAt }))
    }
    const plan = buildImportPlan({
      parsed,
      mode,
      targetLedgerId,
      targetLedger,
      targetFolders,
      targetAttachments,
      targetLedgerName: targetLedger?.name,
      bindMemberId: bindMemberId || (parsed.data.members[0]?.id ?? ''),
      targetLedgers: targetLedgersFor(req.user!.id),
      decisions: readDecisions(req),
    })
    res.json({ plan })
  },
)

ebillRouter.post(
  '/import',
  (req, res) => {
    const modeRaw = String(req.query.mode ?? 'new')
    if (modeRaw !== 'new' && modeRaw !== 'replace' && modeRaw !== 'merge') {
      fail('INVALID_IMPORT_MODE', '不支持的导入模式')
    }
    const bindMemberId = String(req.query.bindMemberId ?? '')
    if (!bindMemberId) fail('INVALID_BIND_MEMBER', '请选择导入人绑定的成员')

    let buffer: Buffer
    if (Buffer.isBuffer(req.body)) {
      buffer = req.body
    } else if (isRecord(req.body) && typeof req.body.data === 'string') {
      buffer = Buffer.from(req.body.data, 'base64')
    } else {
      fail('INVALID_EBILL', '请上传 .ebill 文件')
    }
    const parsed = parseEbill(buffer)
    const ledgerId = importEbill(parsed, {
      mode: modeRaw as EbillImportMode,
      targetLedgerId: req.query.targetLedgerId ? String(req.query.targetLedgerId) : undefined,
      bindMemberId,
      userId: req.user!.id,
      decisions: readDecisions(req),
    })
    res.json({ ledger: buildLedgerJson(ledgerId) })
  },
)
