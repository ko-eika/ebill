# EikaBill API 一览

> 从 README 迁入的完整 REST 列表与字段说明（README 只保留面向使用者的概览）。
> 通用约定：成功响应直接返回资源；错误统一信封 `{ "error": { "code": "UNAUTHENTICATED", "message": "请先登录" } }`；账本写操作成功后返回 `{ ledger }`。

## 账本导入导出（.ebill）

> 接口基址：默认 `BASE_PATH=/ebill`，以下（含认证 / 用户 / 账本接口）表中的 `/api/...` 均相对 API 基址 `/ebill/api`（完整路径如 `/ebill/api/ledgers`）；`BASE_PATH=/` 时为 `/api/...`。根路径始终保留 `GET /api/health`。

`.ebill` 是标准 ZIP 归档（含 `manifest.json`、`ledger.json`、`files/<sha256>` 附件），包含账本全部业务数据与附件原文件，可供桌面版 / 第三方工具直接读写，详见 [`EBILLE_FORMAT.md`](./EBILLE_FORMAT.md)。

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
| GET | `/api/ledgers` | 当前用户可访问的账本列表（仅返回绑定为成员的账本；全局管理员同样不例外） |
| POST | `/api/ledgers` | 新建账本（`name` / `description?` / `color?` / `defaultCategories?`），创建者自动成为所有者并生成默认分类（餐饮 / 交通 / 购物 / 其他，可由前端按界面语言传入） |
| PATCH | `/api/ledgers/:id` | 编辑账本名称 / 说明 / 标识色（需读写及以上权限） |
| DELETE | `/api/ledgers/:id` | 删除账本及其全部数据（仅账本所有者） |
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
| GET | `/api/uploads/:id` | 读取附件文件（需登录；上传者本人或可读账本成员可访问，否则 404；账目 / 转账的附件以该 URL 展示） |
| GET | `/api/ledgers/:id/attachments` | 账本附件库：`{ folders, attachments }`（含文件夹、大小、引用次数等） |
| POST | `/api/ledgers/:id/attachments` | 向账本上传附件（base64 JSON，可带 `folderId`）；需读写及以上权限；同账本按内容 `sha256` 去重，重复时返回已有附件（`duplicate: true`） |
| PATCH | `/api/ledgers/:id/attachments/:attachmentId` | 重命名附件 / 移动到文件夹（`name?` / `folderId?`）；需所有者或账本内「管理」权限 |
| DELETE | `/api/ledgers/:id/attachments/:attachmentId` | 删除附件：同时从引用它的账目 / 转账记录中移除，并在无其他引用时清理磁盘文件；需所有者或账本内「管理」权限 |
| POST | `/api/ledgers/:id/attachment-folders` | 新建附件文件夹；需所有者或账本内「管理」权限 |
| PATCH | `/api/ledgers/:id/attachment-folders/:folderId` | 重命名附件文件夹；需所有者或账本内「管理」权限 |
| DELETE | `/api/ledgers/:id/attachment-folders/:folderId` | 删除附件文件夹（文件夹内附件移回根目录）；需所有者或账本内「管理」权限 |

**服务端权限规则**（与前端 `permissionsFor` 一致）：

- 全局管理员（`users.role = 'admin'`）：仅负责账号 / 用户管理，不自动拥有任何账本数据的查看或管理权限；只有被账本所有者绑定为成员后才按成员权限访问
- 所有者（成员 `role = 'owner'`）：账本内最高权限，查看 / 管理账目与转账 / 管理分类 / 管理成员 / 转让所有权 / 删除账本
- 成员权限 `read`：仅查看；`write`：可管理账目与转账记录、可上传附件并可关联账本已有或本人上传的附件，但不能重命名 / 移动 / 删除附件或管理附件文件夹；`admin`（管理）：额外可管理分类与附件（重命名 / 移动 / 删除 / 附件文件夹管理）
- 成员管理、所有权转让、删除账本仅账本所有者；编辑账本信息需读写及以上
- 非成员访问账本返回 404 `LEDGER_NOT_FOUND`（不暴露账本是否存在）；权限不足返回 403 `FORBIDDEN`
- 付款明细与承担明细均以「分」校验：各自金额合计必须精确等于账目金额；已选付款人的付款明细必须填写付款日期，承担人不可重复；旧版 `payers` / `bearerIds` / `bearerWeights` 数据在迁移 v8 时按原权重分摊为明细金额
