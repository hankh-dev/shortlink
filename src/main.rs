use shortlink::{AppState, config::Config, db, routes, telemetry};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env();
    telemetry::init_tracing(config.log_format);

    let pool = db::init_pool(&config.database_url).await?;
    let state = AppState::new(pool, config.base_url.clone());
    let app = routes::build_router(state);

    let addr = config.socket_addr();
    let listener = TcpListener::bind(&addr).await?;

    tracing::info!(
        listen_addr = %addr,
        swagger_ui = %format!("http://{addr}/swagger-ui"),
        openapi_json = %format!("http://{addr}/api-docs/openapi.json"),
        "shortlink server started"
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("shortlink server shut down gracefully");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %err, "failed to install Ctrl+C handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to install SIGTERM handler");
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => tracing::info!("received Ctrl+C, initiating graceful shutdown"),
        () = terminate => tracing::info!("received SIGTERM, initiating graceful shutdown"),
    }
}
