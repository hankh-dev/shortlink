use axum::Router;
use tower_http::cors::CorsLayer;
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};
use utoipa_swagger_ui::SwaggerUi;

use crate::{AppState, handlers, telemetry};

/// OpenAPI 3.1 문서 메타데이터 정의
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Shortlink API",
        version = env!("CARGO_PKG_VERSION"),
        description = "Rust Axum + utoipa + tracing + SQLite(sqlx) 기반의 URL 단축기 및 클릭 통계 REST API입니다.\n\n- 로컬 실행 시 `/swagger-ui`에서 직접 Try it out 테스트가 가능합니다.\n- GitHub Pages에서는 코드에서 자동 추출된 최신 OpenAPI 스펙을 바로 열람할 수 있습니다.",
        license(name = "MIT", url = "https://opensource.org/licenses/MIT"),
        contact(
            name = "hankh-dev",
            url = "https://github.com/hankh-dev/shortlink"
        )
    ),
    servers(
        (url = "http://localhost:3000", description = "로컬 개발 서버")
    ),
    tags(
        (name = "System", description = "서버 상태 및 헬스체크"),
        (name = "Links", description = "단축 URL 생성·조회·수정·삭제"),
        (name = "Analytics", description = "단축 URL 클릭 통계 및 유입 분석"),
        (name = "Redirect", description = "단축 코드 기반 원본 URL 리다이렉트")
    )
)]
pub struct ApiDoc;

fn api_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(handlers::health::health_check))
        .routes(routes!(
            handlers::links::create_link,
            handlers::links::list_links
        ))
        .routes(routes!(
            handlers::links::get_link,
            handlers::links::update_link,
            handlers::links::delete_link
        ))
        .routes(routes!(handlers::links::get_link_stats))
        .routes(routes!(handlers::redirect::redirect_to_original))
}

/// DB 연결 없이 순수 OpenAPI 스펙만 생성합니다 (`export-openapi` 바이너리 및 테스트에서 재사용).
pub fn build_openapi() -> utoipa::openapi::OpenApi {
    let (_, api) = api_router().split_for_parts();
    api
}

/// 라이브 Swagger UI, CORS, Request ID, `tracing` HTTP 로깅이 결합된 전체 Axum 라우터를 생성합니다.
pub fn build_router(state: AppState) -> Router {
    let (router, mut api) = api_router().split_for_parts();
    // 라이브 서버의 Swagger UI는 PORT 변경·배포 환경과 무관하게 현재 접속 중인 서버로 요청하도록 상대 경로("/") 사용
    api.servers = Some(vec![
        utoipa::openapi::ServerBuilder::new()
            .url("/")
            .description(Some("현재 실행 중인 서버"))
            .build(),
    ]);

    let router = router
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", api))
        .with_state(state)
        .layer(CorsLayer::permissive());

    telemetry::apply_http_tracing(router)
}
