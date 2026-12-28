import { Router } from 'express'
import { z } from 'zod'
import { db } from '../db.js'
import { nextId } from '../snowflake.js'
import { ApiError } from '../errors.js'
import { hashPassword } from '../auth/password.js'
import { requireAdmin, requireAuth } from '../auth/session.js'
import { toPublicUser, type UserRow } from '../auth/types.js'
import { passwordSchema, roleSchema, usernameSchema } from '../auth/validation.js'

export const usersRouter = Router()

// 用户目录：任意登录用户可读（用于账本绑定的候选用户列表）
usersRouter.get('/directory', requireAuth, (_req, res) => {
  const rows = db
    .prepare(
      'SELECT id, username, display_name FROM users WHERE is_active = 1 ORDER BY id ASC',
    )
    .all() as Array<{ id: string; username: string; display_name: string }>
  res.json({
    users: rows.map((row) => ({
      id: row.id,
      username: row.username,
      displayName: row.display_name,
    })),
  })
})

usersRouter.use(requireAuth, requireAdmin)

const idSchema = z.string().trim().min(1).max(64)

function getUserRow(id: string): UserRow {
  const row = db.prepare('SELECT * FROM users WHERE id = ?').get(id) as
    | UserRow
    | undefined
  if (!row) {
    throw new ApiError(404, 'USER_NOT_FOUND', '用户不存在')
  }
  return row
}

function countActiveAdmins(): number {
  const row = db
    .prepare(
      "SELECT COUNT(*) AS count FROM users WHERE role = 'admin' AND is_active = 1",
    )
    .get() as { count: number }
  return row.count
}

function isUniqueViolation(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    String((error as { code: unknown }).code).startsWith('SQLITE_CONSTRAINT')
  )
}

usersRouter.get('/', (_req, res) => {
  const rows = db
    .prepare('SELECT * FROM users ORDER BY id ASC')
    .all() as UserRow[]
  res.json({ users: rows.map(toPublicUser) })
})

const createUserSchema = z.object({
  username: usernameSchema,
  displayName: z
    .string()
    .trim()
    .min(1, '昵称不能为空')
    .max(32, '昵称最多 32 个字符')
    .optional(),
  password: passwordSchema,
  role: roleSchema.default('user'),
})

usersRouter.post('/', async (req, res) => {
  const input = createUserSchema.parse(req.body)
  const passwordHash = await hashPassword(input.password)
  const displayName = input.displayName ?? input.username

  let user: UserRow
  try {
    const id = nextId()
    db.prepare(
      'INSERT INTO users (id, username, display_name, password_hash, role, is_active, created_at) VALUES (?, ?, ?, ?, ?, 1, ?)',
    ).run(id, input.username, displayName, passwordHash, input.role, Date.now())
    user = getUserRow(id)
  } catch (error) {
    if (isUniqueViolation(error)) {
      throw new ApiError(409, 'USERNAME_TAKEN', '用户名已存在')
    }
    throw error
  }

  res.status(201).json({ user: toPublicUser(user) })
})

const updateUserSchema = z
  .object({
    displayName: z
      .string()
      .trim()
      .min(1, '昵称不能为空')
      .max(32, '昵称最多 32 个字符')
      .optional(),
    role: roleSchema.optional(),
    isActive: z.boolean().optional(),
  })
  .refine(
    (data) =>
      data.displayName !== undefined ||
      data.role !== undefined ||
      data.isActive !== undefined,
    { message: '没有需要更新的字段' },
  )

usersRouter.patch('/:id', (req, res) => {
  const id = idSchema.parse(req.params.id)
  const input = updateUserSchema.parse(req.body)
  const target = getUserRow(id)
  const self = req.user!

  if (id === self.id && input.isActive === false) {
    throw new ApiError(400, 'CANNOT_DISABLE_SELF', '不能停用当前登录账号')
  }

  if (id === self.id && input.role !== undefined && input.role !== 'admin') {
    throw new ApiError(400, 'CANNOT_DEMOTE_SELF', '不能取消自己的管理员角色')
  }

  const removingActiveAdmin =
    target.role === 'admin' &&
    target.is_active === 1 &&
    (input.role === 'user' || input.isActive === false)

  if (removingActiveAdmin && countActiveAdmins() <= 1) {
    throw new ApiError(400, 'LAST_ADMIN', '至少需要保留一名启用状态的管理员')
  }

  const fields: string[] = []
  const params: Record<string, string | number> = { id }

  if (input.displayName !== undefined) {
    fields.push('display_name = @displayName')
    params.displayName = input.displayName
  }
  if (input.role !== undefined) {
    fields.push('role = @role')
    params.role = input.role
  }
  if (input.isActive !== undefined) {
    fields.push('is_active = @isActive')
    params.isActive = input.isActive ? 1 : 0
  }

  if (fields.length === 0) {
    throw new ApiError(400, 'NO_CHANGES', '没有需要更新的字段')
  }

  db.prepare(
    `UPDATE users SET ${fields.join(', ')} WHERE id = @id`,
  ).run(params)

  if (input.isActive === false) {
    db.prepare('DELETE FROM sessions WHERE user_id = ?').run(id)
  }

  res.json({ user: toPublicUser(getUserRow(id)) })
})

const resetPasswordSchema = z.object({
  password: passwordSchema,
})

usersRouter.post('/:id/reset-password', async (req, res) => {
  const id = idSchema.parse(req.params.id)
  const input = resetPasswordSchema.parse(req.body)
  getUserRow(id)

  const passwordHash = await hashPassword(input.password)
  db.prepare('UPDATE users SET password_hash = ? WHERE id = ?').run(
    passwordHash,
    id,
  )
  db.prepare('DELETE FROM sessions WHERE user_id = ?').run(id)

  res.json({ ok: true })
})

usersRouter.delete('/:id', (req, res) => {
  const id = idSchema.parse(req.params.id)

  if (id === req.user!.id) {
    throw new ApiError(400, 'CANNOT_DELETE_SELF', '不能删除当前登录账号')
  }

  getUserRow(id)
  db.prepare('DELETE FROM users WHERE id = ?').run(id)

  res.json({ ok: true })
})
