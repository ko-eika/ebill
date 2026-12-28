include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub fn find(path: &str) -> Option<&'static EmbeddedAsset> {
    let normalized = path.trim_start_matches('/');
    ASSETS.iter().find(|asset| asset.path == normalized)
}

pub fn index() -> &'static EmbeddedAsset {
    find("index.html").expect("embedded index.html missing")
}

pub fn cache_control(path: &str) -> &'static str {
    if path == "index.html" {
        "no-cache"
    } else if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    }
}
