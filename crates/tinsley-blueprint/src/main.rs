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

    let cfg = Config::from_env();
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
    tinsley_blueprint::api_monitor::spawn_sampler(state.clone());
    let app = build_router(state);
    if let Err(e) = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    {
        eprintln!("blueprint: server error: {e}");
        std::process::exit(1);
    }
}
