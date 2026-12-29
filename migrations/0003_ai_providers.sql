-- 0003_ai_providers: 供应商 + 模型列表
-- 旧 ai_models 一表同时承载「连接配置（接口地址 / 密钥 / 可见性）」与「模型能力与参数」；
-- v11 拆为 ai_providers（连接、共享与启用）+ ai_models（每个供应商下多个模型的能力配置）。
-- 迁移策略：同一用户下「接口地址 + 密钥 + 可见性 + 启用状态 + 授权名单」完全相同的旧模型合并为一个供应商；
-- 模型 id 保持不变，因此 ai_user_prefs.default_model_id 与历史引用继续有效。

CREATE TABLE IF NOT EXISTS ai_providers (
  id TEXT PRIMARY KEY,
  owner_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  protocol TEXT NOT NULL DEFAULT 'openai',
  base_url TEXT NOT NULL,
  api_key TEXT NOT NULL DEFAULT '',
  enabled INTEGER NOT NULL DEFAULT 1,
  visibility TEXT NOT NULL DEFAULT 'private',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_providers_owner ON ai_providers(owner_id);

CREATE TABLE IF NOT EXISTS ai_provider_shares (
  provider_id TEXT NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (provider_id, user_id)
);
CREATE INDEX IF NOT EXISTS idx_ai_provider_shares_user ON ai_provider_shares(user_id);

CREATE TABLE IF NOT EXISTS ai_models_v11 (
  id TEXT PRIMARY KEY,
  provider_id TEXT NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  model TEXT NOT NULL,
  context_window INTEGER NOT NULL DEFAULT 32768,
  max_output_tokens INTEGER NOT NULL DEFAULT 4096,
  input_types TEXT NOT NULL DEFAULT '["text"]',
  reasoning_levels TEXT NOT NULL DEFAULT '[]',
  reasoning_mapping TEXT NOT NULL DEFAULT '{}',
  default_reasoning_level TEXT NOT NULL DEFAULT '',
  supports_tools INTEGER NOT NULL DEFAULT 1,
  temperature REAL NOT NULL DEFAULT 0.2,
  extra_body TEXT NOT NULL DEFAULT '',
  enabled INTEGER NOT NULL DEFAULT 1,
  last_test_at INTEGER NULL,
  last_test_ok INTEGER NULL,
  last_test_message TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

-- 旧模型分组键（供应商 + 授权名单签名）
CREATE TEMP TABLE _ai_mig_models AS
SELECT
  m.id AS model_id,
  m.owner_id || '|' || m.base_url || '|' || m.visibility || '|' || m.enabled || '|' || m.api_key || '|' ||
  COALESCE((
    SELECT group_concat(x.user_id, ',')
    FROM (SELECT s.user_id FROM ai_model_shares s WHERE s.model_id = m.id ORDER BY s.user_id) x
  ), '') AS grp
FROM ai_models m;

INSERT INTO ai_providers (id, owner_id, name, protocol, base_url, api_key, enabled, visibility, created_at, updated_at)
SELECT
  'p' || MIN(m.id),
  m.owner_id,
  MIN(m.name),
  'openai',
  m.base_url,
  m.api_key,
  m.enabled,
  m.visibility,
  MIN(m.created_at),
  MAX(m.updated_at)
FROM ai_models m
JOIN _ai_mig_models g ON g.model_id = m.id
GROUP BY g.grp;

INSERT INTO ai_provider_shares (provider_id, user_id, created_at)
SELECT
  'p' || (SELECT MIN(g2.model_id) FROM _ai_mig_models g2 WHERE g2.grp = g.grp),
  s.user_id,
  MIN(s.created_at)
FROM ai_model_shares s
JOIN _ai_mig_models g ON g.model_id = s.model_id
GROUP BY g.grp, s.user_id;

-- 旧能力开关映射：
-- - supports_vision：1 → ["text","image"]，0 → ["text"]
-- - reasoning：0 → 仅 off（映射 reasoning_effort: none，保持旧行为）；1 → off/low/medium/high（默认 medium）
-- - max_tokens → max_output_tokens；上下文窗口默认 32768
INSERT INTO ai_models_v11 (
  id, provider_id, name, model, context_window, max_output_tokens,
  input_types, reasoning_levels, reasoning_mapping, default_reasoning_level,
  supports_tools, temperature, extra_body, enabled,
  last_test_at, last_test_ok, last_test_message, created_at, updated_at
)
SELECT
  m.id,
  'p' || (SELECT MIN(g2.model_id) FROM _ai_mig_models g2 WHERE g2.grp = g.grp),
  m.name,
  m.model,
  32768,
  m.max_tokens,
  CASE WHEN m.supports_vision != 0 THEN '["text","image"]' ELSE '["text"]' END,
  CASE WHEN m.reasoning != 0 THEN '["off","low","medium","high"]' ELSE '["off"]' END,
  CASE WHEN m.reasoning != 0
    THEN '{"off":{"reasoning_effort":"none"},"low":{"reasoning_effort":"low"},"medium":{"reasoning_effort":"medium"},"high":{"reasoning_effort":"high"}}'
    ELSE '{"off":{"reasoning_effort":"none"}}'
  END,
  CASE WHEN m.reasoning != 0 THEN 'medium' ELSE 'off' END,
  m.supports_tools,
  m.temperature,
  m.extra_body,
  m.enabled,
  m.last_test_at,
  m.last_test_ok,
  m.last_test_message,
  m.created_at,
  m.updated_at
FROM ai_models m
JOIN _ai_mig_models g ON g.model_id = m.id;

DROP TABLE _ai_mig_models;
DROP TABLE ai_model_shares;
DROP TABLE ai_models;
ALTER TABLE ai_models_v11 RENAME TO ai_models;
CREATE INDEX IF NOT EXISTS idx_ai_models_provider ON ai_models(provider_id);
