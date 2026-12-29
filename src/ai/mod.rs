//! AI 领域：OpenAI 兼容客户端（`client`）、模型配置与权限（`models`）、
//! 对话上下文（`context`）、系统提示词（`prompt`）、工具集（`tools`）与对话循环（`chat`）。
//! HTTP 处理器在 `crate::api::ai`。
//!
//! 设计约束（面向 9B 级本地模型）：
//! - 模型只负责理解语言与选择工具；金额、统计、余额、均摊全部由后端计算；
//! - 写操作只生成「账目草稿卡片」，用户在界面上确认后走现有 REST 接口落库；
//! - 所有工具按当前登录用户的账本权限执行；指定账本的会话不能跨账本访问；
//! - 最后一条用户消息可附带一张图片（支持视觉的模型直接在小票 / 截图上识图并调用草稿工具）。

pub mod chat;
pub mod client;
pub mod context;
pub mod models;
pub mod prompt;
pub mod tools;
