use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use utoipa::ToSchema;

/// 표준 JSON 에러 응답 본문
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErrorResponse {
    /// 기계 판독 가능한 에러 코드
    #[schema(example = "NOT_FOUND")]
    pub code: String,
    /// 사람이 읽을 수 있는 에러 설명
    #[schema(example = "Short link 'abc1234' was not found")]
    pub message: String,
}

/// 애플리케이션 도메인 및 인프라 에러
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    InvalidInput(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Conflict(String),

    #[error("{0}")]
    Expired(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = match &self {
            AppError::InvalidInput(msg) => {
                tracing::warn!(error_code = "INVALID_INPUT", message = %msg, "bad request");
                (StatusCode::BAD_REQUEST, "INVALID_INPUT", msg.clone())
            }
            AppError::NotFound(msg) => {
                tracing::warn!(error_code = "NOT_FOUND", message = %msg, "resource not found");
                (StatusCode::NOT_FOUND, "NOT_FOUND", msg.clone())
            }
            AppError::Conflict(msg) => {
                tracing::warn!(error_code = "CONFLICT", message = %msg, "resource conflict");
                (StatusCode::CONFLICT, "CONFLICT", msg.clone())
            }
            AppError::Expired(msg) => {
                tracing::info!(error_code = "LINK_EXPIRED", message = %msg, "link expired");
                (StatusCode::GONE, "LINK_EXPIRED", msg.clone())
            }
            AppError::Database(err) => {
                tracing::error!(error = %err, "database query failed");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "An internal database error occurred".to_string(),
                )
            }
            AppError::Internal(err) => {
                tracing::error!(error = %err, "internal server error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "An internal server error occurred".to_string(),
                )
            }
        };

        let body = ErrorResponse {
            code: code.to_string(),
            message,
        };

        (status, Json(body)).into_response()
    }
}
