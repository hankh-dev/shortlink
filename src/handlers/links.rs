use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{Duration, Utc};
use rand::RngExt;
use url::Url;

use crate::{
    AppState,
    error::{AppError, ErrorResponse},
    models::{
        ClickEvent, CreateLinkRequest, DailyClickCount, LinkResponse, LinkRow, LinkStatsResponse,
        ListLinksQuery, ListLinksResponse, RefererCount, UpdateLinkRequest,
    },
};

const BASE62_ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const GENERATED_CODE_LEN: usize = 7;
const MAX_CODE_GENERATION_ATTEMPTS: usize = 5;
const MAX_URL_LENGTH: usize = 2048;
const MAX_EXPIRES_IN_HOURS: i64 = 87_600; // 약 10년
const RESERVED_CODES: &[&str] = &[
    "health",
    "swagger-ui",
    "api",
    "api-docs",
    "docs",
    "metrics",
    "favicon.ico",
    "robots.txt",
];

/// 새 단축 URL 생성
#[utoipa::path(
    post,
    path = "/api/v1/links",
    tag = "Links",
    summary = "단축 URL 생성",
    description = "원본 HTTP/HTTPS URL을 짧은 코드로 변환하여 저장합니다. `custom_code`를 생략하면 7자리 Base62 랜덤 코드가 자동 발급됩니다.",
    request_body = CreateLinkRequest,
    responses(
        (status = 201, description = "단축 URL 생성 성공", body = LinkResponse),
        (status = 400, description = "잘못된 입력값 (URL 형식 오류, 유효하지 않은 코드/만료시간)", body = ErrorResponse),
        (status = 409, description = "이미 사용 중인 커스텀 코드", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state, payload), fields(custom_code = ?payload.custom_code))]
pub async fn create_link(
    State(state): State<AppState>,
    Json(payload): Json<CreateLinkRequest>,
) -> Result<(StatusCode, Json<LinkResponse>), AppError> {
    let original_url = validate_url(&payload.original_url)?;
    let now = Utc::now();
    let expires_at = parse_expires_in_hours(payload.expires_in_hours, now)?;

    let custom_code = match payload.custom_code {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                validate_code(trimmed)?;
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let inserted = if let Some(code) = custom_code {
        insert_link_row(&state, &code, &original_url, now, expires_at)
            .await
            .map_err(|err| map_insert_error(err, &code))?
    } else {
        let mut last_err = None;
        let mut created = None;

        for _ in 0..MAX_CODE_GENERATION_ATTEMPTS {
            let code = generate_random_code();
            match insert_link_row(&state, &code, &original_url, now, expires_at).await {
                Ok(row) => {
                    created = Some(row);
                    break;
                }
                Err(err) if is_unique_violation(&err) => {
                    tracing::warn!(code = %code, "generated short code collided; retrying");
                    last_err = Some(err);
                }
                Err(err) => return Err(AppError::Database(err)),
            }
        }

        match created {
            Some(row) => row,
            None => {
                return Err(last_err.map(AppError::Database).unwrap_or_else(|| {
                    AppError::Internal("failed to allocate unique code".into())
                }));
            }
        }
    };

    tracing::info!(id = inserted.id, code = %inserted.code, "created short link");

    Ok((
        StatusCode::CREATED,
        Json(inserted.into_response(&state.base_url, now)),
    ))
}

/// 단축 URL 목록 조회
#[utoipa::path(
    get,
    path = "/api/v1/links",
    tag = "Links",
    summary = "단축 URL 목록 조회",
    description = "생성된 단축 URL 목록을 최신순으로 조회합니다. `search` 파라미터로 코드 또는 원본 URL을 부분 검색할 수 있습니다.",
    params(ListLinksQuery),
    responses(
        (status = 200, description = "목록 조회 성공", body = ListLinksResponse),
        (status = 400, description = "잘못된 페이지네이션 파라미터", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state), fields(limit = ?query.limit, offset = ?query.offset, search = ?query.search))]
pub async fn list_links(
    State(state): State<AppState>,
    Query(query): Query<ListLinksQuery>,
) -> Result<Json<ListLinksResponse>, AppError> {
    let limit = query.limit.unwrap_or(20);
    let offset = query.offset.unwrap_or(0);

    if !(1..=100).contains(&limit) {
        return Err(AppError::InvalidInput(
            "limit must be between 1 and 100".to_string(),
        ));
    }
    if offset < 0 {
        return Err(AppError::InvalidInput(
            "offset must be greater than or equal to 0".to_string(),
        ));
    }

    let search_pattern = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));

    let (rows, total): (Vec<LinkRow>, i64) = if let Some(pattern) = &search_pattern {
        let total = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM links WHERE code LIKE ?1 OR original_url LIKE ?1",
        )
        .bind(pattern)
        .fetch_one(&state.db)
        .await?;

        let rows = sqlx::query_as::<_, LinkRow>(
            "SELECT id, code, original_url, click_count, created_at, expires_at \
             FROM links \
             WHERE code LIKE ?1 OR original_url LIKE ?1 \
             ORDER BY id DESC \
             LIMIT ?2 OFFSET ?3",
        )
        .bind(pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.db)
        .await?;

        (rows, total)
    } else {
        let total = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM links")
            .fetch_one(&state.db)
            .await?;

        let rows = sqlx::query_as::<_, LinkRow>(
            "SELECT id, code, original_url, click_count, created_at, expires_at \
             FROM links \
             ORDER BY id DESC \
             LIMIT ?1 OFFSET ?2",
        )
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.db)
        .await?;

        (rows, total)
    };

    let now = Utc::now();
    let items = rows
        .into_iter()
        .map(|row| row.into_response(&state.base_url, now))
        .collect();

    Ok(Json(ListLinksResponse {
        items,
        total,
        limit,
        offset,
    }))
}

/// 단축 URL 상세 정보 조회
#[utoipa::path(
    get,
    path = "/api/v1/links/{code}",
    tag = "Links",
    summary = "단축 URL 상세 조회",
    description = "단축 코드로 링크 메타데이터와 누적 클릭 수를 조회합니다.",
    params(
        ("code" = String, Path, description = "단축 URL 코드", example = "rust-learn")
    ),
    responses(
        (status = 200, description = "조회 성공", body = LinkResponse),
        (status = 404, description = "존재하지 않는 단축 코드", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state), fields(code = %code))]
pub async fn get_link(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<LinkResponse>, AppError> {
    let row = fetch_link_by_code(&state, &code).await?;
    Ok(Json(row.into_response(&state.base_url, Utc::now())))
}

/// 단축 URL 수정
#[utoipa::path(
    patch,
    path = "/api/v1/links/{code}",
    tag = "Links",
    summary = "단축 URL 수정",
    description = "기존 단축 URL의 원본 주소 또는 만료 시각을 갱신합니다.",
    params(
        ("code" = String, Path, description = "단축 URL 코드", example = "rust-learn")
    ),
    request_body = UpdateLinkRequest,
    responses(
        (status = 200, description = "수정 성공", body = LinkResponse),
        (status = 400, description = "잘못된 입력값", body = ErrorResponse),
        (status = 404, description = "존재하지 않는 단축 코드", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state, payload), fields(code = %code))]
pub async fn update_link(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(payload): Json<UpdateLinkRequest>,
) -> Result<Json<LinkResponse>, AppError> {
    let clear_expiration = payload.clear_expiration.unwrap_or(false);
    if payload.original_url.is_none() && payload.expires_in_hours.is_none() && !clear_expiration {
        return Err(AppError::InvalidInput(
            "at least one field (original_url, expires_in_hours, or clear_expiration) must be provided".to_string(),
        ));
    }
    if clear_expiration && payload.expires_in_hours.is_some() {
        return Err(AppError::InvalidInput(
            "cannot specify both clear_expiration=true and expires_in_hours".to_string(),
        ));
    }

    let existing = fetch_link_by_code(&state, &code).await?;
    let now = Utc::now();

    let next_url = match payload.original_url {
        Some(raw) => validate_url(&raw)?,
        None => existing.original_url,
    };

    let next_expires_at = if clear_expiration {
        None
    } else if let Some(hours) = payload.expires_in_hours {
        parse_expires_in_hours(Some(hours), now)?
    } else {
        existing.expires_at
    };

    let updated = sqlx::query_as::<_, LinkRow>(
        "UPDATE links \
         SET original_url = ?1, expires_at = ?2 \
         WHERE code = ?3 \
         RETURNING id, code, original_url, click_count, created_at, expires_at",
    )
    .bind(&next_url)
    .bind(next_expires_at)
    .bind(&code)
    .fetch_one(&state.db)
    .await?;

    tracing::info!(id = updated.id, code = %updated.code, "updated short link");
    Ok(Json(updated.into_response(&state.base_url, now)))
}

/// 단축 URL 삭제
#[utoipa::path(
    delete,
    path = "/api/v1/links/{code}",
    tag = "Links",
    summary = "단축 URL 삭제",
    description = "단축 URL과 연관된 모든 클릭 로그를 영구 삭제합니다.",
    params(
        ("code" = String, Path, description = "단축 URL 코드", example = "rust-learn")
    ),
    responses(
        (status = 204, description = "삭제 성공"),
        (status = 404, description = "존재하지 않는 단축 코드", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state), fields(code = %code))]
pub async fn delete_link(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<StatusCode, AppError> {
    let result = sqlx::query("DELETE FROM links WHERE code = ?1")
        .bind(&code)
        .execute(&state.db)
        .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!(
            "Short link '{code}' was not found"
        )));
    }

    tracing::info!(code = %code, "deleted short link");
    Ok(StatusCode::NO_CONTENT)
}

/// 단축 URL 클릭 통계 조회
#[utoipa::path(
    get,
    path = "/api/v1/links/{code}/stats",
    tag = "Analytics",
    summary = "클릭 통계 조회",
    description = "단축 URL의 총 클릭 수, 최근 30일 일별 클릭 추이, 상위 유입 Referer, 최근 클릭 이벤트(최대 10건)를 반환합니다.",
    params(
        ("code" = String, Path, description = "단축 URL 코드", example = "rust-learn")
    ),
    responses(
        (status = 200, description = "통계 조회 성공", body = LinkStatsResponse),
        (status = 404, description = "존재하지 않는 단축 코드", body = ErrorResponse)
    )
)]
#[tracing::instrument(skip(state), fields(code = %code))]
pub async fn get_link_stats(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<LinkStatsResponse>, AppError> {
    let row = fetch_link_by_code(&state, &code).await?;
    let link_id = row.id;
    let total_clicks = row.click_count;

    let daily_clicks = sqlx::query_as::<_, DailyClickCount>(
        "SELECT substr(clicked_at, 1, 10) AS date, COUNT(*) AS clicks \
         FROM clicks \
         WHERE link_id = ?1 \
         GROUP BY substr(clicked_at, 1, 10) \
         ORDER BY date DESC \
         LIMIT 30",
    )
    .bind(link_id)
    .fetch_all(&state.db)
    .await?;

    let top_referers = sqlx::query_as::<_, RefererCount>(
        "SELECT COALESCE(NULLIF(TRIM(referer), ''), '(direct)') AS referer, COUNT(*) AS clicks \
         FROM clicks \
         WHERE link_id = ?1 \
         GROUP BY COALESCE(NULLIF(TRIM(referer), ''), '(direct)') \
         ORDER BY clicks DESC, referer ASC \
         LIMIT 10",
    )
    .bind(link_id)
    .fetch_all(&state.db)
    .await?;

    let recent_clicks = sqlx::query_as::<_, ClickEvent>(
        "SELECT id, clicked_at, referer, user_agent \
         FROM clicks \
         WHERE link_id = ?1 \
         ORDER BY id DESC \
         LIMIT 10",
    )
    .bind(link_id)
    .fetch_all(&state.db)
    .await?;

    let now = Utc::now();
    Ok(Json(LinkStatsResponse {
        link: row.into_response(&state.base_url, now),
        total_clicks,
        daily_clicks,
        top_referers,
        recent_clicks,
    }))
}

async fn fetch_link_by_code(state: &AppState, code: &str) -> Result<LinkRow, AppError> {
    sqlx::query_as::<_, LinkRow>(
        "SELECT id, code, original_url, click_count, created_at, expires_at \
         FROM links WHERE code = ?1",
    )
    .bind(code)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Short link '{code}' was not found")))
}

async fn insert_link_row(
    state: &AppState,
    code: &str,
    original_url: &str,
    created_at: chrono::DateTime<Utc>,
    expires_at: Option<chrono::DateTime<Utc>>,
) -> Result<LinkRow, sqlx::Error> {
    sqlx::query_as::<_, LinkRow>(
        "INSERT INTO links (code, original_url, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4) \
         RETURNING id, code, original_url, click_count, created_at, expires_at",
    )
    .bind(code)
    .bind(original_url)
    .bind(created_at)
    .bind(expires_at)
    .fetch_one(&state.db)
    .await
}

fn validate_url(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_LENGTH {
        return Err(AppError::InvalidInput(format!(
            "original_url must be between 1 and {MAX_URL_LENGTH} characters"
        )));
    }

    let parsed = Url::parse(trimmed)
        .map_err(|_| AppError::InvalidInput("original_url must be a valid URL".to_string()))?;

    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::InvalidInput(
            "original_url must use http or https scheme with a valid host".to_string(),
        ));
    }

    Ok(parsed.to_string())
}

fn validate_code(code: &str) -> Result<(), AppError> {
    if !(3..=32).contains(&code.len()) {
        return Err(AppError::InvalidInput(
            "custom_code must be between 3 and 32 characters".to_string(),
        ));
    }

    if !code
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(AppError::InvalidInput(
            "custom_code may only contain ASCII letters, digits, '-' and '_'".to_string(),
        ));
    }

    if RESERVED_CODES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(code))
    {
        return Err(AppError::InvalidInput(format!(
            "custom_code '{code}' is reserved"
        )));
    }

    Ok(())
}

fn parse_expires_in_hours(
    hours: Option<i64>,
    now: chrono::DateTime<Utc>,
) -> Result<Option<chrono::DateTime<Utc>>, AppError> {
    match hours {
        None => Ok(None),
        Some(h) if (1..=MAX_EXPIRES_IN_HOURS).contains(&h) => Ok(Some(now + Duration::hours(h))),
        Some(_) => Err(AppError::InvalidInput(format!(
            "expires_in_hours must be between 1 and {MAX_EXPIRES_IN_HOURS}"
        ))),
    }
}

fn generate_random_code() -> String {
    let mut rng = rand::rng();
    (0..GENERATED_CODE_LEN)
        .map(|_| {
            let idx = rng.random_range(0..BASE62_ALPHABET.len());
            BASE62_ALPHABET[idx] as char
        })
        .collect()
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db_err) if db_err.is_unique_violation())
}

fn map_insert_error(err: sqlx::Error, code: &str) -> AppError {
    if is_unique_violation(&err) {
        AppError::Conflict(format!("Short code '{code}' is already in use"))
    } else {
        AppError::Database(err)
    }
}
