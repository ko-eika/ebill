
CREATE TABLE IF NOT EXISTS users (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL COLLATE NOCASE UNIQUE,
  display_name TEXT NOT NULL,
  password_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  role TEXT NOT NULL DEFAULT 'user',
  is_active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE IF NOT EXISTS sessions (
  token_hash TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions(user_id);
CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);

CREATE TABLE IF NOT EXISTS ledgers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  color TEXT NOT NULL,
  created_by TEXT NULL REFERENCES users(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS ledger_members (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  user_id TEXT NULL REFERENCES users(id) ON DELETE SET NULL,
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
  icon TEXT NOT NULL DEFAULT '',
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
  updated_at INTEGER NOT NULL,
  payer_ids TEXT NOT NULL DEFAULT '[]',
  payer_weights TEXT NULL,
  payers TEXT NOT NULL DEFAULT '[]'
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
  uploaded_by TEXT NULL REFERENCES users(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL,
  sha256 TEXT NULL
);
CREATE INDEX IF NOT EXISTS idx_uploads_sha256 ON uploads(sha256);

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
