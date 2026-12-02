use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// SQLite `links` 테이블 매핑 구조체
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LinkRow {
    pub id: i64,
    pub code: String,
    pub original_url: String,
    pub click_count: i64,
    pub created_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
}

impl LinkRow {
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        self.expires_at.is_some_and(|exp| exp <= now)
    }

    pub fn into_response(self, base_url: &str, now: DateTime<Utc>) -> LinkResponse {
        let is_expired = self.is_expired(now);
        let short_url = format!("{}/{}", base_url.trim_end_matches('/'), self.code);
        LinkResponse {
            id: self.id,
            code: self.code,
            short_url,
            original_url: self.original_url,
            click_count: self.click_count,
            is_expired,
            created_at: self.created_at,
            expires_at: self.expires_at,
        }
    }
}

/// 헬스체크 응답
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HealthResponse {
    #[schema(example = "ok")]
    pub status: String,
    #[schema(example = "connected")]
    pub database: String,
    #[schema(example = "0.1.0")]
    pub version: String,
}

/// 단축 URL 생성 요청
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateLinkRequest {
    /// 단축할 원본 HTTP/HTTPS URL
    #[schema(example = "https://www.rust-lang.org/learn")]
    pub original_url: String,
    /// 직접 지정할 단축 코드 (생략 시 7자리 랜덤 Base62 코드 자동 생성, 3~32자 영문/숫자/`-`/`_`)
    #[schema(example = "rust-learn")]
    pub custom_code: Option<String>,
    /// 만료까지의 시간(시간 단위, 1~87600). 생략 시 만료 없음
    #[schema(example = 24)]
    pub expires_in_hours: Option<i64>,
}

/// 단축 URL 수정 요청
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateLinkRequest {
    /// 변경할 원본 HTTP/HTTPS URL
    #[schema(example = "https://doc.rust-lang.org/book/")]
    pub original_url: Option<String>,
    /// 현재 시점 기준 새로 설정할 만료 시간(시간 단위, 1~87600)
    #[schema(example = 72)]
    pub expires_in_hours: Option<i64>,
    /// `true`일 경우 기존 만료 시각을 제거하여 무기한 링크로 변경
    #[schema(example = false)]
    pub clear_expiration: Option<bool>,
}

/// 단축 URL 응답 DTO
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LinkResponse {
    #[schema(example = 1)]
    pub id: i64,
    #[schema(example = "rust-learn")]
    pub code: String,
    #[schema(example = "http://localhost:3000/rust-learn")]
    pub short_url: String,
    #[schema(example = "https://www.rust-lang.org/learn")]
    pub original_url: String,
    #[schema(example = 42)]
    pub click_count: i64,
    #[schema(example = false)]
    pub is_expired: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
}

/// 단축 URL 목록 조회 쿼리 파라미터
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ListLinksQuery {
    /// 한 페이지에 반환할 최대 항목 수 (기본 20, 최대 100)
    #[param(example = 20, minimum = 1, maximum = 100)]
    pub limit: Option<i64>,
    /// 건너뛸 항목 수 (기본 0)
    #[param(example = 0, minimum = 0)]
    pub offset: Option<i64>,
    /// 단축 코드 또는 원본 URL 부분 검색어
    #[param(example = "rust")]
    pub search: Option<String>,
}

/// 단축 URL 목록 응답
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListLinksResponse {
    pub items: Vec<LinkResponse>,
    #[schema(example = 1)]
    pub total: i64,
    #[schema(example = 20)]
    pub limit: i64,
    #[schema(example = 0)]
    pub offset: i64,
}

/// 일별 클릭 집계 항목
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct DailyClickCount {
    /// UTC 날짜 (`YYYY-MM-DD`)
    #[schema(example = "2026-12-02")]
    pub date: String,
    #[schema(example = 15)]
    pub clicks: i64,
}

/// 유입 Referer별 클릭 집계 항목
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct RefererCount {
    #[schema(example = "https://github.com/hankh-dev/shortlink")]
    pub referer: String,
    #[schema(example = 9)]
    pub clicks: i64,
}

/// 개별 클릭 이벤트 로그
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct ClickEvent {
    #[schema(example = 101)]
    pub id: i64,
    pub clicked_at: DateTime<Utc>,
    #[schema(example = "https://github.com/hankh-dev/shortlink")]
    pub referer: Option<String>,
    #[schema(example = "Mozilla/5.0")]
    pub user_agent: Option<String>,
}

/// 단축 URL 클릭 통계 응답
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LinkStatsResponse {
    pub link: LinkResponse,
    #[schema(example = 42)]
    pub total_clicks: i64,
    /// 최근 일별 클릭 수 (최근 30일, 내림차순)
    pub daily_clicks: Vec<DailyClickCount>,
    /// 상위 유입 Referer 목록 (최대 10개)
    pub top_referers: Vec<RefererCount>,
    /// 최근 클릭 이벤트 목록 (최대 10개)
    pub recent_clicks: Vec<ClickEvent>,
}
