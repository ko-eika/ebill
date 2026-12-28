import { createHash, randomUUID } from 'node:crypto'
import { copyFileSync, existsSync, mkdirSync, readFileSync, renameSync } from 'node:fs'
import path from 'node:path'
import Database from 'better-sqlite3'
import { allocateCents } from './ledgers/money.js'
import { newSnowflakeGenerator } from './snowflake.js'

export const dataDir = process.env.DATA_DIR
  ? path.resolve(process.env.DATA_DIR)
  : path.resolve(import.meta.dirname, '../data')

mkdirSync(dataDir, { recursive: true })

export const dbPath = path.join(dataDir, 'eika-bill.db')

export const db = new Database(dbPath)

// WAL 提升并发读性能，外键约束保证关联数据一致性
db.pragma('journal_mode = WAL')
db.pragma('foreign_keys = ON')
db.pragma('busy_timeout = 5000')

/**
 * 使用 SQLite 的 user_version 做轻量版本化迁移。
 * 后续账单表按版本号追加，不修改已发布的迁移。
 */
export function migrate(): void {
  const version = db.pragma('user_version', { simple: true }) as number

  if (version < 1) {
    db.transaction(() => {
      db.exec(`
        CREATE TABLE IF NOT EXISTS users (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          username TEXT NOT NULL COLLATE NOCASE UNIQUE,
          display_name TEXT NOT NULL,
          password_hash TEXT NOT NULL,
          created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sessions (
          token_hash TEXT PRIMARY KEY,
          user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
          created_at INTEGER NOT NULL,
          expires_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions(user_id);
        CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);
      `)
      db.pragma('user_version = 1')
    })()
  }

  if (version < 2) {
    db.transaction(() => {
      db.exec(`
        ALTER TABLE users ADD COLUMN role TEXT NOT NULL DEFAULT 'user';
        ALTER TABLE users ADD COLUMN is_active INTEGER NOT NULL DEFAULT 1;

        UPDATE users
        SET role = 'admin'
        WHERE id = (SELECT MIN(id) FROM users);
      `)
      db.pragma('user_version = 2')
    })()
  }

  if (version < 3) {
    db.transaction(() => {
      db.exec(`
        CREATE TABLE IF NOT EXISTS ledgers (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          description TEXT NOT NULL DEFAULT '',
          color TEXT NOT NULL,
          created_by INTEGER NULL REFERENCES users(id) ON DELETE SET NULL,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS ledger_members (
          id TEXT PRIMARY KEY,
          ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          user_id INTEGER NULL REFERENCES users(id) ON DELETE SET NULL,
          role TEXT NOT NULL DEFAULT 'member',
          permission TEXT NOT NULL DEFAULT 'write',
          joined_at INTEGER NOT NULL,
          UNIQUE (ledger_id, user_id)
        );
        CREATE INDEX IF NOT EXISTS idx_ledger_members_ledger ON ledger_members(ledger_id);
        CREATE INDEX IF NOT EXISTS idx_ledger_members_user ON ledger_members(user_id);

        CREATE TABLE IF NOT EXISTS ledger_categories (
          id TEXT PRIMARY KEY,
          ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          color TEXT NOT NULL,
          parent_id TEXT NULL REFERENCES ledger_categories(id) ON DELETE RESTRICT
        );
        CREATE INDEX IF NOT EXISTS idx_ledger_categories_ledger ON ledger_categories(ledger_id);

        CREATE TABLE IF NOT EXISTS bills (
          id TEXT PRIMARY KEY,
          ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
          title TEXT NOT NULL,
          amount_cents INTEGER NOT NULL,
          category_id TEXT NOT NULL REFERENCES ledger_categories(id) ON DELETE RESTRICT,
          date TEXT NOT NULL,
          payer_id TEXT NULL REFERENCES ledger_members(id) ON DELETE SET NULL,
          paid_at TEXT NULL,
          bearer_ids TEXT NOT NULL,
          bearer_weights TEXT NULL,
          note TEXT NOT NULL DEFAULT '',
          attachments TEXT NOT NULL DEFAULT '[]',
          created_by TEXT NOT NULL,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_bills_ledger ON bills(ledger_id);

        CREATE TABLE IF NOT EXISTS settlements (
          id TEXT PRIMARY KEY,
          ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
          from_member_id TEXT NOT NULL REFERENCES ledger_members(id) ON DELETE CASCADE,
          to_member_id TEXT NOT NULL REFERENCES ledger_members(id) ON DELETE CASCADE,
          amount_cents INTEGER NOT NULL,
          date TEXT NOT NULL,
          note TEXT NOT NULL DEFAULT '',
          attachments TEXT NOT NULL DEFAULT '[]',
          created_by TEXT NOT NULL,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_settlements_ledger ON settlements(ledger_id);

        CREATE TABLE IF NOT EXISTS uploads (
          id TEXT PRIMARY KEY,
          name TEXT NOT NULL,
          type TEXT NOT NULL,
          size INTEGER NOT NULL,
          path TEXT NOT NULL,
          uploaded_by INTEGER NULL REFERENCES users(id) ON DELETE SET NULL,
          created_at INTEGER NOT NULL
        );
      `)
      db.pragma('user_version = 3')
    })()
  }

  if (version < 4) {
    db.transaction(() => {
      db.exec(`
        ALTER TABLE bills ADD COLUMN payer_ids TEXT NOT NULL DEFAULT '[]';
        ALTER TABLE bills ADD COLUMN payer_weights TEXT NULL;

        UPDATE bills
        SET payer_ids = json_array(payer_id)
        WHERE payer_id IS NOT NULL AND payer_ids = '[]';
      `)
      db.pragma('user_version = 4')
    })()
  }

  if (version < 5) {
    db.transaction(() => {
      db.exec("ALTER TABLE bills ADD COLUMN payers TEXT NOT NULL DEFAULT '[]'")
      const rows = db
        .prepare('SELECT id, payer_ids, payer_weights, paid_at FROM bills')
        .all() as Array<{
        id: string
        payer_ids: string | null
        payer_weights: string | null
        paid_at: string | null
      }>
      const update = db.prepare('UPDATE bills SET payers = ? WHERE id = ?')
      for (const row of rows) {
        let ids: string[] = []
        let weights: Record<string, number> | null = null
        try {
          ids = JSON.parse(row.payer_ids ?? '[]') as string[]
        } catch {
          ids = []
        }
        try {
          weights = JSON.parse(row.payer_weights ?? 'null') as Record<string, number> | null
        } catch {
          weights = null
        }
        const entries = ids.map((memberId) => {
          const entry: { memberId: string; weight?: number; paidAt: string | null } = {
            memberId,
            paidAt: row.paid_at ?? null,
          }
          const weight = weights ? Number(weights[memberId]) : NaN
          if (Number.isFinite(weight) && weight > 0) entry.weight = weight
          return entry
        })
        update.run(JSON.stringify(entries), row.id)
      }
      db.pragma('user_version = 5')
    })()
  }

  if (version < 6) {
    db.transaction(() => {
      db.exec("ALTER TABLE ledger_categories ADD COLUMN icon TEXT NOT NULL DEFAULT ''")
      const knownIcons: Record<string, string> = {
        餐饮: 'food',
        Food: 'food',
        交通: 'transport',
        Transport: 'transport',
        购物: 'shopping',
        Shopping: 'shopping',
        其他: 'other',
        Other: 'other',
      }
      const rows = db
        .prepare("SELECT id, name FROM ledger_categories WHERE icon = ''")
        .all() as Array<{ id: string; name: string }>
      const update = db.prepare('UPDATE ledger_categories SET icon = ? WHERE id = ?')
      for (const row of rows) {
        const icon = knownIcons[row.name]
        if (icon) update.run(icon, row.id)
      }
      db.pragma('user_version = 6')
    })()
  }

  if (version < 7) {
    db.transaction(() => {
      db.exec(`
        ALTER TABLE uploads ADD COLUMN sha256 TEXT NULL;

        CREATE TABLE IF NOT EXISTS ledger_attachment_folders (
          id TEXT PRIMARY KEY,
          ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          created_at INTEGER NOT NULL,
          UNIQUE (ledger_id, name)
        );
        CREATE INDEX IF NOT EXISTS idx_attachment_folders_ledger ON ledger_attachment_folders(ledger_id);

        CREATE TABLE IF NOT EXISTS ledger_attachments (
          ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
          upload_id TEXT NOT NULL REFERENCES uploads(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          folder_id TEXT NULL REFERENCES ledger_attachment_folders(id) ON DELETE SET NULL,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL,
          PRIMARY KEY (ledger_id, upload_id)
        );
        CREATE INDEX IF NOT EXISTS idx_ledger_attachments_ledger ON ledger_attachments(ledger_id);
        CREATE INDEX IF NOT EXISTS idx_ledger_attachments_folder ON ledger_attachments(folder_id);
        CREATE INDEX IF NOT EXISTS idx_uploads_sha256 ON uploads(sha256);
      `)

      // 回填已有 uploads 的 sha256（用于同账本附件去重）
      const uploadsDir = path.join(dataDir, 'uploads')
      const uploads = db
        .prepare('SELECT id, path FROM uploads WHERE sha256 IS NULL')
        .all() as Array<{ id: string; path: string }>
      const updateHash = db.prepare('UPDATE uploads SET sha256 = ? WHERE id = ?')
      for (const row of uploads) {
        const filePath = path.join(uploadsDir, row.path)
        if (!existsSync(filePath)) continue
        const hash = createHash('sha256').update(readFileSync(filePath)).digest('hex')
        updateHash.run(hash, row.id)
      }

      // 把已有账目 / 转账记录中的附件收编为账本附件库记录
      const insertAttachment = db.prepare(
        `INSERT OR IGNORE INTO ledger_attachments
          (ledger_id, upload_id, name, folder_id, created_at, updated_at)
         VALUES (?, ?, ?, NULL, ?, ?)`,
      )
      const getUpload = db.prepare('SELECT id, name, created_at FROM uploads WHERE id = ?')
      const now = Date.now()
      const tables = ['bills', 'settlements'] as const
      for (const table of tables) {
        const rows = db
          .prepare(`SELECT ledger_id, attachments, created_at FROM ${table}`)
          .all() as Array<{ ledger_id: string; attachments: string; created_at: number }>
        for (const row of rows) {
          let items: Array<{ id?: string; name?: string }> = []
          try {
            items = JSON.parse(row.attachments ?? '[]') as Array<{ id?: string; name?: string }>
          } catch {
            items = []
          }
          if (!Array.isArray(items)) continue
          for (const item of items) {
            if (!item || typeof item.id !== 'string') continue
            const upload = getUpload.get(item.id) as
              | { id: string; name: string; created_at: number }
              | undefined
            if (!upload) continue
            insertAttachment.run(
              row.ledger_id,
              upload.id,
              (typeof item.name === 'string' && item.name.trim()) || upload.name,
              upload.created_at ?? row.created_at ?? now,
              now,
            )
          }
        }
      }
      db.pragma('user_version = 7')
    })()
  }

  if (version < 8) {
    db.transaction(() => {
      interface OldPayer {
        memberId: string
        weight?: number
        paidAt: string | null
      }
      interface NewPaymentDetail {
        id: string
        categoryId: string
        memberId: string | null
        amountCents: number
        paidAt: string | null
      }
      interface NewBearerDetail {
        memberId: string
        amountCents: number
      }
      const rows = db
        .prepare(
          'SELECT id, ledger_id, amount_cents, category_id, payers, bearer_ids, bearer_weights FROM bills',
        )
        .all() as Array<{
        id: string
        ledger_id: string
        amount_cents: number
        category_id: string
        payers: string
        bearer_ids: string
        bearer_weights: string | null
      }>
      const ownerStmt = db.prepare(
        "SELECT id FROM ledger_members WHERE ledger_id = ? AND role = 'owner' LIMIT 1",
      )
      const update = db.prepare(
        'UPDATE bills SET payers = ?, bearer_ids = ?, bearer_weights = NULL WHERE id = ?',
      )
      const parse = <T>(raw: string | null, fallback: T): T => {
        if (!raw) return fallback
        try {
          return JSON.parse(raw) as T
        } catch {
          return fallback
        }
      }
      for (const row of rows) {
        const total = row.amount_cents
        // 旧付款记录 -> 付款明细（分类沿用原账目分类，金额按原权重分摊）
        const oldPayers = parse<OldPayer[]>(row.payers, [])
        let paymentDetails: NewPaymentDetail[]
        if (oldPayers.length === 0) {
          paymentDetails = [
            {
              id: randomUUID(),
              categoryId: row.category_id,
              memberId: null,
              amountCents: total,
              paidAt: null,
            },
          ]
        } else {
          const shares = allocateCents(
            total,
            oldPayers.map((entry) =>
              Number.isFinite(entry.weight) && entry.weight! > 0 ? entry.weight! : 1,
            ),
          )
          paymentDetails = oldPayers.map((entry, index) => ({
            id: randomUUID(),
            categoryId: row.category_id,
            memberId: entry.memberId,
            amountCents: shares[index] ?? 0,
            paidAt: entry.paidAt ?? null,
          }))
        }
        // 旧承担人 ids + 权重 -> 承担明细（含分摊金额）
        let bearerIds = parse<string[]>(row.bearer_ids, [])
        if (bearerIds.length === 0) {
          const owner = ownerStmt.get(row.ledger_id) as { id: string } | undefined
          bearerIds = owner ? [owner.id] : []
        }
        const oldWeights = parse<Record<string, number> | null>(row.bearer_weights, null)
        let bearerDetails: NewBearerDetail[]
        if (bearerIds.length === 0) {
          bearerDetails = []
        } else {
          const shares = allocateCents(
            total,
            bearerIds.map((id) => {
              const weight = oldWeights ? Number(oldWeights[id]) : NaN
              return Number.isFinite(weight) && weight > 0 ? weight : 1
            }),
          )
          bearerDetails = bearerIds.map((memberId, index) => ({
            memberId,
            amountCents: shares[index] ?? 0,
          }))
        }
        update.run(
          JSON.stringify(paymentDetails),
          JSON.stringify(bearerDetails),
          row.id,
        )
      }
      db.pragma('user_version = 8')
    })()
  }

  if (version < 9) {
    // 自动备份迁移前数据库（含 WAL 内容由 SQLite 检查点合并到主文件）
    db.pragma('wal_checkpoint(TRUNCATE)')
    const backupPath = path.join(dataDir, `eika-bill.v8-backup-${Date.now()}.db`)
    copyFileSync(dbPath, backupPath)

    // 迁移期间使用严格递增的虚拟时钟，保证所有新旧 ID 不重复（同一毫秒 workerId=0 序列空间也不用等待）
    let migrationClock = Date.now()
    const gen = newSnowflakeGenerator(0, () => ++migrationClock)
    const map = <T extends string | number | null>(table: string, idColumn: string): ((old: T) => T) => {
      const tableMap = new Map<string, string>()
      const rows = db.prepare(`SELECT ${idColumn} AS id FROM ${table}`).all() as Array<{ id: T }>
      for (const row of rows) {
        if (row.id === null) continue
        tableMap.set(String(row.id), gen.nextId())
      }
      return ((old: T): T => {
        if (old === null) return null as T
        return (tableMap.get(String(old)) ?? String(old)) as T
      }) as (old: T) => T
    }

    const mapUser = map<string>('users', 'id')
    const mapLedger = map<string>('ledgers', 'id')
    const mapMember = map<string>('ledger_members', 'id')
    const mapCategory = map<string>('ledger_categories', 'id')
    const mapBill = map<string>('bills', 'id')
    const mapSettlement = map<string>('settlements', 'id')
    const mapUpload = map<string>('uploads', 'id')
    const mapFolder = map<string>('ledger_attachment_folders', 'id')

    const parse = <T>(raw: string | null, fallback: T): T => {
      if (!raw) return fallback
      try {
        return JSON.parse(raw) as T
      } catch {
        return fallback
      }
    }
    const rewriteAttachmentIds = (raw: string): string => {
      const list = parse<Array<{ id?: string }>>(raw, [])
      if (!Array.isArray(list)) return '[]'
      return JSON.stringify(list.map((a) => ({ ...a, id: a.id ? mapUpload(a.id) : a.id })))
    }
    const rewritePayers = (raw: string): string => {
      const list = parse<
        Array<{
          id?: string
          categoryId?: string
          memberId?: string | null
          amountCents?: number
          paidAt?: string | null
        }>
      >(raw, [])
      if (!Array.isArray(list)) return '[]'
      return JSON.stringify(
        list.map((p) => ({
          id: gen.nextId(),
          categoryId: p.categoryId ? mapCategory(p.categoryId) : p.categoryId,
          memberId: p.memberId ? mapMember(p.memberId) : null,
          amountCents: p.amountCents ?? 0,
          paidAt: p.paidAt ?? null,
        })),
      )
    }
    const rewriteBearerIds = (raw: string): string => {
      const list = parse<Array<{ memberId: string; amountCents: number }>>(raw, [])
      if (!Array.isArray(list)) return '[]'
      return JSON.stringify(
        list.map((b) => ({ memberId: mapMember(b.memberId), amountCents: b.amountCents })),
      )
    }

    db.pragma('foreign_keys = OFF')
    try {
      db.transaction(() => {
        db.exec(`
          CREATE TABLE users_new (
            id TEXT PRIMARY KEY,
            username TEXT NOT NULL COLLATE NOCASE UNIQUE,
            display_name TEXT NOT NULL,
            password_hash TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            role TEXT NOT NULL DEFAULT 'user',
            is_active INTEGER NOT NULL DEFAULT 1
          );

          CREATE TABLE sessions_new (
            token_hash TEXT PRIMARY KEY,
            user_id TEXT NOT NULL REFERENCES users_new(id) ON DELETE CASCADE,
            created_at INTEGER NOT NULL,
            expires_at INTEGER NOT NULL
          );
          CREATE INDEX idx_sessions_new_user_id ON sessions_new(user_id);
          CREATE INDEX idx_sessions_new_expires_at ON sessions_new(expires_at);

          CREATE TABLE ledgers_new (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            color TEXT NOT NULL,
            created_by TEXT NULL REFERENCES users_new(id) ON DELETE SET NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
          );

          CREATE TABLE ledger_members_new (
            id TEXT PRIMARY KEY,
            ledger_id TEXT NOT NULL REFERENCES ledgers_new(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            user_id TEXT NULL REFERENCES users_new(id) ON DELETE SET NULL,
            role TEXT NOT NULL DEFAULT 'member',
            permission TEXT NOT NULL DEFAULT 'write',
            joined_at INTEGER NOT NULL,
            UNIQUE (ledger_id, user_id)
          );
          CREATE INDEX idx_ledger_members_new_ledger ON ledger_members_new(ledger_id);
          CREATE INDEX idx_ledger_members_new_user ON ledger_members_new(user_id);

          CREATE TABLE ledger_categories_new (
            id TEXT PRIMARY KEY,
            ledger_id TEXT NOT NULL REFERENCES ledgers_new(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            icon TEXT NOT NULL DEFAULT '',
            parent_id TEXT NULL REFERENCES ledger_categories_new(id) ON DELETE RESTRICT
          );
          CREATE INDEX idx_ledger_categories_new_ledger ON ledger_categories_new(ledger_id);

          CREATE TABLE bills_new (
            id TEXT PRIMARY KEY,
            ledger_id TEXT NOT NULL REFERENCES ledgers_new(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            amount_cents INTEGER NOT NULL,
            category_id TEXT NOT NULL REFERENCES ledger_categories_new(id) ON DELETE RESTRICT,
            date TEXT NOT NULL,
            payer_id TEXT NULL REFERENCES ledger_members_new(id) ON DELETE SET NULL,
            paid_at TEXT NULL,
            bearer_ids TEXT NOT NULL,
            bearer_weights TEXT NULL,
            note TEXT NOT NULL DEFAULT '',
            attachments TEXT NOT NULL DEFAULT '[]',
            created_by TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            payer_ids TEXT NOT NULL DEFAULT '[]',
            payer_weights TEXT NULL,
            payers TEXT NOT NULL DEFAULT '[]'
          );
          CREATE INDEX idx_bills_new_ledger ON bills_new(ledger_id);

          CREATE TABLE settlements_new (
            id TEXT PRIMARY KEY,
            ledger_id TEXT NOT NULL REFERENCES ledgers_new(id) ON DELETE CASCADE,
            from_member_id TEXT NOT NULL REFERENCES ledger_members_new(id) ON DELETE CASCADE,
            to_member_id TEXT NOT NULL REFERENCES ledger_members_new(id) ON DELETE CASCADE,
            amount_cents INTEGER NOT NULL,
            date TEXT NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            attachments TEXT NOT NULL DEFAULT '[]',
            created_by TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
          );
          CREATE INDEX idx_settlements_new_ledger ON settlements_new(ledger_id);

          CREATE TABLE uploads_new (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            type TEXT NOT NULL,
            size INTEGER NOT NULL,
            path TEXT NOT NULL,
            uploaded_by TEXT NULL REFERENCES users_new(id) ON DELETE SET NULL,
            created_at INTEGER NOT NULL,
            sha256 TEXT NULL
          );
          CREATE INDEX idx_uploads_new_sha256 ON uploads_new(sha256);

          CREATE TABLE ledger_attachment_folders_new (
            id TEXT PRIMARY KEY,
            ledger_id TEXT NOT NULL REFERENCES ledgers_new(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            UNIQUE (ledger_id, name)
          );
          CREATE INDEX idx_attachment_folders_new_ledger ON ledger_attachment_folders_new(ledger_id);

          CREATE TABLE ledger_attachments_new (
            ledger_id TEXT NOT NULL REFERENCES ledgers_new(id) ON DELETE CASCADE,
            upload_id TEXT NOT NULL REFERENCES uploads_new(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            folder_id TEXT NULL REFERENCES ledger_attachment_folders_new(id) ON DELETE SET NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (ledger_id, upload_id)
          );
          CREATE INDEX idx_ledger_attachments_new_ledger ON ledger_attachments_new(ledger_id);
          CREATE INDEX idx_ledger_attachments_new_folder ON ledger_attachments_new(folder_id);
        `)

        const insertUser = db.prepare(
          `INSERT INTO users_new (id, username, display_name, password_hash, created_at, role, is_active)
           VALUES (?, ?, ?, ?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM users').all() as Array<Record<string, unknown>>) {
          insertUser.run(
            mapUser(r.id as string),
            r.username,
            r.display_name,
            r.password_hash,
            r.created_at,
            r.role ?? 'user',
            r.is_active ?? 1,
          )
        }

        const insertSession = db.prepare(
          `INSERT INTO sessions_new (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM sessions').all() as Array<Record<string, unknown>>) {
          insertSession.run(r.token_hash, mapUser(r.user_id as string), r.created_at, r.expires_at)
        }

        const insertLedger = db.prepare(
          `INSERT INTO ledgers_new (id, name, description, color, created_by, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM ledgers').all() as Array<Record<string, unknown>>) {
          insertLedger.run(
            mapLedger(r.id as string),
            r.name,
            r.description ?? '',
            r.color,
            r.created_by == null ? null : mapUser(r.created_by as string),
            r.created_at,
            r.updated_at,
          )
        }

        const insertMember = db.prepare(
          `INSERT INTO ledger_members_new (id, ledger_id, name, user_id, role, permission, joined_at)
           VALUES (?, ?, ?, ?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM ledger_members').all() as Array<Record<string, unknown>>) {
          insertMember.run(
            mapMember(r.id as string),
            mapLedger(r.ledger_id as string),
            r.name,
            r.user_id == null ? null : mapUser(r.user_id as string),
            r.role ?? 'member',
            r.permission ?? 'write',
            r.joined_at,
          )
        }

        const insertCategory = db.prepare(
          `INSERT INTO ledger_categories_new (id, ledger_id, name, color, icon, parent_id)
           VALUES (?, ?, ?, ?, ?, ?)`,
        )
        const categoryRows = db.prepare('SELECT * FROM ledger_categories').all() as Array<
          Record<string, unknown>
        >
        for (const r of categoryRows) {
          insertCategory.run(
            mapCategory(r.id as string),
            mapLedger(r.ledger_id as string),
            r.name,
            r.color,
            r.icon ?? '',
            r.parent_id == null ? null : mapCategory(r.parent_id as string),
          )
        }

        const insertBill = db.prepare(
          `INSERT INTO bills_new (
             id, ledger_id, title, amount_cents, category_id, date, payer_id, paid_at,
             bearer_ids, bearer_weights, note, attachments, created_by, created_at, updated_at,
             payer_ids, payer_weights, payers
           ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM bills').all() as Array<Record<string, unknown>>) {
          insertBill.run(
            mapBill(r.id as string),
            mapLedger(r.ledger_id as string),
            r.title,
            r.amount_cents,
            mapCategory(r.category_id as string),
            r.date,
            r.payer_id == null ? null : mapMember(r.payer_id as string),
            r.paid_at ?? null,
            rewriteBearerIds((r.bearer_ids as string) ?? '[]'),
            r.bearer_weights ?? null,
            r.note ?? '',
            rewriteAttachmentIds((r.attachments as string) ?? '[]'),
            mapMember(r.created_by as string),
            r.created_at,
            r.updated_at,
            (r.payer_ids as string) ?? '[]',
            r.payer_weights ?? null,
            rewritePayers((r.payers as string) ?? '[]'),
          )
        }

        const insertSettlement = db.prepare(
          `INSERT INTO settlements_new (
             id, ledger_id, from_member_id, to_member_id, amount_cents, date,
             note, attachments, created_by, created_at, updated_at
           ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM settlements').all() as Array<Record<string, unknown>>) {
          insertSettlement.run(
            mapSettlement(r.id as string),
            mapLedger(r.ledger_id as string),
            mapMember(r.from_member_id as string),
            mapMember(r.to_member_id as string),
            r.amount_cents,
            r.date,
            r.note ?? '',
            rewriteAttachmentIds((r.attachments as string) ?? '[]'),
            mapMember(r.created_by as string),
            r.created_at,
            r.updated_at,
          )
        }

        const uploadsDir = path.join(dataDir, 'uploads')
        const insertUpload = db.prepare(
          `INSERT INTO uploads_new (id, name, type, size, path, uploaded_by, created_at, sha256)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
        )
        const uploadRows = db.prepare('SELECT * FROM uploads').all() as Array<Record<string, unknown>>
        for (const r of uploadRows) {
          const newId = mapUpload(r.id as string)
          const oldName = (r.path as string) || (r.id as string)
          const oldFile = path.join(uploadsDir, path.basename(oldName))
          const newFile = path.join(uploadsDir, newId)
          if (existsSync(oldFile) && oldFile !== newFile) {
            renameSync(oldFile, newFile)
          }
          insertUpload.run(
            newId,
            r.name,
            r.type,
            r.size,
            newId,
            r.uploaded_by == null ? null : mapUser(r.uploaded_by as string),
            r.created_at,
            r.sha256 ?? null,
          )
        }

        const insertFolder = db.prepare(
          `INSERT INTO ledger_attachment_folders_new (id, ledger_id, name, created_at)
           VALUES (?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM ledger_attachment_folders').all() as Array<
          Record<string, unknown>
        >) {
          insertFolder.run(
            mapFolder(r.id as string),
            mapLedger(r.ledger_id as string),
            r.name,
            r.created_at,
          )
        }

        const insertLa = db.prepare(
          `INSERT INTO ledger_attachments_new
             (ledger_id, upload_id, name, folder_id, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?)`,
        )
        for (const r of db.prepare('SELECT * FROM ledger_attachments').all() as Array<
          Record<string, unknown>
        >) {
          insertLa.run(
            mapLedger(r.ledger_id as string),
            mapUpload(r.upload_id as string),
            r.name,
            r.folder_id == null ? null : mapFolder(r.folder_id as string),
            r.created_at,
            r.updated_at,
          )
        }

        for (const table of [
          'ledger_attachments',
          'ledger_attachment_folders',
          'uploads',
          'settlements',
          'bills',
          'ledger_categories',
          'ledger_members',
          'ledgers',
          'sessions',
          'users',
        ]) {
          db.exec(`DROP TABLE ${table}`)
          db.exec(`ALTER TABLE ${table}_new RENAME TO ${table}`)
        }
        db.pragma('user_version = 9')
      })()
    } finally {
      db.pragma('foreign_keys = ON')
    }
  }

  // 顺带清理过期会话，避免表无限增长
  db.prepare('DELETE FROM sessions WHERE expires_at <= ?').run(Date.now())
}
