# EikaBill（个人账单）

[![CI](https://github.com/ko-eika/ebill/actions/workflows/ci.yml/badge.svg)](https://github.com/ko-eika/ebill/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

EikaBill 是一个本地优先的个人 / 家庭共同账单管理系统：多账本、成员与权限、多级分类、付款与承担明细、结算、附件库，并支持开放账本交换格式 `.ebill` 的导出、导入与逐条差异决策。

后端是 Rust 单二进制（编译期内嵌前端）+ SQLite，前端为 Vue 3 / TypeScript / Naive UI，默认挂在 `/ebill` 子路径（`BASE_PATH` 可配置，`/` 表示根路径）。当前版本 `v0.5.2`。

## 功能特性

- **账号与权限**：首次启动创建账号（首个账号自动成为管理员，之后仅允许登录，新账号由管理员创建）；管理员可管理用户（新建、编辑昵称 / 角色、停用 / 启用、重置密码、删除，不能停用 / 降级 / 删除自己，始终保留至少一名启用的管理员）；个人可修改昵称与密码（修改密码后其他设备会话失效）。密码使用 `argon2id` 加盐哈希（兼容旧版 `scrypt` 哈希，登录成功后自动升级），会话令牌仅存 SHA-256 摘要，Cookie 为 `HttpOnly` + `SameSite=Lax`。
- **多账本**：书架式首页，支持新建 / 编辑 / 删除账本；账本内分「账目 / 结算 / 分类 / 附件」四个标签页。
- **成员与权限**：成员可仅作为账本成员，也可绑定系统用户；账本内权限分为所有者（最高权限，可管理成员、转让所有权、删除账本）/ 管理（读写 + 分类管理 + 附件重命名/移动/删除/文件夹管理）/ 读写（账目与转账、上传附件）/ 只读。系统管理员仅负责用户管理，不自动拥有任何账本数据的查看或管理权限，需作为账本成员才能访问。权限由服务端强制校验。
- **账目**：金额、多条付款明细（每条含金额 / 分类 / 付款人（可空 = 未付款）/ 付款日期，支持把一条账目按分类拆分）、多条承担明细（金额 / 比例双向联动）、多行备注、多附件；付款与承担金额合计需精确等于账目金额；表单兼容中文输入法选词回车。
- **结算**：按付款明细与承担明细计算成员差额，生成结算方案并支持一键结算（可逐笔调整金额、填写备注），同时记录转账（双方、金额、日期、多行备注、附件）。
- **分类**：多级分类（所有层级可选），颜色 + 图标区分（内置常用图标，可搜索全部 `@vicons/tabler` 图标），编辑与删除带成环 / 引用保护。
- **附件库**：文件管理式界面，支持拖拽上传、文件夹、重命名、移动；同一账本内按内容 SHA-256 去重；图片 / PDF / 文本在线预览。
- **`.ebill` 导入导出**：标准 ZIP 归档（`manifest.json` + `ledger.json` + `files/<sha256>`），包含账本全部业务数据与附件原文件；导入支持新建 / 覆盖 / 合并，提供差异预览、冲突高亮与逐条决策（保留现有 / 采用导入 / 删除）。
- **外观与语言**：浅色 / 深色 / 跟随系统；8 种预设主题色 + 自定义主题色；简体中文 / English；桌面可收起侧边栏 + 移动端抽屉，自适应宽屏。
- **单二进制交付**：前端构建产物编译期内嵌，运行时只需一个可执行文件与数据目录，备份数据目录即备份应用。

## 快速开始

### 使用 Docker 部署（推荐）

需要 Docker，以及 `deploy.sh` 处理 `.env` 时使用的 Python 3。

```bash
cp .env.example .env
# 按需修改 .env（默认端口 8101、BASE_PATH=/ebill；首次启动后在页面创建管理员）
./deploy.sh
```

`deploy.sh` 会用仓库根的标准多阶段 `Dockerfile` 构建镜像，并以 `docker run --env-file` 启动容器（不使用 docker compose）；数据卷挂载到 `./data`，容器重建后数据仍在。

- 访问：<http://localhost:8101/ebill/>（访问 `/` 或不带尾斜杠的 `/ebill` 会自动跳转）
- 首次打开进入「创建账号」，创建后自动登录；**首个账号自动成为管理员**
- 健康检查：`GET http://localhost:8101/api/health`
- 宿主机映射端口默认 `8101`，可用 `HOST_PORT=xxxx ./deploy.sh` 覆盖

> 生产环境（如 evo）采用「本机交叉编译 `x86_64-unknown-linux-musl` 静态二进制 + `image/Dockerfile` 轻量镜像、部署目录不放源码」的方式，步骤与验证见 [`docs/DEPLOY.md`](docs/DEPLOY.md)。

### 直接运行二进制

```bash
cd web && npm ci && npm run build   # 先构建前端（供后端编译期内嵌）
cargo build --release --locked      # 产物 target/release/eikabill-server
DATA_DIR=./data PORT=8101 ./target/release/eikabill-server
```

首次运行后访问 <http://localhost:8101/ebill/> 创建账号。

## 使用说明

1. **创建账号**：首次访问 `/ebill/` 创建初始账号（自动成为管理员）；之后管理员可在「用户管理」里为其他成员创建账号。
2. **新建账本**：首页即「我的账本」，点击末尾的「新建账本」占位卡片创建账本，可设置名称、说明、标识色与默认分类。
3. **成员与权限**：在账本页头点击「成员」按钮打开成员抽屉，可添加成员（绑定或不绑定系统用户）、调整权限、移除成员或转让所有权。
4. **记账与结算**：在账本「账目」页点击今天节点里的「记账」新增账目，填写付款明细与承担明细；「结算」页查看结算统计与方案，支持一键结算并记录转账。
5. **分类与附件**：在「分类」页维护多级分类；「附件」页管理账本附件库，也可在记账 / 结算时直接上传或复用已有附件。
6. **导入导出**：在首页「我的账本」导入 `.ebill` 文件（新建 / 覆盖 / 合并，支持差异预览与逐条决策）；在账本卡片菜单中选择「导出 .ebill」导出当前账本。
7. **外观与语言**：侧边栏底部用户面板内切换界面语言、主题模式与主题配色，选择会持久化保存。

更详细的界面与交互约定见 [`docs/DESIGN.md`](docs/DESIGN.md)；接口一览见 [`docs/API.md`](docs/API.md)；`.ebill` 格式规范见 [`docs/EBILLE_FORMAT.md`](docs/EBILLE_FORMAT.md)。

### 访问路径与反向代理

默认 `BASE_PATH=/ebill`：

- 前端入口为 `/ebill/`，API 位于 `/ebill/api/*`；根路径只保留 `GET /api/health` 供健康检查；访问 `/` 会 302 跳到 `/ebill/`
- 反向代理只需转发 `/ebill/` 前缀并保留前缀（例如 `proxy_pass http://127.0.0.1:8101;`，结尾不要加 `/`）
- 设 `BASE_PATH=/` 可挂到根路径；`BASE_PATH` 只允许字母数字与 `-_.~/`，不能以 `/api` 开头

## 配置

环境变量（容器部署时写入 `.env`，参考 [`.env.example`](.env.example)）：

| 变量 | 默认 | 说明 |
|---|---|---|
| `PORT` | `8101` | 后端监听端口 |
| `DATA_DIR` | `data`（容器内 `/data`） | SQLite 与附件目录：`eika-bill.db`、`uploads/` |
| `BASE_PATH` | `/ebill` | 访问路径前缀；`/` 表示根路径 |
| `COOKIE_SECURE` | `false` | HTTPS 部署时设为 `true`，使会话 Cookie 带 `Secure` |
| `SNOWFLAKE_WORKER_ID` | `0` | 雪花 ID 机器号（`0..1023`，多实例时各不相同） |
| `HOST_PORT` | `8101` | 仅 `deploy.sh` 使用：宿主机映射端口（`-p HOST_PORT:8101`） |

- 数据库为 SQLite（v9 结构，WAL + 外键），金额以「分」计算；全部实体主键为雪花算法字符串 ID（见 [`docs/ID_SPEC.md`](docs/ID_SPEC.md)）。
- 数据都在 `DATA_DIR`（容器内 `/data`，由 `./data` 挂载）：备份该目录即备份应用；升级时保留该卷即可。
- 已有 v9 数据库与 `uploads/` 可直接打开，旧账号密码可直接登录；低于 v9 的旧库请先用历史版本 `v0.2.0`（`git tag v0.2.0`）启动迁移一次。

## 开发

**技术栈**：后端 Rust（axum + tokio + rusqlite bundled + zip，根 crate `src/`）；前端 Vue 3 + TypeScript + Vite + Naive UI + Vue Router + Pinia + vue-i18n + ECharts 6；数据库 SQLite。

```bash
cd web && npm ci                # 安装前端依赖
cd web && npm run typecheck     # 前端类型检查（vue-tsc）
cd web && npm run build         # 构建前端 → web/dist
cargo build --release --locked  # 根 crate，build.rs 内嵌 web/dist
cargo test --release --locked --all-targets
```

本地联调：先 `cd web && npm run build`，再终端 A 运行 `cargo run --release`（后端 8101），终端 B 运行 `cd web && npm run dev`（Vite 5173，把 `/ebill/api` 代理到 8101，访问 <http://localhost:5173/ebill/>）。

目录结构、构建细节与硬性规则见 [`AGENTS.md`](AGENTS.md)；开发标准见 [`docs/STANDARDS.md`](docs/STANDARDS.md)；踩坑记录见 [`docs/PITFALLS.md`](docs/PITFALLS.md)。

## 文档

| 文档 | 内容 |
|---|---|
| [`docs/DEPLOY.md`](docs/DEPLOY.md) | 部署手册：产物说明、evo 发布流程、标准 Dockerfile 构建、备份恢复、故障排查 |
| [`docs/DESIGN.md`](docs/DESIGN.md) | 设计说明：前端工程化、主题令牌、响应式布局、账本业务与界面交互 |
| [`docs/API.md`](docs/API.md) | REST API 一览：认证、用户管理、账本、附件与 `.ebill` 接口 |
| [`docs/EBILLE_FORMAT.md`](docs/EBILLE_FORMAT.md) | `.ebill` 账本交换格式规范 |
| [`docs/ID_SPEC.md`](docs/ID_SPEC.md) | 雪花 ID 规范 |
| [`docs/PLAN.md`](docs/PLAN.md) / [`docs/PROGRESS.md`](docs/PROGRESS.md) | 项目计划、里程碑与进度（开发维护用） |
| [`docs/STANDARDS.md`](docs/STANDARDS.md) / [`docs/PITFALLS.md`](docs/PITFALLS.md) | 开发标准与踩坑记录（开发维护用） |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Git 分支、提交与版本规范 |
| [`AGENTS.md`](AGENTS.md) | 编码 agent 入口 |

## 开源协议

本项目（含代码、文档、`.ebill` 格式规范与示例）采用 **MIT License** 协议开源，详见根目录 [`LICENSE`](LICENSE)。
