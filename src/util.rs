use chrono::{TimeZone, Utc};

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn iso_from_ms(ms: i64) -> String {
    match Utc.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
        None => "1970-01-01T00:00:00.000Z".to_string(),
    }
}

pub fn now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn to_cents(amount: f64) -> i64 {
    (amount * 100.0).round() as i64
}

pub fn cents_to_amount(cents: i64) -> f64 {
    cents as f64 / 100.0
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn normalize_key(value: &str) -> String {
    value
        .trim()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// 最大余数法分摊金额（分），保证合计精确等于 total_cents
pub fn allocate_cents(total_cents: i64, weights: &[f64]) -> Vec<i64> {
    if weights.is_empty() {
        return Vec::new();
    }
    let mut total_weight: f64 = weights.iter().map(|w| w.max(0.0)).sum();
    let mut normalized: Vec<f64> = weights.iter().map(|w| w.max(0.0)).collect();
    if total_weight <= 0.0 {
        normalized = vec![1.0; weights.len()];
        total_weight = normalized.len() as f64;
    }
    let mut result: Vec<i64> = normalized
        .iter()
        .map(|w| ((total_cents as f64 * *w) / total_weight + 1e-9).floor() as i64)
        .collect();
    let allocated: i64 = result.iter().sum();
    let mut order: Vec<(usize, f64)> = normalized
        .iter()
        .enumerate()
        .map(|(index, w)| {
            let exact = (total_cents as f64 * *w) / total_weight;
            let floor = (exact + 1e-9).floor();
            (index, exact - floor)
        })
        .collect();
    order.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    let mut leftover = total_cents - allocated;
    let mut cursor = 0usize;
    while leftover > 0 && !order.is_empty() {
        let target = order[cursor % order.len()].0;
        result[target] += 1;
        leftover -= 1;
        cursor += 1;
    }
    if leftover < 0 {
        let mut over = -leftover;
        let mut idx = 0usize;
        while over > 0 && idx < result.len() {
            if result[idx] > 0 {
                result[idx] -= 1;
                over -= 1;
            }
            idx += 1;
        }
    }
    result
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

pub fn parse_json_array<T: serde::de::DeserializeOwned>(raw: Option<&str>) -> Vec<T> {
    match raw {
        Some(s) if !s.is_empty() => serde_json::from_str::<Vec<T>>(s).unwrap_or_default(),
        _ => Vec::new(),
    }
}
