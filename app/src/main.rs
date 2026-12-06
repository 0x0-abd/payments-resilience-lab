use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use payments_api::{AppState, acquirer::AcquirerClient, config::Config, repo::PgRepo, telemetry};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    telemetry::init_logging();
    let config = Config::from_env()?;

    let metrics = telemetry::metrics_handle();
    // Periodic housekeeping for the recorder (drains histogram data between scrapes).
    let upkeep = metrics.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            upkeep.run_upkeep();
        }
    });

    let acquirer = AcquirerClient::new(
        &config.acquirer_url,
        config.acquirer_timeout,
        config.acquirer_retries,
    );
    // If every acquirer attempt can outlast the request timeout, our own
    // timeout would cut the call off mid-retry. Refuse to start instead.
    if acquirer.max_duration() >= config.request_timeout {
        return Err(format!(
            "REQUEST_TIMEOUT_MS ({:?}) must exceed the acquirer's worst case ({:?}: \
             ACQUIRER_TIMEOUT_MS x (ACQUIRER_RETRIES + 1) + backoff)",
            config.request_timeout,
            acquirer.max_duration()
        )
        .into());
    }

    // The URL contains the password: read from the mounted file, never logged.
    let database_url = std::fs::read_to_string(&config.database_url_file)
        .map_err(|e| format!("reading {}: {e}", config.database_url_file.display()))?;
    // Connects and applies migrations. If the database isn't reachable the
    // process exits, and Kubernetes restarts it until it is.
    let repo = PgRepo::connect(
        database_url.trim(), // Secret files often end with a newline
        config.database_ssl_mode,
        config.db_max_connections,
    )
    .await?;
    tracing::info!(
        max_connections = config.db_max_connections,
        "database connected, migrations applied"
    );

    let state = AppState {
        repo,
        acquirer,
        metrics,
        shutting_down: Arc::new(AtomicBool::new(false)),
    };
    let app = payments_api::router(state.clone(), config.request_timeout);

    let listener = TcpListener::bind(config.listen_addr).await?;
    tracing::info!(addr = %config.listen_addr, "listening");

    // When `shutdown_signal` returns, axum stops accepting connections and
    // waits for in-flight requests to finish (bounded by the request timeout).
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(state.shutting_down, config.shutdown_drain))
        .await?;

    state.repo.close().await;
    tracing::info!("shutdown complete");
    Ok(())
}

/// Waits for SIGTERM (Kubernetes) or Ctrl-C (local), then:
/// 1. marks the pod not ready, so `/healthz/ready` returns 503;
/// 2. keeps serving normally for `drain`, because Traefik may still send
///    requests until it notices the pod is gone.
///
/// The binary runs as PID 1 in the container. The kernel gives PID 1 no default
/// SIGTERM action, so without this handler SIGTERM would do nothing and
/// Kubernetes would SIGKILL us after 30 s.
async fn shutdown_signal(shutting_down: Arc<AtomicBool>, drain: Duration) {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = sigterm.recv() => {}
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await.ok();

    shutting_down.store(true, Ordering::Relaxed);
    tracing::info!(drain_secs = drain.as_secs(), "shutdown started, draining");
    tokio::time::sleep(drain).await;
    tracing::info!("drain finished, closing listener");
}
