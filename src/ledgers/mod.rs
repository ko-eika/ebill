//! 账本领域：数据访问（`data`）与账目/转账校验计算（`rules`）。
//! HTTP 处理器在 `crate::api::ledgers`；权限判定在 `crate::permissions`。

pub mod data;
pub mod rules;
