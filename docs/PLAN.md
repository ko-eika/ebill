# EikaBill 项目计划

> 更新：2026-12-28（文档重整 + 仓库布局迁移；路线图自原 `docs/FEATURE_PLAN.md` 迁入，原稿归档在 [archive/FEATURE_PLAN-2026-12-24.md](./archive/FEATURE_PLAN-2026-12-24.md)）。
> 当前真实状态与验证证据见 [PROGRESS.md](./PROGRESS.md)；部署与升级见 [DEPLOY.md](./DEPLOY.md)；开发标准见 [STANDARDS.md](./STANDARDS.md)。

## 1. 目标与非目标

**一句话**：本地优先的个人/家庭共同账单系统——多账本、成员与权限、多级分类、付款/承担明细、结算与附件库，支持开放账本交换格式 `.ebill` 的导出、导入与逐条差异决策。

### 目标

1. 账号与权限：首个账号为管理员（`admin`），其余为普通用户（`user`）；全局管理员仅负责用户管理，不自动拥有账本数据权限；账本内角色为所有者 / 管理 / 读写 / 只读，所有者拥有账本最高权限。
2. 账本核心：账本、成员（可绑定或仅本地）、多级分类（颜色 + 图标）、账目（多条付款明细 + 多条承担明细）、结算（统计、方案、一键结算、转账记录）、附件库（内容去重、文件夹、预览/下载）。
3. 对外开放格式：`.ebill` 标准 ZIP 归档（`manifest.json` + `ledger.json` + `files/<sha256>`），规范见 [EBILLE_FORMAT.md](./EBILLE_FORMAT.md)；导入支持 `new` / `replace` / `merge` 三种模式与逐条决策。
4. 体验：深浅主题 + 8 组预设/自定义主题色、中英文 i18n、桌面/移动端响应式布局、附件库文件管理式交互、表单 IME 兼容。
5. 交付：Rust 单二进制（编译期内嵌前端）、SQLite（WAL + 外键）、单容器非 root 运行、CI 门禁（typecheck/build/test）。
6. 数据兼容：SQLite v9 基线 + 增量迁移（最新 v11），旧版 scrypt 密码摘要仍可登录（登录后自动升级为 argon2id）、`.ebill` v1 往返一致。
7. AI 助手（v0.7.0 起，v0.7.2 重构为供应商 + 模型列表）：用户自带 OpenAI 兼容模型（本机 LM Studio 等），按供应商配置接口地址 / 协议 / 密钥与可见性（私有 / 共享给指定用户 / 公开），一个供应商下可配置多个模型（上下文窗口、最大输出、输入类型、动态推理等级与逐级参数映射）；助手基于账本真实数据回答并生成**账单草稿卡片**，用户核对后确认入账（助手不直接写库），支持小票/截图识图。

### 非目标（当前不做）

- 多租户 SaaS、水平扩展、读写分离（单实例自托管应用）。
- 收入账目类型、周期账目、预算提醒等（列入后续里程碑，未开工）。
- 云同步 / 实时协同、桌面端（Tauri）/ PWA（列入 `v0.4+` 规划，视优先级）。
- 第三方客户端 SDK；仅提供 `.ebill` 规范与示例。

## 2. 已确定的技术方案

| 项 | 选择 |
|---|---|
| 后端 | Rust stable（axum 0.8 + tokio + rusqlite bundled + zip + serde/chrono）；单二进制，前端 `dist` 由 `build.rs` 编译期内嵌 |
| 数据库 | SQLite（`user_version = 9`，WAL + 外键 + `busy_timeout`），`DATA_DIR/eika-bill.db` + `DATA_DIR/uploads/` |
| 密码/会话 | 新密码 argon2id（PHC）；存量 scrypt 兼容校验（Node 兼容夹具）并在成功登录后升级；会话令牌 32 字节随机数，DB 存 SHA-256 摘要；Cookie `HttpOnly; SameSite=Lax`，`COOKIE_SECURE` 控制 `Secure` |
| 主键 | 雪花算法十进制字符串（见 [ID_SPEC.md](./ID_SPEC.md)） |
| 前端 | Vue 3 + Vite + TypeScript + Naive UI + Vue Router + Pinia + vue-i18n（zh-CN / en）+ ECharts 6（按需） |
| 主题 | `src/theme.ts` 为唯一令牌来源：8 组预设 + 自定义主色 + 深/浅中性色 + `themeOverridesFor()` / `cssVarsFor()` |
| 部署 | 多阶段 `Dockerfile`，非 root（uid 10001），`/data` 卷，根路径 `/api/health` 健康检查；默认挂在 `/ebill/`（`BASE_PATH` 可配，`/` 为根路径） |
| 协议兼容 | HTTP JSON 契约使用 camelCase 字段；错误信封 `{error:{code,message,details?}}`（UPPER_SNAKE code） |

### 仓库结构

- **现状（统一布局，2026-12-28 已迁移）**：根目录 Rust crate（`Cargo.toml` / `build.rs` / `src/` / `migrations/` / `tests/`）+ `web/` 前端（含 `web/package.json`、`web/package-lock.json` 与 `web/scripts/api-parity.mjs`）+ 统一 `docs/`，与 FrpCert 一致；根目录无 npm 工程。
- **后端模块结构（2026-12-29 重构，`v0.7.1` 发布）**：`src/` 顶层只留 `main.rs` / `lib.rs` 与公共基础（`config` / `db` / `error` / `state` / `models` / `permissions` / `validation` / `util` / `snowflake` / `embedded`）；HTTP 层集中在 `api/`（`mod.rs` 路由与中间件、`static_assets.rs`、处理器 `auth` / `users` / `ledgers` / `attachments` / `ebill` / `ai`）；领域按目录聚合：`auth/`、`users/`、`ledgers/{data,rules}`、`attachments/`、`ebill/{types,archive,plan,import,export}`、`ai/{client,models,context,prompt,tools,chat}`。处理器只做参数提取 / 调领域 / 映射错误 / 返回 JSON，业务规则与 SQL 在领域模块。
- 迁移细节与验证见 [PROGRESS.md](./PROGRESS.md)；`migrations/0001_baseline_v9.sql` 为 v9 基线，编号增量迁移器（EB-14）已于 2026-12-29 建立（`src/db.rs` 的 `MIGRATIONS` + `migrate()` + `schema_migrations` 记录表），后续结构变更一律追加 `migrations/NNNN_*.sql`。

## 3. 总体架构

```
浏览器 ── /ebill/* ──▶ Rust 服务（axum） ──▶ SPA 内嵌资源（build.rs 嵌入 web/dist）
              │              └─ <base href="/ebill/">（按 BASE_PATH 注入）
              ├─ /ebill/api/* ─▶ 认证 / 用户 / 账本 / 成员 / 分类 / 账目 / 结算 / 附件 / .ebill
              │              ├─ 权限：系统角色 + 账本成员权限（服务端强制）
              │              ├─ SQLite（DATA_DIR/eika-bill.db，v9）+ 雪花 ID
              │              └─ 附件文件（DATA_DIR/uploads/<id>，同账本 sha256 去重）
              └─ /api/health ─ 根路径健康检查（固定保留）
```

- 单实例、无外部依赖；所有运行期数据在 `DATA_DIR`（默认 `data`，容器 `/data`），备份该目录即备份应用。
- 前端产物编译期内嵌进二进制；本地开发由 Vite 把 `/ebill/api` 代理到后端（默认 `BASE_PATH=/ebill`）。

## 4. 数据模型（SQLite v11）

> 最新 schema 版本 11：`0001_baseline_v9`（v9 基线）+ `0002_ai`（v10：AI 模型 / 共享 / 偏好初版）+ `0003_ai_providers`（v11：供应商 + 模型列表）。

| 表 | 主要列 / 关系 | 说明 |
|---|---|---|
| `users` | `id`（雪花字符串）, `username` UNIQUE, `display_name`, `password_hash`, `role`（`admin`/`user`）, `disabled`, `created_at` | 用户；首个注册账号为管理员 |
| `sessions` | `token_hash` PK, `user_id`, `expires_at` | 7 天会话；停用/改密/重置密码时删除 |
| `ledgers` | `id`, `name`, `description`, `color`, `owner_user_id`, `created_at`, `updated_at` | 账本 |
| `ledger_members` | `id`, `ledger_id`, `user_id?`（NULL=未绑定）, `name`, `role`（`owner`/`admin`/`write`/`read`）, `created_at`；`UNIQUE(ledger_id, user_id)` | 成员与权限 |
| `ledger_categories` | `id`, `ledger_id`, `name`, `color`, `icon`, `parent_id?`, `created_at` | 多级分类；禁止成环；同级重名拒绝 |
| `bills` | `id`, `ledger_id`, `title`, `amount_cents`, `date`, `payment_details`(JSON), `bearer_details`(JSON), `note`, `attachments`(JSON), `created_by`, `created_at`, `updated_at` | 账目；付款明细 `[{id,categoryId,memberId|null,amountCents,paidAt}]`、承担明细 `[{memberId,amountCents}]`，两者合计均须等于账目金额 |
| `settlements` | `id`, `ledger_id`, `from_member_id`, `to_member_id`, `amount_cents`, `date`, `note`, `attachments`(JSON), `created_at`, `updated_at` | 转账记录 |
| `uploads` | `id`, `name`, `mime`, `size`, `sha256`, `uploaded_by`, `created_at` | 上传附件元数据；磁盘文件 `DATA_DIR/uploads/<id>` |
| `ledger_attachments` | `ledger_id`, `upload_id`, `name`, `folder_id?`, … | 账本附件库（内容 sha256 去重、文件夹） |
| `ledger_attachment_folders` | `id`, `ledger_id`, `name`, … | 附件文件夹 |
| `ai_providers`（v11） | `id`, `owner_id`, `name`, `protocol`（`openai`）, `base_url`, `api_key`, `enabled`, `visibility`（`private`/`shared`/`public`）, `created_at`, `updated_at` | AI 供应商（接口地址 / 密钥 / 协议 / 可见性 / 启用）；`api_key` 只写不读 |
| `ai_provider_shares`（v11） | `provider_id`, `user_id`, `created_at`（PK `(provider_id, user_id)`） | `visibility = shared` 时授权的用户 |
| `ai_models`（v11） | `id`, `provider_id`（`ON DELETE CASCADE`）, `name`, `model`, `context_window`, `max_output_tokens`, `input_types`（JSON：`text`/`image`/`audio`/`video`）, `reasoning_levels`（JSON 数组）, `reasoning_mapping`（JSON：等级 → 请求体顶层补丁）, `default_reasoning_level`, `supports_tools`, `temperature`, `extra_body`, `enabled`, `last_test_at/ok/message`, `created_at`, `updated_at` | 模型配置；挂在供应商下，一个供应商可配置多个模型 |
| `ai_user_prefs`（v10） | `user_id` PK, `default_model_id`（`ON DELETE SET NULL`）, `updated_at` | 每个用户的默认助手模型 |

- 所有实体主键均为雪花十进制字符串（见 [ID_SPEC.md](./ID_SPEC.md)）；金额以「分」整数存储/计算，接口以「元」传输。
- 迁移历史：`v7` 附件库与内容哈希；`v8` 付款明细/承担明细模型；`v9` 基线；`v10` AI 模型 / 共享 / 偏好（2026-12-29，已随 v0.7.0 发布）；`v11` AI 供应商 + 模型列表（2026-12-29，已随 v0.7.2 发布：旧模型按供应商签名合并迁移、保留模型 ID、`ai_model_shares` 合并到 `ai_provider_shares`）。`user_version < 9` 的旧库需先用 `v0.2.0`（Node 版）迁移。
- 数据库连接：`rusqlite` + `Arc<Mutex<Connection>>`；重活（ZIP、argon2 / scrypt、大导入导出）在 `spawn_blocking` 执行；写操作使用事务。

## 5. 接口与契约

完整 REST 列表与字段见 [API.md](./API.md)；要点：

- 统一错误信封：`{"error":{"code":"UPPER_SNAKE","message":"中文可展示文案","details":[{"path","message"}]}}`；`message` 面向用户，前端不按 `code` 硬编码文案。
- 认证：`/api/auth/{status,setup,login,logout,me,change-password}`；其余 `/api/*` 需登录；用户管理需管理员；账本访问按成员权限（非成员返回 404 `LEDGER_NOT_FOUND`）。
- 账本资源：`/api/ledgers`、`/members`、`/categories`、`/bills`、`/settlements`、`/attachments`、`/attachment-folders`（资源包裹形式如 `{ledger}`，存量契约保持不变）。
- `.ebill`：`GET /api/ledgers/{id}/export`、`POST /api/ledgers/import/plan`、`POST /api/ledgers/import`（raw body，100 MB 上限，`X-Ebill-Decisions` 提交逐条决策）。
- 附件：`POST /api/uploads`（base64 JSON，≤10 MB）、`GET /api/uploads/{id}`、账本附件库接口。
- 健康检查：`GET /api/health`。
- AI（v0.7.2）：`/api/ai/providers`（GET/POST）、`/api/ai/providers/:id`（PATCH/DELETE）、`/api/ai/providers/:id/models`（POST）、`/api/ai/models`（GET/POST，POST 兼容旧扁平写法）、`/api/ai/models/test`（POST）、`/api/ai/models/:id`（PATCH/DELETE）、`/api/ai/prefs`（GET/PUT）、`/api/ai/chat`（POST）、`/api/ai/chat/stream`（POST SSE 流式）；密钥只写不读、供应商与模型仅 owner 可改可删可测、可见性与共享上移到供应商；模型支持上下文窗口、最大输出、输入类型、动态推理等级标签（自定义名称、保留顺序、逐级 JSON 参数映射）；`defaultReasoningLevel` 为后端兼容字段（前端不再配置，未传时按 `off` / `none` / 首个等级推断）；详见 [API.md](./API.md)「AI 供应商、模型与账单助手」。
- 安全基线（v0.5.0 已实现）：会话绑定 CSRF（非安全方法校验 `X-CSRF-Token`）、移除 permissive CORS、`GET /api/uploads/{id}` 按上传者/可读账本成员授权（否则 404）、登录失败限速（429 + `Retry-After`）、安全响应头与 tracing 请求日志。见 [PROGRESS.md](./PROGRESS.md)。

## 6. 安全与隐私基线

- 密码 argon2id（兼容旧 scrypt，登录成功后升级）；会话令牌只存 SHA-256 摘要；Cookie `HttpOnly` + `SameSite=Lax`（HTTPS 时 `COOKIE_SECURE=true` 加 `Secure`）。
- 服务端强制权限：全局管理员仅管理用户，不自动访问账本；账本权限由所有者/管理/读写/只读成员决定；前端隐藏按钮不是安全边界。
- 管理约束：不能停用/降级/删除自己；始终至少保留一名启用的管理员；停用/重置密码后其会话立即失效。
- 密钥与数据：不提交 `.env`、`data/`、`*.db`、上传文件；`.ebill` 导入校验路径穿越与引用完整性；附件按内容 sha256 去重。
- 已实现（v0.5.0）：CSRF、登录限速、安全响应头、tracing 请求日志；可配置 `BASE_PATH` 已实现（2026-12-28，提交 `ec8ca2e`）；编号增量迁移器（EB-14）与 argon2id 渐进升级（EB-13）已于 2026-12-29 随 `v0.6.0` 发布并部署 evo。

## 7. 里程碑与路线图

### 已交付里程碑

| 版本 | 主题 | 结果 |
|---|---|---|
| `v0.1.0`（初始正式版） | 应用骨架与核心账本 | 账号认证、用户管理、外观设置；账本/成员/分类/账目/结算/附件前后端；主题与 i18n；响应式布局（原 alpha.1 / beta.1 / beta.2 过程提交已合并） |
| `v0.2.0` | 数据与交换格式 | 全量迁移雪花主键；`.ebill` 导出导入、差异预览与逐条决策 |
| `v0.3.0` | 后端 Rust 化与交付 | Rust 单二进制内嵌前端；`/ebill` 子路径；Docker 多阶段镜像（非 root）；106 项 API 对照回归；GitHub Actions CI；MIT 协议 |
| `v0.4.0` | 规范化与交付一致 | 统一仓库布局（根 crate + `web/`、`migrations/`、`tests/`）；统一发布方式（本机交叉编译 `x86_64-unknown-linux-musl` 静态二进制 + `image/Dockerfile` 轻量镜像，部署目录不放源码）；可配置 `BASE_PATH` 子路径部署（默认 `/ebill`，`/` 为根路径）；文档自包含 |
| `v0.5.0` | 安全基线与工程门禁 | 会话级 CSRF、登录限速、附件授权、安全响应头、移除 permissive CORS、tracing 请求日志；clippy `-D warnings` / fmt 纳入 CI；前端 CSRF 注入、原生标签迁移、类型集中到 `api/types.ts` |
| `v0.5.1` | 页面回归修复 | 图表模板 ref 解包（`n-el` 组件实例 `$el`）、侧栏品牌按钮叠放样式修复（PATCH，2026-12-29 已发布） |
| `v0.5.2` | PDF 预览、导出与账本权限修复 | 上传文件读取响应改 `X-Frame-Options: SAMEORIGIN`；导出缺失附件跳过并清理引用、增加导出反馈；全局管理员不再默认访问账本、所有者最高权限、分类与附件敏感操作权限细化；适配 108 项 API 回归（PATCH，2026-12-29 已发布并部署 evo） |
| `v0.6.0` | 增量迁移器、argon2id 密码升级与弹窗拆分 | 编号增量迁移器（`MIGRATIONS` + `schema_migrations`，EB-14）；argon2id 密码哈希并支持旧 scrypt 登录后渐升（EB-13）；`BillFormModal` / `ImportLedgerModal` 拆分子组件并补齐模板回调类型注解（MINOR，2026-12-29 已发布并部署 evo） |
| `v0.7.0` | AI 模型管理与 AI 账单助手 | 模型管理页 `/ai/models`（私有/指定用户/公开可见性、密钥只写不读、连通性探针、默认模型）；账单助手 `/ai/assistant`（工具循环、草稿卡片确认后入账、小票/截图识图、图片压缩）；v10 迁移 `migrations/0002_ai.sql`（`ai_models` / `ai_model_shares` / `ai_user_prefs`）（MINOR，2026-12-29 已发布：`master` 发布提交 `1a2c74a` + 附注标签 `v0.7.0`） |
| `v0.7.1` | 后端模块化重构 | `src/` 整理为 `api/` HTTP 层（路由装配、中间件、静态资源、按资源处理器）+ 领域目录（`auth` / `users` / `ledgers` / `attachments` / `ebill` / `ai`）+ 顶层公共基础；拆分原 1550 行 `ai_chat.rs` 与 1405 行 `ledgers_routes.rs`、拆分 `ebill.rs`；清理死代码占位函数；行为零变更（PATCH，2026-12-29 已发布：`master` 发布提交 `fb48b17` + 附注标签 `v0.7.1`） |
| `v0.7.2` | AI 模型配置重构为供应商 + 模型列表与设置表单重排 | 模型配置改为「供应商（接口地址 / 协议 / 密钥 / 可见性与共享 / 启用）+ 模型列表」；模型扩展上下文窗口、最大输出、输入类型、动态推理等级与逐级参数映射；对话支持 `reasoningLevel` 与上下文预算裁剪；v11 迁移合并旧模型并保留模型 ID；旧扁平接口与旧字段兼容；模型 / 供应商弹窗统一为 `SettingsModal` + `ai-form` 横向行式布局并移除前端默认推理等级配置（PATCH，2026-12-30 已发布：`master` 发布提交 + 附注标签 `v0.7.2`） |

> 注：`master` 只保留每个正式里程碑的单条发布提交与附注标签（`v0.1.0` `23cb8af` → `v0.2.0` `b5e8d24` → `v0.3.0` `14ddc44` → `v0.4.0` → `v0.5.0` → `v0.6.0` → `v0.7.0` → `v0.7.1` → `v0.7.2` 发布提交）；v0.1.0 周期的 alpha/beta 过程提交已合并，不再保留在 master；预发布只在 `preview`。版本级别（大 / 小 / 修订）判定见 `CONTRIBUTING.md` §0。

### v0.5.0 交付说明（安全基线与工程门禁，2026-12-29 已发布）

1. **安全基线（P0）✅**：会话级 CSRF + 前端拦截器 + 测试；移除 permissive CORS；`GET /api/uploads/{id}` 授权校验；登录失败限速（429 + `Retry-After`）；安全响应头；tracing 请求日志。
2. **工程门禁（P1）✅**：CI 增加 clippy `-D warnings` 与 fmt 检查；集成测试覆盖 CSRF、附件越权、限速、安全头与子路径挂载。
3. **前端对齐（P1/P2）✅**：原生标签迁移为 `n-el` / `n-button`、实体类型集中到 `api/types.ts`；大弹窗已按需拆分（`BillFormModal.vue` → `BillPaymentsCard` / `BillBearersCard` + 共享 `utils/share.ts`，`ImportLedgerModal.vue` → `ImportPlanWorkspace`，均 ≤700 行，2026-12-29 于 `preview`）。
4. **待办**：`api-parity` 重跑（编号增量迁移器 EB-14 与密码 argon2id 渐进升级 EB-13 已于 2026-12-29 完成，均在 `preview`）。

> 已并入 `v0.4.0`：统一仓库布局迁移、统一发布方式（交叉编译 + 轻量镜像）、可配置 `BASE_PATH`（运行时 `<base href>` 注入）。

### AI 模型管理与账单助手（`v0.7.0` 已发布，`1a2c74a`）

首期（2026-12-29 随 `v0.7.0` 发布）：

1. **模型管理页面 `/ai/models`**：用户（含管理员）各自添加自己的模型；字段名称、模型 ID、接口地址（OpenAI 兼容 `{baseUrl}/chat/completions`，如本机 LM Studio 的 `/v1` 地址）、API Key（只写不读）、温度、最大 token、深度思考开关、工具 / 视觉能力、`extra_body`、启用开关；可见性「仅自己 / 授权指定用户 / 公开给所有人」；设为默认模型；「测试连接」分项检查（基础对话 + 工具调用）与最近测试结果展示。模型仅 owner 可查看地址 / 修改 / 删除 / 测试。
2. **AI 助手 `/ai/assistant`**：选择模型与账本（可不限定）对话；快捷提示（本月花费、分类统计、成员余额、重复账目、记一笔）；工具循环（最多 5 轮）：`get_ledger_overview` / `query_bills` / `category_stats` / `member_balances` / `find_duplicates` / `suggest_bill_draft`；金额与统计一律以工具结果为准，不编造。
3. **草稿记账**：模型调用 `suggest_bill_draft` 返回结构化草稿卡片（标题、金额、日期、分类、付款人、承担明细、备注），助手**不直接写库**；用户点「确认记账」打开标准 `BillFormModal`（预填）核对后保存入账，卡片标记「已记账」；可「忽略」。账本只读成员调用草稿工具会被拒绝。
4. **小票 / 截图识别**：支持 `supportsVision` 的模型在对话中附带一张图片（前端压缩，≤8MB），识别后直接生成草稿卡片走同一确认流程。
5. **验证**：`tests/ai.rs` 4 项集成测试（mock 上游）+ 本机 LM Studio `qwen/qwen3.5-9b` 实测（探针 8.9s、问账 14.0s、草稿 13.1s、小票识图 18.3s，浏览器端到端确认入账）。

### 供应商 + 模型列表重构（`v0.7.2` 已发布）

- **供应商 + 模型列表**：模型配置从扁平结构改为「供应商（接口地址 / 协议 / 密钥 / 可见性与共享 / 启用）+ 模型列表（一个供应商下多个模型）」；模型配置扩展 `contextWindow`、`maxOutputTokens`、`inputTypes`（text/image/audio/video）、`reasoningLevels`（动态标签，无固定枚举，1~24 字符、最多 12 个、保序去重）、`reasoningMapping`（等级 → 请求体顶层 JSON 补丁），保留 `supportsTools`、`temperature`、`extraBody` 与最近测试结果；`supportsVision` 由 `inputTypes` 含 `image` 推导；`defaultReasoningLevel` 保留为后端兼容字段（默认等级缺省优先 `off` / `none`，否则首个等级）。
- **对话适配**：`/api/ai/chat` 新增 `reasoningLevel`（未配置等级不发送推理参数，缺省用兼容的默认等级，请求等级不在模型已配置列表内返回 400），响应返回实际 `reasoningLevel`；按 `contextWindow − maxOutputTokens` 计算上下文预算裁剪消息；请求体合并顺序为「基础字段 → 推理等级映射 → `extraBody`」；输入类型不含 `image` 时带图返回 `AI_VISION_UNSUPPORTED`；模型 / 供应商停用分别返回 `AI_MODEL_DISABLED` / `AI_PROVIDER_DISABLED`。
- **兼容**：迁移 v11 合并旧模型为供应商且保留模型 ID；旧扁平 `/api/ai/models` 写入仍可用（自动建供应商、接受 `maxTokens` / `supportsVision` / `reasoning` 旧字段）；旧探针请求与旧会话请求行为保持兼容。
- **前端**：`/ai/models` 改为供应商分组视图（新建 / 编辑 / 删除供应商、供应商下新增 / 编辑 / 删除 / 测试模型）；模型与供应商弹窗统一为 `SettingsModal` 外壳 + `ai-form` 横向行式表单（标签不超过四字、列宽 124px、图标悬浮提示、必填星号对齐；控件整行等宽与开关靠右；输入类型四等分复选卡片；推理等级动态标签；推理映射与额外参数为整宽 JSON 文本域并支持格式化；连接测试在正文独立面板展示）；新增 / 编辑模型不再配置默认推理等级；`/ai/assistant` 推理等级下拉只列模型配置的等级，切换模型自动选 `off` / `none` / 首个等级并由用户切换，对话时显式传入；模型选项显示「供应商 / 模型」。
- **发布级别说明**：本次是对 `v0.7.0` AI 能力的延续与内部重构，旧数据自动迁移、旧接口兼容，未占用 `v0.8.0` 里程碑，按 PATCH（`v0.7.2`）发布；`v0.8.0` 起仍按下方后续功能规划执行。

### AI 助手交互升级（preview 开发中）

- **流式对话**：新增 `POST /api/ai/chat/stream`（SSE），按 `meta` / `reasoning` / `delta` / `tool_start` / `tool_done` / `card` / `done` / `error` 事件推送；上游支持 OpenAI 兼容 SSE 增量（正文、`reasoning_content` / `reasoning`、流式 `tool_calls`、`usage`），并兼容不支持 `stream` 的非流式上游回退。
- **多会话历史**：前端按用户本地持久化历史会话（搜索、重命名、删除、新建切换），刷新后恢复；会话存储在 `localStorage`（`eb-ai-chat-v1:<userId>`），图片 dataURL 不落本地存储。
- **消息交互**：Assistant 支持 Markdown（标题、列表、表格、引用、代码块复制、任务列表；先转义 HTML，杜绝原始 HTML 注入）；推理过程可折叠、工具调用分步状态、草稿卡片保持确认后才入账；消息支持复制、重新生成 / 失败重试、编辑并重新发送（发送前不破坏原会话，可取消编辑）、停止生成并保留已输出内容。
- **输入与偏好**：支持粘贴 / 拖拽 / 按钮添加图片（视觉模型）；模型 / 账本 / 推理等级 / 历史栏开关按用户持久化（`eb-ai-prefs:<userId>`）；自动跟随滚动与回到底部按钮；窄屏历史栏改为抽屉。

### 后端模块化重构（`v0.7.1` 已发布，`fb48b17`）

`src/` 顶层只保留 `main.rs` / `lib.rs` 与公共基础（`config` / `db` / `error` / `state` / `models` / `permissions` / `validation` / `util` / `snowflake` / `embedded`）；HTTP 层集中在 `api/`（`mod.rs` 路由装配与全局中间件、`static_assets.rs`、处理器 `auth` / `users` / `ledgers` / `attachments` / `ebill` / `ai`）；领域按目录聚合：`auth/`、`users/`、`ledgers/{data,rules}`、`attachments/`、`ebill/{types,archive,plan,import,export}`、`ai/{client,models,context,prompt,tools,chat}`。处理器只做参数提取 → 调领域逻辑 → 映射错误 → 返回 JSON；行为与对外接口零变更，36 项 Rust 测试、clippy、fmt 与前端构建通过。

后续可做（不阻塞首期）：多轮上下文持久化到账本；对话历史保存与检索；批量草稿确认；分类/成员记忆纠偏；更多工具（预算、趋势、导出报告）；流式输出；工具调用失败重试；`api-parity` 增补 AI 断言；云端模型服务实测；移动端助手体验打磨。

### 后续功能规划（`v0.8.0` 起，按需取用）

| 优先级 | 功能 | 说明 / 验收 |
|---|---|---|
| P1 | 附件孤儿清理与备份恢复 | 删除账本/附件时清理无引用 `uploads` 行与磁盘文件；CLI 清理脚本幂等并输出报告；备份/恢复演练步骤 |
| P1 | 导入历史与撤销 | 记录每次导入摘要（来源文件、模式、目标、时间、决策快照）；支持单次导入回滚；导入前自动快照 |
| P1 | 差异列表性能与批量操作 | 上千条差异改用虚拟列表/分页；仅看冲突、按状态批量选择、按成员/分类/日期过滤；1000 条流畅滚动 |
| P1 | 导入体验增强 | 上传/解析进度与耗时、大文件超时提示、多文件批量导入、导入前摘要 |
| P2 | 账本回收站与操作日志 | 删除账本/账目可恢复；关键操作审计（创建/修改/删除/导入/结算）与变更对比 |
| P2 | 账目增强 | 收入类型、标签、周期账目、常用模板、附件备注 |
| P2 | 搜索、统计与预算 | 全局搜索；按月/成员/分类趋势图、分类预算与超支提醒、导出 PNG、年度汇总 |
| P2 | 结算增强 | 多轮结算历史对比、清账计划导出、部分结算进度跟踪、结算提醒 |
| P2 | 附件增强 | 批量打包下载、缩略图与压缩、预览翻页、附件访问权限按账本校验 |
| P2 | 权限与协作 | 自定义角色、只读分享链接（带过期）、邀请接受流程、会话管理与 2FA |
| P3 | `.ebill` 生态 | JSON Schema、示例包、官方 CLI 校验/转换、`formatVersion` 1.x 向后兼容策略 |
| P3 | 桌面端 / PWA | Tauri 复用前端与 `.ebill`；PWA 离线查看与快捷记账 |
| P3 | 云同步与备份、性能 | WebDAV/S3 同步与冲突合并（复用差异决策 UI）；大数据量分页与索引优化；可观测性与安全加固 |

### 执行约定

- 每个里程碑开工前补齐验收标准、版本级别（`CONTRIBUTING.md` §0）与测试用例；完成后按 `CONTRIBUTING.md` 在 `preview` 提交并更新 [PROGRESS.md](./PROGRESS.md)，正式转正时再压成 `master` 一条提交并打标签 `vX.Y.Z`。
- 文档与实现同步：新增/修改端点更新本文件或 README；变更 `.ebill` 结构递增 [EBILLE_FORMAT.md](./EBILLE_FORMAT.md) 的 `formatVersion`。
