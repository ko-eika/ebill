import { createHash } from 'node:crypto'
import { mkdirSync, unlinkSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { Router } from 'express'
import { z } from 'zod'
import { db, dataDir } from '../db.js'
import { ApiError } from '../errors.js'
import { nextId } from '../snowflake.js'
import { requireAuth } from '../auth/session.js'
import {
  getLedgerAttachmentWithUpload,
  touchLedger,
  type LedgerAttachmentJoined,
} from './data.js'
import { assertPermission, requireLedgerRead } from './permissions.js'

export const ledgerAttachmentsRouter = Router()

ledgerAttachmentsRouter.use(requireAuth)

const uploadsDir = path.join(dataDir, 'uploads')
const MAX_UPLOAD_BYTES = 10 * 1024 * 1024

const uploadSchema = z.object({
  name: z.string().trim().min(1, '文件名不能为空').max(255, '文件名过长'),
  type: z.string().max(120).optional(),
  data: z.string().min(1, '文件内容为空'),
  folderId: z.string().trim().min(1).max(64).nullable().optional(),
})

const attachmentUpdateSchema = z.object({
  name: z.string().trim().min(1, '文件名不能为空').max(255, '文件名过长').optional(),
  folderId: z.string().trim().min(1).max(64).nullable().optional(),
})

const folderSchema = z.object({
  name: z.string().trim().min(1, '请输入文件夹名称').max(40, '文件夹名称最多 40 个字符'),
})

interface FolderRow {
  id: string
  ledger_id: string
  name: string
  created_at: number
}

function folderToJson(row: FolderRow) {
  return { id: row.id, name: row.name, createdAt: row.created_at }
}

function attachmentToJson(row: LedgerAttachmentJoined, usageCount: number) {
  return {
    id: row.upload_id,
    name: row.name,
    size: row.upload_size,
    type: row.upload_type,
    url: `/api/uploads/${row.upload_id}`,
    folderId: row.folder_id,
    createdAt: row.created_at,
    updatedAt: row.updated_at,
    usageCount,
  }
}

function getFolderRow(ledgerId: string, folderId: string): FolderRow {
  const row = db
    .prepare('SELECT * FROM ledger_attachment_folders WHERE ledger_id = ? AND id = ?')
    .get(ledgerId, folderId) as FolderRow | undefined
  if (!row) {
    throw new ApiError(404, 'FOLDER_NOT_FOUND', '文件夹不存在')
  }
  return row
}

function getFolderRowOrNull(ledgerId: string, folderId: string | null): FolderRow | null {
  if (folderId === null) return null
  return getFolderRow(ledgerId, folderId)
}

function getAttachmentJoined(ledgerId: string, attachmentId: string): LedgerAttachmentJoined {
  const row = getLedgerAttachmentWithUpload(ledgerId, attachmentId)
  if (!row) {
    throw new ApiError(404, 'ATTACHMENT_NOT_FOUND', '附件不存在')
  }
  return row
}

/** 统计每个附件在账本账目 / 转账记录中被引用的次数 */
function usageCountsOf(ledgerId: string): Map<string, number> {
  const counts = new Map<string, number>()
  const tables = ['bills', 'settlements'] as const
  for (const table of tables) {
    const rows = db
      .prepare(`SELECT attachments FROM ${table} WHERE ledger_id = ?`)
      .all(ledgerId) as Array<{ attachments: string }>
    for (const row of rows) {
      let items: Array<{ id?: string }> = []
      try {
        items = JSON.parse(row.attachments ?? '[]') as Array<{ id?: string }>
      } catch {
        items = []
      }
      if (!Array.isArray(items)) continue
      for (const item of items) {
        if (item && typeof item.id === 'string') {
          counts.set(item.id, (counts.get(item.id) ?? 0) + 1)
        }
      }
    }
  }
  return counts
}

function usageCountOf(ledgerId: string, attachmentId: string): number {
  return usageCountsOf(ledgerId).get(attachmentId) ?? 0
}

// ======================= 附件列表 / 上传 / 重命名 / 移动 / 删除 =======================

ledgerAttachmentsRouter.get('/:id/attachments', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  const ledgerId = access.ledger.id
  const folders = db
    .prepare(
      'SELECT * FROM ledger_attachment_folders WHERE ledger_id = ? ORDER BY name COLLATE NOCASE ASC, created_at ASC',
    )
    .all(ledgerId) as FolderRow[]
  const rows = db
    .prepare(
      `SELECT la.*, u.name AS upload_name, u.type AS upload_type, u.size AS upload_size,
              u.path AS upload_path, u.uploaded_by AS upload_uploaded_by,
              u.created_at AS upload_created_at, u.sha256 AS upload_sha256
       FROM ledger_attachments la
       JOIN uploads u ON u.id = la.upload_id
       WHERE la.ledger_id = ?
       ORDER BY la.created_at DESC, la.rowid DESC`,
    )
    .all(ledgerId) as LedgerAttachmentJoined[]
  const usage = usageCountsOf(ledgerId)
  res.json({
    folders: folders.map(folderToJson),
    attachments: rows.map((row) => attachmentToJson(row, usage.get(row.upload_id) ?? 0)),
  })
})

ledgerAttachmentsRouter.post('/:id/attachments', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理附件')
  const ledgerId = access.ledger.id
  const input = uploadSchema.parse(req.body)
  const folderId = input.folderId ?? null
  if (folderId !== null) getFolderRow(ledgerId, folderId)
  const match = input.data.match(/^data:[^;]*;base64,(.*)$/s)
  const base64 = match ? match[1]! : input.data
  let buffer: Buffer
  try {
    buffer = Buffer.from(base64, 'base64')
  } catch {
    throw new ApiError(400, 'INVALID_FILE', '文件内容不合法')
  }
  if (buffer.length === 0) {
    throw new ApiError(400, 'INVALID_FILE', '文件内容为空')
  }
  if (buffer.length > MAX_UPLOAD_BYTES) {
    throw new ApiError(413, 'FILE_TOO_LARGE', '文件过大（最大 10MB）')
  }
  const sha256 = createHash('sha256').update(buffer).digest('hex')

  // 同一账本内按内容去重：命中已有附件直接复用，不重复落盘
  const existing = db
    .prepare(
      `SELECT la.*, u.name AS upload_name, u.type AS upload_type, u.size AS upload_size,
              u.path AS upload_path, u.uploaded_by AS upload_uploaded_by,
              u.created_at AS upload_created_at, u.sha256 AS upload_sha256
       FROM ledger_attachments la
       JOIN uploads u ON u.id = la.upload_id
       WHERE la.ledger_id = ? AND u.sha256 = ?
       ORDER BY la.created_at ASC
       LIMIT 1`,
    )
    .get(ledgerId, sha256) as LedgerAttachmentJoined | undefined
  if (existing) {
    res.json({
      attachment: attachmentToJson(existing, usageCountOf(ledgerId, existing.upload_id)),
      duplicate: true,
    })
    return
  }

  mkdirSync(uploadsDir, { recursive: true })
  const id = nextId()
  const type = input.type?.trim() || 'application/octet-stream'
  const now = Date.now()
  writeFileSync(path.join(uploadsDir, id), buffer)
  db.transaction(() => {
    db.prepare(
      'INSERT INTO uploads (id, name, type, size, path, uploaded_by, created_at, sha256) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
    ).run(id, input.name, type, buffer.length, id, req.user!.id, now, sha256)
    db.prepare(
      `INSERT INTO ledger_attachments (ledger_id, upload_id, name, folder_id, created_at, updated_at)
       VALUES (?, ?, ?, ?, ?, ?)`,
    ).run(ledgerId, id, input.name, folderId, now, now)
    touchLedger(ledgerId, now)
  })()
  const row = getLedgerAttachmentWithUpload(ledgerId, id)!
  res.status(201).json({ attachment: attachmentToJson(row, 0), duplicate: false })
})

ledgerAttachmentsRouter.patch('/:id/attachments/:attachmentId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理附件')
  const ledgerId = access.ledger.id
  const attachmentId = String(req.params.attachmentId)
  const input = attachmentUpdateSchema.parse(req.body)
  const row = getAttachmentJoined(ledgerId, attachmentId)
  const name = input.name !== undefined ? input.name : row.name
  let folderId = row.folder_id
  if (input.folderId !== undefined) {
    getFolderRowOrNull(ledgerId, input.folderId)
    folderId = input.folderId
  }
  const now = Date.now()
  db.transaction(() => {
    db.prepare(
      `UPDATE ledger_attachments SET name = ?, folder_id = ?, updated_at = ?
       WHERE ledger_id = ? AND upload_id = ?`,
    ).run(name, folderId, now, ledgerId, attachmentId)
    touchLedger(ledgerId, now)
  })()
  const updated = getAttachmentJoined(ledgerId, attachmentId)
  res.json({
    attachment: attachmentToJson(updated, usageCountOf(ledgerId, attachmentId)),
  })
})

ledgerAttachmentsRouter.delete('/:id/attachments/:attachmentId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理附件')
  const ledgerId = access.ledger.id
  const attachmentId = String(req.params.attachmentId)
  const row = getAttachmentJoined(ledgerId, attachmentId)
  const now = Date.now()

  db.transaction(() => {
    for (const table of ['bills', 'settlements'] as const) {
      const rows = db
        .prepare(`SELECT id, attachments FROM ${table} WHERE ledger_id = ?`)
        .all(ledgerId) as Array<{ id: string; attachments: string }>
      for (const record of rows) {
        let items: Array<{ id?: string }> = []
        try {
          items = JSON.parse(record.attachments ?? '[]') as Array<{ id?: string }>
        } catch {
          items = []
        }
        if (!Array.isArray(items)) continue
        const filtered = items.filter((item) => item && item.id !== attachmentId)
        if (filtered.length === items.length) continue
        db.prepare(`UPDATE ${table} SET attachments = ?, updated_at = ? WHERE id = ?`).run(
          JSON.stringify(filtered),
          now,
          record.id,
        )
      }
    }
    db.prepare(
      'DELETE FROM ledger_attachments WHERE ledger_id = ? AND upload_id = ?',
    ).run(ledgerId, attachmentId)
    touchLedger(ledgerId, now)
  })()

  // 没有其他账本附件库引用时清理 uploads 记录与磁盘文件
  const stillUsed = db
    .prepare('SELECT 1 AS used FROM ledger_attachments WHERE upload_id = ? LIMIT 1')
    .get(attachmentId) as { used: number } | undefined
  if (!stillUsed) {
    db.prepare('DELETE FROM uploads WHERE id = ?').run(attachmentId)
    try {
      unlinkSync(path.join(uploadsDir, row.upload_path))
    } catch {
      // 文件已不存在时忽略
    }
  }
  res.json({ ok: true })
})

// ======================= 附件文件夹 =======================

ledgerAttachmentsRouter.post('/:id/attachment-folders', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理附件')
  const ledgerId = access.ledger.id
  const input = folderSchema.parse(req.body)
  const duplicate = db
    .prepare('SELECT id FROM ledger_attachment_folders WHERE ledger_id = ? AND name = ?')
    .get(ledgerId, input.name) as { id: string } | undefined
  if (duplicate) {
    throw new ApiError(400, 'FOLDER_NAME_EXISTS', '已存在同名文件夹')
  }
  const id = nextId()
  const now = Date.now()
  db.prepare(
    'INSERT INTO ledger_attachment_folders (id, ledger_id, name, created_at) VALUES (?, ?, ?, ?)',
  ).run(id, ledgerId, input.name, now)
  touchLedger(ledgerId, now)
  res.status(201).json({ folder: folderToJson({ id, ledger_id: ledgerId, name: input.name, created_at: now }) })
})

ledgerAttachmentsRouter.patch('/:id/attachment-folders/:folderId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理附件')
  const ledgerId = access.ledger.id
  const folder = getFolderRow(ledgerId, String(req.params.folderId))
  const input = folderSchema.parse(req.body)
  const duplicate = db
    .prepare(
      'SELECT id FROM ledger_attachment_folders WHERE ledger_id = ? AND name = ? AND id != ?',
    )
    .get(ledgerId, input.name, folder.id) as { id: string } | undefined
  if (duplicate) {
    throw new ApiError(400, 'FOLDER_NAME_EXISTS', '已存在同名文件夹')
  }
  db.prepare('UPDATE ledger_attachment_folders SET name = ? WHERE id = ?').run(
    input.name,
    folder.id,
  )
  touchLedger(ledgerId)
  res.json({ folder: folderToJson({ ...folder, name: input.name }) })
})

ledgerAttachmentsRouter.delete('/:id/attachment-folders/:folderId', (req, res) => {
  const access = requireLedgerRead(String(req.params.id), req.user!)
  assertPermission(access.canWrite, '当前权限不足，无法管理附件')
  const ledgerId = access.ledger.id
  const folder = getFolderRow(ledgerId, String(req.params.folderId))
  db.transaction(() => {
    db.prepare('DELETE FROM ledger_attachment_folders WHERE id = ?').run(folder.id)
    touchLedger(ledgerId)
  })()
  res.json({ ok: true })
})
