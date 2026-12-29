# `.ebill` 账本交换格式规范

`.ebill` 是 EikaBill 的开放账本交换格式：一个标准 ZIP 归档（扩展名 `.ebill`），包含账本的全部业务数据与全部附件原始文件。任何语言或工具只要按本规范读写，即可与 EikaBill 互操作（类似电子书文件与阅读器的关系）。

## 文件结构

```
<账本名称>.ebill  (ZIP)
├── manifest.json        # 包清单与校验信息（必需）
├── ledger.json          # 账本完整业务数据（必需）
└── files/
    └── <sha256>         # 附件原始字节，按 SHA-256 去重（可选，0..N 个）
```

 ZIP 使用标准 Deflate 压缩；`files/<sha256>` 不带文件扩展名，真实文件名、MIME 与大小记录于 `ledger.json` 的 `attachments` 中。

## `manifest.json`

```json
{
  "format": "eikabill-ledger",
  "formatVersion": 1,
  "appVersion": "0.1.0",
  "exportedAt": "2026-12-23T12:00:00.000Z",
  "idAlgorithm": "snowflake-2020",
  "ledgerId": "547...",
  "ledgerName": "宅基地自建房",
  "ledgerSha256": "<ledger.json 原始字节的 sha256 hex>",
  "files": [
    { "path": "files/<sha256>", "sha256": "<sha256 hex>", "size": 12345 }
  ]
}
```

| 字段 | 说明 |
| --- | --- |
| `format` | 固定 `"eikabill-ledger"` |
| `formatVersion` | 整数，当前 `1`；不兼容的结构变更时递增 |
| `appVersion` | 导出方应用版本（仅供参考） |
| `exportedAt` | ISO-8601 UTC 时间 |
| `idAlgorithm` | 固定 `"snowflake-2020"`，见 `ID_SPEC.md` |
| `ledgerId` / `ledgerName` | 导出源账本 ID 与名称（导入时可不沿用原 ID） |
| `ledgerSha256` | `ledger.json` 原始字节的 SHA-256 小写 hex，用于完整性校验 |
| `files` | 附件文件清单；`path` 固定 `files/<sha256>`，`size` 为字节数 |

## `ledger.json`

顶层字段：

```json
{
  "ledger": {
    "name": "宅基地自建房",
    "description": "",
    "color": "#2563eb",
    "createdAt": 1766000000000,
    "updatedAt": 1766000000000
  },
  "members": [],
  "categories": [],
  "bills": [],
  "settlements": [],
  "attachmentFolders": [],
  "attachments": []
}
```

### `members`

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 成员 ID（雪花 ID） |
| `name` | string | 成员名称 |
| `role` | `"owner" \| "member"` | 账本角色（导入时由导入模式重新指定所有者） |
| `permission` | `"read" \| "write" \| "admin"` | 权限 |
| `joinedAt` | number | 加入时间戳（毫秒） |
| `boundUser` | `{ userId: string, username: string }?` | 仅作信息记录，**导入不自动绑定系统用户** |

### `categories`

`id`、`name`、`color`、`icon`、`parentId`（`string | null`，引用同数组内 `id`）。

### `bills`

`id`、`title`、`amount`（元，两位小数）、`date`（`YYYY-MM-DD`）、`note`、`createdBy`（成员 ID）、`createdAt`、`updatedAt`，以及：

- `paymentDetails`: `[{ id, categoryId, memberId: string | null, amount, paidAt: string | null }]`；`memberId = null` 表示未付款；`amount` 合计必须等于 `amount`
- `bearerDetails`: `[{ memberId, amount }]`；`amount` 合计必须等于 `amount`
- `attachments`: `string[]`，元素为 `attachments[].id`

### `settlements`

`id`、`fromMemberId`、`toMemberId`、`amount`（元）、`date`、`note`、`createdBy`、`createdAt`、`updatedAt`、`attachments: string[]`。

### `attachmentFolders`

`id`、`name`、`createdAt`。

### `attachments`

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 附件 ID（雪花 ID），被 `bills[].attachments` / `settlements[].attachments` 引用 |
| `name` | string | 显示文件名（可重命名，不改变 `files/` 路径） |
| `type` | string | MIME 类型 |
| `size` | number | 字节数 |
| `sha256` | string | 原始字节 SHA-256 小写 hex，与 `manifest.files[].sha256`、`file` 一致 |
| `folderId` | string \| null | 所属文件夹 ID，引用 `attachmentFolders[].id` |
| `file` | string | `files/<sha256>` |
| `createdAt` / `updatedAt` | number | 时间戳（毫秒） |

## 校验规则（导入方必须执行）

1. 文件可解压为标准 ZIP，且包含 `manifest.json` 与 `ledger.json`。
2. `manifest.format === "eikabill-ledger"`、`manifest.formatVersion === 1`（遇到更高主版本应拒绝并提示升级）。
3. 计算 `ledger.json` 原始字节 SHA-256，与 `manifest.ledgerSha256` 一致。
4. 对 `manifest.files` 每一项：读取 `path`，校验存在性、字节数与 `size` 一致、SHA-256 与 `sha256` 一致；`ledger.json` 中每个 `attachments[].file` 必须存在于清单中。
5. 检查引用完整性：`categories[].parentId`、`bills[].paymentDetails[].categoryId / memberId`、`bills[].bearerDetails[].memberId`、`settlements[].fromMemberId / toMemberId`、`attachments[].folderId` 与 `bills[].attachments / settlements[].attachments` 必须指向本文件内存在的实体 ID；金额合计约束见上。
6. 任一校验失败应拒绝导入并给出明确错误，不写入部分数据。

## 导入模式与所有权规则（EikaBill 实现约定）

| 模式 | 行为 |
| --- | --- |
| `new` | 创建新账本；所有内部 ID 重新分配雪花 ID；当前导入人成为所有者并绑定到所选导入成员；其余成员不自动绑定系统账号 |
| `replace` | 仅允许对**当前用户为所有者**的账本执行；保留账本 ID，替换成员 / 分类 / 账目 / 转账 / 附件夹 / 附件库；所有者绑定到所选导入成员，其余成员不自动绑定 |
| `merge` | 仅允许对**当前用户为所有者**的账本执行；导入实体重新分配雪花 ID 后追加；成员按姓名复用、分类按名称+父级路径复用、附件按 sha256 复用；现有成员绑定与所有权不变 |

- 成员与系统用户账号的绑定属于本系统本地关系，不随 `.ebill` 自动迁移；导入时新成员默认不绑定。
- 覆盖 / 合并时，只允许选择所有权属于当前用户的账本（全局管理员也须为账本所有者，不能凭管理员角色覆盖）。

## 差异预览与逐条决策（EikaBill 导入向导）

EikaBill 在真正导入前提供差异计划 `POST /api/ledgers/import/plan`（raw `.ebill` body，参数 `mode` / `targetLedgerId` / `bindMemberId`），返回覆盖前/后的计数、支出总额与逐条建议决策；确认导入时通过 `X-Ebill-Decisions` 请求头（JSON 的 UTF-8 base64）提交最终决策 `decisions`。

每条决策面向**最终账本状态**：

| 决策 | 含义 |
| --- | --- |
| `keep` | 保留现有记录（导入侧对应记录不纳入） |
| `take` | 采用导入侧记录（现有无则新增，现有有则覆盖） |
| `drop` | 删除现有记录 |

`decisions` 结构：`{ [section]: { [key]: 'keep'|'take'|'drop' } }`，`section` 为 `bills` / `settlements` / `members` / `categories` / `attachmentFolders` / `attachments`，`key` 为 `incoming:<index>` 或 `existing:<id>`。服务端重新解析文件并按相同规则重建计划校验决策，不信任前端摘要；若最终账本引用了被删除的实体或删除了绑定的所有者成员，则拒绝导入并回滚（含新写入的附件文件）。

自动匹配建议：账目按 `date + amount + title`、结算按 `date + amount + fromName + toName`、成员按 `name`、分类按完整名称路径、附件夹按 `name`、附件按 `sha256`；内容相同建议 `keep`，不同建议 `take` 并标记差异字段，无匹配建议 `take`。`merge` 模式下仅现有的记录默认建议 `keep`；`replace` 模式下仅现有的记录默认建议 `drop`（最终结果默认与文件内容一致，用户可在逐条决策中改为保留）。被 `drop` 的成员、分类或附件若仍被保留的现有记录引用，导入会被拒绝并给出提示。

## 示例与互操作提示

- 第三方工具可以不修改原始字节，仅编辑 `ledger.json` 并重算 `manifest.ledgerSha256`；增删附件时同步维护 `files/` 与 `manifest.files`。
- 金额以元为单位（JSON number，最多两位小数）；若要避免浮点误差，内部建议使用整数分计算。
- 导入方应忽略未知字段，以便未来向后兼容地扩展 `formatVersion = 1`。
- 导出方若本地附件文件缺失，无法提供原始字节时应跳过该附件，并同步移除 `bills[].attachments` / `settlements[].attachments` 中对它的引用，保证导出的 `.ebill` 仍满足引用完整性；EikaBill 导出时会记录告警日志。
