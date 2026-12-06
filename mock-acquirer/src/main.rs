//! mock-acquirer: a stand-in for the third party that approves or declines
//! card payments, with switchable faults. Test infrastructure, not the product.

mod routes;

use std::env;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use metrics_exporter_prometheus::PrometheusBuilder;
use routes::{AppState, Faults};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let listen: SocketAddr = var("LISTEN_ADDR", "0.0.0.0:8080")?;
    // Loopback only: the fault panel is reachable through `kubectl port-forward`
    // (which needs Kubernetes permission), never from another pod.
    let admin: SocketAddr = var("ADMIN_ADDR", "127.0.0.1:8081")?;
    let drain = Duration::from_secs(var("SHUTDOWN_DRAIN_SECS", "2")?);
    // Faults can also start switched on, e.g. for a drill that begins at boot.
    let faults = Faults {
        latency_ms: var("FAULT_LATENCY_MS", "0")?,
        error_rate: var("FAULT_ERROR_RATE", "0")?,
        ambiguous_rate: var("FAULT_AMBIGUOUS_RATE", "0")?,
    };

    let metrics = PrometheusBuilder::new().install_recorder()?;
    let state = AppState::new(faults, metrics);

    // One shutdown signal, watched by both servers.
    let (stop_tx, stop_rx) = watch::channel(false);
    let api = axum::serve(
        TcpListener::bind(listen).await?,
        routes::api_router(state.clone()),
    )
    .with_graceful_shutdown(stopped(stop_rx.clone()));
    let admin_server = axum::serve(
        TcpListener::bind(admin).await?,
        routes::admin_router(state.clone()),
    )
    .with_graceful_shutdown(stopped(stop_rx));
    tracing::info!(%listen, %admin, ?faults, "listening");

    tokio::spawn(async move {
        shutdown_signal().await;
        state.shutting_down.store(true, Ordering::Relaxed); // readiness → 503
        tracing::info!(drain_secs = drain.as_secs(), "shutdown started, draining");
        tokio::time::sleep(drain).await;
        let _ = stop_tx.send(true);
    });

    tokio::try_join!(api, admin_server)?;
    tracing::info!("shutdown complete");
    Ok(())
}

async fn stopped(mut rx: watch::Receiver<bool>) {
    let _ = rx.wait_for(|stop| *stop).await;
}

/// SIGTERM (Kubernetes) or Ctrl-C (local). Same reasoning as the API: the
/// binary is PID 1, so without a handler SIGTERM would be ignored.
async fn shutdown_signal() {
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
}

fn var<T>(name: &str, default: &str) -> Result<T, String>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let raw = env::var(name).unwrap_or_else(|_| default.to_owned());
    raw.parse()
        .map_err(|e| format!("{name}={raw:?} is invalid: {e}"))
}
