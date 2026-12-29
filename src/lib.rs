//! EikaBill 后端库入口：导出各模块供 `main.rs` 与 `tests/` 使用。
//!
//! 分层：`api`（HTTP 路由、中间件与处理器）→ 领域模块 `auth` / `users` / `ledgers` /
//! `attachments` / `ebill` / `ai` → 公共基础 `db` / `models` / `permissions` /
//! `validation` / `util` / `error` / `state` / `config` / `embedded` / `snowflake`。

pub mod ai;
pub mod api;
pub mod attachments;
pub mod auth;
pub mod config;
pub mod db;
pub mod ebill;
pub mod embedded;
pub mod error;
pub mod ledgers;
pub mod models;
pub mod permissions;
pub mod snowflake;
pub mod state;
pub mod users;
pub mod util;
pub mod validation;
