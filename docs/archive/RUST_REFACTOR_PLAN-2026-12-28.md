# 后端 Rust 重构计划

> 版本：v1.0（2026-12-28）· 对应里程碑：`v0.3.0` 预研 / `v0.4.0` 桌面化基础

## 一、背景与目标

当前后端为 Node.js 22 + Express + better-sqlite3，单进程生产实测（真实数据副本）：

- 空闲常驻内存约 86 MB，普通接口平均 ~7 ms，CPU 空闲接近 0；
- 导出 48MB `.ebill` 时内存峰值约 311 MB、耗时约 1.8s（同步 `zipSync` 阻塞事件循环）；
- 导入差异计划（50MB 上传）内存峰值约 342 MB、耗时约 0.65s（同步 `unzipSync`）。

本次重构目标：

1. **行为完全兼容**：保持现有 HTTP API 契约、错误码与中文提示、SQLite v9 表结构、`.ebill` v1 格式、认证 Cookie 与密码哈希格式不变，**前端无需修改**。
2. **显著降低资源占用**：常驻内存目标 < 20 MB；大 `.ebill` 导入/导出改为文件级流式处理，峰值内存控制在 ~50 MB 量级；CPU 密集操作放到阻塞线程池（`spawn_blocking`），不阻塞异步运行时。
3. **单二进制部署**：静态链接/单一可执行文件，无需 Node 运行时，便于 Docker / 小内存 VPS / 后续 Tauri 桌面端复用。
4. **可回归验证**：以同一份数据副本并行启动 Node 与 Rust 服务，通过接口对照测试与真实数据校验保证等价性后再切换。

## 二、范围与边界

- Rust 主服务位于 `server/`（crate 名 `eikabill-server`）；旧 Node 服务在重构稳定验收完成后已从仓库移除。
- 前端 `client/dist` 在编译期通过 `server/build.rs` 内嵌进 Rust 二进制，部署时只需单文件可执行程序 + 外部数据目录。
- 前端 `client/` 不改任何请求路径、字段、响应结构；只调整根目录脚本与文档。
- 数据目录：继续使用 `DATA_DIR`（默认 `server/data`）下的 `eika-bill.db` 与 `uploads/`，数据库仍为 SQLite v9（`user_version = 9`）。已有 v9 库直接打开；全新建库时直接初始化 v9 结构；检测到低于 v9 的库时返回明确升级提示（可先用历史版本 v0.2.0 的 Node 服务迁移）。
- 环境变量：`PORT`（默认 3000）、`DATA_DIR`、`COOKIE_SECURE`、`SNOWFLAKE_WORKER_ID` 保持一致。

## 三、技术选型

| 领域 | 选型 | 说明 |
| --- | --- | --- |
| Web 框架 | `axum` 0.8 + `tokio` | 与前端无状态 REST 契合；路由参数语法 `{id}` |
| SQLite | `rusqlite`（`bundled`）+ `Mutex<Connection>` | 同步轻量，和 better-sqlite3 行为接近；重活放 `spawn_blocking` |
| 序列化 | `serde` + `serde_json` | `#[serde(rename_all = "camelCase")]` 对齐前端字段 |
| ZIP | `zip` crate | 导出写临时文件、导入从临时文件打开，避免整包驻留内存 |
| 哈希/加密 | `sha2`、`scrypt`、`base64` | 兼容 Node `scrypt$salt$hash`（N=16384,r=8,p=1,keylen=64，base64url 无填充）与 sha256 hex |
| 随机数 | `rand` / `OsRng` | 会话 token（32 字节 base64url）、密码盐（16 字节） |
| 时间 | `chrono` | ISO-8601 UTC 毫秒格式对齐 JS `toISOString()` |
| 静态资源 / CORS | `tower-http`（`fs`、`cors`） | `/ebill` 挂载 `client/dist` 与 SPA 回退 |

## 四、目录结构

```
server/
├── Cargo.toml
├── src/
│   ├── main.rs          # 启动：读取 env、初始化 DB、构建 Router、监听
│   ├── state.rs         # AppState（DB 连接、data_dir、雪花生成器）
│   ├── error.rs         # ApiError + IntoResponse（{error:{code,message}}）
│   ├── snowflake.rs     # 雪花 ID 生成器（与旧 Node 实现一致）
│   ├── db.rs            # PRAGMA、v9 schema、会话清理
│   ├── auth/            # password(scrypt)、session/cookie、路由
│   ├── users.rs         # 用户管理与目录
│   ├── ledgers/
│   │   ├── mod.rs
│   │   ├── routes.rs    # 账本/成员/分类/账目/结算路由
│   │   ├── data.rs      # 查询与 LedgerJson 组装、附件解析
│   │   ├── permissions.rs
│   │   ├── validation.rs
│   │   ├── attachments.rs
│   │   ├── uploads.rs   # /api/uploads
│   │   ├── ebill_types.rs
│   │   ├── ebill.rs     # 导出、解析、路由
│   │   ├── ebill_plan.rs
│   │   └── ebill_import.rs
│   └── money.rs         # allocateCents（最大余数法）
└── tests/               # Rust 集成测试
```

## 五、接口兼容清单

全部沿用现有路径、方法、参数与响应结构（`{ledger}` / `{ledgers}` / `{user}` / `{users}` / `{attachment}` / `{folder}` / `{folders,attachments}` / `{ok:true}` / `{error:{code,message,details?}}`）：

| 分组 | 接口 |
| --- | --- |
| 健康 | `GET /api/health` |
| 认证 | `GET /api/auth/status`、`POST /setup`、`POST /login`、`POST /logout`、`GET /me`、`PATCH /me`、`POST /change-password` |
| 用户 | `GET /api/users/directory`、`GET/POST /api/users`、`PATCH/DELETE /api/users/{id}`、`POST /api/users/{id}/reset-password` |
| 账本 | `GET/POST /api/ledgers`、`PATCH/DELETE /api/ledgers/{id}` |
| 成员 | `POST /api/ledgers/{id}/members`、`PATCH/DELETE /api/ledgers/{id}/members/{memberId}`、`POST /api/ledgers/{id}/transfer-ownership` |
| 分类 | `POST /api/ledgers/{id}/categories`、`PATCH/DELETE /api/ledgers/{id}/categories/{categoryId}` |
| 账目 | `POST /api/ledgers/{id}/bills`、`PATCH/DELETE /api/ledgers/{id}/bills/{billId}` |
| 结算 | `POST /api/ledgers/{id}/settlements`、`PATCH/DELETE /api/ledgers/{id}/settlements/{settlementId}` |
| 附件库 | `GET/POST /api/ledgers/{id}/attachments`、`PATCH/DELETE /api/ledgers/{id}/attachments/{attachmentId}`、`POST /api/ledgers/{id}/attachment-folders`、`PATCH/DELETE /api/ledgers/{id}/attachment-folders/{folderId}` |
| 上传 | `POST /api/uploads`（base64 JSON）、`GET /api/uploads/{id}`（流式返回文件） |
| `.ebill` | `GET /api/ledgers/{id}/export`、`POST /api/ledgers/import/plan`、`POST /api/ledgers/import`（raw body，`X-Ebill-Decisions` base64 JSON） |
| 静态 | `/ebill` 静态资源与 SPA 回退，`/` 与 `/ebill` 重定向到 `/ebill/`；`/api/*` 未匹配返回 JSON 404 |
| 通用 | 请求体限制：JSON 12MB、导入 raw 100MB；CORS 全开；错误处理与权限规则与 Node 版一致 |

## 六、关键实现约定（对齐 Node 行为）

1. **雪花 ID**：41 位自 2020-01-01 UTC 毫秒 + 10 位 `SNOWFLAKE_WORKER_ID` + 12 位序列，输出十进制字符串；时钟回拨等待≤2 秒。
2. **认证**：密码摘要 `scrypt$<salt base64url>$<hash base64url>`，scrypt 参数 N=16384/r=8/p=1/len=64；会话 token 32 字节 base64url，数据库存 sha256 hex；Cookie 名 `eikabill_session`，`HttpOnly; SameSite=Lax; Path=/; Max-Age=7d`，`COOKIE_SECURE=true` 时加 `Secure`；停用账号/过期会话判定一致。
3. **权限**：`permissions.ts` 规则逐条对照（管理员全权、所有者、绑定成员 permission=read/write/admin、非成员返回 404 `LEDGER_NOT_FOUND`）。
4. **校验与错误**：Zod 校验规则与 message/错误码逐条迁移；非法输入统一返回 `{error:{code:"INVALID_INPUT", message:"请求参数不合法", details:[...]}}`；业务错误保持原 code 与中文文案；500 返回 `INTERNAL_ERROR`。
5. **账目/结算/成员逻辑**：金额分处理（`round(x*100)`）、付款明细合计=总额、承担明细合计=总额、成员移除时按比例重分摊、分类循环/重名校验、所有权转让、附件解析/去重/删除清理等，与现有 Node 代码一致。
6. **`.ebill`**：`manifest.json` / `ledger.json` / `files/<sha256>` 结构、校验和、引用完整性校验、plan 自动匹配键与 diffFields、`replace` 默认删除仅现有、`merge` 默认保留、决策映射与原子事务/失败清理文件，完全按照 `docs/EBILLE_FORMAT.md` 与历史 Node 实现的行为对齐。
7. **流式与内存**：导出先写临时 `.ebill` 文件再流式响应并清理；导入上传先落临时文件再解析；附件下载流式写出；ZIP 压缩/解压、scrypt 哈希等 CPU 操作在 `spawn_blocking` 执行。
8. **启动与迁移**：启动时打开 `eika-bill.db`，设置 WAL/外键/busy_timeout，检查 `user_version`：0 则初始化 v9；9 直接使用；其他返回错误提示。启动时清理过期会话。

## 七、实施步骤

1. **脚手架与基础层**：创建 Rust 服务目录（现为 `server/`），加入依赖、`AppState`、`ApiError`、雪花、DB 初始化与 schema。
2. **认证与用户**：scrypt 兼容验证/生成、会话与 Cookie、认证/用户全套路由。
3. **账本核心**：账本、成员、分类、账目、结算路由与数据组装、权限、校验。
4. **附件与上传**：上传、附件库/文件夹管理、权限与去重、文件清理、流式下载。
5. **`.ebill`**：导出、解析校验、差异计划、三种模式导入与决策应用（含所有本轮修正的边界）。
6. **静态托管与入口**：CORS、静态资源、SPA 回退、重定向、JSON 404、优雅关闭。
7. **测试与对照验证**：`cargo test` 单元/集成测试；`scripts/api-parity.mjs` 接口回归脚本；真实数据副本迁移校验、`.ebill` 往返与逐条决策测试；前端 UI 实测。
8. **工程集成与文档**：根目录 npm 脚本（`rust:build` / `rust:start` / `rust:dev`）、`.gitignore`、README / CONTRIBUTING 更新；记录性能对比。

## 八、验证与验收标准

- `cargo clippy` / `cargo test` 通过；根目录 `npm run typecheck`、`npm run build` 继续通过（前端未受影响）。
- 用真实数据副本启动 Rust 服务：2 个账本、42 + 23 笔账目、附件 75 个文件、总金额 ¥90,854.70 / ¥12,103.30 完全一致；现有账号密码可直接登录。
- 接口对照测试（隔离副本）：认证/用户/账本 CRUD/成员/分类/账目/结算/附件库/上传/.ebill 导出、差异计划、三种模式导入与决策、错误码与权限拒绝全部通过；现有 Node 版本 55 项断言场景在 Rust 服务全部通过。
- 资源表现：空闲 RSS 目标 < 20MB；48MB `.ebill` 导出/导入峰值显著低于 Node（目标 < 200MB，争取 < 100MB）；导出/导入期间普通请求不被长时间阻塞。
- 前端全流程（Chrome 1920×1080 + 移动端）：登录、账本页、各标签页、分类表单、导入导出弹窗均可正常使用。

## 九、风险与回滚

- **行为偏差风险**：以接口对照测试 + 真实 `.ebill` 往返 + 前端实测兜底；发现差异逐项修正后再切换默认脚本。
- **SQLite 兼容风险**：完全沿用 v9 表结构与索引，不改 schema；如有新迁移须递增 `user_version`。
- **回滚方案**：可通过历史版本（如 `v0.2.0` 的 Node 后端）临时恢复服务；SQLite v9 与 `.ebill` 数据格式完全兼容。
- **遗留项**（不在本次范围）：`users.id` 之外的系统表迁移历史（< v9 旧库）、删除账本孤儿附件清理、自动化 CI 等按 `FEATURE_PLAN.md` 后续迭代处理。


## 十、实施与验收结果（2026-12-28）

重构已按本计划完成（Rust 服务位于 `server/`，约 8,900 行含测试）；旧 Node 后端已在稳定验收后移除，仓库仅保留 Rust 后端。

**功能与兼容性**
- 全部 REST 路由、错误码/提示、Cookie 会话格式、scrypt 密码摘要（已用 Node 生成的哈希夹具验证可直接登录）、SQLite v9 表结构、`.ebill` v1 格式与导入差异决策逻辑均已对齐；前端零改动。
- 自动化测试：`cargo test --release` 7 项通过（雪花/分摊/密码/凭据解析/数据库初始化/API 冒烟）；`scripts/api-parity.mjs` 在 Node 与 Rust 服务上均 **106/106** 通过（认证、用户、账本、成员、分类、账目、结算、附件库、上传下载、导出、差异计划、新账本/合并/覆盖导入、非法决策、权限边界、清理后外键检查）。
- 交叉兼容：Node 导出 `.ebill` → Rust 导入成功，Rust 导出 → Node 导入成功；两版导出的 `ledger.json` 规范化后完全一致（42 笔账目 / ¥90,854.70 / 67 附件）。
- 前端在可见 Chrome（Rust 服务 3700 托管打包产物）下实测：账本列表、账本详情、导入弹窗、移动端 390px 均正常，无控制台错误；根路径/裸 `/ebill` 302、SPA 回退、`/api/*` JSON 404 均与 Node 行为一致。

**资源实测（同一真实数据副本，生产模式）**

| 指标 | Node 版 | Rust 版 | 变化 |
| --- | --- | --- | --- |
| 空闲常驻内存 RSS | 94.5 MB | **5.9 MB** | 约 -94% |
| 登录（scrypt 校验） | 142 ms | 100 ms | 更快 |
| `GET /api/ledgers` ×200 平均 | 6.88 ms | 4.70 ms | 更快 |
| 导出 48MB `.ebill` | 1652 ms / **329.4 MB** RSS | **1112 ms / 16.8 MB** RSS | 内存约 -95% |
| 导入 `plan`（50MB 上传） | 510 ms / **352.4 MB** RSS | **344 ms / 26.8 MB** RSS | 内存约 -92% |
| 发布二进制 | 需 Node 运行时 | **6.6 MB** 单文件（内嵌前端） | 部署更简 |

**实施差异说明**
- 旧库（`user_version < 9`）不做在线迁移，直接提示先用历史版本（v0.2.0 Node 后端）完成迁移；新建库直接初始化 v9。
- 导入接口对非所有者目标的 `FORBIDDEN` 状态码按 Node 实际行为保持 400（其余权限路由保持 403）。
- 大 `.ebill` 导入/导出改为临时文件 + 流式 ZIP 与响应；CPU 密集操作放入 `spawn_blocking`。
- 根目录脚本：`dev:server` / `build:server` / `start:server` / `test:server` / `typecheck:server`；`scripts/api-parity.mjs` 已纳入仓库。

## 十一、Docker 镜像

根目录 `Dockerfile`（配合 `.dockerignore`）采用三阶段构建：

1. `node:22-bookworm-slim` 阶段安装前端依赖并构建 `client/dist`；
2. `rust:1.93-bookworm` 阶段编译 `server/` 的 release 二进制（先缓存依赖层）；
3. `debian:bookworm-slim` 运行镜像只包含 `eikabill-server` 二进制与前端产物，非 root 用户运行，暴露 3000，挂载 `/data` 卷（`DATA_DIR=/data`），内置 `/api/health` 健康检查。

应用路由固定在 `/ebill/` 子路径下（`/` 与 `/ebill` 自动跳转 `/ebill/`），与本地开发/生产运行一致；前端产物已内嵌进 `eikabill-server` 二进制，运行镜像只包含该二进制。容器默认以 uid 10001 非 root 运行；绑定挂载已有 `server/data` 时需保证目录可写（`--user "$(id -u):$(id -g)"` 或 `chown -R 10001:10001`）。Docker 镜像内已通过完整接口回归测试（106/106）。
