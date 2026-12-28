//! Blueprint backend binary entry point.

use std::net::SocketAddr;
use tinsley_blueprint::config::Config;
use tinsley_blueprint::{build_router, AppState};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let cfg = match Config::try_from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("blueprint: configuration error: {e}");
            std::process::exit(1);
        }
    };
    let addr = format!("{}:{}", cfg.host, cfg.port);
    let state = match AppState::new(cfg).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("blueprint: failed to initialise state: {e}");
            std::process::exit(1);
        }
    };
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("blueprint: failed to bind {addr}: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!(
        listen = %addr,
        environment = %state.cfg.environment.id(),
        environment_label = %state.cfg.environment.label(),
        data_dir = %state.cfg.data_dir.display(),
        bp_dir = %state.cfg.bp_dir.display(),
        web_dist = %state.cfg.web_dist.display(),
        "Tinsley Blueprint backend listening (independent of game server lifecycle)"
    );
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let mut sampler = tinsley_blueprint::api_monitor::spawn_sampler(state.clone(), shutdown_rx);
    let app = build_router(state.clone());
    let serve_result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        let _ = shutdown_tx.send(true);
    })
    .await;
    // Stop the sampler within a bounded time, then clean up isolated QA
    // services this Blueprint process owns. Live/staging services stay up.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), &mut sampler).await;
    tinsley_blueprint::services::cleanup_on_shutdown(&state.cfg);
    if let Err(e) = serve_result {
        eprintln!("blueprint: server error: {e}");
        std::process::exit(1);
    }
}
