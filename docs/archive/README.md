# EikaBill 文档归档索引

> 本目录保存被替代/已完成的历史文档快照，**只读不改**；与现行文档冲突时以现行文档为准。归档文件命名：`<原文件名>-<原文档日期或归档日期 YYYY-MM-DD>.md`。

| 文件 | 原路径 | 归档日期 | 说明 |
|---|---|---|---|
| [FEATURE_PLAN-2026-12-24.md](./FEATURE_PLAN-2026-12-24.md) | `docs/FEATURE_PLAN.md` | 2026-12-28 | 功能完善计划书（2026-12-24 版）：产品路线图已拆入 `docs/PLAN.md` §7，测试记录/待改进项已拆入 `docs/PROGRESS.md`；文中技术栈仍写 Node/Express，已过期 |
| [RUST_REFACTOR_PLAN-2026-12-28.md](./RUST_REFACTOR_PLAN-2026-12-28.md) | `docs/RUST_REFACTOR_PLAN.md` | 2026-12-28 | 后端 Rust 重构计划（含实施与验收结果）：已完成任务的历史方案；现行事实见 `docs/PLAN.md`、`docs/PROGRESS.md`、`docs/DEPLOY.md` |

## 归档规则

1. 被替代的现行文档用 `git mv` 移入本目录并改名 `<原名>-<日期>.md`，在本表登记；不直接删除。
2. 归档文件不再修改（除非修复死链/脱敏等破坏性问题，并在提交说明注明）。
3. 新文档引用历史结论时引用归档文件对应章节，不把历史细节抄回现行文档。
