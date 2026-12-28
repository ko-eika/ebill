use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::error::{ApiError, ApiResult};

/// 区分 JSON 字段缺省（Absent）与显式 null（Null）
#[derive(Debug, Clone, Default)]
pub enum Nullable<T> {
    #[default]
    Absent,
    Null,
    Value(T),
}

impl<T> Nullable<T> {
    pub fn is_present(&self) -> bool {
        !matches!(self, Nullable::Absent)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Nullable<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NullableVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for NullableVisitor<T> {
            type Value = Nullable<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any value or null")
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Nullable::Null)
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Nullable::Null)
            }
            fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
                T::deserialize(d).map(Nullable::Value)
            }
            fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Nullable::Value)
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                T::deserialize(de::value::StrDeserializer::<E>::new(v)).map(Nullable::Value)
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                T::deserialize(de::value::BoolDeserializer::<E>::new(v)).map(Nullable::Value)
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                T::deserialize(de::value::I64Deserializer::<E>::new(v)).map(Nullable::Value)
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                T::deserialize(de::value::U64Deserializer::<E>::new(v)).map(Nullable::Value)
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                T::deserialize(de::value::F64Deserializer::<E>::new(v)).map(Nullable::Value)
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
                T::deserialize(de::value::SeqAccessDeserializer::new(seq)).map(Nullable::Value)
            }
        }
        deserializer.deserialize_any(NullableVisitor(std::marker::PhantomData))
    }
}

pub fn parse_json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> ApiResult<T> {
    if bytes.is_empty() {
        return Err(ApiError::validation("", "请求体不能为空"));
    }
    serde_json::from_slice::<T>(bytes).map_err(|e| {
        let path = e
            .to_string()
            .split(" at line ")
            .next()
            .unwrap_or("")
            .to_string();
        ApiError::validation(&path, "参数格式不正确")
    })
}

pub fn trim_required(value: &str, path: &str, message: &str) -> ApiResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(ApiError::validation(path, message));
    }
    Ok(v.to_string())
}

pub fn check_len(
    value: &str,
    path: &str,
    min: usize,
    max: usize,
    min_msg: &str,
    max_msg: &str,
) -> ApiResult<()> {
    let len = value.chars().count();
    if len < min {
        return Err(ApiError::validation(path, min_msg));
    }
    if len > max {
        return Err(ApiError::validation(path, max_msg));
    }
    Ok(())
}

pub fn validate_username(value: &str) -> ApiResult<String> {
    let v = value.trim();
    check_len(
        v,
        "username",
        2,
        32,
        "用户名至少 2 个字符",
        "用户名最多 32 个字符",
    )?;
    if !v
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return Err(ApiError::validation(
            "username",
            "用户名只能包含字母、数字、下划线或短横线",
        ));
    }
    Ok(v.to_string())
}

pub fn validate_password(value: &str, path: &str) -> ApiResult<()> {
    check_len(value, path, 8, 72, "密码至少 8 位", "密码最多 72 位")
}

pub fn validate_display_name(value: &str, path: &str) -> ApiResult<String> {
    let v = value.trim();
    check_len(v, path, 1, 32, "昵称不能为空", "昵称最多 32 个字符")?;
    Ok(v.to_string())
}

pub fn validate_role(value: &str, path: &str) -> ApiResult<String> {
    match value {
        "admin" | "user" => Ok(value.to_string()),
        _ => Err(ApiError::validation(path, "角色不合法")),
    }
}

pub fn validate_permission(value: &str, path: &str) -> ApiResult<String> {
    match value {
        "read" | "write" | "admin" => Ok(value.to_string()),
        _ => Err(ApiError::validation(path, "权限不合法")),
    }
}

pub fn validate_color(value: &str, path: &str, message: &str) -> ApiResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(ApiError::validation(path, message));
    }
    if v.chars().count() > 20 {
        return Err(ApiError::validation(path, "颜色值过长"));
    }
    Ok(v.to_string())
}

pub fn validate_id(value: &str, path: &str) -> ApiResult<String> {
    let v = value.trim();
    check_len(v, path, 1, 64, "ID 不能为空", "ID 过长")?;
    Ok(v.to_string())
}

pub fn validate_date(value: &str, path: &str) -> ApiResult<String> {
    let bytes = value.as_bytes();
    let ok = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                true
            } else {
                b.is_ascii_digit()
            }
        });
    if !ok {
        return Err(ApiError::validation(
            path,
            "日期格式不正确（应为 YYYY-MM-DD）",
        ));
    }
    Ok(value.to_string())
}

pub fn validate_paid_at(value: &str, path: &str) -> ApiResult<String> {
    let bytes = value.as_bytes();
    let ok = bytes.len() == 16
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b' '
        && bytes[13] == b':'
        && bytes.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 || i == 10 || i == 13 {
                true
            } else {
                b.is_ascii_digit()
            }
        });
    if !ok {
        return Err(ApiError::validation(
            path,
            "付款时间格式不正确（应为 YYYY-MM-DD HH:mm）",
        ));
    }
    Ok(value.to_string())
}

pub fn validate_amount(value: f64, path: &str) -> ApiResult<f64> {
    if !value.is_finite() {
        return Err(ApiError::validation(path, "金额不合法"));
    }
    if value <= 0.0 {
        return Err(ApiError::validation(path, "金额需大于 0"));
    }
    if value > 1_000_000_000.0 {
        return Err(ApiError::validation(path, "金额过大"));
    }
    Ok(value)
}

pub fn validate_note(value: &str, path: &str) -> ApiResult<()> {
    if value.chars().count() > 500 {
        return Err(ApiError::validation(path, "备注最多 500 个字符"));
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AttachmentRef {
    pub id: String,
}

pub fn validate_attachments(
    list: Option<Vec<AttachmentRef>>,
    path: &str,
) -> ApiResult<Vec<AttachmentRef>> {
    let items = list.unwrap_or_default();
    if items.len() > 20 {
        return Err(ApiError::validation(path, "附件最多 20 个"));
    }
    for item in &items {
        validate_id(&item.id, "attachments.id")?;
    }
    Ok(items)
}

pub fn reject_unknown_fields(_path: &str, _message: &str) -> ApiError {
    ApiError::validation("", "没有需要更新的字段")
}
