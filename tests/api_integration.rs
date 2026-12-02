use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shortlink::{
    AppState, db,
    models::{HealthResponse, LinkResponse, LinkStatsResponse, ListLinksResponse},
    routes,
};
use sqlx::SqlitePool;
use tower::ServiceExt;

async fn setup_test_app() -> (Router, SqlitePool) {
    let pool = db::init_in_memory_pool()
        .await
        .expect("in-memory sqlite pool should initialize");
    let state = AppState::new(pool.clone(), "http://localhost:3000");
    let app = routes::build_router(state);
    (app, pool)
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, axum::http::HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let request_body = if let Some(payload) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(payload.to_string())
    } else {
        Body::empty()
    };

    let response = app
        .clone()
        .oneshot(builder.body(request_body).unwrap())
        .await
        .unwrap();

    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json_val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            panic!(
                "expected valid JSON response, got: {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };

    (status, headers, json_val)
}

#[tokio::test]
async fn health_check_returns_ok_and_request_id_header() {
    let (app, _) = setup_test_app().await;

    let (status, headers, body) = send_json(&app, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers.contains_key("x-request-id"),
        "response must propagate x-request-id header"
    );

    let health: HealthResponse = serde_json::from_value(body).unwrap();
    assert_eq!(health.status, "ok");
    assert_eq!(health.database, "connected");
    assert_eq!(health.version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn swagger_ui_and_openapi_json_are_served() {
    let (app, _) = setup_test_app().await;

    let swagger_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/swagger-ui/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(swagger_resp.status(), StatusCode::OK);
    let html = String::from_utf8(
        swagger_resp
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(
        html.to_ascii_lowercase().contains("swagger"),
        "swagger UI HTML should contain swagger assets"
    );

    let (status, _, spec) = send_json(&app, Method::GET, "/api-docs/openapi.json", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(spec["info"]["title"], "Shortlink API");

    let paths = spec["paths"].as_object().expect("paths object must exist");
    for expected in [
        "/health",
        "/api/v1/links",
        "/api/v1/links/{code}",
        "/api/v1/links/{code}/stats",
        "/{code}",
    ] {
        assert!(
            paths.contains_key(expected),
            "OpenAPI spec is missing path: {expected}"
        );
    }
}

#[tokio::test]
async fn link_crud_and_validation_work() {
    let (app, _) = setup_test_app().await;

    // 1. 잘못된 URL 거부
    let (status, _, err_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({ "original_url": "ftp://invalid.example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err_body["code"], "INVALID_INPUT");

    // 2. 예약어 커스텀 코드 거부
    let (status, _, err_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({
            "original_url": "https://www.rust-lang.org",
            "custom_code": "swagger-ui"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err_body["code"], "INVALID_INPUT");

    // 3. 커스텀 코드 생성 성공
    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({
            "original_url": "https://www.rust-lang.org/learn",
            "custom_code": "rust-learn",
            "expires_in_hours": 24
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let created: LinkResponse = serde_json::from_value(body).unwrap();
    assert_eq!(created.code, "rust-learn");
    assert_eq!(created.short_url, "http://localhost:3000/rust-learn");
    assert_eq!(created.click_count, 0);
    assert!(!created.is_expired);
    assert!(created.expires_at.is_some());

    // 4. 중복 코드 충돌 (409)
    let (status, _, err_body) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({
            "original_url": "https://doc.rust-lang.org",
            "custom_code": "rust-learn"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(err_body["code"], "CONFLICT");

    // 5. 랜덤 코드 자동 발급 생성
    let (status, _, body) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({ "original_url": "https://docs.rs/axum" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let random_link: LinkResponse = serde_json::from_value(body).unwrap();
    assert_eq!(random_link.code.len(), 7);

    // 6. 목록 및 검색 조회
    let (status, _, body) =
        send_json(&app, Method::GET, "/api/v1/links?limit=10&offset=0", None).await;
    assert_eq!(status, StatusCode::OK);
    let list: ListLinksResponse = serde_json::from_value(body).unwrap();
    assert_eq!(list.total, 2);
    assert_eq!(list.items.len(), 2);

    let (status, _, body) = send_json(&app, Method::GET, "/api/v1/links?search=axum", None).await;
    assert_eq!(status, StatusCode::OK);
    let filtered: ListLinksResponse = serde_json::from_value(body).unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].code, random_link.code);

    // 7. 수정 (원본 URL 변경 + 만료 제거)
    let (status, _, body) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/links/rust-learn",
        Some(json!({
            "original_url": "https://doc.rust-lang.org/book/",
            "clear_expiration": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated: LinkResponse = serde_json::from_value(body).unwrap();
    assert_eq!(updated.original_url, "https://doc.rust-lang.org/book/");
    assert!(updated.expires_at.is_none());

    // 8. 삭제 및 404 확인
    let (status, _, _) = send_json(&app, Method::DELETE, "/api/v1/links/rust-learn", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, err_body) =
        send_json(&app, Method::GET, "/api/v1/links/rust-learn", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(err_body["code"], "NOT_FOUND");
}

#[tokio::test]
async fn redirect_records_clicks_and_stats_endpoint_aggregates_them() {
    let (app, _) = setup_test_app().await;

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({
            "original_url": "https://github.com/hankh-dev/shortlink",
            "custom_code": "gh-repo"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Referer 있는 요청 2회
    for _ in 0..2 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/gh-repo")
                    .header(header::REFERER, "https://news.ycombinator.com/")
                    .header(header::USER_AGENT, "ShortlinkTest/1.0")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(
            resp.headers().get(header::LOCATION).unwrap(),
            "https://github.com/hankh-dev/shortlink"
        );
    }

    // Direct 요청 1회
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/gh-repo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);

    // 통계 검증
    let (status, _, body) = send_json(&app, Method::GET, "/api/v1/links/gh-repo/stats", None).await;
    assert_eq!(status, StatusCode::OK);
    let stats: LinkStatsResponse = serde_json::from_value(body).unwrap();

    assert_eq!(stats.total_clicks, 3);
    assert_eq!(stats.link.click_count, 3);
    assert_eq!(stats.daily_clicks.len(), 1);
    assert_eq!(stats.daily_clicks[0].clicks, 3);
    assert_eq!(stats.recent_clicks.len(), 3);
    assert_eq!(stats.top_referers.len(), 2);
    assert_eq!(
        stats.top_referers[0].referer,
        "https://news.ycombinator.com/"
    );
    assert_eq!(stats.top_referers[0].clicks, 2);
    assert_eq!(stats.top_referers[1].referer, "(direct)");
    assert_eq!(stats.top_referers[1].clicks, 1);
}

#[tokio::test]
async fn expired_link_returns_gone() {
    let (app, pool) = setup_test_app().await;

    let (status, _, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/links",
        Some(json!({
            "original_url": "https://example.com",
            "custom_code": "old-link",
            "expires_in_hours": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let past = Utc::now() - Duration::hours(1);
    sqlx::query("UPDATE links SET expires_at = ?1 WHERE code = 'old-link'")
        .bind(past)
        .execute(&pool)
        .await
        .unwrap();

    let (status, _, err_body) = send_json(&app, Method::GET, "/old-link", None).await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(err_body["code"], "LINK_EXPIRED");

    let (status, _, body) = send_json(&app, Method::GET, "/api/v1/links/old-link", None).await;
    assert_eq!(status, StatusCode::OK);
    let link: LinkResponse = serde_json::from_value(body).unwrap();
    assert!(link.is_expired);
}

#[test]
fn static_docs_openapi_json_is_in_sync_with_code() {
    let expected = format!(
        "{}\n",
        routes::build_openapi()
            .to_pretty_json()
            .expect("OpenAPI serialization must succeed")
    );
    let actual = std::fs::read_to_string("docs/openapi.json")
        .expect("docs/openapi.json should exist (run `cargo run --bin export-openapi`)");
    assert_eq!(
        actual, expected,
        "docs/openapi.json is out of sync; run `cargo run --bin export-openapi -- docs/openapi.json`"
    );
}
