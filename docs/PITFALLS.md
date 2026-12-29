# EikaBill 开发踩坑与长期约束

> 只记录长期有效、容易再次踩到的坑与实现约束；当前进度/验证证据见 [PROGRESS.md](./PROGRESS.md)，完整规则见 [STANDARDS.md](./STANDARDS.md)。

## 构建与工程

- **前端必须先构建**：`web/dist` 由根 `build.rs` 编译期内嵌进 Rust 二进制。改了前端却没 `cd web && npm run build`，Rust 编出来的仍是旧页面；构建时找不到 `web/dist/index.html` 会 panic。
- **npm 脚本只在前端目录**：根目录已无 `package.json` / workspaces；`web/package.json` 的 `typecheck` / `build` 只处理前端，后端一律在仓库根用 `cargo`。`web/package-lock.json` 含跨平台可选包（如 `@rolldown/binding-linux-*`），如出现无关大改，先确认是否本机 npm 版本重写造成，不要随手提交。
- **Rust 测试需要前端产物**：`cargo test` 前先 `cd web && npm run build`，确保 `web/dist` 存在且不是旧版本。
- **镜像构建顺序**：Dockerfile 三阶段（node 24 构建 `web/` → rust 编译根 crate 内嵌二进制 → debian-slim 运行），运行镜像只保留二进制，不含源码/Node。
- **部署前缀 `BASE_PATH`**：默认 `/ebill`，前端构建用相对 base + 后端注入 `<base href="/ebill/">`，API 在 `/ebill/api/*`、Cookie Path 为 `/ebill`；`BASE_PATH=/` 时挂根路径（`/api/*`），根路径始终保留 `GET /api/health`。反向代理必须**原样转发整个 `/ebill/`（含 `/ebill/api/*`）且 `proxy_pass` 结尾不要加 `/`**；只代理页面而不保留前缀会导致登录/接口 404。

## 数据库与 Rust 后端

- **rusqlite 锁**：连接是 `Arc<Mutex<Connection>>`；不要在持锁期间做 ZIP 解压/压缩、argon2 / scrypt 校验、文件流等重活（放 `spawn_blocking` 并在锁外完成）；锁中毒用 `unwrap_or_else(|e| e.into_inner())`。
- **schema 版本与迁移**：`db.rs` 的 `migrate()` 按 `MIGRATIONS` 里的 `version` 递增顺序应用迁移，每条在单事务内执行 SQL + 写 `user_version` + 写 `schema_migrations` 记录，失败整体回滚；全新库（`user_version=0`）应用 v9 基线，已有库对 `version <= user_version` 的迁移**只补记记录、不重跑 SQL**（避免动生产结构）；`user_version < 9` 拒绝启动并提示先用 v0.2.0（Node 版）迁移，`> 最新` 也拒绝启动（防止旧程序打开新库）。改 schema 必须新增 `migrations/NNNN_*.sql` 并在 `MIGRATIONS` 登记递增 `version`，**不要改 `0001_baseline_v9.sql` 的语义**；已应用迁移的 checksum 与文件不一致只会告警，不要依赖它兜底。
- **SQLite 重建表需关闭外键**：SQLite 不能在事务内切换 `PRAGMA foreign_keys`；涉及重建表 / 删除被引用旧表的迁移（如 v11 把扁平 `ai_models` 合并为供应商 + 模型）必须在事务外先关外键，迁移完成后恢复原状态并执行 `PRAGMA foreign_key_check`（有结果即报错）。`migrate()` 已统一包装这一流程。
- **v11 模型→供应商数据映射**：旧 v10 模型按（`owner_id`、`base_url`、`visibility`、`enabled`、`api_key`、共享用户集合）签名分组合并为 `ai_providers`（id 为 `'p' || MIN(模型 id)`），**旧模型 ID 保持不变**，这样 `ai_user_prefs.default_model_id`、旧接口返回的 `id` 与前端缓存仍然有效；会话 / 模型请求一律通过模型所属供应商取地址与密钥。
- **推理参数注入顺序**：上游请求体先写基础字段 → 再合并本次推理等级的 `reasoningMapping`（顶层补丁）→ 最后合并模型级 `extraBody`（`extraBody` 优先级最高）；不要再恢复「模型关闭推理就写死 `reasoning_effort: none`」的旧逻辑——旧模型兼容由迁移生成的 `reasoningMapping.off = {"reasoning_effort":"none"}` 表达，未配置推理等级的模型不发送任何推理参数。
- **推理等级是动态标签，不要限定固定枚举**：`reasoningLevels` 允许模型自定义等级名（保留用户输入顺序，校验 1~24 字符、不含空白 / 控制字符、最多 12 个）；不同模型可能只支持部分等级（如仅 `none` / `low` / `high` 或带 `xhigh`），向不支持的模型传递错误等级会被上游拒绝，因此对话请求的 `reasoningLevel` 必须校验在模型已配置列表内，前端新增 / 编辑模型用动态标签输入，展示自定义等级时 `te()` 判断翻译键是否存在并回退原始标签，不要直接 `t('aiModels.reasoning.' + level)`。
- **上下文预算**：按模型 `contextWindow − maxOutputTokens` 计算输入字符预算并 clamp 到 2000~60000（1 token ≈ 1 字符保守估算）；图片/工具消息不受 `supportsVision` 旧字段影响，视觉能力由 `inputTypes` 是否包含 `image` 推导。
- **密码哈希兼容**：新哈希为 argon2id PHC（`$argon2id$...`，校验兼容 `{argon2}` 前缀）；旧 `scrypt$<salt base64url>$<hash base64url>`（N=16384,r=8,p=1,keylen=64，base64url 无填充）只保留校验，必须继续兼容 Node 夹具（测试里有固定夹具，别改参数）；仅**成功登录**后升为 argon2id，写回用 `WHERE id = ? AND password_hash = ?` 防并发覆盖。
- **雪花 ID**：十进制字符串（41 位毫秒时间戳自 2020-01-01 + 10 位 `SNOWFLAKE_WORKER_ID` + 12 位序列）；时钟回拨最多等 2 秒；多实例必须不同 worker id；导入 `.ebill` 时所有实体重新分配本系统雪花 ID。
- **金额**：库内一律「分」整数；最大余数法分摊保证合计精确（`money.rs::allocateCents`）；接口以元传输，前端显示两位小数；不要引入浮点金额运算。
- **`.ebill` 导入决策**：matched 行必须同时登记 `incoming:<i>` 与 `existing:<id>` 映射；保留/覆盖/删除决策要同步维护实体映射，否则引用会缺失；`replace` 下仅现有记录默认建议 `drop`、`merge` 默认 `keep`；保留的账目若引用被删成员/分类/附件必须拒绝并给明确提示。
- **导入事务与临时文件**：导出先写临时 `.ebill` 再流式响应并清理；导入先落临时文件再解析；数据库写入与决策应用走事务，失败回滚并清理临时文件。
- **所有权绑定唯一约束**：`ledger_members(ledger_id, user_id)` 唯一；绑定新所有者时先插入再原子切换，清理其他成员的 owner 角色和同用户绑定，否则 409/500。
- **权限失败语义**：非成员访问账本返回 404 `LEDGER_NOT_FOUND`（不泄露存在性）；权限不足返回 403 `FORBIDDEN`；导入接口对非所有者目标按历史行为返回 400，不要"顺手统一"成 403 破坏存量契约。
- **API 对照脚本**：`web/scripts/api-parity.mjs`（`cd web && npm run test:parity`）依赖隔离副本 `TEST_DB` 与 `BASE`，不要指向真实 `data/`；脚本 108 项断言覆盖导入/导出/权限边界。
- **静态资源**：`src/embedded.rs` 负责内嵌资源与缓存头（`/assets/*` 长缓存，`index.html` 不缓存）；新增静态路径需同时更新路由与缓存策略。

## 前端（Vue / Naive UI）

- **组件自动引入只覆盖模板**：模板里写 `<n-card>` 自动解析；`h()` 渲染函数里用到的组件、`useMessage/useDialog/useNotification`、`FormRules/FormInst` 必须手动从 `naive-ui` import；`components.d.ts` 生成入库、不要手改。
- **中文输入法回车**：账目/表单输入用 IME 选词回车不能触发提交——判断 `e.isComposing` 或监听 composition 事件；项目已有全局与页面级处理，沿用不要绕过。
- **NLayout 滚动**：`n-layout` 内部 `.n-layout-scroll-container` 需要 `height:100%` 且父级 flex 列，否则整页滚动或高度异常；账本详情页宽屏是固定统计区 + 时间线内部滚动。
- **NInputNumber 可空**：绑定值类型 `number | null`，清空后直接 `.toFixed()` 会报错；提交前判空。
- **NList 行内操作**：`#suffix` 容易被主内容压扁，行内操作优先整行 flex + 固定 `flex-shrink:0`（`.row-actions` 规范）。
- **Naive 浮层与样式**：主题统一经 `themeOverridesFor()` / `cssVarsFor()`，不要用 `:deep` 覆盖 Naive 内部类改颜色；`NDataTable`/弹窗等浮层在窄屏需测横向滚动/全屏；下拉/popconfirm 用真实鼠标事件测试（无头 Chrome 需 `--no-sandbox`）。
- **主题切换**：`theme.ts` + `style.css` 默认变量 + `index.html` 内联防闪烁脚本三者保持一致；改色只动 `theme.ts` 与默认变量，组件只消费 `var(--eb-*)` / `var(--n-*)`。
- **i18n**：`zh-CN.ts` 与 `en.ts` 键结构必须对等；新增文案同时补两种语言，否则缺键回退/编译报错；日期/金额格式化跟随 locale 但不能改变接口数值。
- **类型位置**：目前实体/权限/分摊类型大量在 `web/src/mock/ledgers.ts`，`web/src/api/*.ts` 也各有一份；改动接口字段时全局搜引用同步（整改目标是集中 `api/types.ts`）。
- **大列表**：差异预览全量渲染 DOM，账目上千会卡（已知待改进）；列表类新功能优先分页/虚拟列表。
- **图片/附件预览**：上传走 base64 JSON（≤10MB），图片用 `NImage`、PDF 内嵌、文本直读、其他走深色预览面板；附件 URL 需登录会话才能打开（新窗口打开依赖 Cookie）。
- **模板事件回调显式标注类型**：`n-select` / `n-tree-select` 的 `@update:value`、`n-dropdown` / 菜单的 `@select` 回调参数在模板里不标类型会成隐式 any；平时增量缓存命中不报，`vue-tsc -b` 干净重建时报 TS7006。统一写成 `(id: string | number | null) => ...` 或 `(v: string | number | null) => ...`。
- **干净类型检查先清增量缓存**：`npm run typecheck` 走 `vue-tsc -b`，缓存位于 `web/node_modules/.tmp/tsconfig.*.tsbuildinfo`；改过类型/自动引入或怀疑缓存过期时先 `rm -f web/node_modules/.tmp/tsconfig.*.tsbuildinfo` 再跑，避免“本机通过、干净环境失败”。

## AI 模型与助手（2026-12-29）

- **OpenAI 兼容关闭深度思考用 `reasoning_effort: "none"`**：LM Studio 下的 Qwen3.5 等混合推理模型默认会输出长思考链，`chat_template_kwargs.enable_thinking=false` 在 LM Studio 无效；请求体仅在 `reasoning == false` 时带 `reasoning_effort: "none"`，开启深度思考时不带该字段；模型特有参数走 `extra_body`（JSON 对象，顶层覆盖请求体）。
- **reqwest 必须 `.no_proxy()`**：本机 LM Studio 监听 `127.0.0.1:1234` 而环境有 `HTTP_PROXY`，不关闭代理会连到代理失败；同时 `reqwest` 用 `rustls-no-provider` 时须先 `rustls::crypto::ring::default_provider().install_default()`（`init_crypto()` 幂等调用），否则首次 HTTPS 请求会 panic。
- **模型响应不回归结构化**：小参数模型（如 `qwen/qwen3.5-9b`）常不调用 `suggest_bill_draft` 而直接写文字草稿，或输出 Markdown `**` / `#`。系统提示词明确「必须先调用 `suggest_bill_draft` 工具…不要用文字自己写草稿代替工具调用」「纯文本、不要输出 Markdown 标记、列表每行以「- 」开头」；前端 `formatReply` 再做轻量清理兜底。改提示词后用真实模型复测 3 次以上确认稳定返回卡片。
- **`v-if` + `:show` 弹窗必须 `watch(..., { immediate: true })`**：`BillFormModal` 在助手页以 `v-if="billLedger"` 挂载后 `show` 已经是 `true`，非 immediate 的 watch 不会触发，表单空白；加 immediate 后 `preset` 正确预填。
- **`n-upload` 包 `n-button` 会撑满整行**：助手输入区需 `.composer-upload { display: inline-flex; width: auto; flex-shrink: 0 }`，发送按钮 `.composer-send { flex-shrink: 0 }`，否则输入框被挤没。
- **模板编译错误定位**：`<n-el v-else>` 内混用 `<template v-if>` 会报 “Element is missing end tag / Invalid end tag”，而 `vue-tsc` 可能只报一堆 TS6133 未使用变量；怀疑模板问题时用 `node -e` 调 `@vue/compiler-sfc` 的 `parse` / `compileTemplate` 直接定位。`v-else` 分支包内容用 `<template v-else><n-el>…</n-el></template>`。
- **AI 草稿只返回卡片、不落库**：`suggest_bill_draft` 是只读计算（仍会校验写权限），保存统一走账目创建接口；卡片预填用 `BillFormModal` 的 `preset`，避免在助手页重写整套表单校验。
- **AI 设置弹窗统一用 `SettingsModal` + `ai-form.css`**：新建 / 编辑供应商与模型弹窗共用 `components/ai/SettingsModal.vue` 外壳（头尾固定、正文滚动、右上角启用开关、底部错误条）与 `components/ai/ai-form.css`（`.ai-form` / `.ai-*` 命名空间），不要再在单个弹窗里重写弹窗外壳或两列栅格；新增字段直接按 `.ai-section` 分组 + 横向行。
- **Naive 横向表单的必填星号**：`n-form-item` 用 `#label` 插槽时 Naive 的必填星号总排在插槽内容之后（会变成「标签 ⓘ *」）。统一 `label-placement="left"` + `:show-require-mark="false"`，由 `FieldLabel` 自绘星号并为非必填字段保留占位，保证所有标签文字左缘对齐；`n-form-item` 的左右网格由 `label-width` 控制（当前 148px）。
- **AI 表单控件宽度统一与开关靠右**：模型 / 供应商弹窗的控制列统一为整行宽度，不要再用窄宽度容器（如旧的 `.ai-field-narrow`）——数字输入加 `:show-button="false"` 走整宽并保留后缀（`tokens`）；输入类型用 `.ai-choice-grid` 等分复选卡片，注意 Naive 的 `n-checkbox-group` 在表单空白列（flex）里会按内容收缩，需补 `.ai-form .n-checkbox-group { width: 100% }` 否则等分网格会退化成单列 88px；推理等级用 `.ai-tags-field` 整行输入框外壳；开关行用 `.ai-switch-row` 靠右缘对齐，与各输入框右缘同线。
- **模型不再配置默认推理等级**：`ModelFormModal` 不展示也不提交 `defaultReasoningLevel`（后端为兼容仍接受该字段，未传时自动按 `off` / `none` / 首个等级推断，`AiModel.defaultReasoningLevel` 仅作响应兼容保留）；助手页推理等级选择器只列模型配置的等级，模型切换或当前值失效时默认选 `off` / `none` / 首个等级，对话请求显式传入 `reasoningLevel`，不要再加回「默认（…）」占位项或依赖模型默认等级。
- **弹窗长表单的测试结果放在正文**：模型弹窗的「连接测试」独立成正文底部面板（状态 + 分项检查紧邻按钮），不要塞回 footer，否则测试结果会顶动底部按钮与弹窗高度。

## 测试与本机环境

- **测试隔离**：后端测试用临时 `DATA_DIR`（不要碰 `data/`）；回归脚本用独立副本库与独立端口。
- **本地开发路径**：先 `cd web && npm run build`，再 `cargo run --release`（后端 8101，默认 `BASE_PATH=/ebill`）+ `cd web && npm run dev`（前端 http://localhost:5173/ebill/，Vite 把 `/ebill/api` 代理到 8101）；首次创建账号自动成为管理员。需要根路径联调时后端用 `BASE_PATH=/ cargo run --release`。
- **数据目录默认值**：`DATA_DIR` 未设置时默认仓库根下 `data/`（已从 `server/data` 调整）；旧的本地数据需显式 `DATA_DIR=...` 或手动移动目录。
- **Node 版本**：本机 Node 在 `~/.local/bin`（非 brew 安装），如命令找不到先确认 `PATH`。
- **No Docker 本机**：本机 macOS 无 Docker 时无法本地验证 `docker build`；只改文档/代码时不要声称镜像已验证，部署验证需在有 Docker 的宿主机进行并回写 `PROGRESS.md`。
