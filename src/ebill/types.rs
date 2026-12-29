use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const EBILL_FORMAT: &str = "eikabill-ledger";
pub const EBILL_FORMAT_VERSION: i64 = 1;
pub const EBILL_APP_VERSION: &str = "0.1.0";
pub const EBILL_MAX_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillManifestFile {
    pub path: String,
    pub sha256: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillManifest {
    pub format: String,
    pub format_version: i64,
    pub app_version: String,
    pub exported_at: String,
    pub id_algorithm: String,
    pub ledger_id: String,
    pub ledger_name: String,
    pub ledger_sha256: String,
    pub files: Vec<EbillManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundUser {
    pub user_id: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillMember {
    pub id: String,
    pub name: String,
    pub role: String,
    pub permission: String,
    pub joined_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bound_user: Option<BoundUser>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillCategory {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillPaymentDetail {
    pub id: String,
    pub category_id: String,
    pub member_id: Option<String>,
    pub amount: f64,
    pub paid_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillBearerDetail {
    pub member_id: String,
    pub amount: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillBill {
    pub id: String,
    pub title: String,
    pub amount: f64,
    pub date: String,
    pub payment_details: Vec<EbillPaymentDetail>,
    pub bearer_details: Vec<EbillBearerDetail>,
    pub note: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillSettlement {
    pub id: String,
    pub from_member_id: String,
    pub to_member_id: String,
    pub amount: f64,
    pub date: String,
    pub note: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillAttachmentFolder {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillAttachment {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub mime_type: String,
    pub size: i64,
    pub sha256: String,
    pub folder_id: Option<String>,
    pub file: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillLedgerMeta {
    pub name: String,
    pub description: String,
    pub color: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EbillLedger {
    pub ledger: EbillLedgerMeta,
    pub members: Vec<EbillMember>,
    pub categories: Vec<EbillCategory>,
    pub bills: Vec<EbillBill>,
    pub settlements: Vec<EbillSettlement>,
    pub attachment_folders: Vec<EbillAttachmentFolder>,
    pub attachments: Vec<EbillAttachment>,
}

#[derive(Debug, Clone)]
pub struct ParsedEbill {
    pub manifest: EbillManifest,
    pub data: EbillLedger,
    pub archive_path: PathBuf,
}

pub type ImportDecisions = HashMap<String, HashMap<String, String>>;

#[derive(Debug, Clone)]
pub struct TargetFolder {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

pub fn mode_is_valid(mode: &str) -> bool {
    matches!(mode, "new" | "replace" | "merge")
}

/// 策略/计划中使用 Value 统一表示 summary 对象
pub type Summary = Value;
