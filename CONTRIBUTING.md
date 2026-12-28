# EikaBill 提交与版本规范

本文件是提交描述的唯一权威规范，**人工提交与 AI 助手提交都必须遵守**。README 提供摘要与入口，详细规则以本文件为准。

## 1. 分支模型

| 分支 | 用途 | 提交粒度 |
| --- | --- | --- |
| `master` | 稳定主线，只放按里程碑整理后的规范化提交；版本标签打在此分支 | 每个里程碑 1 条提交（squash / amend 合并开发零碎提交） |
| `preview` | 开发预览分支，保留完整开发过程 | 允许细粒度提交，但每条仍须符合提交类型规范 |

- 日常开发在 `preview` 上进行，按进度分批 squash 到 `master`（不是 fast-forward 合并）。
- 不要在 `master` 上直接堆积开发过程中的零碎提交。
- 两条分支的代码树在同步点应保持一致（`git diff master preview` 无输出）。

## 2. 提交描述格式

```
<type>(<scope>): <subject>
```

- **type**（必填，小写）：见下表。
- **scope**（可选）：
  - `master` 分支**必须**写版本范围，如 `(v0.1.0)`、`(v0.1.0-beta.2)`，标识该提交属于哪个版本里程碑（见第 3 节）。
  - `preview` 分支可省略 scope，只写 `<type>: <subject>`。
- **subject**（必填）：中文简明描述，不超过 60 字，不用句号结尾，说明「做了什么」而非「改了哪个文件」。
- 需要正文时另起空行写 `body`，说明动机或兼容性影响；破坏性变更在页脚写 `BREAKING CHANGE: ...`。

### 提交类型（type）

| type | 使用场景 |
| --- | --- |
| `feat` | 新功能、新接口、新页面、数据模型迁移 |
| `fix` | 修复缺陷（含移动端适配问题、交互异常、校验错误） |
| `refactor` | 重构代码结构 / 组件替换 / 内部实现调整，不新增功能也不修 bug |
| `style` | 布局、排版、视觉与文案样式调整，不改变业务行为 |
| `docs` | 仅文档变更（README、本规范等） |
| `chore` | 构建配置、依赖、脚本、工程化与仓库维护 |
| `test` | 新增或修改测试 |
| `perf` | 性能优化 |

示例：

```text
feat(v0.1.0): 主题配色支持自定义颜色并持久化
fix(v0.1.0-beta.2): 修复结算页、用户表格、分类卡片等移动端适配问题
refactor(v0.1.0-alpha.1): 全面采用 Naive UI 组件并统一承担人列表与弹窗排版
style: 分类表单校验提示预留固定空间
```

### 禁止事项

- 禁止无类型前缀的提交（如「修改一下」「修复 bug」「更新 README」）。
- 禁止在 `master` 上提交没有版本 scope 的记录。
- 禁止一次提交混杂多个无关里程碑；按第 3 节分组。

## 3. 里程碑与版本规则

版本号遵循 `vMAJOR.MINOR.PATCH[-alpha.N|-beta.N]`，与 `package.json` 的 `version` 保持一致；发布里程碑在 `master` 上打附注标签 `git tag -a vX.Y.Z -m vX.Y.Z`。

当前已归档的里程碑（新提交按当前最新里程碑继续递增）：

| 版本标签 | 里程碑内容 |
| --- | --- |
| `v0.1.0-alpha.1` | 应用骨架、账号认证、用户管理、外观设置；账本前端原型；Naive UI 化重构 |
| `v0.1.0-beta.1` | 前后端全栈实现与附件库；结算与分类统计汇总、附件缩略图；付款明细 / 承担明细模型迁移（数据库迁移 v8） |
| `v0.1.0-beta.2` | 分类图标迁移 Tabler 与全量搜索；分类表单布局/颜色交互调整；移动端适配修复；分类表单头像式布局定稿 |
| `v0.1.0` | 主题配色支持自定义颜色并持久化 |
| `v0.2.0` | 全量迁移雪花主键；`.ebill` 导出导入、差异预览与逐条决策；功能完善计划 |
| `v0.3.0` | Rust 后端重构为单二进制（内嵌前端）；`/ebill` 子路径；Docker 多阶段构建；GitHub Actions CI 与 MIT 开源协议 |

后续版本升级约定：

- 新增可单独交付的功能集 → 递增 `MINOR`（如 `v0.2.0-beta.1` → `v0.2.0`），并在 `package.json` / `package-lock.json` 同步 `version`。
- 仅修复与微调 → 递增 `PATCH`（如 `v0.1.1`）；较大功能迭代先发 `alpha.N` / `beta.N` 再转正。
- 数据库迁移须递增 `server/src/db.rs` 的 `user_version`，并在里程碑说明中标注迁移版本；主键与 ID 规则见 `docs/ID_SPEC.md`。
- 变更 `.ebill` 导出结构时须递增 `docs/EBILLE_FORMAT.md` 中的 `formatVersion`，保证向后兼容或明确拒绝旧版本。
- 不兼容的 schema / API 变更属于 `MAJOR` 或 `BREAKING CHANGE`，须在提交页脚注明。
- 每个里程碑的最后一条提交与版本标签对应；里程碑内的所有提交使用同一个版本 scope。

## 4. AI 助手提交检查清单

AI 助手在每次执行 `git commit` 前必须逐条核对：

1. 确认当前分支：`master` 只提交规范化里程碑 squash 结果，`preview` 用于日常开发提交。
2. 确认提交描述符合 `<type>(<scope>): <subject>`；`master` 必有版本 scope，`preview` 必有 type。
3. 确认 type 与上表匹配（新功能 `feat`、修 bug `fix`、结构重构 `refactor`、样式排版 `style`）。
4. 确认提交前 `npm run typecheck` 与 `npm run build` 通过。
5. 确认未把 `server/data/eika-bill.db`、上传文件、临时测试脚本纳入提交。
6. 里程碑完成时同步更新 `package.json` / `package-lock.json` 的 `version`，并在 `master` 打对应附注标签。
