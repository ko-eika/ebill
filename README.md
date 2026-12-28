# EikaBill（个人账单）

[![CI](https://github.com/ko-eika/ebill/actions/workflows/ci.yml/badge.svg)](https://github.com/ko-eika/ebill/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

个人账单管理系统：Rust 单二进制后端（内嵌前端）+ SQLite + Vue 3 / TypeScript / Naive UI，默认挂在 `/ebill` 子路径（`BASE_PATH` 可配置，`/` 表示根路径）。当前版本 `v0.4.0`。

> **开发文档**：进度与已知问题 [`docs/PROGRESS.md`](docs/PROGRESS.md) · 路线图与契约 [`docs/PLAN.md`](docs/PLAN.md) · 开发标准 [`docs/STANDARDS.md`](docs/STANDARDS.md) · 部署运维 [`docs/DEPLOY.md`](docs/DEPLOY.md) · 踩坑记录 [`docs/PITFALLS.md`](docs/PITFALLS.md) · 提交规范 [`CONTRIBUTING.md`](CONTRIBUTING.md) · ID 规则 [`docs/ID_SPEC.md`](docs/ID_SPEC.md) · `.ebill` 格式 [`docs/EBILLE_FORMAT.md`](docs/EBILLE_FORMAT.md)。编码 agent 先读 [`AGENTS.md`](AGENTS.md)。

## 已实现

- 首次启动创建本地唯一账号（用户名 / 昵称 / 密码），之后仅允许登录
- **首个注册的账号自动成为管理员**（`admin`），后续账号默认为普通用户（`user`）
- 登录、退出、7 天会话保持、前端路由守卫（管理员页面需额外鉴权）
- 密码使用 `scrypt` 加盐哈希；会话令牌仅存 SHA-256 摘要
- 会话 Cookie 使用 `HttpOnly` + `SameSite=Lax`
- 用户管理模块（管理员）：账号列表、新建、编辑昵称/角色、停用/启用、重置密码、删除
  - 自我保护：不能停用自己的账号、不能降级自己的管理员角色、不能删除自己
  - 始终保留至少一名启用的管理员
  - 停用账号后其全部会话立即失效；重置密码同理
- 个人信息（自助）：点击用户面板顶部账号卡片打开「修改个人信息」弹窗，可修改自己的昵称与密码（修改密码需验证当前密码，其他设备会话随即失效，当前设备保持登录）
- **账本核心业务（前后端已联调）**：首页即「我的账本」；账本内分「账目 / 结算 / 分类」三个标签页（统计信息整合在账目页上方）；账目支持金额、多条付款明细（每条含金额 / 分类 / 付款人（可空 = 未付款）/ 付款日期，可把一条大账目按分类拆分统计；分类选择使用 `NTreeSelect` 树形选择）、多条承担明细（金额 / 比例 / 承担人双向联动）、多行备注与附件；结算支持结算统计、结算方案与一键结算（确认弹窗可调整每笔金额，支持部分结算）、转账记录（多行备注 / 附件）；分类支持多级（所有层级可选）、颜色 + 图标区分（内置 38 个常用分类图标，并可搜索选择全部 1519 个 `@vicons/tabler` 图标（懒加载、虚拟列表），可选无图标）；成员可未绑定（仅账本成员）或绑定系统用户；权限含所有权（可转让）/ 管理 / 读写 / 只读，系统管理员拥有全部权限；全部数据落库 SQLite、服务端校验权限，附件存服务器并需登录后访问（详见「账本业务」章节）
- 表单兼容中文输入法（IME 选词回车不会误提交）
- 响应式布局：桌面全高侧边栏（可收起 248↔64px，LOGO 图标本身即收起/展开触发器）+ 移动端顶栏抽屉
- 应用默认部署在 `/ebill` 子路径下（`BASE_PATH` 可配置为 `/` 或其它合法子路径；同一构建产物适配运行时 `<base href>` 注入）
- 外观设置（侧边栏底部用户面板内）：主题模式（系统默认 / 深色模式 / 浅色模式）、8 种预设主题配色 + 自定义主题配色（NColorPicker 取色）、界面语言切换，选择均持久化
- 国际化：简体中文 / 英文，默认跟随系统语言，未适配的语言回退中文

## 技术栈

| 层 | 选型 |
| --- | --- |
| 前端 | Vue 3 + TypeScript + Vite |
| UI | Naive UI |
| 路由 / 状态 | Vue Router + Pinia |
| 国际化 | vue-i18n（composition 模式） |
| 后端 | Rust（axum + tokio + rusqlite bundled + zip，仓库根 crate `src/`）；前端构建产物在编译期内嵌进二进制 |
| 数据库 | SQLite（v9 结构，WAL + 外键） |
| 校验 | Rust 手写校验 |
| 图表 | ECharts 6（按需引入 PieChart / LineChart / Grid / Tooltip / CanvasRenderer） |

## 前端工程化

**Naive UI 按需引入**（`web/vite.config.ts`）：通过 `unplugin-vue-components` + `NaiveUiResolver` 自动解析模板里的 `n-button` 等标签，只打包实际用到的组件，无需在每个文件里手动 import。注意：

- hooks（`useMessage` / `useDialog` / `useNotification`）与类型（`FormRules`、`FormInst`、`DropdownOption` 等）仍需手动 `import`
- `src/components.d.ts` 由插件生成，补齐 IDE 的类型提示，构建时自动更新，不要手改

**Naive UI 组件优先（见 `AGENTS.md`）**：写 / 改前端前先查 Naive UI 现成组件，能用组件就不手写原生控件；自定义样式块用 `n-el` 模拟原生元素。当前页面用到的组件：

- 列表 / 表格 / 树：`NList` + `NListItem`（账目、转账记录、结算方案、成员）、`NDataTable`（用户管理）、`NTable`（结算统计）、`NTree`（多级分类）
- 布局 / 展示：`NCard`、`NFlex`、`NSpace`、`NStatistic`（汇总 / 统计卡片）、`NProgress`（统计占比条）、`NTag`、`NAvatar`、`NGAvatarGroup`（`naive-ui/generic` 泛型组件，成员头像组：悬停 Tooltip 显示姓名、`+N` 下拉查看剩余成员）、`NIcon`（`icons.ts` 已统一包装）、`NText`、`NEmpty`、`NResult`
- 表单与上传：`NForm`、`NInput`、`NInputNumber`、`NSelect`、`NDatePicker`、`NDynamicInput`（承担人动态列表）、`NUpload` + `NUploadDragger`（附件上传，支持拖拽）、`NTreeSelect`
- 浮层 / 反馈：`NModal`、`NDrawer`、`NDropdown`、`NTooltip`、`NDialog`、`NMessage`、`NAlert`

**全局 Provider**（`App.vue`）：`NConfigProvider`（语言 `zhCN`/`enUS` 与暗色 `darkTheme` 均按 appStore 响应式切换 + 主题色覆盖）→ `NMessageProvider` → `NDialogProvider` → `NNotificationProvider`，业务代码直接调用 `useMessage()` 等即可。

**集中主题与配色**：

- `src/theme.ts` 是唯一事实来源：
  - `THEME_COLORS`：8 种预设主题色（blue 为默认），浅色主色保证在白底 / 浅底上可读，`hover` / `pressed` 向黑色混合加深
  - `paletteFor()`：除预设 key 外还支持自定义十六进制颜色，按主色动态推导 `hover` / `pressed` / `deep` / `soft` 及对比文字色；侧边栏用户面板「主题配色 → 自定义」通过 `NColorPicker` 取色并持久化
  - `NEUTRALS`：浅 / 深两套中性色（背景、表面、浮层、输入框、边框、文字层级、阴影、书架搁板等）
  - `resolveTheme()`：深色模式自动把主色向白色混合提亮（主按钮文字改用深色 `contrast`），`soft` 改为「深色表面 + 主色」混合底，`softText` 单独使用高对比的文字色
  - `themeOverridesFor()`：向 `NConfigProvider` 注入完整的 `common` 覆盖（主色、`cardColor` / `modalColor` / `popoverColor` / `tableColor` / `inputColor` / 文字 / 边框 / 悬停色 / 滚动条等）与 `Menu` 选中态，使 Naive 组件与自写 CSS 共用同一套表面与文字 token，深浅模式下不再混用 Naive 默认灰
  - `cssVarsFor()`：把当前主题色 + 深浅模式对应的语义变量全部写入 `<html>`：`--eb-primary*`、`--eb-primary-soft-text`（浅底上的文字色，不再直接用主色）、`--eb-primary-ring`、`--eb-error`、`--eb-shadow` 及全部中性色
- `src/style.css` 的 `:root` 与 `:root[data-theme='dark']` 保留与 `theme.ts` 一致的默认值（blue 主题），供首屏 JS 执行前使用
- 组件只用语义变量：浅底元素用 `background: var(--eb-primary-soft); color: var(--eb-primary-soft-text)`，焦点环用 `var(--eb-primary-ring)`，普通卡片悬停、边框、阴影走中性 token，不滥用主题色
- 颜色统一通过 `themeOverrides` / CSS 变量适配（不覆盖 Naive 内部类名，局部 `:deep` 仅用于必要的布局微调），避免样式冲突
- `web/index.html` 的内联脚本：首屏渲染前从 localStorage 读出深浅模式并写入 `data-theme`，避免跟随系统暗色时的白屏闪烁
- 改主题只动 `theme.ts` 与 `style.css` 默认变量，不要在组件里硬编码颜色

**品牌标志**：`web/public/logo.svg`（圆角方块 + 品牌渐变 + 几何 E 字标，同时作为 favicon）。应用内 brand-mark（侧边栏 / 抽屉 / 登录页）内联同一字标路径，背景用 `--eb-brand-gradient`，随所选主题色变化。

## 目录结构

```
EikaBill/
├── Cargo.toml / Cargo.lock / build.rs   # 根 Rust crate（单二进制 eikabill-server）
├── src/                                # Rust 后端（axum + tokio + rusqlite + zip）
│   ├── app.rs                          # 路由装配：/api 接口与 /ebill 前端
│   ├── auth.rs / users.rs              # 认证、会话、用户管理
│   ├── ledgers_*.rs                    # 账本、成员、分类、账目、结算数据与路由
│   ├── attachments.rs                  # 附件上传、存储与附件库
│   ├── ebill*.rs                       # .ebill 导出、导入与差异计划
│   ├── db.rs                           # SQLite 连接与 v9 基线初始化
│   ├── embedded.rs                     # 内嵌前端资源与缓存头
│   ├── snowflake.rs                    # 雪花主键生成
│   └── ...                             # 错误、模型、权限、校验、状态与工具
├── migrations/0001_baseline_v9.sql     # SQLite v9 基线结构
├── tests/                              # Rust 单元测试与 API 冒烟测试
├── web/                                # 前端（Vue 3 + TypeScript + Vite + Naive UI）
│   ├── index.html / vite.config.ts / tsconfig*.json / package.json / package-lock.json
│   ├── public/logo.svg                 # 品牌标志 / favicon
│   ├── scripts/api-parity.mjs          # 106 项 API 回归脚本（需隔离数据副本）
│   └── src/
│       ├── api/                        # axios 与认证 / 用户 / 账本 / 附件接口
│       ├── components/                 # 通用组件与业务弹窗（ledger / users）
│       ├── layouts/                    # 应用外壳：桌面侧栏 + 移动端顶栏/抽屉
│       ├── views/                      # 登录、账本列表、用户管理、账本详情 Tab
│       ├── mock/                       # 账本类型与分摊 / 权限 / 分类树计算辅助
│       ├── utils/                      # 金额 / 字节 / 日期等格式化工具
│       ├── i18n/                       # vue-i18n 实例与 zh-CN / en 词条
│       ├── router/                     # 路由与登录 / 管理员守卫
│       ├── stores/                     # Pinia：认证、外观、账本 store
│       ├── theme.ts / style.css        # 设计令牌与全局样式
│       └── main.ts
├── docs/                               # PLAN / PROGRESS / DEPLOY / STANDARDS / PITFALLS / ID_SPEC / EBILLE_FORMAT；历史快照在 docs/archive/
├── Dockerfile                          # 标准多阶段构建（前端 → Rust → Debian runtime，备选）
├── image/Dockerfile                    # 轻量运行镜像（ubuntu:latest + 预编译二进制；evo 发布用）
├── deploy.sh / .env.example            # Docker 启动脚本与环境变量样例（docker run --env-file）
├── .cargo/config.toml                  # Cargo 镜像配置
├── .github/workflows/ci.yml            # GitHub Actions CI（类型检查、测试、构建）
├── CONTRIBUTING.md / AGENTS.md / README.md
└── LICENSE                             # MIT
```

根目录没有 `package.json` / npm workspaces：前端依赖、锁文件与 npm 脚本都在 `web/`，后端只认根 `Cargo.toml`。

## 开发

首次准备（安装前端依赖并构建一次 `web/dist` 供后端内嵌）：

```bash
cd web && npm ci
cd web && npm run build
```

本地联调（两个终端）：

```bash
# 终端 A：后端 3000（在仓库根）
cargo run --release

# 终端 B：前端 Vite 5173（在 web/）
cd web && npm run dev
```

- 前端：http://localhost:5173/ebill/（直接访问 5173 根路径、或不带尾斜杠的 `/ebill` 都会自动 302 跳转）
- 后端：http://localhost:3000
- 首次打开会进入「创建账号」，创建后自动登录
- 前端改动由 Vite 热更新；后端内嵌的页面需 `cd web && npm run build` 后重新 `cargo build` / `cargo run`

## 构建 / 生产

```bash
cd web && npm ci                 # 首次或依赖变更
cd web && npm run typecheck      # 前端类型检查（vue-tsc）
cd web && npm run build          # 构建前端 → web/dist
cargo build --release --locked   # 根 crate，build.rs 内嵌 web/dist
cargo test --release --locked    # Rust 单元 + API 冒烟
./target/release/eikabill-server # 启动（可配 DATA_DIR / PORT）
```

`cd web && npm run build` 先产出 `web/dist`，随后 `cargo build` 通过根 `build.rs` 把 `web/dist` 编译进 Rust 二进制，产出的 `target/release/eikabill-server` 是单文件可执行程序，运行时同时提供前端页面与 API。应用固定在 **`/ebill`** 子路径下：

- 前端入口 http://localhost:3000/ebill/（默认 `BASE_PATH=/ebill`）
- 访问 `/` 自动 302 跳到 `/ebill/`
- SPA 兜底：`/ebill/` 下的任意前端路由（如 `/ebill/users`）都返回注入 `<base href="/ebill/">` 的 `index.html`
- API 位于 `/ebill/api/*`（与前端同前缀）；根路径只保留 `GET /api/health` 供容器健康检查
- 反向代理只需转发 `/ebill/` 前缀且保留前缀（`proxy_pass http://127.0.0.1:3000;` 结尾不要加 `/`）；设 `BASE_PATH=/` 可挂到根路径


### 后端服务（Rust 单二进制）

仓库根是 EikaBill 的唯一后端 crate（axum + tokio + rusqlite + zip），前端 `web/dist` 在编译期通过根 `build.rs` 内嵌进二进制，运行时只需分发单个可执行文件与外部数据目录（当前状态与资源实测见 [`docs/PROGRESS.md`](docs/PROGRESS.md)，重构历史见 [`docs/archive/RUST_REFACTOR_PLAN-2026-12-28.md`](docs/archive/RUST_REFACTOR_PLAN-2026-12-28.md)）：

```bash
cd web && npm run build          # 先构建前端 web/dist
cargo build --release --locked   # 内嵌前端，产物 target/release/eikabill-server（单文件）
cargo test --release --locked    # 单元 + API 冒烟测试
./target/release/eikabill-server # 运行（或 DATA_DIR=./data PORT=3000 ./target/release/eikabill-server）
```

- 环境变量：`PORT`（默认 3000）、`DATA_DIR`（默认 `data`）、`COOKIE_SECURE`、`SNOWFLAKE_WORKER_ID`、`BASE_PATH`（默认 `/ebill`；`/` 表示根路径，不能以 `/api` 开头）。
- 现有 v9 数据库与 `uploads/` 可直接打开，已有账号密码（scrypt）可直接登录；低于 v9 的旧库请使用历史版本 v0.2.0（`git tag v0.2.0`）启动迁移一次，Rust 版会提示升级。
- 前端无需单独部署；`/ebill/`、SPA 回退、`/ebill/assets/*` 静态资源全部由内嵌资源提供，`/` 与 `/ebill` 自动跳转 `/ebill/`。
- 接口回归脚本：`cd web && TEST_DB=<隔离副本>/eika-bill.db BASE=http://127.0.0.1:3000 npm run test:parity`（106 项断言）。
- 实测资源（同一份真实数据副本）：空闲 RSS 约 **6 MB**；48MB `.ebill` 导出约 **1.1s / 峰值 17 MB**；50MB 导入差异计划约 **0.34s / 峰值 27 MB**；旧 Node 版本对比峰值分别约 329 MB / 352 MB。
- 发布二进制约 **6.6 MB**（已内嵌约 3 MB 前端构建产物），运行时仅需该文件与外部 `DATA_DIR` 数据目录；旧 Node.js 后端已在重构稳定验收后从仓库移除（可通过 git 历史查看）。

## 部署

发布方式与 FrpCert 一致（统一规范见 `docs/DEPLOY.md`）：

- **evo / 生产（当前方式）**：本机交叉编译 `x86_64-unknown-linux-musl` 静态二进制（约 6.6 MB，`cargo build --release --locked --target x86_64-unknown-linux-musl --bin eikabill-server`）→ 上传到部署目录 `image/eikabill-server` → `image/Dockerfile` 轻量镜像（`FROM ubuntu:latest`，COPY 二进制，安装 `ca-certificates`/`curl`，非 root，HEALTHCHECK `/api/health`）→ 执行 `./deploy.sh`（`docker build ./image` + `docker run --env-file`，不使用 docker compose）。**部署目录不放源码**，详见 [`docs/DEPLOY.md`](docs/DEPLOY.md) §2–§3。
- **标准 Dockerfile（备选 / 有 Docker 的 Linux 主机）**：仓库根 `Dockerfile` 三阶段构建（Node 24 构建 `web/` → Rust 编译内嵌前端 → Debian slim 运行），`cp .env.example .env && ./deploy.sh`（仓库根存在 `Dockerfile` 时以根为上下文）。

```bash
# 仓库根：标准 Dockerfile 构建并启动（有 Docker 的 Linux 主机）
cp .env.example .env
./deploy.sh          # HOST_PORT 可覆盖宿主机映射端口（默认 3000）
```

- 访问前端：http://localhost:3000/ebill/（`/` 与 `/ebill` 自动跳转到 `/ebill/`）
- 健康检查：`GET http://localhost:3000/api/health`
- 容器内环境变量：`PORT=3000`、`DATA_DIR=/data`、`COOKIE_SECURE=false`（HTTPS 反向代理下设为 `true`）、`SNOWFLAKE_WORKER_ID`、`BASE_PATH`（默认 `/ebill`）
- 数据卷 `/data` 保存 `eika-bill.db`（含 WAL）与 `uploads/`，升级时保留该卷即可；容器默认非 root 用户 `eikabill`（uid 10001），绑定挂载宿主机目录时确保目录可写（`--user "$(id -u):$(id -g)"` 或 `chown -R 10001:10001`）

## 提交与版本规范

人工与 AI 提交统一遵守 **[`CONTRIBUTING.md`](CONTRIBUTING.md)**（唯一权威规范）：

- **分支**：`preview` 为日常开发与预发布分支（细粒度提交，`-alpha.N` / `-beta.N` 只打在这里）；`master` 只在里程碑转正时接收**一条**发布提交（把 preview 相对上一正式版的差异压成一条），正式标签 `vX.Y.Z` 只从该提交打。
- **`master` 禁止出现 alpha / beta / rc 的提交或标签**、禁止零碎提交与 merge 提交。
- **格式**：`<type>(<scope>): <subject>`；`master` 的 scope 必须是正式版本号（如 `feat(v0.4.0): ...`），`preview` 至少带 type。
- **版本**：`vMAJOR.MINOR.PATCH`，同步 `Cargo.toml`、`web/package.json`、`web/package-lock.json`；里程碑历史见 `CONTRIBUTING.md` §5。
- **持续集成**：GitHub Actions（`.github/workflows/ci.yml`）运行 `cd web && npm ci && npm run typecheck && npm run build` 与 `cargo test --release --locked --all-targets`。

## 账本导入导出（.ebill）

> 接口基址：默认 `BASE_PATH=/ebill`，以下（含认证 / 用户 / 账本接口）表中的 `/api/...` 均相对 API 基址 `/ebill/api`（完整路径如 `/ebill/api/ledgers`）；`BASE_PATH=/` 时为 `/api/...`。根路径始终保留 `GET /api/health`。

`.ebill` 是标准 ZIP 归档（含 `manifest.json`、`ledger.json`、`files/<sha256>` 附件），包含账本全部业务数据与附件原文件，可供桌面版 / 第三方工具直接读写，详见 [`docs/EBILLE_FORMAT.md`](docs/EBILLE_FORMAT.md)。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/ledgers/:id/export` | 导出账本为 `.ebill`（需登录且有账本读权限） |
| POST | `/api/ledgers/import/plan?mode=new\|replace\|merge&targetLedgerId=...&bindMemberId=...` | 计算覆盖前/后差异与逐条建议决策（不写库） |
| POST | `/api/ledgers/import?mode=new\|replace\|merge&targetLedgerId=...&bindMemberId=...` | 导入 `.ebill`（`application/octet-stream`，100MB 上限），`bindMemberId` 为导入文件中代表当前用户的成员 ID，可选 `X-Ebill-Decisions` 头提交逐条决策 |

- 导入向导提供三步：选择文件 → 模式/目标 → **差异预览与逐条决策**（覆盖前/后统计、账目/结算/成员/分类/附件分栏对比、冲突高亮、逐条选「保留现有 / 采用导入 / 删除」），决策契约见 `docs/EBILLE_FORMAT.md`。

- 导入模式：`new` 新建账本（当前导入人成为所有者）；`replace` 覆盖 / `merge` 合并，均只允许对**所有权属于当前用户**的账本执行。
- 成员与系统账号的绑定属于本系统本地关系，不随文件自动迁移；其余导入成员默认不绑定账号。
- 主键算法：`docs/ID_SPEC.md`（41 位时间戳 + 10 位机器号 + 12 位序列号，十进制字符串）。

## 认证接口

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/health` | 健康检查 |
| GET | `/api/auth/status` | 是否已创建账号 |
| POST | `/api/auth/setup` | 首次创建账号（已有账号返回 409） |
| POST | `/api/auth/login` | 登录并写入会话 Cookie |
| POST | `/api/auth/logout` | 退出并删除会话 |
| GET | `/api/auth/me` | 当前登录用户（未登录返回 401） |
| PATCH | `/api/auth/me` | 修改自己的昵称（`displayName`） |
| POST | `/api/auth/change-password` | 修改自己的密码（`currentPassword` / `newPassword`；其他会话失效并换发当前会话） |

## 用户管理接口（需登录 + 管理员角色）

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/users` | 用户列表 |
| GET | `/api/users/directory` | 用户目录（任意登录用户可访问，供绑定账本成员 / 转让所有权选择用户） |
| POST | `/api/users` | 新建用户（`username` / `displayName?` / `password` / `role?`，默认普通用户） |
| PATCH | `/api/users/:id` | 更新昵称、角色或启用状态 |
| POST | `/api/users/:id/reset-password` | 重置密码，并使该用户全部会话失效 |
| DELETE | `/api/users/:id` | 删除用户及其会话 |

角色与保护规则：

- `role`：`admin`（管理员）/ `user`（普通用户）；首个注册的账号自动为 `admin`
- 普通用户访问 `/api/users` 返回 403 `FORBIDDEN`
- 不能停用自己、不能取消自己的管理员角色、不能删除自己（400）
- 删除/降级最后一名启用的管理员会被拒绝（400 `LAST_ADMIN`）
- 停用账号的会话立即失效，再次登录返回 403 `ACCOUNT_DISABLED`

错误统一格式：

```json
{ "error": { "code": "UNAUTHENTICATED", "message": "请先登录" } }
```

## 账本接口（需登录）

账本数据全部经后端 API 读写；所有修改接口成功后返回 `{ ledger }`（完整账本 JSON，含成员 / 分类 / 账目 / 转账），前端 store 直接替换缓存。金额以「元」传输、服务端按「分」整数存储。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/ledgers` | 当前用户可访问的账本列表（绑定成员的账本；系统管理员为全部账本） |
| POST | `/api/ledgers` | 新建账本（`name` / `description?` / `color?` / `defaultCategories?`），创建者自动成为所有者并生成默认分类（餐饮 / 交通 / 购物 / 其他，可由前端按界面语言传入） |
| PATCH | `/api/ledgers/:id` | 编辑账本名称 / 说明 / 标识色（需读写及以上权限） |
| DELETE | `/api/ledgers/:id` | 删除账本及其全部数据（所有者或系统管理员） |
| POST | `/api/ledgers/:id/members` | 添加成员（`name?` / `userId?` / `permission?`），可以仅名称或绑定系统用户；重复绑定返回 409 |
| PATCH | `/api/ledgers/:id/members/:memberId` | 编辑成员（改名 / 绑定或解绑用户 / 调整权限；所有者仅允许改名） |
| DELETE | `/api/ledgers/:id/members/:memberId` | 移除成员（非所有者）；同时移除其转账记录、从承担明细中剔除并重新分摊（无承担人时回退为所有者）、其付款明细置为未付款（付款人清空） |
| POST | `/api/ledgers/:id/transfer-ownership` | 转让所有权（`userId`）；目标用户已是成员则直接成为所有者，否则自动加入账本；原所有者降为普通成员（管理权限） |
| POST | `/api/ledgers/:id/categories` | 新建分类（`name` / `color` / `parentId?`）；同级同名、父级不存在会返回 400 |
| PATCH | `/api/ledgers/:id/categories/:categoryId` | 编辑分类（改名 / 颜色 / 移动父级）；禁止移到自身或后代下（防止成环） |
| DELETE | `/api/ledgers/:id/categories/:categoryId` | 删除分类；存在子分类或付款明细引用该分类时拒绝 |
| POST | `/api/ledgers/:id/bills` | 新增账目（`title` / `amount` / `date` / `paymentDetails` / `bearerDetails` / `note?` / `attachments?`）；`paymentDetails` 为付款明细数组 `[{ categoryId, memberId\|null, amount, paidAt\|null }]`（`memberId = null` 表示未付款明细），`bearerDetails` 为承担明细数组 `[{ memberId, amount }]`；两组金额合计均需等于账目金额 |
| PATCH | `/api/ledgers/:id/bills/:billId` | 编辑账目 |
| DELETE | `/api/ledgers/:id/bills/:billId` | 删除账目 |
| POST | `/api/ledgers/:id/settlements` | 新增转账记录（`fromMemberId` / `toMemberId` / `amount` / `date` / `note?` / `attachments?`）；转账人与收款人不能相同 |
| PATCH | `/api/ledgers/:id/settlements/:settlementId` | 编辑转账记录 |
| DELETE | `/api/ledgers/:id/settlements/:settlementId` | 删除转账记录 |
| POST | `/api/uploads` | 上传附件（JSON：`{ name, type, data }`，`data` 为 base64 或 dataURL，单文件 ≤ 10MB）→ `{ attachment }` |
| GET | `/api/uploads/:id` | 读取附件文件（需登录；账目 / 转账的附件以该 URL 展示） |
| GET | `/api/ledgers/:id/attachments` | 账本附件库：`{ folders, attachments }`（含文件夹、大小、引用次数等） |
| POST | `/api/ledgers/:id/attachments` | 向账本上传附件（base64 JSON，可带 `folderId`）；同账本按内容 `sha256` 去重，重复时返回已有附件（`duplicate: true`） |
| PATCH | `/api/ledgers/:id/attachments/:attachmentId` | 重命名附件 / 移动到文件夹（`name?` / `folderId?`） |
| DELETE | `/api/ledgers/:id/attachments/:attachmentId` | 删除附件：同时从引用它的账目 / 转账记录中移除，并在无其他引用时清理磁盘文件 |
| POST | `/api/ledgers/:id/attachment-folders` | 新建附件文件夹 |
| PATCH | `/api/ledgers/:id/attachment-folders/:folderId` | 重命名附件文件夹 |
| DELETE | `/api/ledgers/:id/attachment-folders/:folderId` | 删除附件文件夹（文件夹内附件移回根目录） |

**服务端权限规则**（与前端 `permissionsFor` 一致）：

- 系统管理员（`users.role = 'admin'`）：全部权限，可访问全部账本
- 所有者（成员 `role = 'owner'`）：全部权限，可管理成员 / 转让所有权 / 删除账本
- 成员权限 `read`：仅查看；`write`：可管理账目与转账记录；`admin`：额外可管理分类
- 成员管理与所有权转让仅所有者或系统管理员；编辑账本信息需读写及以上
- 非成员访问账本返回 404 `LEDGER_NOT_FOUND`（不暴露账本是否存在）；权限不足返回 403 `FORBIDDEN`
- 付款明细与承担明细均以「分」校验：各自金额合计必须精确等于账目金额；已选付款人的付款明细必须填写付款日期，承担人不可重复；旧版 `payers` / `bearerIds` / `bearerWeights` 数据在迁移 v8 时按原权重分摊为明细金额

## 响应式布局

- 应用外壳使用 CSS Grid：`auto minmax(0, 1fr)` 两列，无全局顶栏，各页面自带标题
- 桌面（> 768px）：全高可收起侧边栏（248px ↔ 64px，宽度 0.25s 过渡，状态持久化）+ 可滚动主内容
  - 导航为 Naive UI `NMenu`：账本（首页）与用户管理（管理员可见）；收起时自动只剩 48px 图标列
  - LOGO 图标本身即收起 / 展开触发器（带 tooltip）：悬浮时 E 字标淡出、按当前状态淡入箭头（展开态 = 左箭头「收起」，收起态 = 右箭头「展开」），离开恢复 LOGO
  - 侧边栏底部唯一入口是用户（头像 + 昵称）：点击弹出面板，宽度与侧栏内容区齐平（224px）；顶部账号卡片（头像 + 昵称 + 角色，点击打开「修改个人信息」弹窗），中间「界面语言 / 主题模式 / 主题配色」为二级菜单（悬浮行向右展开子菜单，选中项行尾打勾），底部退出登录；收起时变头像按钮，面板从侧栏右侧弹出
- 移动端（≤ 768px）：顶栏显示页面标题 + 汉堡按钮，打开 `NDrawer` 抽屉（288px，含品牌头 + 同一套侧边栏）
- 账本卡片 / 账目列表 / 统计面板使用 `auto-fit + minmax` 自适应列数；登录页使用 Grid 居中、Flex 纵向排列
- 高度使用 `100dvh`，适配移动端浏览器地址栏

## 账本业务

账本核心业务前后端已打通：`web/src/stores/ledgers.ts` 通过 `web/src/api/ledgers.ts` 调用后端 API，列表首次进入时加载、写操作后以后端返回的完整账本替换本地缓存；`web/src/mock/ledgers.ts` 仅保留类型定义与分摊 / 权限 / 分类树等纯前端计算辅助。页面结构与交互如下：

**页面结构**

- 首页 `/` =「我的账本」：内容宽度撑满主区域，**书架式布局**——每行是一块木质搁板（浅 / 深主题各有一套配色，行尾留白），账本以立着的「书」呈现（书脊 + 标识色封面，封面含名称、说明、支出合计、成员头像 / 人数 / 账目数与更新时间；自己的账本不显示身份标签，共享给自己的账本左上角有「共享」角标）；列表末尾始终保留一个虚线「新建账本」空书位，支持新建 / 编辑 / 删除账本（删除仅所有者或系统管理员）
- 账本详情 `/ledgers/:id`（内容撑满主区域），页头含返回、账本信息、**我的权限标签**（所有者不显示；系统管理员显示「系统管理员」；其他绑定成员显示只读 / 读写 / 管理）与**成员按钮**（头像 + 成员数，点击打开成员管理抽屉）；四个标签页（路由同步）：
  - **账目** `/ledgers/:id`：宽屏桌面端（≥1366px）页面不整体滚动——顶部统计面板与筛选栏固定，仅下方时间线卡片内部滚动；窄桌面 / 移动端恢复整页自然滚动，统计面板高度自适应、图表单列排布。顶部统计面板（`LedgerStatsPanel`）：
    - 概览指标 6 张卡片：总支出（共 n 笔）、本月支出（本月 n 笔）、已付款（n 笔 · 付款率 %，带 `NProgress` 进度条）、待付款（n 笔未付款，有待付款时金额用警告色）、人均支出（n 位成员）、最高单笔（账目名称）
    - 图表区三张固定高度 300px 的 **ECharts** 卡片并排：**顶级分类支出**（环形饼图按顶级分类聚合子分类支出，外侧引导线标签显示分类名 + 占比，中心显示总支出）、**全分类统计**（Treemap 矩形树图，按账目实际所属分类（含子分类）展示金额占比，悬浮 Tooltip 显示金额 / 占比 / 笔数）、**按月趋势**（折线图带数据点、面积填充、网格线与 Tooltip）
    - 图表颜色 / 提示框样式读取当前主题 CSS 变量并随主题色与深浅模式重绘；桌面端宽屏（≥1366px）固定统计区并仅滚动时间线，移动端图表卡片自适应高度、单列排布、搜索（名称或备注）、分类（多级，带缩进）/ 付款人（含「未付款」）筛选、账目时间线（`NTimeline`）：按日期倒序分组，**始终保留今天节点**（无账目时也显示），节点头部为日期 + 星期（简体中文格式如「2026年12月18日 星期五」）与合并统计 Tag（`NTag`：`2 笔 · 合计 ¥100.00`，靠左排列），节点按当日付款状态区分（`NTimelineItem` 的 `type` 与统计 Tag 同步）：**全部未付款 = 默认（灰）**、**部分未付款 = 警告（橙）**、**全部已付款 = 成功（绿）**；同一天的账目卡片水平并排、自适应换行（卡片含名称、金额、多分类标签 / 未付款或部分未付款标签、付款明细摘要、记录人、多行备注、附件缩略图 / 文件徽标、承担人头像与人均金额、编辑 / 删除）；新增账目入口改为今天节点内的虚线「记账」占位卡片（不再放在顶部汇总条），新增 / 编辑 / 删除账目（受权限控制）
  - **结算** `/ledgers/:id/settlements`：桌面端同样固定上方内容，仅转账记录时间线内部滚动（移动端整页滚动）；**结算统计**与**结算方案**在宽屏下左右各占一半并排展示（≤1100px 自动堆叠）：结算统计表（已付款 / 应承担 / 转账净额 / 当前差额，差额 = 已付款 − 应承担 ± 转账净额，多付 / 少付 / 已结清着色）；结算方案（按当前差额算出成员之间还需转账的金额）及**一键结算**（弹出二次确认弹窗，可逐笔调整转账金额（默认取方案建议值、上限为建议金额），并可填写备注（默认「一键结算」，支持多行，可清空）；确认后按调整后金额自动生成转账记录；全部结清后显示「已结清，无需转账」）；**转账记录**改为 `NTimeline` 时间线：按日期倒序分组，始终保留今天节点与虚线「结算」占位卡片（不再放在卡片右上角），节点头部为日期 + 星期与合并统计 Tag（`n 笔 · 合计 ¥…`），有记录的日期显示成功状态、空节点为默认状态；同一天转账卡片水平并排、自适应换行（转账人 → 收款人、金额、多行备注、附件、编辑 / 删除）
    - 结算全部以「分」整数运算：按付款明细区分已付款 / 未付款，已付款明细金额按承担明细金额权重分摊到各承担人（最大余数法保证合计精确），差额总和恒为 0；**未付款明细**（付款人空）尚未产生实际支付，不计入结算方案（补充付款人后自动计入）；结算统计同时展示各成员含未付款的总应承担、已付款、未付款分摊与当前差额
  - **附件** `/ledgers/:id/attachments`：见上方附件管理说明
  - **分类** `/ledgers/:id/categories`：每个顶级分类一张独立 `NCard` 卡片（顶级分类本身不用折叠），网格水平排列、自动换行（`repeat(auto-fill, minmax(340px, 1fr))`）；卡片固定高度 300px，头部显示顶级分类图标徽标（`CategoryMark`，颜色 + 图标）+ 名称 + 笔数/金额与编辑 / 删除；卡片内从**二级分类开始使用 `NCollapse` 折叠面板**（二级分类为 `NCollapseItem`，头部含图标徽标、名称、笔数/金额与「添加子分类 / 编辑 / 删除」，展开后按层级缩进展示三级及更深子分类行），子分类超出时卡片内部 `NScrollbar` 滚动；footer 固定虚线「添加」占位按钮（原「添加子分类」文案缩短为「添加」；无管理权限时显示只读提示 / 暂无子分类）；顶级分类卡片网格末尾始终保留虚线「新建分类」占位卡片（标题区不再放新建按钮）。分类表单支持选择颜色与图标（图标区分为「常用图标」与「全部图标」两个标签页：常用含无图标置顶 + 38 个高频图标；全部页懒加载全部 `@vicons/tabler` 图标，支持按中文/英文名称搜索并用虚拟列表渲染；选中后在表单顶部实时预览当前图标与颜色）；图标同步显示在记账分类下拉、分类标签、统计按分类面板中；编辑可改父级（树选择避免成环），删除时存在账目或子分类不可删
- 成员管理抽屉（页头「成员」按钮打开）：成员列表（权限标签与普通权限一致：**所有** / 管理 / 读写 / 只读，不单独显示「所有者」字样；绑定用户名 / 未绑定、加入时间）；所有者或系统管理员可在成员列表末尾的虚线「添加成员」占位卡片添加成员（可不绑定用户仅作账本成员，也可绑定系统用户并设置权限；抽屉标题区不再放添加按钮）、编辑成员（改名 / 绑定或更换用户 / 调整权限；所有者与普通成员共用同一编辑弹窗，所有者权限固定显示为「所有」）、移除成员、**转让**（转让所有权）
- **附件** `/ledgers/:id/attachments`：文件管理式附件库——顶部工具栏含位置面包屑 / 搜索 / 新建文件夹 / 上传附件；支持直接拖拽多个文件或文件夹到页面任意位置上传（覆盖层提示松开，拖入的文件夹自动创建 / 复用同名附件文件夹并将其中文件归入）；根目录在同一网格中展示文件夹卡片与未分类文件，**文件夹与附件卡片尺寸完全一致**（固定高度、文件管理式大图标 / 缩略图 + 底部名称与信息），点击文件夹进入；支持把附件卡片直接拖到文件夹卡片上移入文件夹（带拖拽 / 目标高亮反馈）；卡片菜单支持预览 / 重命名 / 移动到文件夹 / 删除；只读权限仅可浏览和下载。账目 / 结算弹窗的附件区可选择账本已有附件绑定，或直接上传新附件（同账本内容去重，复用已有文件不重复落盘）；图片附件使用 Naive UI `NImage` 预览，PDF 用内嵌查看，文本直接读取预览，其他类型提供统一的深色预览面板（新窗口打开 / 下载）
- 不存在的账本 / 无权访问显示 404 结果页并可返回首页

**账目字段**

| 字段 | 说明 |
| --- | --- |
| 金额 | 必填，大于 0，两位小数 |
| 名称 | 必填，账目名称 |
| 日期 | 默认今天 |
| 付款明细 | 独立 **NCard**（`NDynamicInput`）：每行依次为「金额 → 分类（`NTreeSelect` 树形分类选择）→ 付款人（可空）→ 付款日期」，**同一成员可重复添加**，每行独立分类与付款日期；付款人为空表示先记录未付款（日期禁用，账目显示未付款 / 部分未付款）；金额直接录入，无比例换算，金额合计需精确等于账目金额；卡片头部扩展区提供「均分」（按分均分总额）；支持一条账目拆成多条付款明细按分类统计 |
| 承担明细 | 独立 **NCard**：header =「承担明细」+「全部成员 / 仅付款人」快捷操作，header-extra 放「均分」；每行依次为「金额 → 比例 → 承担人」，行尾 − / + 增删；金额与比例双向联动并自动归一化，金额合计精确等于账目金额；承担人不可重复 |
| 备注 | 多行文本（保留换行） |
| 附件 | 可多选图片 / PDF 等；选择后立即上传到 `POST /api/uploads`（服务器 `DATA_DIR/uploads/` 落盘并在 `uploads` 表登记），图片显示缩略图，其他显示文件徽标，保存时账目 / 转账仅保存附件 id；列表中附件可点击在新标签页打开（需登录会话），上传中禁止提交并提示 |

**转账记录字段（结算）**

转账人（默认当前用户）、收款人（须与转账人不同）、金额、转账日期（默认今天）、多行备注、附件（与账目共用附件组件）。一键结算弹窗中可调整每笔转账金额（默认取建议值，上限为建议金额），并可填写备注（默认「一键结算」，支持多行），确认后按调整后金额与备注生成记录。

**成员与权限**

- 成员分为两种：**未绑定成员**（仅账本内的名字，不关联登录账号）与**绑定成员**（关联系统用户，登录后可见并操作该账本；候选用户来自后端 `GET /api/users/directory`，列出全部启用账号）
- **所有者（所有权）**：账本所有者本身也是成员之一，可编辑自身信息（与普通成员共用同一编辑弹窗，权限显示为「所有」）；权限级别最高，可管理成员并**转让所有权**（成员行内「转让」按钮）
  - 转让所有权：选择另一个系统用户（目录用户或当前登录用户）；目标已是成员 → 直接设为所有者，尚不是成员 → 自动加入账本并成为所有者；原所有者降为普通成员（保留「管理」权限）
- **系统管理员**（全局 `admin` 角色）：拥有全部权限，可访问全部账本（不受成员限制），可执行成员管理、分类管理、转让 / 修正所有者等全部操作
- 其余绑定成员权限级别：**只读**（仅查看）/ **读写**（可记账目与转账）/ **管理**（额外可管理分类）
- 作用范围（`permissionsFor(ledger, userId, isSystemAdmin)` 统一计算，UI 按权限隐藏 / 显示操作按钮）：
  - 所有者 / 系统管理员：全部权限；成员管理与转让所有权仅所有者或系统管理员
  - 管理：在读写基础上可管理分类（新建 / 添加子分类 / 编辑 / 删除）
  - 读写：可管理账目与转账记录
  - 只读：隐藏记账、编辑删除账目 / 转账、分类管理、成员管理操作
- 未绑定成员没有登录入口，权限对其不生效（默认读写）

**界面与交互约定**

- **主操作按钮**：`type="primary"` + `PlusIcon`（16px）+ 默认尺寸，统一放在页面 / 面板标题右侧（新建用户、新建分类）；列表内新增入口（新建账本 / 记账 / 结算 / 添加成员）使用虚线占位卡片
- **列表行内操作**：`quaternary size="tiny"` 文本按钮，统一右对齐（`.row-actions`，gap 2px、始终可见），顺序为 编辑 / 删除（成员为 编辑 / 移除，分类为 添加子分类 / 编辑 / 删除）
- **弹窗底部**：统一 `.modal-actions` 右对齐、间距 12px，取消在左、主操作在右（提交中禁用 / loading）
- **字段文案**：账目名称字段为「名称」；转账记录的双方为「转账人」「收款人」

**数据存储**

- 账本 / 成员 / 分类 / 账目 / 转账 / 附件元数据存于 SQLite（`DATA_DIR/eika-bill.db`，默认 `data/eika-bill.db`，迁移版本 9：账目 `payers` 列升级为付款明细 `[{ id, categoryId, memberId|null, amountCents, paidAt }]`，`bearer_ids` 列升级为承担明细 `[{ memberId, amountCents }]`，旧数据按原承担权重 / 付款权重自动拆分金额；v7 新增附件库与内容哈希），附件文件存于 `DATA_DIR/uploads/`
- 新建账本仅创建账本本身与默认分类，不再预置演示账目；全部实体主键（含用户、账本、成员、分类、账目、转账、附件）均为雪花算法字符串 ID，见 `docs/ID_SPEC.md`
- 迁移与旧原型 localStorage 数据互不影响（旧 `eb-mock-ledgers-*` 键不再使用）

## 外观设置（主题 / 语言）

侧边栏底部用户面板内的「界面语言 / 主题模式 / 主题配色」三个二级子菜单统一切换（悬浮行向右展开；移动端在抽屉内的用户面板同样入口），选择即时生效并写入 localStorage（刷新、重登均保留）：

| 项 | 取值 | 默认 |
| --- | --- | --- |
| 界面语言 | 简体中文 / English | 跟随系统 |
| 主题模式 | 系统默认 / 深色模式 / 浅色模式 | 系统默认 |
| 主题配色 | 8 种预设（蓝 / 青 / 绿 / 琥珀 / 红 / 紫罗兰 / 粉 / 岩灰，key 见 `theme.ts`）+ 自定义（通过 `NColorPicker` 选择任意十六进制颜色） | 蓝 |

- **深浅主题**：`系统默认` 时监听 `prefers-color-scheme`，系统切深色前端实时跟随；也可手动固定浅色 / 深色。暗色时 `<html data-theme="dark">` 切到 `style.css` 的暗色变量组，并向 Naive UI 注入 `darkTheme`
- **主题色**：`useAppStore` 按所选色（预设 key 或自定义 `#rrggbb`）与当前深浅模式把全部 `--eb-*` 语义变量写到 `<html>`，同时用 `themeOverridesFor()` 生成对应的 Naive UI `common` / `Menu` 覆盖，二者同源（`theme.ts`）；自定义颜色会动态推导 hover / pressed / deep / soft 及对比文字色；深色下主色提亮、浅底文字使用独立高对比 token，避免主题色与背景搭配看不清；Naive 卡片 / 弹窗 / 浮层 / 输入框 / 表格背景与页面表面统一
- **国际化**：`detectLocale()` 的判定顺序为「用户显式选择（localStorage `eb-locale`）> 系统语言（`en*` 用英文）> 简体中文」。当前只适配 zh-CN / en 两种语言，其他语言一律回退中文
- 持久化键：`eb-locale`、`eb-theme-mode`、`eb-theme-color`、`eb-sidebar-collapsed`（桌面侧栏收起状态）

## 数据与配置

- SQLite 文件：`DATA_DIR/eika-bill.db`（默认 `data/eika-bill.db`，已开启 WAL、外键，版本化迁移）
- 可用环境变量：
  - `PORT`：后端端口，默认 `3000`
  - `DATA_DIR`：SQLite 目录，默认 `data`
  - `COOKIE_SECURE=true`：HTTPS 部署时启用 Secure Cookie
  - `SNOWFLAKE_WORKER_ID`：雪花 ID 机器号（`0..1023`，默认 `0`；多实例部署时需各不相同）
  - `BASE_PATH`：访问路径前缀，默认 `/ebill`（接口在 `/ebill/api`，Cookie Path 跟随前缀）；设 `/` 挂到根路径；只允许字母数字与 `-_.~/`，不能以 `/api` 开头

## 开源协议

本项目（含代码、文档、`.ebill` 格式规范与示例）采用 **MIT License** 协议开源，详见根目录 [`LICENSE`](LICENSE)。

- 可自由使用、复制、修改、合并、发布、分发、再许可和销售，需保留版权与许可声明；
- GitHub 仓库的 License 字段应显示 `MIT`（SPDX 标识）；
- 软件按「原样」提供，不含任何明示或默示担保。

## 后续

- 路线图、里程碑与接口契约见 [`docs/PLAN.md`](docs/PLAN.md)；实时进度与已知问题见 [`docs/PROGRESS.md`](docs/PROGRESS.md)；历史规划快照见 [`docs/archive/FEATURE_PLAN-2026-12-24.md`](docs/archive/FEATURE_PLAN-2026-12-24.md)。
- 可扩展：账目类型（收入）、邀请绑定用户的通知与接受流程、附件上传改用 multipart / 对象存储与孤儿文件清理、统计图表增强、账本内按成员筛选等（详见 PLAN「后续功能规划」）。
