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
6. 数据兼容：SQLite v9 表结构、旧版 scrypt 密码摘要仍可登录（登录后自动升级为 argon2id）、`.ebill` v1 往返一致。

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

## 4. 数据模型（SQLite v9）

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

- 所有实体主键均为雪花十进制字符串（见 [ID_SPEC.md](./ID_SPEC.md)）；金额以「分」整数存储/计算，接口以「元」传输。
- 迁移历史：`v7` 附件库与内容哈希；`v8` 付款明细/承担明细模型；`v9` 当前结构。`user_version < 9` 的旧库需先用 `v0.2.0`（Node 版）迁移。
- 数据库连接：`rusqlite` + `Arc<Mutex<Connection>>`；重活（ZIP、argon2 / scrypt、大导入导出）在 `spawn_blocking` 执行；写操作使用事务。

## 5. 接口与契约

完整 REST 列表与字段见 [API.md](./API.md)；要点：

- 统一错误信封：`{"error":{"code":"UPPER_SNAKE","message":"中文可展示文案","details":[{"path","message"}]}}`；`message` 面向用户，前端不按 `code` 硬编码文案。
- 认证：`/api/auth/{status,setup,login,logout,me,change-password}`；其余 `/api/*` 需登录；用户管理需管理员；账本访问按成员权限（非成员返回 404 `LEDGER_NOT_FOUND`）。
- 账本资源：`/api/ledgers`、`/members`、`/categories`、`/bills`、`/settlements`、`/attachments`、`/attachment-folders`（资源包裹形式如 `{ledger}`，存量契约保持不变）。
- `.ebill`：`GET /api/ledgers/{id}/export`、`POST /api/ledgers/import/plan`、`POST /api/ledgers/import`（raw body，100 MB 上限，`X-Ebill-Decisions` 提交逐条决策）。
- 附件：`POST /api/uploads`（base64 JSON，≤10 MB）、`GET /api/uploads/{id}`、账本附件库接口。
- 健康检查：`GET /api/health`。
- 安全基线（v0.5.0 已实现）：会话绑定 CSRF（非安全方法校验 `X-CSRF-Token`）、移除 permissive CORS、`GET /api/uploads/{id}` 按上传者/可读账本成员授权（否则 404）、登录失败限速（429 + `Retry-After`）、安全响应头与 tracing 请求日志。见 [PROGRESS.md](./PROGRESS.md)。

## 6. 安全与隐私基线

- 密码 argon2id（兼容旧 scrypt，登录成功后升级）；会话令牌只存 SHA-256 摘要；Cookie `HttpOnly` + `SameSite=Lax`（HTTPS 时 `COOKIE_SECURE=true` 加 `Secure`）。
- 服务端强制权限：全局管理员仅管理用户，不自动访问账本；账本权限由所有者/管理/读写/只读成员决定；前端隐藏按钮不是安全边界。
- 管理约束：不能停用/降级/删除自己；始终至少保留一名启用的管理员；停用/重置密码后其会话立即失效。
- 密钥与数据：不提交 `.env`、`data/`、`*.db`、上传文件；`.ebill` 导入校验路径穿越与引用完整性；附件按内容 sha256 去重。
- 已实现（v0.5.0）：CSRF、登录限速、安全响应头、tracing 请求日志；可配置 `BASE_PATH` 已实现（2026-12-28，提交 `ec8ca2e`）；编号增量迁移器（EB-14）与 argon2id 渐进升级（EB-13）已于 2026-12-29 在 `preview` 完成。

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

> 注：`master` 只保留每个正式里程碑的单条发布提交与附注标签（`v0.1.0` `23cb8af` → `v0.2.0` `b5e8d24` → `v0.3.0` `14ddc44` → `v0.4.0` → `v0.5.0` 发布提交）；v0.1.0 周期的 alpha/beta 过程提交已合并，不再保留在 master；预发布只在 `preview`。版本级别（大 / 小 / 修订）判定见 `CONTRIBUTING.md` §0。

### v0.5.0 交付说明（安全基线与工程门禁，2026-12-29 已发布）

1. **安全基线（P0）✅**：会话级 CSRF + 前端拦截器 + 测试；移除 permissive CORS；`GET /api/uploads/{id}` 授权校验；登录失败限速（429 + `Retry-After`）；安全响应头；tracing 请求日志。
2. **工程门禁（P1）✅**：CI 增加 clippy `-D warnings` 与 fmt 检查；集成测试覆盖 CSRF、附件越权、限速、安全头与子路径挂载。
3. **前端对齐（P1/P2）✅**：原生标签迁移为 `n-el` / `n-button`、实体类型集中到 `api/types.ts`；大弹窗已按需拆分（`BillFormModal.vue` → `BillPaymentsCard` / `BillBearersCard` + 共享 `utils/share.ts`，`ImportLedgerModal.vue` → `ImportPlanWorkspace`，均 ≤700 行，2026-12-29 于 `preview`）。
4. **待办**：`api-parity` 重跑（编号增量迁移器 EB-14 与密码 argon2id 渐进升级 EB-13 已于 2026-12-29 完成，均在 `preview`）。

> 已并入 `v0.4.0`：统一仓库布局迁移、统一发布方式（交叉编译 + 轻量镜像）、可配置 `BASE_PATH`（运行时 `<base href>` 注入）。

### 后续功能规划（`v0.6.0` 起，按需取用）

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
