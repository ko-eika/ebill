import { Router } from 'express'
import { z } from 'zod'
import { db } from '../db.js'
import { nextId } from '../snowflake.js'
import { ApiError } from '../errors.js'
import { hashPassword, verifyPassword } from './password.js'
import { clearSession, createSession, requireAuth } from './session.js'
import { toPublicUser, type UserRow } from './types.js'
import { passwordSchema, usernameSchema } from './validation.js'

export const authRouter = Router()

const setupSchema = z.object({
  username: usernameSchema,
  displayName: z.string().trim().min(1, '昵称不能为空').max(32, '昵称最多 32 个字符').optional(),
  password: passwordSchema,
})

const loginSchema = z.object({
  username: z.string().trim().min(1, '请输入用户名'),
  password: z.string().min(1, '请输入密码'),
})

authRouter.get('/status', (_req, res) => {
  const row = db.prepare('SELECT COUNT(*) AS count FROM users').get() as { count: number }
  res.json({ initialized: row.count > 0 })
})

authRouter.post('/setup', async (req, res) => {
  const input = setupSchema.parse(req.body)
  const passwordHash = await hashPassword(input.password)
  const displayName = input.displayName ?? input.username

  const user = db.transaction(() => {
    const row = db.prepare('SELECT COUNT(*) AS count FROM users').get() as { count: number }
    if (row.count > 0) {
      throw new ApiError(409, 'ALREADY_INITIALIZED', '账号已创建，请直接登录')
    }

    const id = nextId()
    db.prepare(
      "INSERT INTO users (id, username, display_name, password_hash, role, is_active, created_at) VALUES (?, ?, ?, ?, 'admin', 1, ?)",
    ).run(id, input.username, displayName, passwordHash, Date.now())

    return db.prepare('SELECT * FROM users WHERE id = ?').get(id) as UserRow
  })()

  createSession(res, user.id)
  res.status(201).json({ user: toPublicUser(user) })
})

authRouter.post('/login', async (req, res) => {
  const input = loginSchema.parse(req.body)
  const user = db
    .prepare('SELECT * FROM users WHERE username = ?')
    .get(input.username) as UserRow | undefined

  const passwordValid = user
    ? await verifyPassword(input.password, user.password_hash)
    : false

  if (!user || !passwordValid) {
    throw new ApiError(401, 'INVALID_CREDENTIALS', '用户名或密码错误')
  }

  if (user.is_active !== 1) {
    throw new ApiError(403, 'ACCOUNT_DISABLED', '账号已停用，请联系管理员')
  }

  createSession(res, user.id)
  res.json({ user: toPublicUser(user) })
})

authRouter.post('/logout', (req, res) => {
  clearSession(req, res)
  res.json({ ok: true })
})

authRouter.get('/me', requireAuth, (req, res) => {
  res.json({ user: req.user })
})

// ---------- 个人信息（登录用户自助修改，无需管理员权限） ----------

const updateProfileSchema = z.object({
  displayName: z
    .string()
    .trim()
    .min(1, '昵称不能为空')
    .max(32, '昵称最多 32 个字符'),
})

authRouter.patch('/me', requireAuth, (req, res) => {
  const input = updateProfileSchema.parse(req.body)
  const userId = req.user!.id

  db.prepare('UPDATE users SET display_name = ? WHERE id = ?').run(
    input.displayName,
    userId,
  )

  const row = db.prepare('SELECT * FROM users WHERE id = ?').get(userId) as UserRow
  res.json({ user: toPublicUser(row) })
})

const changePasswordSchema = z.object({
  currentPassword: z.string().min(1, '请输入当前密码'),
  newPassword: passwordSchema,
})

authRouter.post('/change-password', requireAuth, async (req, res) => {
  const input = changePasswordSchema.parse(req.body)
  const userId = req.user!.id

  const row = db.prepare('SELECT * FROM users WHERE id = ?').get(userId) as UserRow
  const valid = await verifyPassword(input.currentPassword, row.password_hash)
  if (!valid) {
    throw new ApiError(400, 'INVALID_CURRENT_PASSWORD', '当前密码不正确')
  }

  const passwordHash = await hashPassword(input.newPassword)
  db.transaction(() => {
    db.prepare('UPDATE users SET password_hash = ? WHERE id = ?').run(
      passwordHash,
      userId,
    )
    // 其他设备的会话全部失效，当前客户端换发新会话（保持登录）
    db.prepare('DELETE FROM sessions WHERE user_id = ?').run(userId)
  })()
  createSession(res, userId)

  res.json({ ok: true })
})
