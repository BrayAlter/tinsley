//! Game gateway skeleton.
//!
//! For now this only accepts TCP connections and logs every byte the client
//! sends to `data/logs/gate-<timestamp>-<n>.bin`, so the gateway handshake can
//! be observed and reimplemented.

use std::fs::{self, File};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::config::Config;

static SESSION: AtomicU64 = AtomicU64::new(0);

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

pub async fn serve(cfg: Config) -> std::io::Result<()> {
    let log_dir = cfg.data_dir.join("logs");
    fs::create_dir_all(&log_dir)?;
    let listener = TcpListener::bind((cfg.gate_host.as_str(), cfg.gate_port)).await?;
    info!("gateway listening on {}:{}", cfg.gate_host, cfg.gate_port);
    let log_dir = Arc::new(log_dir);
    loop {
        let (mut socket, peer) = listener.accept().await?;
        let log_dir = log_dir.clone();
        tokio::spawn(async move {
            let n = SESSION.fetch_add(1, Ordering::SeqCst) + 1;
            let path = log_dir.join(format!("gate-{}-{n}.bin", stamp()));
            info!("connection #{n} from {peer} -> {}", path.display());
            let mut dump = match File::create(&path) {
                Ok(f) => f,
                Err(e) => {
                    warn!("#{n} cannot create dump file: {e}");
                    return;
                }
            };
            let mut buf = vec![0u8; 65536];
            let mut total = 0usize;
            loop {
                match socket.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(nread) => {
                        total += nread;
                        let _ = dump.write_all(&buf[..nread]);
                        let _ = dump.flush();
                        let head: Vec<String> = buf[..nread.min(64)]
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect();
                        info!("#{n} recv {nread} bytes: {}", head.join(""));
                    }
                    Err(e) => {
                        info!("#{n} read error: {e}");
                        break;
                    }
                }
            }
            info!("connection #{n} closed after {total} bytes");
        });
    }
}
