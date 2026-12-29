# EikaBill 进度与交接

> 更新：2026-12-29（**后端 `src/` 按模块重构（已随 `v0.7.1` 发布）**：把平铺的 24 个顶层 `.rs` 文件整理为「`api/` HTTP 层 + 领域目录 + 公共基础」——`api/{mod,static_assets,auth,users,ledgers,attachments,ebill,ai}.rs`（处理器、路由装配与中间件），领域目录 `auth/`、`users/`、`ledgers/{data,rules}.rs`、`attachments/`、`ebill/{types,archive,export,plan,import}.rs`、`ai/{client,models,context,prompt,tools,chat}.rs`（原 1550 行 `ai_chat.rs` 拆为 context/prompt/tools/chat，原 1405 行 `ledgers_routes.rs` 拆为 `api/ledgers.rs` + `ledgers/rules.rs`），公共基础 `config/db/error/state/models/permissions/validation/util/snowflake/embedded` 留在顶层；清理 5 个死代码占位函数（`_unused*`、`user_public_simple`、`iso_now_header`），`api::create_app` / `ebill::parse_ebill_archive` 等对外路径保持导出；行为零变更：`cargo test --release --locked --all-targets` **36 项通过**、`cargo clippy --all-targets --locked -- -D warnings` 0 告警、`cargo fmt --all -- --check` 通过、`web` typecheck / build 通过（前端未改）；同步更新 `AGENTS.md`、`docs/STANDARDS.md` §2.1、`docs/PLAN.md`）。
> 更新：2026-12-29（**AI 模型管理与账单助手（已随 `v0.7.0` 发布，`master` 发布提交 `1a2c74a`）**：新增 v10 迁移 `migrations/0002_ai.sql`（`ai_models` / `ai_model_shares` / `ai_user_prefs`）；后端新增 `src/ai_client.rs`（OpenAI 兼容 `{baseUrl}/chat/completions`，reqwest + rustls ring + `.no_proxy()`，关闭深度思考用 `reasoning_effort: "none"`）、`src/ai_models.rs`（模型 CRUD、私有/指定用户共享/公开可见性、默认模型偏好、连通性探针；API Key 只写不读仅返回 `hasApiKey`，`baseUrl`/`extraBody`/`sharedUserIds` 仅 owner 可见）、`src/ai_chat.rs`（最多 5 轮工具循环：`get_ledger_overview` / `query_bills` / `category_stats` / `member_balances` / `find_duplicates` / `suggest_bill_draft`；受账本读权限约束，草稿只返回卡片不落库；支持视觉模型图片输入 ≤8MB；会话限定账本不可跨账本）；前端新增 `/ai/models` 模型管理页（卡片网格、新建/编辑弹窗、测试连接分项检查、共享/公开、设为默认）与 `/ai/assistant` 助手页（模型与账本选择、快捷提示、对话气泡、草稿卡片「确认记账」弹出 `BillFormModal` 预填并保存入账、图片压缩上传、Markdown 轻量清理），侧栏新增「AI 助手 / 模型管理」入口，中英文文案对等；`cargo test --release --locked --all-targets` **36 项通过**（lib 7 + api 10 + ai 4 + unit 15，`tests/ai.rs` 用 mock 上游覆盖共享可见性与密钥只写不读、探针写回结果、工具循环草稿卡片、视觉/权限/错误映射），clippy 0 告警、fmt 通过、`web` typecheck / build 通过；本机 LM Studio（`qwen/qwen3.5-9b`，临时 `DATA_DIR`）实测：探针 8.9s、问账 14.0s、草稿 13.1s、小票识图 18.3s，浏览器端到端确认入账成功且落库字段正确（后续追问金额正确）。
> 更新：2026-12-29（**v0.6.0 新增编号增量迁移器 / argon2id 渐进升级 / 弹窗拆分并部署 evo**：`migrations/0001_baseline_v9.sql` + `MIGRATIONS` + `migrate()` + `schema_migrations` 记录表（EB-14）；新密码生成 argon2id PHC，旧 `scrypt` 保留校验并在登录成功后机会式升级（EB-13）；`BillFormModal` 拆出 `BillPaymentsCard` / `BillBearersCard` 与共享 `utils/share.ts`，`ImportLedgerModal` 拆出 `ImportPlanWorkspace`（均 ≤700 行），并补齐 NSelect / NTreeSelect / NDropdown 模板回调参数类型以通过干净缓存 `vue-tsc`；`cargo test --release --locked --all-targets` 30 项通过、clippy 0 告警、fmt 通过、`web` typecheck / build 通过；已推送 GitHub（`master` 发布提交 `97c12cb` + 附注标签 `v0.6.0`）并部署 evo：容器 `healthy`、`Config.User=1000:1001`、`/api/health` 200、`/ebill/api/auth/status` 为 `initialized:true`、生产库新增 `schema_migrations` 且记录 `(9, 0001_baseline_v9)`、数据完整（users 2 / bills 46）、部署前已备份 `data.bak-20261229-v060`）。
> 更新：2026-12-29（**大弹窗按需拆分（preview，已随 v0.6.0 发布）**：`BillFormModal.vue`（1222 行）把付款明细 / 承担明细两张卡片分别拆出 `BillPaymentsCard.vue`、`BillBearersCard.vue`，换算工具（`sumPercentCents` / `sumAmountCents` / `splitEvenlyPercents` / `normalizeRows` / `percentToAmount` / `applyPercentsToAmounts`）与 `PaymentRow` / `BearerRow` 行类型抽到 `web/src/utils/share.ts`，主弹窗只留表单外壳、校验与提交（441 行）；`ImportLedgerModal.vue`（1153 行）把指标条 / 差异对比工作区与行文案拆出 `ImportPlanWorkspace.vue`，主弹窗只留配置区、文件解析、决策状态与提交（537 行）；行为、样式、文案键不变，`npm run typecheck` 与 `npm run build` 通过；**已随 `v0.6.0` 发布并部署 evo**）。
> 更新：2026-12-29（**密码哈希 argon2id 渐进升级 EB-13（preview，已随 v0.6.0 发布）**：引入 `argon2` crate，新密码 / 改密 / 管理员新建与重置一律生成 argon2id PHC 哈希（校验兼容 Spring 风格 `{argon2}` 前缀）；旧 `scrypt$salt$hash` 保留校验，**仅在登录成功后**机会式升级为 argon2id（失败登录不触发；写回带 `WHERE id = ? AND password_hash = ?` 防并发覆盖；升级失败只告警不影响本次登录）；新增单元测试（旧 scrypt 夹具仍可验证、新哈希为 argon2id 且盐随机、`{argon2}` 前缀兼容、畸形哈希拒绝）与集成测试（失败登录不升级 / 成功登录升级 / 升级后不重复升级）；`cargo test --release --locked --all-targets` 30 项通过、clippy 0 告警、fmt 通过；**已随 `v0.6.0` 发布并部署 evo**。
> 更新：2026-12-29（**编号增量迁移器 EB-14（preview，已随 v0.6.0 发布）**：`src/db.rs` 新增 `MIGRATIONS` 列表 + `migrate()` + `schema_migrations` 记录表（`version` / `name` / `checksum` / `applied_at`）；全新库应用 v9 基线，已有库对 `version <= user_version` 的迁移只补记记录不重跑 SQL，待应用迁移按 `version` 递增在单事务内执行（SQL + `user_version` + 记录，失败回滚）；`user_version < 9` 或 `> 最新` 拒绝启动且不写入；已应用迁移 checksum 漂移只告警。新增 7 项迁移器测试，`cargo test --release --locked --all-targets` 27 项通过、clippy 0 告警、fmt 通过；**已随 `v0.6.0` 发布并部署 evo**（部署会在生产库新增 `schema_migrations` 表，需先备份 `DATA_DIR`）。
> 更新：2026-12-29（**v0.5.2 修复版**：修复 PDF 附件内嵌预览被 X-Frame-Options 拦截、优化 `.ebill` 导出反馈并修复缺失附件引用导致导入失败；权限收紧为全局管理员仅管理用户、不默认访问账本，所有者最高权限，管理权限额外管理分类与附件敏感操作，读写成员可上传附件并关联已有/本人上传附件；修复 CI 格式检查失败、补充权限与附件测试并适配 108 项 API 回归脚本；20 项 Rust 测试、108/108 API 回归、14/14 浏览器 UI 验证全部通过）。
> 更新：2026-12-29（**附件管理权限细化（preview 待发布）**：账本内「管理」权限（`permission = admin`）额外可管理分类与附件（重命名 / 移动 / 删除 / 附件文件夹管理）；「读写」成员可管理账目与转账、可上传附件并关联账本已有附件，但不能执行附件敏感操作（重命名 / 移动 / 删除 / 文件夹管理）；账目/转账引用外部未入库 upload 时仅允许上传者本人，否则拒绝；前端按权限显示上传与管理入口）。> 更新：2026-12-29（**账本权限收紧（preview 待发布）**：全局管理员（`users.role = admin`）不再拥有任何账本的查看 / 管理权限，仅负责用户管理；账本列表、读取、修改、删除、导出、导入目标与附件访问全部只认账本成员绑定与成员权限；账本所有者拥有最高权限（成员管理 / 转让所有权 / 删除账本）；覆盖 / 合并导入的目标账本所有权判断改为账本 owner 成员绑定，避免转让所有权后失效；前端同步移除管理员特权与「系统管理员」账本标签，并补充权限回归测试）。> 更新：2026-12-29（**导出缺失附件一致性修复（preview 待发布）**：导出时遇到本地缺失的附件文件会记录告警并跳过该附件，同时从导出账目 / 结算的 `attachments` 引用中移除其 ID，避免生成「转账记录 / 账目引用了不存在的附件」的无效 `.ebill`；补充导出→导入回归测试与 `EBILLE_FORMAT.md` 说明）。> 更新：2026-12-29（**导出 .ebill 交互反馈优化（preview 待发布）**：导出操作增加「正在导出账本…」加载提示与「已开始下载」成功提示、同账本导出期间防止重复点击，导出请求超时提高至 120 秒并延后释放 Blob URL；排查确认后端导出接口正常返回 ZIP（自建房约 50MB / 1.2s、测试账本约 6.5MB），Chrome 本地下载会先以 `.crdownload` 形式等待数秒后落盘，之前界面无任何反馈导致看似无响应）。> 更新：2026-12-29（**附件 PDF 预览修复（preview 待发布）**：上传文件读取响应改为 `X-Frame-Options: SAMEORIGIN`，解决全局 `DENY` 导致附件库 / 账目 / 结算弹窗中的 PDF iframe 预览显示「localhost 拒绝了我们的连接请求」；其他页面与接口继续保持 `DENY`，并补充接口断言；图片（缩略图）、文本（fetch）、其他文件（兜底面板）与其他打开/下载入口不受该响应头影响）。2026-12-29（**v0.5.1 页面回归修复**：修复 `LedgerStatsPanel.vue` 模板 ref 指向 `n-el` 组件实例导致饼图 / 矩形树图 / 趋势折线三图空白（新增 `chartDom()` 解包 `$el`）；修复 `AppSidebar.vue` 品牌切换按钮改用 `n-button` 后字标与折叠箭头叠放样式失效（补 `:deep(.n-button__content)` 网格布局）；本地启动实测账本列表、账本详情四标签页（图表正常）、分类、结算、附件、用户管理与外观菜单浅 / 深 / 英文切换）。2026-12-29（**v0.5.0 安全基线与工程门禁**：新增会话级 CSRF（`X-CSRF-Token`，非安全方法中间件校验 + 前端拦截器注入 + 测试）与登录失败限速（429 + `Retry-After`）；移除 `CorsLayer::permissive()`；`GET /api/uploads/{id}` 增加账本/上传者/管理员授权校验；新增安全响应头中间件与请求日志；`println!/eprintln!` 改为 `tracing`；`cargo clippy -D warnings` / `cargo fmt --check` 全绿并纳入 CI；前端模板原生标签迁移为 `n-el`、类型集中到 `api/types.ts`；版本 `0.5.0`，已部署 evo 并推送 GitHub）。2026-12-29（端口重新分配：ebill 默认与生产端口由 `3000` 调整为 `8101`，FrpCert 为 `8100`，两者连续且 frpcert < ebill；evo `PORT` 与反代上游同步，见 §1 线上状态与 [DEPLOY.md](./DEPLOY.md)）。2026-12-28（文档重整 + 仓库布局迁移；发布方式统一为「本机交叉编译 musl 静态二进制 + `image/Dockerfile` 轻量镜像」，与 FrpCert 一致；支持可配置 `BASE_PATH` 并部署到 `https://app.koeika.cn/ebill/`；转正 `v0.4.0` 并推送 GitHub）：原 `FEATURE_PLAN.md` 的测试记录/待改进项与 `RUST_REFACTOR_PLAN.md` 的实施结果合并至此；原稿归档在 [archive/](./archive/README.md)）。
> 配套文档：[PLAN.md](./PLAN.md)（路线图与契约）、[DEPLOY.md](./DEPLOY.md)（部署手册）、[STANDARDS.md](./STANDARDS.md)（开发标准）、[PITFALLS.md](./PITFALLS.md)（踩坑）、[CONTRIBUTING.md](../CONTRIBUTING.md)（Git 规范）。

## 1. 当前状态
- **版本/分支**：最新正式里程碑 `v0.7.1`；`master` 共 10 条正式发布提交（`v0.1.0` `23cb8af`、`v0.2.0` `b5e8d24`、`v0.3.0` `14ddc44`、`v0.4.0`、`v0.5.0`、`v0.5.1`、`v0.5.2`、`v0.6.0` `97c12cb`、`v0.7.0` `1a2c74a` 与 `v0.7.1` 发布提交，均带附注标签）；`preview` 已同步 `v0.7.1` 发布提交并推送 `origin`；原含 alpha/beta 与过程提交的历史保留在本地备份分支（`dev/pre-normalization-2026-12`、`backup/preview-before-v0.4.0`、`backup/preview-before-v0.5.2`，不推送）。
- **技术形态**：根 crate 为唯一后端（Rust：axum + tokio + rusqlite bundled + zip，`src/` 按 `api/` + 领域模块组织、`tests/`、`migrations/`），前端 `web/`（Vue 3 + Naive UI + Pinia + vue-i18n + ECharts），`web/dist` 由根 `build.rs` 编译期内嵌进单二进制 `eikabill-server`；SQLite（最新 schema v10：v9 基线 + `0002_ai`）；默认挂在 `/ebill/` 子路径（`BASE_PATH` 可配置，`/` 为根路径；根路径保留 `/api/health`）。
- **仓库布局（2026-12-28）**：已与 FrpCert 对齐（根 crate + `web/` + `migrations/` + `tests/`，无根 `package.json`），提交 `0faf676`；结构见 [PLAN.md](./PLAN.md) §2「仓库结构」与 [STANDARDS.md](./STANDARDS.md) §1.2。
- **线上状态（2026-12-29，evo）**：部署目录 `/vol1/1000/docker/ebill`（运行时仅 `data/`、`.env`、`deploy.sh`、`image/`，不放源码），宿主机端口 `8101`，容器 `eikabill`（`eikabill:latest`）`healthy`（`Config.User=1000:1001`，与宿主机部署用户一致），2026-12-29 升级 **v0.6.0**（`master` 发布提交 `97c12cb`，musl 静态二进制 7,568,360 字节、sha256 `83eacb4ea2cbabea1c727ffc0b175e652aed6e0588f6adfe6d636972a2158ceb`；`/api/health` 200（sqlite 3.55.0），`/ebill/api/auth/status` 为 `{"initialized":true}`，`/ebill/` 200 且前端资源 `assets/index-DCJ8QedM.js`，安全响应头 `nosniff` / `X-Frame-Options: DENY` / `Referrer-Policy: no-referrer` 生效；部署前已停容器备份 `data.bak-20261229-v060`，启动后生产库新增 `schema_migrations`（`user_version=9`，记录 `(9, 0001_baseline_v9)`），业务数据完整（users 2 / bills 46）；直连 `http://192.168.1.8:8101/ebill/` 与经反代 `https://app.koeika.cn/ebill/` 均 200）；此前 v0.5.2 / v0.5.0 部署验证记录保留于历史提交。
- **测试/门禁（2026-12-29，含 v0.7.0 AI 助手与 v0.7.1 重构）**：`cd web && npm run typecheck && npm run build` 通过；`cargo test --release --locked --all-targets` **36 项通过**（lib 7：配置/基路径/Cookie/index 注入 + `ai_client` 基址归一化 / `extra_body` 解析；api 10：含冒烟、CSRF、附件授权、附件管理权限、账本权限隔离、登录限速、安全响应头、`/ebill` 子路径挂载、导出缺失附件回归、旧 scrypt 登录成功后升级 argon2id；ai 4：`tests/ai.rs` 模型共享可见性与密钥只写不读、探针走工具并写回结果、工具循环返回草稿卡片、视觉/权限/错误映射；unit 15：含迁移器 7 项——基线记录、重开幂等、旧 v9 库回填、低/高版本拒绝、按序应用、失败回滚、编号非递增拒绝，密码哈希 4 项——旧 scrypt 夹具可验证、新哈希 argon2id、`{argon2}` 前缀兼容、畸形哈希拒绝）；`cargo clippy --release --all-targets --locked -- -D warnings` 0 告警；`cargo fmt --all -- --check` 通过；隔离副本 `web/scripts/api-parity.mjs` **108/108 通过**；浏览器 UI 完整流程 **14/14 通过**（登录、账本、账目/结算/分类/附件、PDF 预览、导出、读写/管理/管理员权限边界）；GitHub Actions 工作流门禁已对齐，`v0.6.0` 已推送并部署 evo，远端 CI 结果以 GitHub Actions 实际运行为准。
- **容器与部署**：发布方式与 FrpCert 统一（2026-12-28）——本机 `cargo build --release --locked --target x86_64-unknown-linux-musl --bin eikabill-server` 交叉编译静态二进制，上传到 evo `/vol1/1000/docker/ebill/image/eikabill-server`，`image/Dockerfile` 轻量镜像（`FROM ubuntu:latest`，COPY 二进制，apt 安装 ca-certificates/curl，非 root 10001，`DATA_DIR=/data`，HEALTHCHECK `/api/health`），`./deploy.sh` 以 `./image` 为上下文构建并 `docker run --env-file` 启动（不使用 compose）；部署目录不放源码。仓库根 `Dockerfile` 保留为标准三阶段源码构建（备选，2026-12-28 曾在 evo 实跑通过，之后清理了源码）；`image/Dockerfile` 入库（`image/.gitignore` 只放行 Dockerfile 与自身），`deploy.sh` 仓库根优先用根 `Dockerfile`、部署目录用 `image/Dockerfile`。
- **未验证/未完成（2026-12-29，v0.7.0 / v0.7.1）**：`v0.7.0`（AI 模型管理与账单助手）与 `v0.7.1`（后端模块化重构）已发布 master 并带附注标签，**尚未部署 evo**（evo 现仍为 `v0.6.0`；部署 v0.7.0 会应用新迁移 `0002_ai`，部署前须备份 `DATA_DIR`；容器访问本机 LM Studio 需使用非回环的局域网地址）；AI 功能已在 mock 上游集成测试与本机 LM Studio（`qwen/qwen3.5-9b`）实测通过，未在其它 OpenAI 兼容服务（云端 API 等）实测；浏览器端到端对助手页流程做了手工验证，未纳入自动化 UI 回归；`api-parity.mjs` 未针对 AI 端点增补断言；`v0.7.1` 行为零变更，沿用 36 项测试结论。
- **文档状态（2026-12-29）**：已统一为标准文档结构（`PLAN/PROGRESS/DEPLOY/STANDARDS/PITFALLS/DESIGN/API` + `archive/`）；README 重组为面向使用者的手册（简介、功能、快速开始、使用说明、配置、开发摘要、文档导航），原接口章节迁至 `docs/API.md`、前端工程与界面交互细节迁至 `docs/DESIGN.md`；旧 `FEATURE_PLAN.md`、`RUST_REFACTOR_PLAN.md` 已归档。

## 2. 已完成功能

| 模块 | 状态 | 说明 / 关键位置 |
|---|---|---|
| 账号与认证 | ✅ | 首次启动创建管理员（之后仅登录）；7 天会话；argon2id 密码哈希（兼容旧 scrypt 并登录后升级）；会话令牌只存 SHA-256；HttpOnly + SameSite=Lax Cookie；`src/auth/` |
| 用户管理（管理员） | ✅ | 列表/新建/编辑/停用/重置密码/删除；自我保护（不能停用/降级/删除自己）；至少保留一名启用管理员；停用后会话立即失效 |
| 个人信息 | ✅ | 修改昵称、修改密码（需当前密码；其他设备会话失效，当前设备保持） |
| 账本核心 | ✅ | 账本 / 成员与权限（所有者、管理、读写、只读；可绑定或未绑定）/ 多级分类（颜色 + 图标，全部 Tabler 图标搜索+虚拟列表）/ 账目（付款明细 + 承担明细 + 多行备注 + 附件）/ 结算（统计、方案、一键结算、转账记录） |
| 附件库 | ✅ | 上传（base64 JSON）、同账本 sha256 去重、文件夹、拖拽、图片/PDF/文本预览、文件管理式网格 |
| 数据模型 | ✅ | 全部实体雪花 ID（[ID_SPEC.md](./ID_SPEC.md)）；SQLite v9（WAL + 外键）；金额以「分」计算 |
| `.ebill` 交换 | ✅ | 导出 ZIP（`manifest.json` + `ledger.json` + `files/<sha256>`）；导入 `new / replace / merge`，差异预览、冲突高亮、逐条决策（保留/覆盖/删除）、引用完整性校验、原子事务 |
| 外观与国际化 | ✅ | 浅色/深色/跟随系统；8 组预设 + 自定义主题色；中英文；桌面侧栏（248↔64 可收起）+ 移动端抽屉；`src/theme.ts` 唯一令牌来源 |
| 前端工程化 | ✅ | Naive UI 自动引入（`unplugin-vue-components` + `NaiveUiResolver`）；`components.d.ts` 生成入库 |
| 后端 Rust 化 | ✅ | 旧 Node/Express 后端已移除；Rust 服务位于根 crate `src/`（约 8,900 行含测试）；API/错误码/Cookie/scrypt/`.ebill` 行为与 Node 版对齐 |
| 交付与 CI | ✅ | 统一发布方式（与 FrpCert 相同）：本机交叉编译 musl 静态二进制 + `image/Dockerfile` 轻量镜像；仓库根 `Dockerfile` 三阶段源码构建（备选）；GitHub Actions CI；MIT License；`deploy.sh` + `.env.example`（2026-12-28 已在 evo 实跑部署） |
| 文档结构 | ✅ | 2026-12-28 统一为 `PLAN/PROGRESS/DEPLOY/STANDARDS/PITFALLS` + `archive/` |
| 仓库布局 | ✅ | 2026-12-28 迁移为根 crate + `web/`（提交 `0faf676`），与 FrpCert 统一；`migrations/0001_baseline_v9.sql` 为 v9 基线 |
| 安全基线（v0.5.0） | ✅ | 会话绑定 CSRF（`X-CSRF-Token` 常量时间校验，403 `CSRF_INVALID`）；登录失败限速（按用户名+IP 15 分钟 5 次，429 + `Retry-After`）；`GET /api/uploads/{id}` 上传者/可读账本成员授权（否则 404）；安全响应头（nosniff / X-Frame-Options / Referrer-Policy）；移除 permissive CORS；`src/auth.rs`、`src/attachments.rs`、`src/app.rs`、`src/error.rs`、`src/state.rs`、`tests/api.rs` |
| 工程门禁与可观测性（v0.5.0） | ✅ | `tracing` + `tracing-subscriber`（env-filter，默认 info）+ 请求日志中间件，去除 `println!/eprintln!`；CI 增加 `cargo fmt --check` 与 `cargo clippy -D warnings`；`src/main.rs`、`src/api/mod.rs`、`.github/workflows/ci.yml` |
| 前端规范化（v0.5.0） | ✅ | axios 注入 `X-CSRF-Token` 与 401 处理（`web/src/api/http.ts`）；认证 store 处理 `csrfToken`；模板原生标签迁移为 `n-el` / `n-button`（22 个视图 / 组件）；实体类型集中到 `web/src/api/types.ts` |
| AI 模型管理（v0.7.0） | ✅ | `/ai/models` 页面 + `src/api/ai.rs` + `src/ai/models.rs`：管理自己的模型（名称 / 模型 ID / 接口地址 / API Key / 温度 / 最大 token / 深度思考 / 工具 / 视觉 / `extra_body` / 启用）；可见性 `private` / `shared`（指定用户）/ `public`；设为默认模型；连通性探针测试（基础对话 + 工具调用分项结果写回 `last_test_*`）；API Key 只写不读；迁移 v10 |
| AI 账单助手（v0.7.0） | ✅ | `/ai/assistant` 页面 + `src/api/ai.rs` + `src/ai/{chat,context,prompt,tools}.rs`：选择模型与账本对话；6 个只读/草稿工具（账本概览、查账目、分类统计、成员余额、查重、生成账单草稿），最多 5 轮工具调用；草稿卡片「确认记账」预填 `BillFormModal` 后走正常记账接口落库；「忽略草稿」；支持图片（小票/截图）识别生成草稿；快捷提示词；中英文文案 |
| AI 模型与助手测试（v0.7.0） | ✅ | `tests/ai.rs` 4 项（mock 上游）：共享/公开可见性与越权、密钥只写不读与留空保留、探针工具调用与结果写回、工具循环与草稿卡片、视觉限制/只读成员拒绝草稿/跨账本 404/错误映射 |
| 后端模块化（v0.7.1） | ✅ | `src/` 整理为 `api/`（HTTP 层）+ 领域目录 `auth/`、`users/`、`ledgers/`、`attachments/`、`ebill/`、`ai/` + 顶层公共基础；拆分 `ai_chat.rs`（1550 行）与 `ledgers_routes.rs`（1405 行）；行为零变更，36 项 Rust 测试 / clippy / fmt / 前端构建通过 |

## 3. 验证证据（2026-12-28，Rust 重构验收与回归）

**功能与兼容性**

- REST 路由、错误码/中文提示、Cookie 会话格式、scrypt 摘要（Node 生成的哈希夹具可直接登录）、SQLite v9 表结构、`.ebill` v1 格式与导入差异决策逻辑均与旧 Node 版对齐；前端零改动。
- `cargo test --release` 7 项通过；`api-parity.mjs`（现位于 `web/scripts/`）在 Node 与 Rust 服务上均 **106/106** 通过（认证、用户、账本、成员、分类、账目、结算、附件库、上传下载、导出、差异计划、新账本/合并/覆盖导入、非法决策、权限边界、清理后外键检查）。
- 交叉兼容：Node 导出 `.ebill` → Rust 导入成功，Rust 导出 → Node 导入成功；`ledger.json` 规范化后一致（42 笔账目 / ¥90,854.70 / 67 附件）。
- 浏览器实测（Rust 服务 3700 托管打包产物）：账本列表、账本详情、导入弹窗、移动端 390px 正常，无控制台错误；根路径 / 裸 `/ebill` 302、SPA 回退、`/api/*` JSON 404 与 Node 行为一致。

**资源实测（同一真实数据副本，生产模式）**

| 指标 | Node 版 | Rust 版 | 变化 |
| --- | --- | --- | --- |
| 空闲常驻内存 RSS | 94.5 MB | **5.9 MB** | 约 -94% |
| 登录（scrypt 校验） | 142 ms | 100 ms | 更快 |
| `GET /api/ledgers` ×200 平均 | 6.88 ms | 4.70 ms | 更快 |
| 导出 48MB `.ebill` | 1652 ms / 329.4 MB RSS | **1112 ms / 16.8 MB** | 内存约 -95% |
| 导入 `plan`（50MB 上传） | 510 ms / 352.4 MB RSS | **344 ms / 26.8 MB** | 内存约 -92% |
| 发布二进制 | 需 Node 运行时 | **6.6 MB 单文件（内嵌前端）** | 部署更简 |

**接口/界面回归（原 FEATURE_PLAN 记录，2026-12-24 前后）**

- 隔离数据副本 + 临时 `DATA_DIR` 上跑接口矩阵 55 项断言；可见 Chrome（1920×1080 / 390×844）跑 UI 端到端，覆盖导入弹窗空态/拖拽/非法文件/新账本导入/合并差异预览/提交跳转/移动端/英文界面，无控制台错误。
- 已修复问题（均已在 Rust 实现中保持）：导入决策映射缺失（matched 行 `keep/drop` 与引用映射）；`replace` 默认仅现有记录建议 `drop`、`merge` 默认 `keep`；覆盖模式绑定新所有者时清理同用户旧绑定避免 UNIQUE 冲突；保留记录引用被删实体的完整性校验；切换模式后残留旧差异计划、未选择目标时清空并提示；英文字段截断/词条循环引用修复。

**实施差异说明（Rust 版）**

- `user_version < 9` 的旧库不做在线迁移，提示先用 `v0.2.0`（Node 后端）迁移一次；新建库直接初始化 v9。
- 导入接口对非所有者目标的 `FORBIDDEN` 状态码按 Node 实际行为保持 400（其余权限路由保持 403）。
- 大 `.ebill` 导入/导出改为临时文件 + 流式 ZIP 与响应；CPU 密集操作放入 `spawn_blocking`。
- 根脚本：`dev:server` / `build:server` / `start:server` / `test:server` / `typecheck:server`（布局迁移前历史）；2026-12-28 起 npm 脚本收敛到 `web/package.json`（`typecheck` / `build` / `test:parity`），脚本位于 `web/scripts/api-parity.mjs`，后端在仓库根用 `cargo`。

**布局迁移验收（2026-12-28，提交 `0faf676`）**

- `cd web && npm ci && npm run typecheck && npm run build` 通过，生成 `web/dist`；`web/package-lock.json` 含 28 个跨平台平台包（含 `@rolldown/binding-linux-*`）。
- `cargo test --release --locked --all-targets` 7 项通过；`target/release/eikabill-server`（6.0 MB 含内嵌前端）用临时 `DATA_DIR` 启动后 `GET /api/health` 返回 200。
- `cargo clippy --release --all-targets` 仍有存量告警、`cargo fmt --all -- --check` 仍有存量格式差异（未纳入本次迁移）。
- `node --check web/scripts/api-parity.mjs` 语法通过；106 项回归需存量种子库与隔离副本，本次未重跑。
- Docker 镜像构建与 `deploy.sh` 实跑（2026-12-28，evo）：`docker build -t eikabill:latest .` 经标准三阶段 Dockerfile 成功（node 24 构建前端 → rust 1.93 编译 → debian runtime，镜像 96.2 MB），`./deploy.sh` 启动容器 `eikabill`，`docker inspect` 健康状态 `healthy`，`http://127.0.0.1:3000/api/health` 200、`/ebill/` 200、`/api/auth/status` 返回 `{"initialized":false}`，数据目录生成 `eika-bill.db`（WAL）。
- 部署期间发现并修复：前端 `vue-tsc` 在干净增量缓存下报 5 处模板回调参数隐式 any（`BillFormModal.vue` 4 处、`CategoryFormModal.vue` 1 处），提交 `6742efe`；Docker 构建新增 `NPM_REGISTRY` 默认 npmmirror、复制 `.cargo/config.toml` 使用 rsproxy，提交 `5da545a`。
- 统一发布方式（2026-12-28，与 FrpCert 一致）：本机 `cargo build --release --locked --target x86_64-unknown-linux-musl --bin eikabill-server` 交叉编译出 6.6 MB 静态二进制（static-pie ELF，`rusqlite` bundled SQLite 由 musl-gcc 编译），上传到 evo `/vol1/1000/docker/ebill/image/eikabill-server`；`image/Dockerfile` 基于 `ubuntu:latest` 构建轻量镜像（140 MB），`./deploy.sh` 重建容器后 `healthy`、`/api/health` 200、`/ebill/` 200、`/api/auth/status` 仍为 `{"initialized":false}`；部署目录不放源码，已删除旧标准镜像（96.2 MB 悬空镜像）。

**BASE_PATH 子路径部署验收（2026-12-28，提交 `ec8ca2e`）**

- 背景：通过 FrpCert 反代以 `https://app.koeika.cn/ebill/` 访问时页面可打开但登录/接口不可用——反代仅暴露 `/ebill/` 前缀，而前端 `baseURL` 写死 `/api`（根路径），`/api/*` 落到反代外返回 nginx 404。
- 改动：新增 `src/config.rs`（`BASE_PATH` 默认 `/ebill`，支持 `/` 与合法子路径，启动校验）；后端 API 挂到 `<BASE_PATH>/api`、Cookie Path 跟随前缀、附件 URL 带前缀、`index.html` 运行时注入 `<base href="/前缀/">`，根路径保留 `GET /api/health`；前端构建改相对 `base: './'`，`api/http.ts` 与路由从 `<base href>` 解析前缀；Vite 开发期保持 `/ebill/` 并代理 `/ebill/api`；`web/scripts/api-parity.mjs` 默认按 `/ebill/api` 访问。
- 验证：`cd web && npm run typecheck && npm run build` 通过（产物 `./assets/...` 相对路径 + `<base href="/" />`）；`cargo test --release --locked --all-targets` 13 项通过；本地临时实例验证 `/` → 302 `/ebill/`、`/ebill/login` 注入 `<base href="/ebill/">`、`/ebill/api/health` 200、`Set-Cookie` `Path=/ebill`、上传返回 `/ebill/api/uploads/<id>`、`/api/ledgers` 根路径 404。
- evo 部署：新二进制 sha256 `8cf42733…` 上传 `image/eikabill-server` 并 `./deploy.sh` 重建，容器 `healthy`；`https://app.koeika.cn/ebill/login` 200、`/ebill/assets/*` 200、`/ebill/api/auth/status` 200、错误密码登录返回 401 JSON；`http://192.168.1.8:3000/ebill/api/health` 200。
- 未验证：真实登录后的浏览器全流程未实测（当前库 `initialized:false`，待首次初始化管理员）；`api-parity` 106 项仍未重跑。

## 4. 已知问题 / 待改进（来自差距分析与原计划）

**安全与工程（优先，见 [标准化计划](../../../plans/05-normalization-plan.md)）**

1. ✅ 2026-12-29（v0.5.0）已修复：会话级 CSRF（`X-CSRF-Token`，非安全方法中间件校验 + 前端拦截器注入）与移除 `CorsLayer::permissive()`。
2. ✅ 2026-12-29（v0.5.0）已修复：`GET /api/uploads/{id}` 校验上传者本人 / 可读账本成员，否则 404（跨账本访问被拒测试覆盖）。
3. ✅ 2026-12-29（v0.5.0）已修复：登录失败限速（429 + `Retry-After`）、安全响应头、`tracing` 结构化日志与请求日志中间件。
4. ✅ 2026-12-28 已支持可配置 `BASE_PATH`（提交 `ec8ca2e`）：默认 `/ebill`、`/` 根路径；后端路由/Cookie Path/附件 URL 跟随前缀，前端相对 base + 运行时 `<base href>` 注入；根路径保留 `/api/health`。
5. ✅ 2026-12-28 已迁移统一布局（根 crate + `web/`，提交 `0faf676`），已补 `deploy.sh`、`.env.example`；发布方式已与 FrpCert 统一为「本机交叉编译 musl 静态二进制 + `image/` 轻量镜像」并在 evo 部署（容器 healthy）；✅ 2026-12-29（v0.5.0）已补齐 CI 的 fmt / clippy 门禁。
6. ✅ 2026-12-29（preview）数据库已文件化为 `migrations/0001_baseline_v9.sql` 并配备编号增量迁移器（`src/db.rs` `MIGRATIONS` + `migrate()` + `schema_migrations` 记录表，EB-14）；后续新增表/列按规范追加 `migrations/NNNN_*.sql` 并递增 `version`。
7. ✅ 2026-12-29（v0.5.0）模板原生标签已迁移为 `n-el` / `n-button`，实体类型已集中到 `api/types.ts`；✅ 2026-12-29（v0.6.0）密码哈希已切换为 argon2id 并支持旧 scrypt 登录后渐升（EB-13）；大弹窗已按需拆分（`BillFormModal.vue` 拆出 `BillPaymentsCard` / `BillBearersCard` + 共享 `utils/share.ts`，`ImportLedgerModal.vue` 拆出 `ImportPlanWorkspace`，均 ≤700 行）；计划内已无剩余项。

**功能与体验（原 FEATURE_PLAN 待改进项）**

- 差异列表全量渲染 DOM，账目上千需虚拟列表/分页。
- 删除账本只级联删除 `ledger_attachments`，未清理不再被引用的 `uploads` 行与磁盘文件（孤儿附件）。
- 新账本导入跳过某条账目时，成员/分类/附件仍按各自分栏决策导入（独立决策预期行为，可增加联动提示）。
- 导入历史、撤销、进度提示缺失；`.ebill` 暂无 JSON Schema 与官方校验 CLI。
- 旧版 `< v9` 库只能借 `v0.2.0` 迁移；无在线升级路径。

## 5. 下一步

1. Phase N1 的 ebill 安全项、工程门禁与前端规范化已于 2026-12-29 随 `v0.5.0` 完成；编号增量迁移器（EB-14）、密码 argon2id 渐进升级（EB-13，30 项测试通过）与大弹窗拆分（F7）已随 `v0.6.0`（`97c12cb`）发布并部署 evo，生产库已备份（`data.bak-20261229-v060`）后新增 `schema_migrations`；计划内已无剩余项。
2. 功能迭代从 `PLAN.md` §7 的 `v0.5.0` / 后续规划中按优先级取用，以里程碑为单位更新本文件。
3. 每次发版前按 `CONTRIBUTING.md` 检查分支与门禁，部署步骤写入 `DEPLOY.md`。

## 6. 交接命令

```bash
cd apps/ebill
cd web && npm ci                             # 首次或依赖变更
cd web && npm run typecheck                  # 前端 vue-tsc
cd web && npm run build                      # 前端构建 → web/dist
cargo test --release --locked                # Rust 单元 + API 冒烟（需先有 web/dist）
cargo build --release --locked               # 单二进制 target/release/eikabill-server
cd web && npm run test:parity                # 108 项接口对照回归（需隔离数据副本）
```

- 本地开发：先 `cd web && npm run build`，再 `cargo run --release`（后端 8101）+ `cd web && npm run dev`（前端 5173，`/ebill/api` 代理到 8101，访问 `/ebill/`）。
- 发布到 evo：按 `docs/DEPLOY.md` §3 交叉编译 `x86_64-unknown-linux-musl` → 上传 `image/eikabill-server` → 在 evo 部署目录执行 `./deploy.sh`。
- 隔离回归：`cd web && TEST_DB=<临时DATA_DIR>/eika-bill.db BASE=http://127.0.0.1:<port> npm run test:parity`；不要指向真实 `data/`。
- 文档索引：`README`（使用手册）、`docs/PLAN.md`、`docs/PROGRESS.md`、`docs/DEPLOY.md`、`docs/STANDARDS.md`、`docs/PITFALLS.md`、`docs/ID_SPEC.md`、`docs/EBILLE_FORMAT.md`、`docs/archive/README.md`。
