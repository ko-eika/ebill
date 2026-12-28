//! 启动配置：访问路径前缀（`BASE_PATH`）。
//!
//! 默认挂在 `/ebill` 下（与 FrpCert 的 `/frpcert` 模型一致）：
//! - 反向代理只需暴露 `/ebill/` 前缀，API 与静态资源都在该前缀下；
//! - 显式设 `BASE_PATH=/` 可挂到根路径（本地直连/本地开发）；
//! - 根路径始终保留 `GET /api/health` 供容器健康检查与直连探活。

/// 默认访问路径前缀：面板挂在 `/ebill` 下；显式设 `BASE_PATH=/` 可挂到根路径。
pub const DEFAULT_BASE_PATH: &str = "/ebill";

/// 从环境变量读取访问路径前缀：未设置或空串使用默认值 `/ebill`。
pub fn base_path_from_env() -> Result<String, String> {
    match std::env::var("BASE_PATH") {
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(DEFAULT_BASE_PATH.to_string())
            } else {
                normalize_base_path(trimmed)
            }
        }
        Err(_) => Ok(DEFAULT_BASE_PATH.to_string()),
    }
}

/// 规范化访问路径前缀（`BASE_PATH`）。
///
/// - 空串 / `/` → `""`（挂在根路径）；
/// - 否则补上前导 `/`、去掉结尾 `/`，返回形如 `/ebill` 或 `/a/b`；
/// - 只允许 `[A-Za-z0-9._~-]` 与 `/` 分隔，禁止 `//`、`.`、`..`，并且不能以 `/api` 开头
///   （根路径上的 `/api/health` 要留给容器健康检查）。
pub fn normalize_base_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return Ok(String::new());
    }
    let with_slash = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    let value = with_slash.trim_end_matches('/').to_string();
    if value.is_empty() {
        return Ok(String::new());
    }
    if value.len() > 128 {
        return Err("长度不能超过 128 个字符".into());
    }
    if value.contains("//") {
        return Err(format!("不能包含连续的 /：{raw}"));
    }
    for segment in value.split('/').skip(1) {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("路径片段不合法：{raw}"));
        }
        if !segment
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~'))
        {
            return Err(format!(
                "只能包含字母、数字与 - _ . ~（收到 {segment:?}）"
            ));
        }
    }
    if value == "/api" || value.starts_with("/api/") {
        return Err("不能以 /api 开头（与接口路径冲突）".into());
    }
    Ok(value)
}

/// 附件等以服务端拼接的绝对地址前缀：根路径部署返回空串，子路径部署返回前缀本身。
pub fn upload_url(base_path: &str, upload_id: &str) -> String {
    format!("{base_path}/api/uploads/{upload_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_base_path() {
        assert_eq!(normalize_base_path("").unwrap(), "");
        assert_eq!(normalize_base_path("   ").unwrap(), "");
        assert_eq!(normalize_base_path("/").unwrap(), "");
        assert_eq!(normalize_base_path("/ebill").unwrap(), "/ebill");
        assert_eq!(normalize_base_path("ebill").unwrap(), "/ebill");
        assert_eq!(normalize_base_path("/ebill/").unwrap(), "/ebill");
        assert_eq!(normalize_base_path(" /a/b/ ").unwrap(), "/a/b");
        assert_eq!(normalize_base_path("/panel_1.2~x").unwrap(), "/panel_1.2~x");

        for bad in [
            "/a//b",
            "/a/../b",
            "/../x",
            "/a/./b",
            "/a b",
            "/api",
            "/api/x",
            "/ebill?x",
            "/a\\b",
            "/a#b",
        ] {
            assert!(normalize_base_path(bad).is_err(), "应当拒绝 {bad:?}");
        }
        let too_long = format!("/{}", "a".repeat(128));
        assert!(normalize_base_path(&too_long).is_err());
    }

    #[test]
    fn builds_upload_urls() {
        assert_eq!(upload_url("", "abc"), "/api/uploads/abc");
        assert_eq!(upload_url("/ebill", "abc"), "/ebill/api/uploads/abc");
    }
}
