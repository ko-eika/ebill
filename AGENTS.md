# AGENTS.md — EikaBill 编码 agent 约定

> 本文件是 EikaBill 仓库内编码 agent 的唯一入口，**自包含**：不依赖仓库外的任何规范文档即可完成开发。
> 通用做法见 [`docs/STANDARDS.md`](docs/STANDARDS.md)；踩坑见 [`docs/PITFALLS.md`](docs/PITFALLS.md)；实时进度见 [`docs/PROGRESS.md`](docs/PROGRESS.md)；Git 规则见 [`CONTRIBUTING.md`](CONTRIBUTING.md)。

## 先读什么（按任务选择）

| 要做什么 | 必读顺序 |
|---|---|
| 任何任务 | 本文件 → `docs/PROGRESS.md`（当前状态与已知问题） |
| 改功能 / 接口 / 数据模型 | `docs/PLAN.md` → `docs/API.md` → `docs/STANDARDS.md` → `docs/ID_SPEC.md` → `docs/EBILLE_FORMAT.md`（涉导入导出时） |
| 改界面 / 交互 / 主题细节 | `docs/DESIGN.md` → `docs/STANDARDS.md` |
| 改前端 / 主题 / i18n | `docs/STANDARDS.md` → 本文件「前端」规则 |
| 构建 / 部署 / 发版 | `docs/DEPLOY.md` → `CONTRIBUTING.md` |
| 遇到怪问题 | `docs/PITFALLS.md` |

## 一句话

EikaBill 是个人 / 小团队账单管理系统：Rust（axum + tokio + rusqlite bundled）+ SQLite + Vue 3 / TypeScript / Naive UI 前端，前端构建产物在编译期内嵌进单二进制，默认挂载在 `/ebill` 子路径（`BASE_PATH` 可配置，`/` 表示根路径），单容器、非 root 运行。

## 项目结构

**统一布局（2026-12-28 已与 FrpCert 对齐）**：

```
ebill/
├── Cargo.toml  Cargo.lock  build.rs   # 根 Rust crate（单二进制 eikabill-server）
├── src/                               # 后端源码（axum + tokio + rusqlite）
├── migrations/                        # 编号 SQL 迁移（0001_baseline_v9.sql 为当前 v9 基线）
├── tests/                             # Rust 集成 / 冒烟测试
├── web/                               # 前端（Vue 3 + TS + Vite + Naive UI），页面在 src/views/
│   ├── package.json  package-lock.json  index.html  vite.config.ts  tsconfig*.json
│   ├── src/{api,components,layouts,stores,views,i18n,router,utils,mock,...}
│   └── scripts/api-parity.mjs         # 108 项 API 一致性回归脚本
├── docs/                              # PLAN / PROGRESS / DEPLOY / STANDARDS / PITFALLS / ID_SPEC / EBILLE_FORMAT / archive
├── Dockerfile  deploy.sh  .env.example
├── image/Dockerfile                   # 轻量运行镜像（ubuntu:latest + 预编译二进制，evo 发布用；二进制不入库）
├── .github/workflows/ci.yml           # typecheck + build + cargo test
├── AGENTS.md / CONTRIBUTING.md / README.md / LICENSE
```

- 根目录**没有** `package.json` / npm workspaces：前端依赖、锁文件与 npm 脚本全部在 `web/`，后端只认根 `Cargo.toml`。

## 构建与测试

```bash
cd web && npm ci                   # 首次或依赖变更（在 web/ 内安装）
cd web && npm run typecheck        # 前端 vue-tsc
cd web && npm run build            # 前端构建 → web/dist（必须先于 cargo build）
cargo build --release --locked     # 根 crate，build.rs 内嵌 web/dist → target/release/eikabill-server
cargo test --release --locked      # Rust 单元 + API 冒烟（需先有 web/dist）
cd web && npm run test:parity      # 108 项 API 回归（需已构建、隔离数据副本）
cargo clippy --all-targets && cargo fmt --all -- --check
```

- 前端改动后必须 `cd web && npm run typecheck` 与 `cd web && npm run build`；后端改动后 `cargo test --release --locked`。
- 本地联调：先 `cd web && npm run build`（供后端内嵌），再终端 A `cargo run --release`（后端 8101，默认 `BASE_PATH=/ebill`，接口在 `/ebill/api`），终端 B `cd web && npm run dev`（Vite 5173，`/ebill/api` 代理到 8101，访问 `http://localhost:5173/ebill/`）。
- 回归脚本在 `web/` 下执行并需隔离数据：`cd web && TEST_DB=<隔离副本>/eika-bill.db BASE=http://127.0.0.1:8101 npm run test:parity`，不要指向真实 `data/`。

## 硬性规则

1. **前端：Naive UI 优先，禁用原生控件替代品**。写界面前先查 Naive 现成组件（列表 `NList`/`NDataTable`/`NTree`、布局 `NFlex`/`NGrid`/`NCard`、表单 `NForm`/`NInput`/`NSelect`/`NDatePicker`/`NDynamicInput`/`NUpload`、反馈 `NModal`/`NDrawer`/`NDialog`/`NMessage`、按钮统一 `NButton`）；确实没有才手写，自定义样式块用 `n-el`。图标交 `NIcon`（`src/components/icons.ts` 已包装）。组件按需自动引入（模板直接写 `n-xxx`；`h()` 渲染函数里需手动 import）。
2. **主题只改 `web/src/theme.ts` 与 `web/src/style.css` 默认变量**。组件只用语义变量（`--eb-primary*`、`--eb-primary-soft-text`、`--eb-primary-ring`、中性色 token），不硬编码颜色、不覆盖 Naive 内部类名；`:deep` 仅用于必要布局微调。
3. **i18n 全覆盖**：所有用户可见文案写进 `web/src/i18n` 的 zh-CN 与 en 词条，不写裸中文；未适配语言回退中文；持久化键 `eb-locale`。
4. **配置归属与密钥**：运行时配置只走环境变量 `PORT`、`DATA_DIR`、`COOKIE_SECURE`、`SNOWFLAKE_WORKER_ID`、`BASE_PATH`（默认 `/ebill`）；不在代码、日志、测试、文档中写入真实密钥或用户数据；测试只用假值、临时 `DATA_DIR`。数据库与 `uploads/` 绝不提交。
5. **认证与授权**：会话 cookie `HttpOnly` + `SameSite=Lax`，令牌只存 SHA-256 摘要；密码默认 `argon2id`（兼容旧 `scrypt` 哈希，成功登录后机会式升级）；所有账本数据接口必须服务端校验账本成员权限（所有者 / 管理 / 读写 / 只读；全局管理员仅管理用户，不自动访问账本数据，除非以成员身份加入）；附件需登录后访问；自我保护规则（不能停用/降级/删除自己，至少保留一名启用管理员，停用或改密使会话失效）。
6. **错误契约**：接口错误统一错误信封（`docs/STANDARDS.md`），字段级校验错误用约定字段名，前端按同一结构展示；不要自创状态码语义。
7. **数据库**：SQLite 开启 WAL 与外键；schema 版本记录在 `user_version`（当前 v9），基线 SQL 在 `migrations/0001_baseline_v9.sql`，由 `src/db.rs` 的编号迁移器（`MIGRATIONS` 列表 + `migrate()`）按序应用，已应用记录写入 `schema_migrations` 表（`version` / `name` / `checksum` / `applied_at`）。**已发布的迁移文件只增不改**：任何结构变更必须新增 `migrations/NNNN_*.sql`、在 `MIGRATIONS` 登记严格递增的 `version`、补测试（全新库 + 旧库升级 + 幂等），并同步更新 `docs/PLAN.md` 数据模型；主键统一雪花 ID（规则见 `docs/ID_SPEC.md`），金额以「分」为整数存储。
8. **`.ebill` 格式**：导出结构变更必须递增 `docs/EBILLE_FORMAT.md` 的 `formatVersion`，保持向后兼容或明确拒绝旧版本。
9. **不要写死数据库路径、端口与访问前缀**：数据库与端口从 `DATA_DIR` / `PORT` 读取；访问前缀从 `BASE_PATH` / `index.html` 的 `<base href>` 解析（前端 `basePath` + `/api`，后端路由、Cookie Path、附件 URL 都跟随 `BASE_PATH`），不要在代码里再写死 `/ebill`。
10. **测试与验证闭环**：声称完成前必须实际运行相关检查并给出真实结果；环境缺失导致无法验证时标注「未验证」。Rust 改动保持 `cargo clippy --all-targets` 0 告警、`cargo fmt --check` 通过。
11. **文档节奏**：实质改动后更新 `docs/PROGRESS.md`（当前状态、已完成、未验证项）；计划变化更新 `docs/PLAN.md`；新踩坑补 `docs/PITFALLS.md`。不把进度流水写进 README。
12. **Git 统一分支模型**（详见 `CONTRIBUTING.md`）：
    - 日常开发与预发布（`vX.Y.Z-alpha.N` / `-beta.N` 标签与提交）只在 `preview` 分支，允许细粒度提交，格式 `<type>(<scope>): <subject>`，type 必填，标题以动词开头（`feat` 写「新增 …」、`fix` 写「修复 …」，正文分条列新增功能 / 修复问题，详见 `CONTRIBUTING.md` §2）。
    - `master` 只在里程碑转正时接收**一条**发布提交：把 `preview` 相对上一正式标签的差异压成一条（`git cherry-pick --no-commit <上一正式标签>..preview` 或 `git merge --squash preview`），提交格式：MINOR / MAJOR 里程碑用 `feat(vX.Y.Z): 新增 <本版本主要新增能力>`，仅修复的 PATCH 里程碑用 `fix(vX.Y.Z): 修复 <本版本主要修复问题>`；打附注标签 `vX.Y.Z`。
    - **`master` 禁止出现 alpha / beta / rc 提交或标签**、禁止零碎提交、禁止 merge commit、禁止 WIP。
    - 转正后把 `master` 同步回 `preview`（保证 `git diff master preview` 为空）。不 push、不改写已发布历史、不改 remote，除非用户明确要求。
    - 版本级别（大 / 小 / 修订）判定见 `CONTRIBUTING.md` §0：不兼容 → MAJOR；向后兼容新功能 / 重点交付 → MINOR；仅修复 → PATCH。版本号同时同步 `web/package.json` 与 `web/package-lock.json`（`Cargo.toml` 的 `version` 保持同号）。
    - 当前 `master` 共 7 条正式里程碑提交（`v0.1.0` → `v0.2.0` → `v0.3.0` → `v0.4.0` → `v0.5.0` → `v0.5.1` → `v0.5.2`，均带附注标签），`preview` 已同步 `v0.5.2` 发布提交；原含 alpha / beta 与过程提交的早期历史及发布前开发过程提交保存在本地备份分支（`dev/pre-normalization-2026-12`、`backup/preview-before-v0.4.0`、`backup/preview-before-v0.5.2`，不推送）。

## 文件导览

| 路径 | 职责 |
|---|---|
| `web/src/api/` | axios 实例与认证 / 用户 / 账本 / 附件接口 |
| `web/src/views/` | 登录、账本列表、用户管理、账本详情 Tab |
| `web/src/components/` | 通用组件与业务弹窗（`ledger/`、`users/`） |
| `web/src/layouts/` | 桌面侧栏 + 移动端顶栏 / 抽屉 |
| `web/src/stores/` | Pinia：认证、外观（主题 / 语言）、账本 |
| `web/src/i18n/`、`theme.ts`、`style.css` | 国际化词条、设计令牌与 Naive 主题覆盖、全局变量 |
| `web/src/mock/` | 账本类型与分摊 / 权限 / 分类树计算辅助 |
| `web/scripts/api-parity.mjs` | 108 项 API 一致性回归脚本（`npm run test:parity`） |
| `build.rs` | 构建期内嵌 `web/dist` |
| `migrations/` | 编号 SQL 迁移（`0001_baseline_v9.sql` 为 v9 基线；后续追加 `0002_*.sql` 并在 `src/db.rs` 的 `MIGRATIONS` 登记） |
| `src/api/` | HTTP 层：`mod.rs` 路由装配（按 `BASE_PATH` 挂载 `/api` 与内嵌前端）与全局中间件、`static_assets.rs` 静态资源与 `<base href>` 注入；处理器按资源拆 `auth.rs` / `users.rs` / `ledgers.rs` / `attachments.rs` / `ebill.rs` / `ai.rs` |
| `src/auth/` | 认证领域：argon2id 密码哈希（兼容旧 scrypt 登录后升级）、会话、CSRF、登录限速 |
| `src/users/` | 用户领域：用户行映射与查询辅助 |
| `src/ledgers/` | 账本领域：`data.rs` 数据访问、`rules.rs` 账目/转账输入校验与字段组装 |
| `src/attachments/` | 附件领域：上传解码、附件/文件夹行查询与引用计数 |
| `src/ebill/` | `.ebill` 交换：`types.rs` 类型、`archive.rs` 归档解析、`export.rs` 导出、`plan.rs` 差异计划、`import.rs` 导入 |
| `src/ai/` | AI 领域：`client.rs` OpenAI 兼容客户端、`models.rs` 模型配置/共享/默认偏好、`context.rs` 对话上下文、`prompt.rs` 提示词、`tools.rs` 工具集、`chat.rs` 对话循环 |
| `src/{config,db,error,state,models,permissions,validation,util,snowflake,embedded}.rs` | 公共基础：启动配置、SQLite 与迁移、错误信封、应用状态、数据模型、权限、校验、工具、雪花 ID、内嵌资源 |
| `docs/` | 见「先读什么」；历史快照在 `docs/archive/` |

## 高频踩坑

- 改前端后必须重新 `cd web && npm run build`，否则二进制内嵌的是旧 `web/dist`。
- `web/src/components.d.ts` 由 unplugin 生成，不要手改。
- 表格 / 列表的 IME 组合输入中回车不得触发表单提交（项目已有处理，新表单沿用同一模式）。
- 附件上传与访问都走鉴权路径；新增加载逻辑别绕过 `api/` 封装直接裸 `fetch`。
- 旧库（< v9）Rust 版会拒绝启动：先用 v0.2.0 迁移一次。
- 更多见 `docs/PITFALLS.md`。

## 当前状态

不在此维护。看 `docs/PROGRESS.md`（当前版本、分支、测试结果、已知问题、下一步）。
