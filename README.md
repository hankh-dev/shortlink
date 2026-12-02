# shortlink

[![Swagger UI](https://img.shields.io/badge/Swagger_UI-OpenAPI_3.1-85EA2D?logo=swagger&logoColor=black)](https://hankh-dev.github.io/shortlink/)
[![CI](https://github.com/hankh-dev/shortlink/actions/workflows/ci.yml/badge.svg)](https://github.com/hankh-dev/shortlink/actions/workflows/ci.yml)
[![Deploy Swagger Pages](https://github.com/hankh-dev/shortlink/actions/workflows/swagger-pages.yml/badge.svg)](https://github.com/hankh-dev/shortlink/actions/workflows/swagger-pages.yml)
![Rust](https://img.shields.io/badge/Rust-Axum_0.8-orange?logo=rust)

`axum`, `utoipa`, `tracing`, `sqlx`(SQLite)로 구현한 **URL 단축기 및 클릭 통계 REST API** 백엔드입니다.

---

## Swagger API 문서 바로가기

- **온라인 Swagger UI (GitHub Pages)**: [https://hankh-dev.github.io/shortlink/](https://hankh-dev.github.io/shortlink/)
- **로컬 실행 시 라이브 Swagger UI**: [http://localhost:3000/swagger-ui](http://localhost:3000/swagger-ui)
- **OpenAPI 3.1 JSON 스펙**: [로컬 엔드포인트](http://localhost:3000/api-docs/openapi.json) · [정적 파일 (`docs/openapi.json`)](docs/openapi.json)

> GitHub Pages 문서는 `main` 브랜치에 푸시될 때마다 GitHub Actions가 코드(`utoipa`)에서 최신 OpenAPI 스펙을 자동 추출하여 배포합니다.

---

## 주요 기능

- **Axum 0.8 REST API**: 단축 URL 생성(랜덤 Base62 또는 커스텀 코드), 목록 검색/페이지네이션, 수정, 삭제, `307 Temporary Redirect`, 만료 처리(`410 Gone`), 헬스체크
- **클릭 통계 분석**: 누적 클릭 수, 최근 30일 일별 클릭 추이, 상위 유입 `Referer`, 최근 클릭 이벤트 로그
- **utoipa + utoipa-axum + utoipa-swagger-ui**: 라우트와 OpenAPI 3.1 스펙을 단일 진실 공급원(Single Source of Truth)으로 관리하며, `vendored` 번들로 로컬 `/swagger-ui` 즉시 제공
- **tracing + tower-http 관측성**: 모든 요청에 고유 `x-request-id`(UUID) 자동 발급·전파, 상태코드 및 지연 시간(`latency_ms`) 로깅, `#[tracing::instrument]` 스팬 추적, `pretty` / `compact` / `json` 로그 포맷 지원
- **SQLite + sqlx 자동 마이그레이션**: 별도 DB 서버 설치 없이 파일 DB 자동 생성(WAL 모드, 외래키 활성화) 및 기동 시 마이그레이션 실행

---

## 빠른 시작 (Quick Start)

```bash
# 1. 저장소 클론
git clone https://github.com/hankh-dev/shortlink.git
cd shortlink

# 2. (선택) 환경변수 파일 준비
cp .env.example .env

# 3. 서버 실행 (SQLite DB 자동 생성 및 마이그레이션 수행)
cargo run
```

서버가 실행되면 브라우저에서 [http://localhost:3000/swagger-ui](http://localhost:3000/swagger-ui)를 열어 모든 API를 바로 테스트할 수 있습니다.

### `curl` 빠른 테스트 예시

```bash
# 헬스체크
curl -i http://localhost:3000/health

# 단축 URL 생성
curl -X POST http://localhost:3000/api/v1/links \
  -H "Content-Type: application/json" \
  -d '{
    "original_url": "https://www.rust-lang.org/learn",
    "custom_code": "rust-learn",
    "expires_in_hours": 24
  }'

# 단축 URL 리다이렉트 테스트 (클릭 로그 자동 기록)
curl -i -H "Referer: https://github.com/hankh-dev/shortlink" http://localhost:3000/rust-learn

# 클릭 통계 조회
curl http://localhost:3000/api/v1/links/rust-learn/stats
```

---

## API 엔드포인트 요약

| 메서드 | 경로 | 태그 | 설명 |
|---|---|---|---|
| `GET` | `/health` | `System` | 서버 및 SQLite DB 연결 상태 확인 |
| `GET` | `/swagger-ui` | `Docs` | 라이브 Swagger UI |
| `GET` | `/api-docs/openapi.json` | `Docs` | OpenAPI 3.1 JSON 스펙 |
| `POST` | `/api/v1/links` | `Links` | 새 단축 URL 생성 |
| `GET` | `/api/v1/links` | `Links` | 단축 URL 목록 조회 (`limit`, `offset`, `search`) |
| `GET` | `/api/v1/links/{code}` | `Links` | 단축 URL 상세 조회 |
| `PATCH` | `/api/v1/links/{code}` | `Links` | 원본 URL 또는 만료 시간 수정 |
| `DELETE` | `/api/v1/links/{code}` | `Links` | 단축 URL 및 연관 클릭 로그 삭제 |
| `GET` | `/api/v1/links/{code}/stats` | `Analytics` | 일별 클릭 추이, 상위 Referer, 최근 클릭 로그 조회 |
| `GET` | `/{code}` | `Redirect` | 클릭 기록 후 원본 URL로 `307 Temporary Redirect` |

---

## 환경변수 설정

| 변수명 | 기본값 | 설명 |
|---|---|---|
| `HOST` | `127.0.0.1` | 서버 바인딩 호스트 |
| `PORT` | `3000` | 서버 포트 |
| `BASE_URL` | `http://localhost:3000` | 응답 `short_url` 생성에 사용할 외부 기준 URL |
| `DATABASE_URL` | `sqlite://data/shortlink.db` | SQLite 데이터베이스 경로 |
| `RUST_LOG` | `shortlink=debug,tower_http=debug,sqlx=warn` | `tracing` 로그 레벨 필터 |
| `LOG_FORMAT` | `pretty` | 로그 출력 형식 (`pretty`, `compact`, `json`) |

JSON 로그 포맷으로 실행하기:

```bash
LOG_FORMAT=json RUST_LOG=shortlink=info,tower_http=info cargo run
```

---

## GitHub에 올린 뒤 Swagger 문서 바로 보이게 설정하기

이 저장소에는 `.github/workflows/swagger-pages.yml`이 포함되어 있어 최초 1회 설정만으로 Swagger UI가 자동 배포됩니다.

1. GitHub에 `hankh-dev/shortlink` 저장소를 생성하고 `main` 브랜치에 푸시합니다.
   ```bash
   git init -b main
   git add .
   git commit -m "Initial commit: shortlink API with Axum, utoipa, tracing"
   git remote add origin https://github.com/hankh-dev/shortlink.git
   git push -u origin main
   ```
2. GitHub 저장소 페이지에서 **Settings → Pages → Build and deployment → Source**를 **`GitHub Actions`**로 변경합니다.
3. **Actions** 탭의 `Deploy Swagger UI to GitHub Pages` 워크플로우가 완료되면 [https://hankh-dev.github.io/shortlink/](https://hankh-dev.github.io/shortlink/)를 클릭해 Swagger UI를 바로 확인할 수 있습니다.

---

## 개발 및 검증 명령어

```bash
# 정적 OpenAPI 스펙(docs/openapi.json) 수동 갱신
cargo run --bin export-openapi -- docs/openapi.json

# 포맷 체크 / Clippy / 전체 테스트
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 프로젝트 구조

```text
.
├── .github/workflows/
│   ├── ci.yml                     # fmt, clippy, test CI
│   └── swagger-pages.yml          # OpenAPI 추출 및 GitHub Pages Swagger 자동 배포
├── docs/
│   ├── index.html                 # GitHub Pages 정적 Swagger UI
│   └── openapi.json               # 자동 생성되는 OpenAPI 3.1 스펙
├── migrations/
│   └── 20261202000001_init.sql    # SQLite 스키마 (links, clicks)
├── src/
│   ├── bin/export_openapi.rs      # DB 없이 OpenAPI JSON만 추출하는 바이너리
│   ├── handlers/                  # health, links, redirect 핸들러
│   ├── config.rs                  # 환경변수 설정
│   ├── db.rs                      # SQLite 풀 초기화 및 마이그레이션
│   ├── error.rs                   # 표준 JSON 에러 응답 & AppError
│   ├── lib.rs                     # 라이브러리 진입점 및 AppState
│   ├── main.rs                    # 서버 기동 및 Graceful Shutdown
│   ├── models.rs                  # DB 모델 및 utoipa ToSchema DTO
│   ├── routes.rs                  # OpenApiRouter 및 SwaggerUi 마운트
│   └── telemetry.rs               # tracing 구독자 및 HTTP Request ID/TraceLayer
└── tests/
    └── api_integration.rs         # 인메모리 SQLite 기반 통합 테스트
```
