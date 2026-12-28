# EikaBill ID 规范（雪花算法）

## 适用范围

EikaBill 中所有业务实体主键统一采用雪花算法生成的**十进制字符串 ID**（最长 19 位，仅含数字），包括：

- 系统用户 `users.id`
- 账本 `ledgers.id`、成员 `ledger_members.id`、分类 `ledger_categories.id`
- 账目 `bills.id`、账目内付款明细 `paymentDetails[].id`、转账 `settlements.id`
- 上传文件 `uploads.id`（同时作为 `DATA_DIR/uploads/<id>` 的文件名）、附件夹 `ledger_attachment_folders.id`

会话 `sessions.token_hash` 是随机令牌的 SHA-256 摘要，不属于实体 ID。

## 位布局

一个雪花 ID 是 63 位非负整数（最高符号位固定为 0），以十进制字符串形式存储与传输：

```
0 | timestamp (41 bit) | workerId (10 bit) | sequence (12 bit)
  |<< 22               |<< 12              |
```

| 段 | 位数 | 说明 |
| --- | --- | --- |
| `timestamp` | 41 | 毫秒时间戳，相对自定义纪元 `EPOCH = 2020-01-01T00:00:00Z`（`1577836800000`），可用约 69 年 |
| `workerId` | 10 | 机器 / 实例编号，范围 `0..1023`，由环境变量 `SNOWFLAKE_WORKER_ID` 指定，默认 `0` |
| `sequence` | 12 | 同一毫秒内的自增序号，范围 `0..4095`，每毫秒每实例最多 4096 个 ID |

计算公式：

```
id = ((timestamp - 1577836800000) << 22) | (workerId << 12) | sequence
```

## 运行约定

- ID 生成器实现见 `server/src/snowflake.ts`，`nextId()` 进程内单调递增。
- 同一毫秒序列号耗尽时，等待下一毫秒再生成。
- 检测到时钟回拨时等待时间追平（最多 2 秒）；超过阈值抛错，避免生成重复 ID。
- 多实例部署时必须为每个实例分配不同的 `SNOWFLAKE_WORKER_ID`，否则存在碰撞风险。
- 由于 ID 仅为数字字符串，天然 URL 安全、可作文件名，且对 SQLite / JavaScript / 其他语言实现都无特殊依赖。

## 兼容性与迁移

- 数据库迁移 `v9` 将旧 UUID / 整数自增主键全量转换为雪花 ID，同步重写所有外键列、JSON 内嵌 ID 与 `uploads` 磁盘文件名。
- 导入 `.ebill` 时，无论文件内 ID 是否为雪花格式，都会重新分配新雪花 ID（详见 `EBILLE_FORMAT.md`）。
