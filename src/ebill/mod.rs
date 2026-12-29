//! `.ebill` 开放账本交换格式：归档解析（`archive`）、导出（`export`）、
//! 差异计划（`plan`）、导入（`import`）与交换类型（`types`）。
//! HTTP 处理器在 `crate::api::ebill`。

pub mod archive;
pub mod export;
pub mod import;
pub mod plan;
pub mod types;

pub use archive::parse_ebill_archive;

use crate::error::ApiError;

pub(crate) fn zip_err(_e: impl std::fmt::Display) -> ApiError {
    ApiError::internal()
}

pub(crate) fn fail(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(400, code, message)
}
