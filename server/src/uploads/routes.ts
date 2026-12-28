import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import path from 'node:path'
import { Router } from 'express'
import { z } from 'zod'
import { dataDir, db } from '../db.js'
import { ApiError } from '../errors.js'
import { nextId } from '../snowflake.js'
import { requireAuth } from '../auth/session.js'

export const uploadsRouter = Router()

uploadsRouter.use(requireAuth)

const uploadsDir = path.join(dataDir, 'uploads')
const MAX_UPLOAD_BYTES = 10 * 1024 * 1024

interface UploadRow {
  id: string
  name: string
  type: string
  size: number
  path: string
  uploaded_by: number | null
  created_at: number
}

const uploadSchema = z.object({
  name: z.string().trim().min(1, '文件名不能为空').max(255, '文件名过长'),
  type: z.string().max(120).optional(),
  data: z.string().min(1, '文件内容为空'),
})

// 原型阶段附件以 base64 JSON 上传（避免引入 multipart 依赖）；后端落盘到 DATA_DIR/uploads
uploadsRouter.post('/', (req, res) => {
  const input = uploadSchema.parse(req.body)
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

  mkdirSync(uploadsDir, { recursive: true })
  const id = nextId()
  const type = input.type?.trim() || 'application/octet-stream'
  writeFileSync(path.join(uploadsDir, id), buffer)
  const sha256 = createHash('sha256').update(buffer).digest('hex')
  db.prepare(
    'INSERT INTO uploads (id, name, type, size, path, uploaded_by, created_at, sha256) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
  ).run(id, input.name, type, buffer.length, id, req.user!.id, Date.now(), sha256)

  res.status(201).json({
    attachment: {
      id,
      name: input.name,
      size: buffer.length,
      type,
      url: `/api/uploads/${id}`,
    },
  })
})

uploadsRouter.get('/:id', (req, res) => {
  const row = db
    .prepare('SELECT * FROM uploads WHERE id = ?')
    .get(req.params.id) as UploadRow | undefined
  if (!row) {
    throw new ApiError(404, 'FILE_NOT_FOUND', '文件不存在')
  }
  const filePath = path.join(uploadsDir, row.path)
  if (!existsSync(filePath)) {
    throw new ApiError(404, 'FILE_NOT_FOUND', '文件不存在')
  }
  res.setHeader('Content-Type', row.type || 'application/octet-stream')
  res.setHeader('Content-Length', row.size)
  res.setHeader('Cache-Control', 'private, max-age=3600')
  res.send(readFileSync(filePath))
})
