use serde::{Deserialize, Serialize};

use crate::util::iso_from_ms;

#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub password_hash: String,
    pub role: String,
    pub is_active: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub is_active: bool,
    pub created_at: String,
}

impl UserRow {
    pub fn to_public(&self) -> PublicUser {
        PublicUser {
            id: self.id.clone(),
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            role: self.role.clone(),
            is_active: self.is_active == 1,
            created_at: iso_from_ms(self.created_at),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LedgerRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub created_by: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct MemberRow {
    pub id: String,
    pub ledger_id: String,
    pub name: String,
    pub user_id: Option<String>,
    pub role: String,
    pub permission: String,
    pub joined_at: i64,
}

#[derive(Debug, Clone)]
pub struct MemberRowWithUser {
    pub id: String,
    pub ledger_id: String,
    pub name: String,
    pub user_id: Option<String>,
    pub role: String,
    pub permission: String,
    pub joined_at: i64,
    pub username: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CategoryRow {
    pub id: String,
    pub ledger_id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BillRow {
    pub id: String,
    pub ledger_id: String,
    pub title: String,
    pub amount_cents: i64,
    pub category_id: String,
    pub date: String,
    pub payers: String,
    pub bearer_ids: String,
    pub note: String,
    pub attachments: String,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct SettlementRow {
    pub id: String,
    pub ledger_id: String,
    pub from_member_id: String,
    pub to_member_id: String,
    pub amount_cents: i64,
    pub date: String,
    pub note: String,
    pub attachments: String,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct UploadRow {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub size: i64,
    pub path: String,
    pub uploaded_by: Option<String>,
    pub created_at: i64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LedgerAttachmentRow {
    pub ledger_id: String,
    pub upload_id: String,
    pub name: String,
    pub folder_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub upload_name: String,
    pub upload_type: String,
    pub upload_size: i64,
    pub upload_path: String,
    pub upload_uploaded_by: Option<String>,
    pub upload_created_at: i64,
    pub upload_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentJson {
    pub id: String,
    pub name: String,
    pub size: i64,
    #[serde(rename = "type")]
    pub mime_type: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberJson {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    pub role: String,
    pub permission: String,
    pub joined_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryJson {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentDetailStored {
    pub id: String,
    pub category_id: String,
    pub member_id: Option<String>,
    pub amount_cents: i64,
    pub paid_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BearerDetailStored {
    pub member_id: String,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentDetailJson {
    pub id: String,
    pub category_id: String,
    pub member_id: Option<String>,
    pub amount: f64,
    pub paid_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BearerDetailJson {
    pub member_id: String,
    pub amount: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillJson {
    pub id: String,
    pub ledger_id: String,
    pub title: String,
    pub amount: f64,
    pub date: String,
    pub payment_details: Vec<PaymentDetailJson>,
    pub bearer_details: Vec<BearerDetailJson>,
    pub note: String,
    pub attachments: Vec<AttachmentJson>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementJson {
    pub id: String,
    pub ledger_id: String,
    pub from_member_id: String,
    pub to_member_id: String,
    pub amount: f64,
    pub date: String,
    pub note: String,
    pub attachments: Vec<AttachmentJson>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerJson {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub members: Vec<MemberJson>,
    pub categories: Vec<CategoryJson>,
    pub bills: Vec<BillJson>,
    pub settlements: Vec<SettlementJson>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub const LEDGER_COLORS: [&str; 8] = [
    "#2563eb", "#0891b2", "#059669", "#d97706", "#dc2626", "#7c3aed", "#db2777", "#475569",
];

pub const DEFAULT_CATEGORIES: [(&str, &str, &str); 4] = [
    ("餐饮", "#f97316", "food"),
    ("交通", "#3b82f6", "transport"),
    ("购物", "#ec4899", "shopping"),
    ("其他", "#64748b", "other"),
];
