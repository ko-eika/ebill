# EikaBill 部署手册

> 更新：2026-12-30（`v0.7.2`：AI 模型配置重构为供应商 + 模型列表，复用 schema v11；从 `v0.7.1`（schema v10）升级时启动自动应用 `0003_ai_providers`，部署前先停容器备份 `DATA_DIR`；已按本流程部署 evo 成功——备份 `data.bak-20261230-v072`，v10→v11 迁移完成，旧模型保留 ID 并合并为供应商）。2026-12-29（端口重新分配：默认与生产端口由 `3000` 调整为 `8101`，同机 FrpCert 面板为 `8100`，两者连续且 frpcert < ebill；容器内监听、宿主机映射、前端开发代理与 FrpCert 反代上游同步）。2026-12-28（统一发布方式：本机交叉编译 musl 静态二进制 + `image/Dockerfile` 轻量镜像，与 FrpCert 一致；部署目录不放源码；标准多阶段 `Dockerfile` 保留为备选；支持 `BASE_PATH` 子路径部署）。当前生产环境：**evo**（`192.168.1.8`），直连面板 `http://192.168.1.8:8101/ebill/`，经 FrpCert 反向代理的公网地址 `https://app.koeika.cn/ebill/`（反代只暴露 `/ebill/` 前缀，默认 `BASE_PATH=/ebill`）。适用范围：自托管单实例部署。
> 契约与路线见 [PLAN.md](./PLAN.md)；当前状态见 [PROGRESS.md](./PROGRESS.md)。

## 1. 产物说明

- 前端 `web/dist` 在编译期由根 `build.rs` 内嵌进 Rust 二进制 `eikabill-server`；运行时只需单文件二进制 + 外部 `DATA_DIR`（默认 `data`，容器 `/data`）。
- 路由（默认 `BASE_PATH=/ebill`）：`/ebill/` 提供内嵌 SPA 与静态资源；`/` 自动跳转 `/ebill/`；`/ebill/api/*` 为 JSON API；前端路由（如 `/ebill/users`）回退注入 `<base href="/ebill/">` 的 `index.html`；根路径只保留 `GET /api/health` 供健康检查。设 `BASE_PATH=/` 时面板与 API 均在根路径（`/api/*`）。
- 数据库：SQLite v11（`eika-bill.db`，WAL + 外键；v9 基线 + `0002_ai` + `0003_ai_providers`）；附件文件在 `DATA_DIR/uploads/`。
- 运行镜像非 root（`eikabill`，uid/gid 10001），监听 `8101`，健康检查 `GET /api/health`。
- 仓库提供两种镜像方式（与 FrpCert 一致）：
  - **evo 当前方式（第 2–3 节）**：本机 `x86_64-unknown-linux-musl` 交叉编译静态二进制 → 上传到部署目录 `image/` → `image/Dockerfile` 轻量镜像构建。**部署目录不放源码。**
  - **标准 Dockerfile（第 4 节，备选）**：仓库根 `Dockerfile` 三阶段（node → rust → debian-slim）从源码构建，用于有 Docker 的 Linux 环境。

### 环境变量

| 变量 | 默认 | 说明 |
|---|---|---|
| `PORT` | `8101` | 后端监听端口 |
| `DATA_DIR` | `data`（容器内固定 `/data`） | SQLite、`uploads/` 根目录；启动后权限收紧 |
| `BASE_PATH` | `/ebill` | 访问路径前缀：面板与 API 挂在 `<BASE_PATH>/`、`<BASE_PATH>/api`；设 `/` 挂到根路径；Cookie Path 跟随前缀；不能以 `/api` 开头 |
| `COOKIE_SECURE` | 未设置 | HTTPS 部署时设 `true` 给会话 Cookie 加 `Secure` |
| `SNOWFLAKE_WORKER_ID` | `0` | 雪花 ID 机器号 `0..1023`；多实例部署时须各不相同 |

> 当前没有运行时可改的系统设置项；未来若增加（如通知/备份策略），按 [STANDARDS.md](./STANDARDS.md) 放 `settings` 表，不再新增环境变量。`.env` 参考根目录 `.env.example`，权限 600，不入库。

## 2. evo 部署目录结构

```
/vol1/1000/docker/ebill/
├── deploy.sh               # 构建镜像 + docker run 启动（保留 .env 的环境变量顺序）
├── .env                    # 0600：PORT / DATA_DIR / COOKIE_SECURE / SNOWFLAKE_WORKER_ID / BASE_PATH
├── image/                  # 轻量镜像构建上下文（预编译二进制；二进制不入库）
│   ├── Dockerfile          # FROM ubuntu:latest，COPY eikabill-server，apt 安装 ca-certificates curl，HEALTHCHECK /api/health
│   └── eikabill-server     # 本机交叉编译的 x86_64-unknown-linux-musl 静态二进制（约 6.6 MB）
└── data/                   # 持久化数据（挂载为容器 /data）
    ├── eika-bill.db（含 -wal / -shm）
    └── uploads/<id>
```

- 部署目录**不放源码、不放 `.git`**；`image/Dockerfile` 已纳入仓库（`image/.gitignore` 只放行 `Dockerfile` 与 `.gitignore`），二进制等发布产物由发布流程上传、不入库。
- `deploy.sh` 与仓库根 `deploy.sh` 是同一份：仓库根存在 `Dockerfile` 时以仓库根为构建上下文（标准构建），否则使用 `image/Dockerfile` 以 `./image` 为上下文（evo 部署目录）。

## 3. 发布步骤（当前 evo 方式）

### 3.1 本机准备（macOS arm64 → Linux x86_64）

1. 构建前端并跑测试：

   ```bash
   cd <ebill 仓库根目录>
   (cd web && npm ci && npm run typecheck && npm run build)
   cargo test --release --locked
   ```

2. 交叉编译 musl 静态二进制（首次需要下载工具链到 `/tmp/x86_64-musl-toolchain`，与 FrpCert 相同）：

   ```bash
   mkdir -p /tmp/x86_64-musl-toolchain && cd /tmp/x86_64-musl-toolchain
   curl -fsSL -o tc.tar.gz https://github.com/messense/homebrew-macos-cross-toolchains/releases/download/v15.2.0/x86_64-unknown-linux-musl-aarch64-darwin.tar.gz
   tar xzf tc.tar.gz && cd <ebill 仓库根目录>

   export PATH="/tmp/x86_64-musl-toolchain/x86_64-unknown-linux-musl/bin:$PATH"
   export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=/tmp/x86_64-musl-toolchain/x86_64-unknown-linux-musl/bin/x86_64-unknown-linux-musl-gcc
   export CC_x86_64_unknown_linux_musl=x86_64-unknown-linux-musl-gcc
   export AR_x86_64_unknown_linux_musl=x86_64-unknown-linux-musl-ar
   cargo build --release --locked --target x86_64-unknown-linux-musl --bin eikabill-server
   ls -lh target/x86_64-unknown-linux-musl/release/eikabill-server   # 约 6.6 MB，static-pie ELF
   ```

   - `rusqlite` 的 bundled SQLite 由交叉工具链 `x86_64-unknown-linux-musl-gcc` 编译；产物静态链接，不依赖 glibc。
   - 仓库根 `cargo build --release --locked`（本机目标）只用于本地运行与测试；发布到 evo 用上面的 musl 目标。

### 3.2 上传到 evo

通过 MeatShell（`upload_file`）或 scp 把 `target/x86_64-unknown-linux-musl/release/eikabill-server` 上传到 `/vol1/1000/docker/ebill/image/eikabill-server`（覆盖旧文件）；`image/Dockerfile` 修改过时同步一份。如担心回滚，可先 `docker tag eikabill:latest eikabill:prev`（成功后删除该标签，不要长期堆积历史备份）。

### 3.3 在 evo 启动

```bash
cd /vol1/1000/docker/ebill
./deploy.sh                      # HOST_PORT 可覆盖宿主机映射端口（默认 8101）
```

- `deploy.sh` 会执行 `docker build -t eikabill:latest ./image`，然后 `docker rm -f eikabill` 再 `docker run -d --name eikabill --restart unless-stopped -p "${HOST_PORT:-8101}:8101" --env-file <去引号后的 .env> -v "$(pwd)/data:/data" --user "$(id -u):$(id -g)" eikabill:latest`。临时 env 文件由 `.env` 去掉外层引号生成（`chmod 600`，`trap` 清理）。
- 容器监听固定 `8101`，宿主机映射由 `HOST_PORT` 控制。`--user "$(id -u):$(id -g)"` 让容器以宿主机 `data/` 的属主身份运行，避免绑定挂载目录无写权限（镜像默认用户 `eikabill`，uid 10001）。
- 统一用 `./deploy.sh`（`docker run --env-file`）重建容器，不要用 docker compose（Compose v2 会把环境变量转成 map 再下发，顺序随机）。
- 验证（2026-12-28 已在 evo 实跑）：容器 `healthy`；`GET http://127.0.0.1:8101/api/health` 200；`/ebill/` 200；`GET /ebill/api/auth/status` 返回 `{"initialized":false}`；经 `https://app.koeika.cn/ebill/` 访问页面、静态资源与 `/ebill/api/*` 均 200。
- **反向代理约定**（FrpCert 反代服务页对 `app.koeika.cn` 的配置）：只暴露 `/ebill/`（与 `= /ebill`）并**原样保留前缀**转发到 `http://127.0.0.1:8101`，`proxy_pass` 结尾**不要加 `/`**；同时带上 `Host`、`X-Real-IP`、`X-Forwarded-For`、`X-Forwarded-Proto https`。不要只转发页面而漏掉 `/ebill/api/*`（前端 API 与静态资源都在 `/ebill/` 下）。

### 3.4 更新与回滚

- 常规更新：重新交叉编译并覆盖 `image/eikabill-server` → 在 evo 执行 `./deploy.sh`。
- 回滚：替换回旧 `image/eikabill-server` 后重新 `./deploy.sh`；数据目录不受影响。

## 4. 标准 Dockerfile 构建（备选 / 其他 Linux 主机）

仓库根 `Dockerfile` 是三阶段构建：`node:24-bookworm-slim` 构建 `web/dist` → `rust:1.93-bookworm` 编译根 crate 并内嵌前端 → `debian:bookworm-slim` 运行（非 root 10001，HEALTHCHECK `/api/health`）。仅在有 Docker 的 Linux 主机使用：

```bash
# 依赖：Node 24、Rust stable 1.93+；命令在仓库根执行
cp .env.example .env && chmod 600 .env
./deploy.sh                      # 仓库根存在 Dockerfile：docker build -t eikabill:latest . 后 docker run --env-file

# 或手动构建与运行
docker build -t eikabill:latest .
docker run -d --name eikabill -p 8101:8101 -v eikabill-data:/data eikabill:latest
docker run -d --name eikabill -p 8101:8101 --user "$(id -u):$(id -g)" \
  -v "$(pwd)/data:/data" eikabill:latest

# 直接运行本机二进制（不使用容器）
cd web && npm ci && npm run typecheck && npm run build   # 先产出 web/dist
cargo build --release --locked                            # 根 crate，内嵌 web/dist
cargo test --release --locked                             # Rust 单元 + API 冒烟
DATA_DIR=./data PORT=8101 ./target/release/eikabill-server
```

- 构建阶段 npm 走 `NPM_REGISTRY`（默认 `https://registry.npmmirror.com`）、cargo 走 `.cargo/config.toml`（rsproxy）。
- 访问前端：`http://localhost:8101/ebill/`（`/` 与 `/ebill` 自动跳转 `/ebill/`）；健康检查 `GET /api/health`。
- 容器默认 uid 10001 运行；绑定挂载已有 `data/` 时需 `--user "$(id -u):$(id -g)"` 或 `chown -R 10001:10001`，否则无法写库与附件。
- 2026-12-28 该三阶段 Dockerfile 已在 evo 上实跑通过（node 24 构建前端 → rust 1.93 编译 → debian runtime）；随后统一改为第 3 节的轻量镜像方式，部署目录中的源码已清理。
- 本机 macOS 无 Docker，未在本机验证标准 Dockerfile 构建。

## 5. 数据与备份恢复

运行时数据全部在 `DATA_DIR`：

| 路径 | 内容 |
|---|---|
| `eika-bill.db`（含 `-wal` / `-shm`） | 用户、会话、账本、成员、分类、账目、结算、附件元数据 |
| `uploads/<id>` | 附件原始字节（账本内按内容 SHA-256 去重） |

- **备份**：最稳妥是停服务后复制整个 `DATA_DIR`（确保 WAL 合并）；热备份用 `sqlite3 eika-bill.db ".backup backup/eika-bill.db"` 并同步复制 `uploads/`，不要直接 `cp` 正在写入的 WAL 库。
- **恢复**：停服务 → 备份现有 `DATA_DIR` → 还原 `eika-bill.db` 与 `uploads/` → 启动服务。
- **升级**：替换二进制/镜像并保留 `DATA_DIR`；当前 schema 为 v11（`v0.7.2` 沿用 v11；从 `v0.7.1` 的 v10 升级会自动应用 `0003_ai_providers`，旧模型按供应商合并且保留模型 ID），启动时按 `src/db.rs` 的 `MIGRATIONS` 自动应用待执行迁移（新结构变更须追加 `migrations/NNNN_*.sql` 并登记）；部署前先停容器备份 `DATA_DIR`（如 `cp -a data data.bak-YYYYMMDD-vXYZ`）。
- **旧库兼容**：低于 `user_version = 9` 的库 Rust 版会拒绝启动并提示先升级；可用历史版本 `v0.2.0`（Node 后端）启动迁移一次，再切回当前版本。
- **回滚**：保留上一版二进制/镜像标签与升级前 `DATA_DIR` 备份；`.ebill` 导出可作为账本级额外备份（不含用户/会话）。

## 6. 验证与回归

- 构建后冒烟：`GET /api/health` → `GET /ebill/api/auth/status` → 登录 → `GET /ebill/api/ledgers`（默认 `BASE_PATH=/ebill`）。
- 接口回归脚本（需隔离数据副本，切勿指向真实库）：

```bash
cd web && TEST_DB=<隔离副本>/eika-bill.db BASE=http://127.0.0.1:8101 npm run test:parity   # 108 项断言
# 脚本默认按 BASE_PATH=/ebill 访问 /ebill/api；若服务以 BASE_PATH=/ 启动，追加 BASE_PATH=/ 环境变量
```

- 测试不访问真实外网/云，使用临时 `DATA_DIR` 与本地请求。

## 7. 常见故障

| 现象 | 排查 / 处理 |
|---|---|
| `./deploy.sh` 报找不到 Dockerfile | 部署目录需有 `image/Dockerfile`（仓库根有 `Dockerfile` 时优先用仓库根） |
| `docker build` 报 `eikabill-server` 不存在 | 先把交叉编译产物上传到 `image/eikabill-server` |
| 启动提示「schema 版本过低」 | 旧库低于 v9：先用 `v0.2.0` Node 版启动迁移一次，再启动当前版本 |
| 容器内无法写数据库/上传附件 | 挂载目录属主非容器用户：使用 `--user "$(id -u):$(id -g)"` 或 `chown -R 10001:10001` 数据目录 |
| 访问 `/` 自动跳到 `/ebill/` | 预期行为（默认 `BASE_PATH=/ebill`）；需要根路径访问时设 `BASE_PATH=/` |
| 反代后页面能开但登录/接口 404 | 反代必须保留 `/ebill/` 前缀并转发整个 `/ebill/`（含 `/ebill/api/*`）；前端 API 基址来自 `<base href>`，不是根路径 `/api` |
| 登录后马上失效 | 检查是否 HTTPS 下未设 `COOKIE_SECURE=true`，或多实例使用相同 `SNOWFLAKE_WORKER_ID` 导致数据异常 |
| 修改前端后页面没变 | 前端产物编译期内嵌：先 `cd web && npm run build`，再重新编译二进制/镜像 |
| 修正 `web/package-lock.json` 后本地依赖异常 | 在 `web/` 下 `npm install` 重新同步；只提交必要的锁文件变更 |
