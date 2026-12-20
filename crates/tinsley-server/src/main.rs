//! tinsley-server: HTTP directory server + gateway skeleton.

mod config;
mod gateway;
mod handshake;
mod http_dir;
mod proto;

use config::Config;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = Config::from_env();
    let http_cfg = cfg.clone();
    let gate_cfg = cfg;

    let http = tokio::spawn(async move {
        if let Err(e) = http_dir::serve(http_cfg).await {
            tracing::error!("http dir failed: {e}");
        }
    });
    let gate = tokio::spawn(async move {
        if let Err(e) = gateway::serve(gate_cfg).await {
            tracing::error!("gateway failed: {e}");
        }
    });

    let _ = tokio::signal::ctrl_c().await;
    http.abort();
    gate.abort();
}
