use std::env;

/// 로그 출력 포맷
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Compact,
    Json,
}

impl LogFormat {
    fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "json" => Self::Json,
            "compact" => Self::Compact,
            _ => Self::Pretty,
        }
    }
}

/// 애플리케이션 런타임 설정
#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub base_url: String,
    pub database_url: String,
    pub log_format: LogFormat,
}

impl Config {
    /// 환경변수(`.env` 포함)에서 설정을 불러옵니다.
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();

        let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let port = env::var("PORT")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(3000);

        let default_base_url = format!("http://localhost:{port}");
        let base_url = env::var("BASE_URL")
            .unwrap_or(default_base_url)
            .trim_end_matches('/')
            .to_string();

        let database_url =
            env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://data/shortlink.db".to_string());

        let log_format = env::var("LOG_FORMAT")
            .map(|v| LogFormat::from_str_lossy(&v))
            .unwrap_or(LogFormat::Pretty);

        Self {
            host,
            port,
            base_url,
            database_url,
            log_format,
        }
    }

    /// TCP 리스너 바인딩 주소 (`HOST:PORT`)
    pub fn socket_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}
