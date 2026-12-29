# EikaBill 开发标准（自包含）

> 版本：v1.1（2026-12-28，仓库布局迁移至统一结构）。本文件是 EikaBill 仓库内的开发规范来源，**自包含**：只读本仓库即可完成开发，不依赖任何外部目录或 evo-app 仓库。
> 规范等级：【必须】= 不遵守视为缺陷；【应当】= 默认遵守，偏离需说明理由；【可以】= 推荐做法。当前尚未达标的项标「待整改」，按 [PLAN.md](./PLAN.md) §7 里程碑推进。
> 上游模板：evo-app `standards/` v1.2（仅作同步参考，不是开发依赖）。

## 1. 项目形态与仓库结构

### 1.1 形态
- 单二进制 + 内嵌前端（编译期把前端 `dist` 嵌入 Rust 二进制）+ SQLite，单容器交付；单实例、自托管、个人/家庭规模。
- 运行期所有可变数据都在 `DATA_DIR`（SQLite、`uploads/` 等）；备份该目录即备份应用；数据目录 0700、含密钥/私钥文件 0600。
- 访问前缀：默认 `BASE_PATH=/ebill`（`/` 为根路径，任意合法子路径均可）；后端路由、Cookie Path、附件 URL 与前端 `<base href>` 都跟随前缀，同一构建产物适配任意前缀；根路径只保留 `GET /api/health` 供健康检查。已实现（2026-12-28，`src/config.rs` + 运行时注入）。

### 1.2 统一仓库布局（已对齐 FrpCert，2026-12-28 迁移）
所有应用采用同一种布局——后端 Rust crate 在仓库根、前端在 `web/`、`docs/` 固定文件集：

```
Cargo.toml  Cargo.lock  build.rs  src/  migrations/  tests/   # Rust 后端（单二进制 eikabill-server）
web/                                                         # 前端（Vue 3 + Vite + Naive UI）
web/src/{api,stores,router,layouts,views,components,i18n,utils,mock,...}
web/scripts/api-parity.mjs                                   # 108 项 API 对照回归脚本
docs/{PLAN,PROGRESS,DEPLOY,STANDARDS,PITFALLS,DESIGN,API}.md  docs/ID_SPEC.md  docs/EBILLE_FORMAT.md  docs/archive/
README.md  AGENTS.md  CONTRIBUTING.md
Dockerfile  deploy.sh  .env.example  .dockerignore  .gitignore  .cargo/config.toml  .github/workflows/ci.yml
```

- 【必须】根目录不放 `package.json` / npm workspaces：前端依赖、锁文件与 npm 脚本全部在 `web/`（`web/package.json`、`web/package-lock.json`），后端只认根 `Cargo.toml`。
- 前端目录：`api/{http.ts,<resource>.ts}`、`stores/`、`router/`、`layouts/`、`views/`、`components/<domain>/`、`utils/`、`theme.ts`、`style.css`、`i18n/`、`mock/`。
- 【必须】目录结构与 FrpCert 保持一致，不再新增第二套约定；新文件按上表归位。

### 1.3 构建顺序
- 【必须】前端先构建：`cd web && npm run build` 产出 `web/dist`，再由根 `build.rs` 在 Rust 编译期内嵌；前端未构建时 `cargo build` 会把它内嵌为旧版本或构建失败。改前端后必须重新构建前端再重编 Rust。
- 【必须】脚本语义：前端脚本在 `web/package.json`（`typecheck` = `vue-tsc -b`、`build` = 类型检查 + Vite 构建、`test:parity` = 108 项接口回归，需隔离数据副本）；后端在仓库根执行 `cargo build --release --locked`、`cargo test --release --locked --all-targets`、`cargo clippy --all-targets`、`cargo fmt --all -- --check`。
- 包管理镜像：Cargo 用 `.cargo/config.toml`（rsproxy）；npm 可用 `--registry=https://registry.npmmirror.com`；不依赖个人全局配置。

## 2. 后端规范（Rust + axum + SQLite）

### 2.1 模块边界
- 目录结构（2026-12-29 重构，对齐工作区标准 `api/` + 领域模块）：`src/` 顶层只保留 `main.rs`、`lib.rs` 与公共基础模块（`config.rs`、`db.rs`、`error.rs`、`state.rs`、`models.rs`、`permissions.rs`、`validation.rs`、`util.rs`、`snowflake.rs`、`embedded.rs`）；其余按模块目录组织：
  - `api/`（HTTP 层）：`mod.rs` 路由装配 / 全局中间件 / `create_app`、`static_assets.rs` 内嵌前端与 SPA 回退，处理器按资源拆 `auth.rs`、`users.rs`、`ledgers.rs`、`attachments.rs`、`ebill.rs`、`ai.rs`；
  - 领域目录：`auth/`、`users/`、`ledgers/{data,rules}.rs`、`attachments/`、`ebill/{types,archive,plan,import,export}.rs`、`ai/{client,models,context,prompt,tools,chat}.rs`，各自 `mod.rs` 只做模块声明与模块级文档。
- 命名：目录 `snake_case`，资源复数；文件 `snake_case`；结构体 `CamelCase`、函数 `snake_case`、常量 `SCREAMING_SNAKE_CASE`。单个文件超过约 1500 行或职责明显分裂时拆子模块（`ai/chat.rs` 由原 1550 行 `ai_chat.rs` 拆为 context/prompt/tools/chat）。
- 【必须】处理器（`src/api/*.rs`）只做：提取参数 → 调领域逻辑 → 映射错误 → 返回 JSON；校验、权限、SQL 放领域模块，便于单测与后台任务复用。`api/mod.rs` 提供 `json_response` 等响应工具。
- 【必须】领域模块不依赖 axum 提取器 / 响应类型（`State`、`Extension`、`Response` 等只出现在 `api/` 与 `error.rs` 的 `IntoResponse` 实现；`HeaderMap` 等 http 基础类型除外）；统一错误经 `ApiError`（`IntoResponse`）返回。
- 【必须】跨模块使用的函数、结构体及被访问的字段标 `pub(crate)`（领域内部用 `pub(super)` 亦可），避免平铺文件时代的私有可见性假设。
- 【必须】`AppState` 可克隆共享（内部 `Arc`），创建/router 纯装配，测试可直接构造。

### 2.2 错误与响应
- 【必须】错误信封 `{"error":{"code":"UPPER_SNAKE","message":"中文可展示文案","details":[{"path","message"}]}}`；`details` 可省略；5xx 只回通用文案，错误链写日志。
- 【必须】状态码：400 参数/校验、401 未登录、403 无权限、404 不存在或无权查看（避免泄露存在性，账本返回 `LEDGER_NOT_FOUND`）、409 冲突（如重复绑定）、429 限速（已实现，带 `Retry-After`）、500 未预期。
- 【必须】成功响应直接返回资源/包裹（存量 `{ledger}` / `{ledgers}` / `{attachment}` / `{ok:true}` 保持兼容，不强制改裸对象）；列表接口必须分页或有界。
- 【必须】`GET` 无副作用；写操作先完成全部校验再落库，多表写入用事务，外部/文件失败时回滚。

### 2.3 输入校验与字段
- 【必须】边界校验：长度、字符集、枚举白名单、数值范围、路径合法性、文件大小/类型；路径拼接拒绝 `..`、绝对路径与穿越；压缩包防穿越。
- 【必须】同一项目内 JSON 字段统一 `camelCase`，数据库列 `snake_case`；时间在库内用整数毫秒、对外用 ISO-8601 UTC 字符串；金额用整数「分」计算，接口以「元」传输，禁止浮点运算金额。
- 【必须】主键统一雪花十进制字符串（[ID_SPEC.md](./ID_SPEC.md)）；响应结构不包含密码哈希、会话 token、内部路径。
- 【应当】校验失败给字段级 `details[].path`，与前端表单字段同名；校验函数集中并配单元测试。

### 2.4 数据库
- SQLite：`journal_mode=WAL`、`foreign_keys=ON`、`busy_timeout`；`rusqlite` + `Arc<Mutex<Connection>>`（本项目存量选择，见 §7 豁免）。
- 【必须】锁内不做长时间阻塞/CPU 密集操作（ZIP、argon2 / scrypt 哈希、大导入导出放 `spawn_blocking`）；锁中毒用 `unwrap_or_else(|e| e.into_inner())`。
- 【必须】SQL 参数绑定，不把用户输入拼进 SQL；多步写用事务，失败回滚不留半成品。
- 【必须】schema 变更必须新增编号迁移文件并递增 `user_version`；v9 基线已文件化为 `migrations/0001_baseline_v9.sql`（`db.rs` 用 `include_str!` 加载）。增量迁移器已建立（EB-14，2026-12-29）：`db.rs` 的 `MIGRATIONS` 列表 + `migrate()` 按 `version` 严格递增顺序应用，每条迁移在单事务内执行 SQL、写 `user_version`、写 `schema_migrations` 记录（`version` / `name` / `checksum` / `applied_at`）；已有库把 `version <= user_version` 的迁移**只补记记录不重跑 SQL**；`< 9` 与 `> 最新` 一律拒绝启动且不写入；已应用迁移的 checksum 与文件不一致只告警。**已发布迁移文件只增不改**，修正只能追加新文件。
- 【必须】外键声明 `ON DELETE` 行为；删除主记录前按业务顺序清理从属数据（当前欠账：删除账本未清理孤儿 `uploads`，列入计划）。

### 2.5 认证、会话与授权
- 密码：新密码 / 改密 / 重置一律 `argon2id`（`Argon2::default()` PHC 字符串，校验兼容 `{argon2}` 前缀）；存量 `scrypt$salt$hash`（与 Node 兼容夹具）保留校验，**成功登录后机会式升级**为 argon2id（失败登录不触发，写回带原哈希条件）。
- 会话：随机 32 字节 token 放 `HttpOnly; SameSite=Lax` Cookie；DB 存 `sha256(token)` + 过期时间 + user_id；登出/停用/改密/重置密码删除旧会话；`COOKIE_SECURE=true` 时加 `Secure`。
- 授权：系统角色（`admin`/`user`）+ 账本成员权限（`owner`/`admin`/`write`/`read`），服务端强制；非成员访问返回 404 不泄露存在性；最后一名启用管理员不可禁用/降级/删除；用户不能停用/降级/删除自己。
- 【必须】CSRF：所有非 `GET/HEAD/OPTIONS` 的 `/api/*` 请求校验 `X-CSRF-Token`（值与会话 token 绑定，常量时间比较，失败 403 `CSRF_INVALID`；登录/setup 豁免但受限速保护）；登录/初始化/me/改密响应返回 `csrfToken`，前端 axios 拦截器自动带。已实现（v0.5.0，`src/auth.rs`、`web/src/api/http.ts`）。
- 【必须】登录失败限速：按用户名 + 客户端 IP 滑动窗口（15 分钟 5 次），超限 429 + `Retry-After`（已实现，`LoginLimiter`）。

### 2.6 配置与密钥
- 启动参数只读环境变量：`PORT`、`DATA_DIR`、`COOKIE_SECURE`、`SNOWFLAKE_WORKER_ID`；集中读取校验，`Debug` 脱敏，缺必填/非法启动失败。
- 【必须】能在系统设置里改的配置一律入 `settings` 表并热生效，不提供环境变量兜底；接口密钥类字段只写不读（返回是否已配置/来源），日志/事件/错误/响应绝不回显。当前尚无运行时可配项；未来出现按此执行。
- 【必须】密钥、私钥、`.env` 内容绝不写入仓库、日志、测试、文档、对话；测试只用假值；`.env` 权限 0600 且不入库。

### 2.7 日志与可观测性
- 【必须】`tracing` + `tracing-subscriber`（env-filter，默认 info）与请求日志中间件（`method, path, status, elapsed_ms`）；禁止用 `println!/eprintln!` 作为运行日志；不记录请求体、Cookie、token。已实现（v0.5.0）。
- 健康检查 `GET /api/health` 仅返回最小信息。

### 2.8 测试
- 分层：模块内 `#[cfg(test)]` 单测（雪花、分摊、密码、凭据解析、DB 初始化）；`tests/` 集成/冒烟测试；`web/scripts/api-parity.mjs` 接口对照回归。
- 【必须】每个新端点至少覆盖：成功、参数校验失败（400）、未登录（401）、无权限（403/404）、关键冲突；写接口覆盖 CSRF 缺失 403；涉及密钥/权限的响应断言不回显敏感值。
- 【必须】测试隔离：独立 `tempfile::tempdir()` 作 `DATA_DIR`；不访问真实外网/云；回归脚本只指向隔离数据副本。
- 门禁命令：`cd web && npm run typecheck`、`cd web && npm run build`、`cargo test --release --locked --all-targets`、`cargo clippy --release --all-targets -- -D warnings`、`cargo fmt --all -- --check`（均已纳入 CI）。

## 3. 前端规范（Vue 3 + Vite + TypeScript + Naive UI）

### 3.1 工程配置
- Vue 3.5+ `<script setup lang="ts">`；TypeScript strict；`npm run build` = 类型检查 + Vite 构建；`vue-tsc` 作为门禁。
- `unplugin-vue-components` + `NaiveUiResolver` 自动引入模板组件；hooks（`useMessage/useDialog/useNotification`）与类型（`FormRules/FormInst`）手动 import；`components.d.ts` 生成入库、不手改。
- ✅ 已实现（2026-12-28）：`base: './'` + `index.html` `<base href="/" />` + 运行时按 `BASE_PATH` 注入；前端 API 基址与路由从 `<base href>` 解析，禁止写死 `/ebill/`；Vite 开发期仍以 `/ebill/` 为前缀并代理 `/ebill/api`。

### 3.2 组件与布局
- 【必须】**能用 Naive UI 组件就用组件**，不手写原生控件；**不使用原生 HTML 标签**（`div/span/p/h1-h6/button/input/table/ul/li/a/strong/code/label/img` 等），容器/文本用 `<n-el>` / `<n-el tag="span">`，图标 `<svg>` 保留（隐藏 file input 仅限无替代时）。【待整改：存量约 125 `<div>` / 52 `<span>` 等，新代码零新增，按页迁移】
- 【必须】按钮统一 `NButton`（链接用 `text type="primary"`；纯图标按钮加 `aria-label`）；图标走 `NIcon` 包装（`components/icons.ts`）。
- 【必须】颜色只用主题 token / CSS 变量（`--eb-*` 或 Naive `--n-*`），组件 `<style>` 禁止硬编码 hex/rgb。【必须】`theme.ts` 是唯一令牌来源；新增颜色先加浅/深两套 token 再使用。
- 【必须】布局用 flex/grid 自适应撑满内容区，不写固定窄宽或左右两栏；页面根 `.page` 统一间距；桌面侧栏可收起（248↔64）、移动端 ≤768px 用 `NDrawer`；表格窄屏横向滚动。
- 【必须】给 `NLayout` 内部 `.n-layout-scroll-container` 补全高 flex 才能只滚动内容区；`NInputNumber` 绑定 `number | null`。

### 3.3 数据层与状态
- 【必须】接口调用只在 `api/*.ts`；HTTP 实例统一封装在 `api/http.ts`；组件不直接 `axios/fetch`、不拼 URL。
- 【必须】接口契约类型集中到 `api/types.ts`（v0.5.0 已完成，`mock/ledgers.ts` 仅再导出）；不使用 `any`；外部数据展示前做类型收窄。
- 【必须】Pinia 用 setup store；状态只放跨页共享数据（auth、app 外观、ledgers 缓存等）；不把 token/敏感数据写入 localStorage，key 带 `eb-` 前缀。
- 【必须】HTTP 拦截器契约：`basePath` 来自 `<base href>`；非 GET/HEAD 自动带 `X-CSRF-Token`（已启用）；401 清登录态并跳登录（登录接口自身除外）；统一 `errorMessage()` 优先展示后端 `error.message`。

### 3.4 表单、列表与反馈
- 【必须】`NForm` + rules（中文提示），提交前 `formRef.validate()`；按钮 `:loading` 且入口防重复提交；关闭弹窗即重置状态。
- 【必须】中文 IME：`@keydown.enter` 判断 `e.isComposing`（或 composition 事件），选词回车不误提交；校验提示单行显示。
- 【必须】危险操作二次确认（`NPopconfirm` / `useDialog`）；成功失败用 `useMessage`；错误来自 `errorMessage()`。
- 【必须】加载中 `NSpin/NSkeleton`、失败 `NAlert/NResult` + 重试、空态 `NEmpty`；行内操作 `quaternary tiny` 靠右、编辑在前危险操作在后；弹窗 footer 右对齐、取消在左主操作在右。
- 【应当】长说明统一 `InfoTip`（`?` + `NTooltip`）；大段帮助放 `/help` 或文档，不堆设置页。

### 3.5 国际化与可访问性
- 【必须】`vue-i18n`（composition，`legacy: false`），`zh-CN` 默认兜底 + `en`，键结构对等；界面文案全部走 `t()`；路由标题存 key，`document.title` 与 `<html lang>` 随语言更新；默认跟随浏览器、未支持语言回退中文，选择持久化 `eb-locale`。
- 【必须】纯图标按钮/可交互元素带 `aria-label`，键盘可用（Enter 提交、Esc 关闭）；有 loading/禁用态；生产代码不留 `console.log` / `debugger`。
- 【必须】主题：`theme.ts` 输出 `--eb-*` 与 Naive `themeOverrides`，`style.css` 提供首屏默认值，`index.html` 内联脚本在首屏前切 `data-theme` 防白屏闪烁。

## 4. 安全基线（汇总）

- 认证：除公开端点（`/api/health`、`/api/auth/{status,setup,login}`）外全部要求登录；默认拒绝、白名单放行。
- 会话/Cookie：`HttpOnly` + `SameSite=Lax`（HTTPS 加 `Secure`），显式 `Max-Age`；登出/改密/停用失效。
- CSRF、登录限速、安全响应头（`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`）、移除 `CorsLayer::permissive()`：均为【必须】，已实现（v0.5.0）并有集成测试覆盖。
- 密码：新哈希 argon2id，存量 scrypt 仅保留校验并在登录成功后升级（已实现，2026-12-29）；比较常量时间；登录错误统一文案不泄露账号存在性。
- 资源授权：所有权限服务端强制；前端隐藏按钮不是安全边界；`GET /api/uploads/{id}` 校验当前用户可读账本引用/本人上传/管理员，否则 404（已实现 v0.5.0）。
- 文件：上传大小/类型校验、内容 SHA-256 去重、防路径穿越；私钥/含密钥文件 0600、目录 0700；子进程用参数数组不拼 shell。
- 浏览器侧：不在 localStorage 存会话/密钥；不放开 CORS。

## 5. 测试与质量门禁

- 【必须】提交前（与 CI 一致）：`cd web && npm run typecheck`、`cd web && npm run build`、`cargo test --release --locked --all-targets`；Rust 改动额外跑 `cargo clippy --release --all-targets -- -D warnings`、`cargo fmt --all -- --check`（已纳入 CI）。
- 【必须】改动页面自测：加载/空/错误/提交中/成功、宽屏/窄屏（含 390px）、浅/深主题、中/英文、无权限视图、刷新后状态。
- 【必须】测试不访问真实外网/云；使用临时 `DATA_DIR` 与本地 mock；API 对照脚本只指向隔离副本。
- 【应当】大组件（>600 行）拆分不趁手改；只随功能改动顺手拆，避免大范围搬家。

## 6. Git、版本与文档

- Git 分支/提交/版本唯一权威见 [CONTRIBUTING.md](../CONTRIBUTING.md)：`preview` 日常开发；`master` 只接收正式里程碑版本的**单条**发布提交（由 preview cherry-pick/squash 压成，scope 为正式 `vX.Y.Z`）；`master` 禁止 alpha/beta/rc 提交或标签，预发布只留在 `preview`。版本级别判定（不兼容 → MAJOR；向后兼容新功能 → MINOR；仅修复 → PATCH）见 `CONTRIBUTING.md` §0。当前 `master` 为 5 条正式里程碑提交（`v0.1.0` `23cb8af` → `v0.2.0` `b5e8d24` → `v0.3.0` `14ddc44` → `v0.4.0` → `v0.5.0` 发布提交，附注标签），`preview` 已同步 `v0.5.0` 并推送 `origin`；原开发历史保留在本地备份分支 `dev/pre-normalization-2026-12`（未推送）。
- 文档职责（同一事实只维护一份）：`README` 面向使用者的项目介绍与使用手册（不含计划 / 进度 / 内部实现细节）；`AGENTS` 编码入口；`CONTRIBUTING` Git 权威；`docs/PLAN` 路线图与契约；`docs/PROGRESS` 实时状态与证据；`docs/DEPLOY` 部署运维；`docs/STANDARDS` 本文件；`docs/PITFALLS` 长期坑；`docs/DESIGN` 前端工程与界面交互详述；`docs/API` 完整 REST 列表；`docs/ID_SPEC` / `docs/EBILLE_FORMAT` 领域规范；`docs/archive/` 只读快照。
- 【必须】完成里程碑：实现 → 验证（测试/实测证据）→ 更新 PROGRESS/README → 再进入下一里程碑；未验证事项如实标注「未验证」。
- 【必须】旧文档先 `git mv` 到 `docs/archive/<原名>-<YYYY-MM-DD>.md` 并在 `archive/README.md` 登记，不直接删除。

## 7. 项目特例与豁免

| 项 | 现状 / 决定 | 原因与范围 |
|---|---|---|
| 数据库驱动 | 保留 `rusqlite` + `Mutex<Connection>`，不迁 sqlx | 行为与旧 Node 版接近、重活已 `spawn_blocking`；v9 基线已文件化到 `migrations/0001_baseline_v9.sql`，自建编号迁移器（`MIGRATIONS` + `schema_migrations`）已建立，不引入 sqlx 迁移宏 |
| 响应包裹 | 账本等写操作保持 `{ledger}` 等资源包裹，不改裸对象 | 存量前端契约稳定优先 |
| 版本号同步 | `Cargo.toml` 与 `web/package.json`、`web/package-lock.json` 同号 | 根目录无 `package.json`，前端单工程在 `web/` |
| 会话实现 | DB 会话（可撤销）而非签名 Cookie | 多用户需要停用/改密即失效 |
| 错误码大小写 | 统一 UPPER_SNAKE（新接口沿用）；存量若有小写按兼容处理 | 与前端只读 `message` 的约定不冲突 |
| 密码哈希 | argon2id 新哈希；存量 scrypt 兼容校验并在成功登录后升级（2026-12-29 完成） | 兼容旧 Node 夹具与存量用户 |
| i18n | 新页面必须接 `t()`，不允许新增硬编码中文 | 已有 zh-CN / en 完整体系 |
| 主题 | 保留现有 8 组 + 自定义主题与深浅模式，不允许回退硬编码 | 本项目已是前端标杆 |

> 本文件内容调整需同步 [PLAN.md](./PLAN.md) / [PROGRESS.md](./PROGRESS.md) 中的里程碑状态；上游 evo-app 标准更新时由规划任务评估是否同步。
