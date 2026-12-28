use std::sync::{Arc, Mutex};

use eikabill_server::{app, config, db, snowflake::SnowflakeGen, state::AppState};

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
        .unwrap_or(3000);
    let data_dir = db::data_dir_from_env();
    let worker_id: u64 = std::env::var("SNOWFLAKE_WORKER_ID")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(|v| v.parse::<u64>().unwrap_or(1024))
        .unwrap_or(0);
    let snowflake = match SnowflakeGen::new(worker_id) {
        Ok(gen) => gen,
        Err(msg) => {
            eprintln!("[EikaBill] {msg}");
            std::process::exit(1);
        }
    };
    let conn = match db::open_db(&data_dir) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("[EikaBill] {msg}");
            std::process::exit(1);
        }
    };
    let db_path = data_dir.join("eika-bill.db");
    let base_path = match config::base_path_from_env() {
        Ok(value) => value,
        Err(msg) => {
            eprintln!("[EikaBill] BASE_PATH 不合法：{msg}");
            std::process::exit(1);
        }
    };
    let log_base = if base_path.is_empty() { "" } else { base_path.as_str() };
    println!("[EikaBill] 访问地址: http://localhost:{port}{log_base}/");
    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        data_dir: Arc::new(data_dir),
        snowflake: Arc::new(Mutex::new(snowflake)),
        cookie_secure: std::env::var("COOKIE_SECURE").map(|v| v == "true").unwrap_or(false),
        base_path: Arc::new(base_path),
    };
    let router = app::create_app(state);
    let addr = format!("0.0.0.0:{port}");
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[EikaBill] 监听 {addr} 失败：{e}");
            std::process::exit(1);
        }
    };
    println!("[EikaBill] SQLite: {}", db_path.display());
    if let Err(e) = axum::serve(listener, router).await {
        eprintln!("[EikaBill] 服务异常退出：{e}");
        std::process::exit(1);
    }
}
