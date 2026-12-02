pub mod config;
pub mod db;
pub mod error;
pub mod handlers;
pub mod models;
pub mod routes;
pub mod telemetry;

use sqlx::SqlitePool;

/// Axum 핸들러 간 공유되는 애플리케이션 상태
#[derive(Debug, Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub base_url: String,
}

impl AppState {
    pub fn new(db: SqlitePool, base_url: impl Into<String>) -> Self {
        Self {
            db,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }
}
