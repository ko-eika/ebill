import { createHash, randomBytes } from 'node:crypto'
import type { CookieOptions, NextFunction, Request, Response } from 'express'
import { db } from '../db.js'
import { ApiError } from '../errors.js'
import { toPublicUser, type PublicUser, type UserRow } from './types.js'

export const SESSION_COOKIE = 'eikabill_session'

const SESSION_TTL_MS = 7 * 24 * 60 * 60 * 1000

const COOKIE_OPTIONS: CookieOptions = {
  httpOnly: true,
  sameSite: 'lax',
  secure: process.env.COOKIE_SECURE === 'true',
  path: '/',
}

function hashToken(token: string): string {
  return createHash('sha256').update(token).digest('hex')
}

function readSessionToken(req: Request): string | undefined {
  return req.cookies?.[SESSION_COOKIE]
}

export function createSession(res: Response, userId: string): void {
  const token = randomBytes(32).toString('base64url')
  const now = Date.now()

  db.prepare(
    'INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)',
  ).run(hashToken(token), userId, now, now + SESSION_TTL_MS)

  res.cookie(SESSION_COOKIE, token, {
    ...COOKIE_OPTIONS,
    maxAge: SESSION_TTL_MS,
  })
}

export function clearSession(req: Request, res: Response): void {
  const token = readSessionToken(req)
  if (token) {
    db.prepare('DELETE FROM sessions WHERE token_hash = ?').run(hashToken(token))
  }
  res.clearCookie(SESSION_COOKIE, COOKIE_OPTIONS)
}

interface SessionUserRow extends UserRow {
  expires_at: number
}

export function resolveSession(req: Request): PublicUser | null {
  const token = readSessionToken(req)
  if (!token) {
    return null
  }

  const tokenHash = hashToken(token)
  const row = db
    .prepare(
      `SELECT u.*, s.expires_at
       FROM sessions s
       JOIN users u ON u.id = s.user_id
       WHERE s.token_hash = ? AND u.is_active = 1`,
    )
    .get(tokenHash) as SessionUserRow | undefined

  if (!row) {
    return null
  }

  if (row.expires_at <= Date.now()) {
    db.prepare('DELETE FROM sessions WHERE token_hash = ?').run(tokenHash)
    return null
  }

  return toPublicUser(row)
}

export function attachUser(req: Request, _res: Response, next: NextFunction): void {
  const user = resolveSession(req)
  if (user) {
    req.user = user
  }
  next()
}

export function requireAuth(req: Request, _res: Response, next: NextFunction): void {
  if (!req.user) {
    next(new ApiError(401, 'UNAUTHENTICATED', '请先登录'))
    return
  }
  next()
}

export function requireAdmin(req: Request, _res: Response, next: NextFunction): void {
  if (!req.user) {
    next(new ApiError(401, 'UNAUTHENTICATED', '请先登录'))
    return
  }
  if (req.user.role !== 'admin') {
    next(new ApiError(403, 'FORBIDDEN', '需要管理员权限'))
    return
  }
  next()
}
