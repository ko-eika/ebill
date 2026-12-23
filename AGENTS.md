# EikaBill 项目约定

## 前端：Naive UI 优先，不要手搓组件

写 / 改前端界面前，先查 Naive UI 现成组件与能力（`node_modules/naive-ui` 或文档），**能用组件就用组件**，不要自己写原生控件；确实没有对应组件时才手写。自定义样式块可用 `n-el`（`<n-el tag="span" class="...">`）模拟原生元素，便于复用 Naive 主题变量与样式配置。

常用映射（本项目已采用）：

- 列表 / 表格：`NList` + `NListItem`（+ `NThing`）、`NDataTable` / `NTable`、`NTree`
- 布局：`NFlex`、`NGrid` / `NFormItemGi`、`NSpace`、`NCard`、`NDivider`
- 数据展示：`NStatistic`、`NProgress`、`NTag`、`NAvatar`、`NGAvatarGroup`（从 `naive-ui/generic` 导入的泛型头像组：`#avatar` + `#rest` 插槽，配合 `NTooltip` / `NDropdown`）、`NIcon`、`NEmpty`、`NResult`
- 表单：`NForm`、`NInput`、`NInputNumber`、`NSelect`、`NDatePicker`、`NDynamicInput`、`NUpload` / `NUploadDragger`、`NTreeSelect`、`NColorPicker`
- 反馈 / 浮层：`NModal`、`NDrawer`、`NDropdown`、`NTooltip`、`NDialog`（useDialog）、`NMessage`（useMessage）、`NAlert`
- 按钮统一用 `NButton`（文本链接用 `text type="primary"`，不要自写 `<button class="link-btn">`）
- 图标交给 `NIcon`：`src/components/icons.ts` 的工厂已用 `NIcon` 包装，`size` 由 NIcon 控制
- 组件按需自动引入（unplugin-vue-components + NaiveUiResolver）：模板里直接写 `n-xxx`；在 `h()` / 渲染函数里用到的组件需从 `naive-ui` 手动 import

## Git 提交规范（必须遵守）

完整规则、分支模型、里程碑与版本规则见 `CONTRIBUTING.md`（README 亦有摘要）。每次 `git commit` 前必须核对：

- 描述格式 `<type>(<scope>): <subject>`，type 只能是 `feat` / `fix` / `refactor` / `style` / `docs` / `chore` / `test` / `perf`；`master` 分支必须带版本 scope（如 `feat(v0.1.0): ...`），`preview` 分支至少带 type。
- `master` 只保留里程碑 squash 后的规范化提交并打版本标签；`preview` 保留开发过程提交。日常开发在 `preview`，按进度 squash 到 `master`。
- 提交前运行 `npm run typecheck` 与 `npm run build`；不要把 `server/data/eika-bill.db`、上传文件或临时脚本提交进去。
