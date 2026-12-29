# EikaBill 提交与版本规范

本文件是 EikaBill **Git 分支、提交与版本的唯一权威规范**，人工提交与 AI 助手提交都必须遵守。所有应用遵循同一套分支模型：

- `master` 是主分支，只保留正式里程碑的**单条**发布提交与正式标签；
- `preview` 是日常开发分支，承载细粒度提交与所有预发布（alpha / beta）；
- **主分支不允许出现 alpha、beta、rc**。

## 0. 里程碑版本规范（置顶）

> 正式版本 `vMAJOR.MINOR.PATCH`；每个正式版本 = 一个里程碑 = `master` 上唯一一条发布提交（MINOR / MAJOR 为 `feat(vX.Y.Z): 新增 ...`，仅修复的 PATCH 为 `fix(vX.Y.Z): 修复 ...`）+ 附注标签 `vX.Y.Z`；`-alpha.N` / `-beta.N` / `-rc.N` 只留在 `preview`，**永不进入 `master`**。

| 级别 | 何时递增 | 本项目典型情形 |
|---|---|---|
| **MAJOR 大版本（X）** | 存在**不兼容变更**，或对外契约已稳定、从 `0.x` 发布 `1.0.0` | 删除/改名 HTTP API 字段或改变错误契约；SQLite 结构/数据语义变更无法平滑自动升级；`.ebill` 格式不兼容；必需环境变量/部署方式不兼容；或 `0.x` 稳定后发布 `1.0.0` |
| **MINOR 小版本（Y）** | **向后兼容**的新功能、新模块、可感知能力或重要交付里程碑（`0.x` 阶段的默认演进方式） | 新增账本/结算/预算等功能；雪花主键迁移与 `.ebill` 导出导入（`v0.2.0`）；Rust 单二进制重写（`v0.3.0`）；统一仓库布局、发布方式与可配置子路径部署（`v0.4.0`）；安全基线与工程门禁（`v0.5.0`）；`0.x` 阶段的不兼容变更也升 MINOR 并写 `BREAKING CHANGE` |
| **PATCH 修订版（Z）** | 仅**向后兼容**的缺陷修复、安全修补、文案 / 样式 / 依赖微调，无新功能 | 修复移动端适配、导入决策 bug、安全漏洞、错误文案；例如 `v0.3.1` |

判定顺序（命中即止）：**不兼容 → MAJOR** ｜ **有新功能 / 新交付里程碑且旧数据旧配置可平滑升级 → MINOR** ｜ **只有修复与微调 → PATCH**。一个里程碑同时包含多类改动时按最高级计；禁止跳号；预发布不占正式版本号（`v0.4.0-beta.1` → `v0.4.0`）。破坏性变更页脚写 `BREAKING CHANGE: ...` 并在 `docs/PLAN.md` / `docs/DEPLOY.md` 写明迁移方法。

## 1. 分支模型

| 分支 | 用途 | 提交粒度 | 允许的标签 |
| --- | --- | --- | --- |
| `master` | 正式发布主线，只放每个里程碑转正时压成的单条发布提交 | 每个里程碑 1 条 | 只允许 `vMAJOR.MINOR.PATCH` |
| `preview` | 日常开发与预发布分支，保留完整开发过程 | 细粒度，每条须符合提交格式 | `vMAJOR.MINOR.PATCH-alpha.N` / `-beta.N` / `-rc.N` |
| `feature/*`、`fix/*`（可选） | 较大的独立改动，可当场开发分支 | 随意，合回 preview 前整理 | 无 |

硬规则：

1. 日常开发、预发布验证都在 `preview`（或临时 `feature/*` / `fix/*`，合回 `preview`）。
2. `master` 只在里程碑转正时前进，每次只增加 **1 条**提交，且必须是 `feat(vX.Y.Z): 新增 <本版本主要新增能力>` 形式的发布提交。
3. `master` 上禁止：`-alpha` / `-beta` / `-rc` 的提交或标签、零碎开发提交、`merge` 提交、WIP / 临时提交。
4. 转正流程是将 `preview` 相对上一正式标签的差异**压成一条**提交，不是 `git merge preview`（禁止在 `master` 产生合并提交）。
5. 转正完成后把 `master` 同步回 `preview`（`git merge --ff-only master`），保证 `git diff master preview` 为空。
6. **历史已重整（2026-12-28 经确认）**：`v0.1.0` 周期内的 `alpha` / `beta` 过程提交与零碎提交已合并为单一 `feat(v0.1.0)` 发布提交；`master` 现为 7 条正式里程碑提交：`v0.1.0`（`23cb8af`）、`v0.2.0`（`b5e8d24`）、`v0.3.0`（`14ddc44`）、`v0.4.0`、`v0.5.0`、`v0.5.1`、`v0.5.2`（见 `git log master`），各自带附注标签。同日按 §2 规范化了全部正式提交与 `preview` 文档提交的描述（标题写明「新增 / 修复 / 文档」等，正文分条列新增功能），代码树未变、仅提交哈希更新。原含 alpha/beta 的早期历史保留在本地备份分支 `dev/pre-normalization-2026-12`、`backup/origin-master-2026-12`、`backup/origin-preview-2026-12`（不推送、可删）。本地 `master` 已按里程碑历史推送至 `origin`（`https://github.com/ko-eika/ebill.git`，默认分支 `master`）；转正完成后 `preview` 与 `master` 指向同一最新正式发布提交。
7. 本仓库默认分支为 `master`；此后不改写已发布历史，不 push、不改 remote，除非用户明确要求。

## 2. 提交描述规范

```
<type>(<scope>): <subject>
```

- **type**（必填，小写）：见下表，必须与改动性质匹配，标明是新增功能、修复 bug 还是其他变更。
- **scope**（可选）：
  - `master`：**必须**是正式版本号，如 `(v0.4.0)`，不允许 `-alpha` / `-beta`。
  - `preview`：可省略，也可写模块名（如 `(auth)`、`(ledger)`、`(docs)`）。
- **subject**（必填）：中文简明，≤60 字，不用句号结尾，**必须以动词开头并说清具体改了什么**：
  - `feat` 写「新增 …」：新增功能 / 接口 / 页面 / 模块；
  - `fix` 写「修复 …」：修复的具体缺陷；
  - 其他类型用「重构 / 调整 / 优化 / 新增文档 / 测试 / 构建」等动词开头；
  - 禁止只写「初始正式版本」「更新」「优化」「修复 bug」这类笼统标题。
- **正文**：空一行后分条列出要点，按 `新增功能：` / `修复问题：` / `其他变更：` 归类（没有的项可省略），再写动机、兼容性影响或验证摘要；破坏性变更在页脚写 `BREAKING CHANGE: ...`。
- **master 发布提交**：MINOR / MAJOR 里程碑标题为 `feat(vX.Y.Z): 新增 <本版本主要新增能力>`，正文分条列出本版本的「新增功能」与「修复问题」；PATCH 里程碑（仅向后兼容修复、无新功能）标题为 `fix(vX.Y.Z): 修复 <本版本主要修复问题>`，正文分条列出本版本的「修复问题」。

| type | 标明 | 使用场景 |
| --- | --- | --- |
| `feat` | 新增功能 | 新功能、新接口、新页面、数据模型迁移；MINOR / MAJOR 里程碑的 master 发布提交用 `feat(vX.Y.Z)` |
| `fix` | 修复 bug | 修复缺陷（含移动端适配、交互异常、校验错误）；PATCH 里程碑的 master 发布提交用 `fix(vX.Y.Z)` |
| `refactor` | 重构 | 重构结构 / 组件替换 / 内部实现调整，不新增功能也不修 bug |
| `style` | 样式调整 | 布局、排版、视觉与文案样式调整，不改变业务行为 |
| `docs` | 文档 | 仅文档变更 |
| `chore` | 工程维护 | 构建配置、依赖、脚本、工程化与仓库维护 |
| `test` | 测试 | 新增或修改测试 |
| `perf` | 性能优化 | 性能优化 |

示例：

```text
# preview 日常提交
feat(auth): 新增登录失败限速
fix: 修复结算页移动端适配问题
docs: 新增统一文档体系并重写 AGENTS、CONTRIBUTING 与 README
refactor(ledger): 重构结算服务与路由分层

# preview 预发布标签（只打在 preview）
git tag -a v0.4.0-beta.1 -m v0.4.0-beta.1

# master 里程碑发布提交（标题「新增 …」+ 正文「新增功能 / 修复问题」）
feat(v0.4.0): 新增统一仓库布局与可配置子路径部署
git tag -a v0.4.0 -m v0.4.0
```

禁止事项：

- 禁止无类型前缀的提交（如「更新」「修复 bug」「修改一下」）；
- 禁止只写笼统标题而不说明新增了什么功能或修复了什么 bug；
- 禁止 `master` 上无正式版本 scope 或带 `-alpha` / `-beta` / `-rc` 的记录；
- 禁止一次提交混杂无关里程碑或无关改动。

## 3. 里程碑转正流程（preview → master）

```bash
# 1. 在 preview 上完成开发、验证，打预发布标签（可选）
git checkout preview
cd web && npm run typecheck && npm run build && cargo test --release --locked
git tag -a v0.4.0-beta.1 -m v0.4.0-beta.1

# 2. 同步版本号（web/package.json / web/package-lock.json；Cargo.toml 同号），在 preview 提交
# 3. 切到 master，把相对上一正式标签的差异压成一条发布提交
git checkout master
git cherry-pick --no-commit <上一正式标签>..preview     # 或用 git merge --squash preview
git commit -m "feat(vX.Y.Z): 新增 <本版本主要新增能力>"   # MINOR / MAJOR 里程碑
# 仅修复的 PATCH 里程碑改用：git commit -m "fix(vX.Y.Z): 修复 <本版本主要修复问题>"
git tag -a v0.4.0 -m v0.4.0

# 4. preview 同步 master，保持两条分支代码树一致
git checkout preview
git merge --ff-only master                              # 若不可 ff：git reset --hard master
git diff master preview                                 # 应为空
```

- 第一个正式标签前没有「上一正式标签」时，用 `preview` 起点到当前的全部提交（或 `git merge --squash preview`）。
- 标签一律附注标签（`git tag -a`），标签只从被验证的发布提交上打。
- 不 push、不改写已发布历史、不改 remote，除非用户明确要求。

## 4. 版本规则

大小版本判定见 §0。落地要求：

- 正式版本 `vMAJOR.MINOR.PATCH`；预发布 `vMAJOR.MINOR.PATCH-alpha.N` / `-beta.N` / `-rc.N` 只能作为 `preview` 分支标签。
- 版本号必须同步：`Cargo.toml` 的 `version`、`web/package.json` 与 `web/package-lock.json`（在 `web/` 下执行 `npm version --no-git-tag-version` 或 `npm install --package-lock-only`，注意保留跨平台 optional 依赖）；根目录不再有 `package.json`。
- 数据库迁移须递增 `src/db.rs` 的 `user_version` 并在里程碑说明中标注；当前 v9 基线为 `migrations/0001_baseline_v9.sql`（后续结构变更新增 `000N_*.sql` / 增量迁移并补迁移器），主键与 ID 规则见 `docs/ID_SPEC.md`。
- 变更 `.ebill` 导出结构须递增 `docs/EBILLE_FORMAT.md` 的 `formatVersion`，保证向后兼容或明确拒绝旧版本。
- 示例：`v0.1.0` 初始正式版（MINOR）；`v0.2.0` 雪花主键 + `.ebill`（MINOR）；`v0.3.0` Rust 单二进制（MINOR）；`v0.4.0` 统一仓库布局与子路径部署（MINOR）；`v0.5.0` 安全基线与工程门禁（MINOR）；仅修复 → `v0.3.1`（PATCH）；对外 API / DB / `.ebill` 不兼容并完成稳定化后 → `v1.0.0`，其后破坏性变更才升 MAJOR。

## 5. 里程碑历史

| 版本标签 | 里程碑内容 | 级别 | 标签位置 |
| --- | --- | --- | --- |
| `v0.1.0` | 初始正式版本：应用骨架与账号认证、用户管理、外观设置；账本 / 成员 / 分类 / 账目 / 附件 / 结算前后端；主题与 i18n、响应式布局（原 `alpha.1` / `beta.1` / `beta.2` 过程提交已合并） | MINOR（首个正式版） | `master` 单独提交 `23cb8af` + 附注标签 `v0.1.0` |
| `v0.2.0` | 全量迁移雪花主键；`.ebill` 导出导入、差异预览与逐条决策 | MINOR | `master` 提交 `b5e8d24` + 附注标签 `v0.2.0` |
| `v0.3.0` | Rust 后端重构为单二进制（内嵌前端）；`/ebill` 子路径；Docker 多阶段构建；106 项 API 对照回归；CI 与 MIT 协议 | MINOR | `master` 提交 `14ddc44` + 附注标签 `v0.3.0` |
| `v0.4.0` | 规范化与交付一致：统一仓库布局（根 crate + `web/`）、统一发布方式（交叉编译 musl 静态二进制 + `image/Dockerfile` 轻量镜像）、可配置 `BASE_PATH` 子路径部署、文档自包含 | MINOR | `master` 发布提交 + 附注标签 `v0.4.0` |
| `v0.5.0` | 安全基线（CSRF、CORS、附件授权、登录限速、安全响应头）+ 工程与可观测性（tracing、请求日志、clippy / fmt 门禁、CI 补全）+ 前端规范化（模板原生标签迁移、类型集中 `api/types.ts`） | MINOR | ✅ 2026-12-29 已发布：`master` 发布提交 + 附注标签 `v0.5.0`，`preview` 同步 |
| `v0.5.1` | 页面回归修复：修复 n-el 重构后的统计图表空白与侧栏品牌按钮样式失效 | PATCH | ✅ 2026-12-29 已发布：`master` 发布提交 + 附注标签 `v0.5.1`，`preview` 同步 |
| `v0.5.2` | 修复 PDF 附件内嵌预览、`.ebill` 导出反馈与缺失附件引用一致性；收紧账本权限（全局管理员不默认访问账本、所有者最高权限、管理权限含分类与附件敏感操作、读写成员可上传附件）；修复 CI 格式检查与 108 项 API 回归脚本 | PATCH | ✅ 2026-12-29 已发布：`master` 发布提交 + 附注标签 `v0.5.2`，`preview` 同步 |
| `v0.6.0` | 新增增量迁移器（`MIGRATIONS` + `schema_migrations`，EB-14）、argon2id 密码哈希与旧 scrypt 登录后升级（EB-13）、大弹窗拆分与模板回调类型注解 | MINOR | ✅ 2026-12-29 已发布：`master` 发布提交 `97c12cb` + 附注标签 `v0.6.0`，`preview` 同步并部署 evo |
| `v0.7.0` | 新增 AI 模型管理（`/ai/models`，可见性私有/指定/公开、密钥只写不读、连通性探针）与 AI 账单助手（`/ai/assistant`，6 工具循环、草稿卡片确认入账、小票识图）；v10 迁移 `0002_ai` | MINOR | ✅ 2026-12-29 已发布：`master` 发布提交 `1a2c74a` + 附注标签 `v0.7.0`，`preview` 同步 |
| `v0.7.1` | 重构后端 `src/` 为 `api/` HTTP 层 + 领域目录 + 公共基础，拆分 `ai_chat.rs` / `ledgers_routes.rs` / `ebill.rs` 超长文件并清理死代码占位函数（行为零变更） | PATCH | ✅ 2026-12-29 已发布：`master` 发布提交 `fb48b17` + 附注标签 `v0.7.1`，`preview` 同步 |
| `v0.7.2` | 重构 AI 模型配置为「供应商 + 模型列表」（v11 迁移、`/api/ai/providers*`、动态推理等级与上下文预算）并整体重排模型 / 供应商设置表单，旧模型与旧接口兼容 | PATCH | ✅ 2026-12-30 已发布：`master` 发布提交 `07683a8` + 附注标签 `v0.7.2`，`preview` 同步 |

> 说明：`master` 只保留以上正式里程碑提交，当前 `git log --oneline master` 为 `v0.7.2 → v0.7.1 → v0.7.0 → v0.6.0 → v0.5.2 → v0.5.1 → v0.5.0 → v0.4.0 → v0.3.0 → v0.2.0 → v0.1.0`；提交描述按 §2 规范化。`preview` 在每次转正后与 `master` 对齐；原含 alpha/beta 的早期开发历史及各里程碑发布前的过程提交保存在本地备份分支（不推送）。

## 6. AI 助手提交检查清单

每次 `git commit` 前逐条核对：

1. 确认当前分支：`preview` 日常提交；`master` 只提交里程碑转正的单条发布提交。
2. 描述符合 `<type>(<scope>): <subject>`；`master` 的 scope 必为正式版本号且无 `-alpha` / `-beta` / `-rc`。
3. type 与改动性质匹配（新功能 `feat`、修 bug `fix`、结构调整 `refactor`、样式 `style`、仅文档 `docs`）。
4. 版本级别按 §0 判定（不兼容 → MAJOR；向后兼容新功能 → MINOR；仅修复 → PATCH；多类按最高级计）。
5. 提交前检查通过：`cd web && npm run typecheck`、`cd web && npm run build`、`cargo test --release --locked`（只改文档时至少确认未破坏构建）。
6. 未把 `data/eika-bill.db`、上传文件、临时测试脚本、`.env` 纳入提交。
7. 里程碑转正时：版本号三处同步、`master` 单条发布提交、附注标签 `vX.Y.Z`、`preview` 已同步 `master`。
