use std::sync::{Arc, Mutex};

use eikabill_server::{app, config, db, snowflake::SnowflakeGen, state::AppState};
use tracing_subscriber::EnvFilter;

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

#[tokio::main]
async fn main() {
    init_tracing();
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
        .unwrap_or(8101);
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
            tracing::error!(error = %msg, "雪花 ID 生成器初始化失败");
            std::process::exit(1);
        }
    };
    let conn = match db::open_db(&data_dir) {
        Ok(c) => c,
        Err(msg) => {
            tracing::error!(error = %msg, "数据库初始化失败");
            std::process::exit(1);
        }
    };
    let db_path = data_dir.join("eika-bill.db");
    let base_path = match config::base_path_from_env() {
        Ok(value) => value,
        Err(msg) => {
            tracing::error!(error = %msg, "BASE_PATH 不合法");
            std::process::exit(1);
        }
    };
    let log_base = if base_path.is_empty() {
        ""
    } else {
        base_path.as_str()
    };
    tracing::info!(port, base_path = %log_base, "EikaBill 启动");
    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        data_dir: Arc::new(data_dir),
        snowflake: Arc::new(Mutex::new(snowflake)),
        cookie_secure: std::env::var("COOKIE_SECURE")
            .map(|v| v == "true")
            .unwrap_or(false),
        base_path: Arc::new(base_path),
        login_limiter: Arc::new(eikabill_server::auth::LoginLimiter::new()),
    };
    let router = app::create_app(state);
    let addr = format!("0.0.0.0:{port}");
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(%addr, error = %e, "监听地址失败");
            std::process::exit(1);
        }
    };
    tracing::info!(sqlite = %db_path.display(), "SQLite 已就绪");
    if let Err(e) = axum::serve(listener, router).await {
        tracing::error!(error = %e, "服务异常退出");
        std::process::exit(1);
    }
}
