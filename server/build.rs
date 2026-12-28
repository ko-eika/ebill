use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn content_type(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn collect(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("读取目录失败 {}：{e}", dir.display()))?
        .filter_map(|item| item.ok())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, base, out)?;
        } else if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
            let rel = path
                .strip_prefix(base)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dist = manifest_dir.join("../client/dist");
    let dist = fs::canonicalize(&dist).unwrap_or_else(|_| {
        panic!(
            "未找到前端构建产物 {}。请先执行 `npm run build -w @eikabill/client`（或根目录 `npm run build`）再编译 Rust 后端。",
            dist.display()
        )
    });
    if !dist.join("index.html").is_file() {
        panic!(
            "前端构建产物缺少 index.html：{}。请先执行 `npm run build -w @eikabill/client`。",
            dist.display()
        );
    }

    let mut files = Vec::new();
    collect(&dist, &dist, &mut files).expect("遍历前端产物失败");

    let mut code = String::new();
    code.push_str("pub struct EmbeddedAsset {\n");
    code.push_str("    pub path: &'static str,\n");
    code.push_str("    pub content_type: &'static str,\n");
    code.push_str("    pub data: &'static [u8],\n");
    code.push_str("}\n\n");
    code.push_str("pub static ASSETS: &[EmbeddedAsset] = &[\n");
    for (rel, abs) in &files {
        let abs_str = abs.to_string_lossy().replace('\\', "/");
        code.push_str(&format!(
            "    EmbeddedAsset {{ path: {:?}, content_type: {:?}, data: include_bytes!({:?}) }},\n",
            rel,
            content_type(rel),
            abs_str
        ));
    }
    code.push_str("];\n");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("assets.rs"), code).expect("写入 assets.rs 失败");
}
