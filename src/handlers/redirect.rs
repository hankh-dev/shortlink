use axum::{
    extract::{Path, State},
    http::{HeaderMap, header},
    response::Redirect,
};
use chrono::Utc;

use crate::{
    AppState,
    error::{AppError, ErrorResponse},
    models::LinkRow,
};

const MAX_HEADER_VALUE_LEN: usize = 512;

/// 단축 URL 리다이렉트 및 클릭 기록
#[utoipa::path(
    get,
    path = "/{code}",
    tag = "Redirect",
    summary = "원본 URL로 리다이렉트",
    description = "유효한 단축 코드로 접속하면 클릭 이벤트(시각, Referer, User-Agent)를 기록하고 원본 URL로 `307 Temporary Redirect` 응답을 반환합니다.",
    params(
        ("code" = String, Path, description = "단축 URL 코드", example = "rust-learn")
    ),
    responses(
        (status = 307, description = "원본 URL로 임시 리다이렉트 (`Location` 헤더 포함)"),
        (status = 404, description = "존재하지 않는 단축 코드", body = ErrorResponse),
        (status = 410, description = "만료된 단축 링크", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state, headers), fields(code = %code))]
pub async fn redirect_to_original(
    State(state): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> Result<Redirect, AppError> {
    let row = sqlx::query_as::<_, LinkRow>(
        "SELECT id, code, original_url, click_count, created_at, expires_at \
         FROM links WHERE code = ?1",
    )
    .bind(&code)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Short link '{code}' was not found")))?;

    let now = Utc::now();
    if row.is_expired(now) {
        return Err(AppError::Expired(format!(
            "Short link '{code}' has expired"
        )));
    }

    let referer = extract_header(&headers, header::REFERER);
    let user_agent = extract_header(&headers, header::USER_AGENT);

    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO clicks (link_id, clicked_at, referer, user_agent) \
         VALUES (?1, ?2, ?3, ?4)",
    )
    .bind(row.id)
    .bind(now)
    .bind(&referer)
    .bind(&user_agent)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE links SET click_count = click_count + 1 WHERE id = ?1")
        .bind(row.id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    tracing::info!(
        link_id = row.id,
        code = %row.code,
        target = %row.original_url,
        referer = ?referer,
        "redirected short link"
    );

    Ok(Redirect::temporary(&row.original_url))
}

fn extract_header(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(MAX_HEADER_VALUE_LEN).collect())
}
