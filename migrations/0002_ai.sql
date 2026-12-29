-- 0002_ai: AI 模型配置（用户私有 / 指定共享 / 公开）、共享授权与每人默认模型
CREATE TABLE IF NOT EXISTS ai_models (
  id TEXT PRIMARY KEY,
  owner_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  base_url TEXT NOT NULL,
  api_key TEXT NOT NULL DEFAULT '',
  model TEXT NOT NULL,
  temperature REAL NOT NULL DEFAULT 0.2,
  max_tokens INTEGER NOT NULL DEFAULT 1024,
  reasoning INTEGER NOT NULL DEFAULT 0,
  supports_tools INTEGER NOT NULL DEFAULT 1,
  supports_vision INTEGER NOT NULL DEFAULT 1,
  extra_body TEXT NOT NULL DEFAULT '',
  enabled INTEGER NOT NULL DEFAULT 1,
  visibility TEXT NOT NULL DEFAULT 'private',
  last_test_at INTEGER NULL,
  last_test_ok INTEGER NULL,
  last_test_message TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_models_owner ON ai_models(owner_id);

CREATE TABLE IF NOT EXISTS ai_model_shares (
  model_id TEXT NOT NULL REFERENCES ai_models(id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (model_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_ai_model_shares_user ON ai_model_shares(user_id);

CREATE TABLE IF NOT EXISTS ai_user_prefs (
  user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
  default_model_id TEXT NULL REFERENCES ai_models(id) ON DELETE SET NULL,
  updated_at INTEGER NOT NULL
);
