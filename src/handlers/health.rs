use axum::{Json, extract::State};

use crate::{AppState, error::AppError, models::HealthResponse};

/// 서버 및 SQLite 데이터베이스 헬스체크
#[utoipa::path(
    get,
    path = "/health",
    tag = "System",
    summary = "서버 헬스체크",
    description = "API 서버 가동 상태와 SQLite 데이터베이스 연결 정상 여부를 확인합니다.",
    responses(
        (status = 200, description = "서버 및 DB 정상 동작 중", body = HealthResponse),
        (status = 500, description = "DB 연결 오류", body = crate::error::ErrorResponse)
    )
)]
#[tracing::instrument(skip(state))]
pub async fn health_check(State(state): State<AppState>) -> Result<Json<HealthResponse>, AppError> {
    sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.db)
        .await?;

    Ok(Json(HealthResponse {
        status: "ok".to_string(),
        database: "connected".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }))
}
