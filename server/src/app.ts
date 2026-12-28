import { existsSync } from 'node:fs'
import path from 'node:path'
import cookieParser from 'cookie-parser'
import cors from 'cors'
import express, { type Express } from 'express'
import { authRouter } from './auth/routes.js'
import { attachUser } from './auth/session.js'
import { db } from './db.js'
import { errorHandler } from './errors.js'
import { ledgerAttachmentsRouter } from './ledgers/attachments.js'
import { ebillRouter } from './ledgers/ebill.js'
import { ledgersRouter } from './ledgers/routes.js'
import { uploadsRouter } from './uploads/routes.js'
import { usersRouter } from './users/routes.js'

export function createApp(): Express {
  const app = express()

  app.use(cors())
  // 附件以 base64 JSON 上传，放宽请求体上限
  app.use(express.json({ limit: '12mb' }))
  app.use(cookieParser())

  // 所有 /api 请求先解析会话，公开接口忽略 req.user 即可
  app.use('/api', attachUser)

  app.get('/api/health', (_req, res) => {
    const row = db
      .prepare('SELECT sqlite_version() AS sqliteVersion')
      .get() as { sqliteVersion: string }

    res.json({
      status: 'ok',
      service: 'eikabill-server',
      time: new Date().toISOString(),
      sqliteVersion: row.sqliteVersion,
    })
  })

  app.use('/api/auth', authRouter)
  app.use('/api/users', usersRouter)
  app.use('/api/ledgers', ledgerAttachmentsRouter)
  app.use('/api/ledgers', ebillRouter)
  app.use('/api/ledgers', ledgersRouter)
  app.use('/api/uploads', uploadsRouter)

  // 生产模式：前端已构建时由 Express 托管，应用挂在 /eika-bill 子路径下
  const APP_PATH = '/eika-bill'
  const clientDist = path.resolve(import.meta.dirname, '../../client/dist')
  const indexHtml = path.join(clientDist, 'index.html')
  if (existsSync(indexHtml)) {
    app.use(APP_PATH, express.static(clientDist))
    // SPA 路由回退：GET /eika-bill/… 且静态资源未命中时返回 index.html
    app.use((req, res, next) => {
      if (
        req.method === 'GET' &&
        (req.path === APP_PATH || req.path.startsWith(`${APP_PATH}/`))
      ) {
        if (req.path === APP_PATH) {
          res.redirect(`${APP_PATH}/`)
          return
        }
        res.sendFile(indexHtml)
        return
      }
      next()
    })
    // 站点根路径跳到应用入口
    app.get('/', (_req, res) => {
      res.redirect(`${APP_PATH}/`)
    })
  }

  app.use('/api', (_req, res) => {
    res.status(404).json({ error: { code: 'NOT_FOUND', message: '接口不存在' } })
  })

  app.use(errorHandler)

  return app
}
