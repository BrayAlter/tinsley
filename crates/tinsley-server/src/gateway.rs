//! Game gateway: handshake v2 server side + observation dumps.
//!
//! Modes (selected by config):
//!   * TINSLEY_GATE_FORWARD=host:port -> relay to that server, recording both
//!     directions (used to observe the live handshake).
//!   * data/probe.bin (or TINSLEY_PROBE_FILE) -> send those bytes after the
//!     first client data (frame-parsing probes).
//!   * default -> handshake v2: answer the client hello with our own server
//!     hello and dump whatever follows.

use std::fs::{self, File};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::config::Config;
use crate::handshake::{self, ServerKey};

static SESSION: AtomicU64 = AtomicU64::new(0);

fn stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn hex(bytes: &[u8]) -> String {
    handshake::hex(bytes)
}

fn probe_bytes(cfg: &Config) -> Option<Vec<u8>> {
    let p = match &cfg.probe_file {
        Some(p) => p.clone(),
        None => cfg.data_dir.join("probe.bin"),
    };
    fs::read(&p).ok().filter(|v| !v.is_empty())
}

pub async fn serve(cfg: Config) -> std::io::Result<()> {
    let log_dir = cfg.data_dir.join("logs");
    fs::create_dir_all(&log_dir)?;
    let listener = TcpListener::bind((cfg.gate_host.as_str(), cfg.gate_port)).await?;
    info!("gateway listening on {}:{}", cfg.gate_host, cfg.gate_port);
    let log_dir = Arc::new(log_dir);
    let cfg = Arc::new(cfg);
    loop {
        let (socket, peer) = listener.accept().await?;
        let log_dir = log_dir.clone();
        let cfg = cfg.clone();
        let n = SESSION.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(target) = cfg.gate_forward.clone() {
            tokio::spawn(async move {
                relay(socket, peer, target, log_dir, n).await;
            });
            continue;
        }
        tokio::spawn(async move {
            session(socket, peer, cfg, log_dir, n).await;
        });
    }
}

async fn session(
    mut socket: tokio::net::TcpStream,
    peer: std::net::SocketAddr,
    cfg: Arc<Config>,
    log_dir: Arc<std::path::PathBuf>,
    n: u64,
) {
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
    let mut pending: Vec<u8> = Vec::new();
    let mut conn_id: u64;
    let mut probed = false;
    let mut reply_done = false;
    loop {
        match socket.read(&mut buf).await {
            Ok(0) => break,
            Ok(nread) => {
                total += nread;
                let _ = dump.write_all(&buf[..nread]);
                let _ = dump.flush();
                info!("#{n} recv {nread} bytes: {}", hex(&buf[..nread.min(256)]));
                if !probed {
                    probed = true;
                    if let Some(p) = probe_bytes(&cfg) {
                        match socket.write_all(&p).await {
                            Ok(()) => info!(
                                "#{n} sent probe {} bytes: {}",
                                p.len(),
                                hex(&p[..p.len().min(256)])
                            ),
                            Err(e) => warn!("#{n} probe write failed: {e}"),
                        }
                    }
                }
                pending.extend_from_slice(&buf[..nread]);
                while let Some((frame, used)) = handshake::parse_frame(&pending) {
                    pending.drain(..used);
                    info!(
                        "#{n} frame msgType={} code={} payloadLen={} payload={}",
                        frame.msg_type,
                        frame.code,
                        frame.payload.len(),
                        hex(&frame.payload[..frame.payload.len().min(160)])
                    );
                    if frame.msg_type == handshake::MT_CLIENT_HELLO && !reply_done {
                        reply_done = true;
                        if let Some(client_pk) = handshake::parse_client_hello(&frame.payload) {
                            let k = ServerKey::generate();
                            conn_id = rand_conn_id();
                            let _ = handshake::save_handshake(&log_dir, n, &client_pk, &k, conn_id);
                            let hello = handshake::build_server_hello(&k, conn_id, cfg.gate_port);
                            info!(
                                "#{n} client_pk={} server_pk={} connid={}",
                                hex(&client_pk),
                                hex(k.public.as_bytes()),
                                conn_id
                            );
                            match socket.write_all(&hello).await {
                                Ok(()) => info!(
                                    "#{n} sent server hello ({} bytes): {}",
                                    hello.len(),
                                    hex(&hello)
                                ),
                                Err(e) => warn!("#{n} server hello write failed: {e}"),
                            }
                        } else {
                            warn!("#{n} client hello payload too short");
                        }
                    }
                }
            }
            Err(e) => {
                info!("#{n} read error: {e}");
                break;
            }
        }
    }
    info!("connection #{n} closed after {total} bytes");
}

fn rand_conn_id() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u64(SESSION.load(Ordering::SeqCst));
    let v = h.finish();
    // keep it in the same 56-bit range the live server uses
    (v & 0x00ff_ffff_ffff_ffff) | 0x0100_0000_0000_0000
}

/// Relay a client connection to `target`, recording both directions to disk.
async fn relay(
    inbound: tokio::net::TcpStream,
    peer: std::net::SocketAddr,
    target: String,
    log_dir: Arc<std::path::PathBuf>,
    n: u64,
) {
    let upstream = match tokio::net::TcpStream::connect(&target).await {
        Ok(s) => s,
        Err(e) => {
            warn!("#{n} relay connect {target} failed: {e}");
            return;
        }
    };
    info!("#{n} relaying {peer} <-> {target}");
    let (mut cr, mut cw) = inbound.into_split();
    let (mut sr, mut sw) = upstream.into_split();
    let c2s_path = log_dir.join(format!("relay-{}-{n}-c2s.bin", stamp()));
    let s2c_path = log_dir.join(format!("relay-{}-{n}-s2c.bin", stamp()));
    let mut c2s = File::create(&c2s_path).ok();
    let mut s2c = File::create(&s2c_path).ok();
    let up = tokio::spawn(async move {
        let mut buf = vec![0u8; 65536];
        loop {
            match cr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(k) => {
                    info!("#{n} c->s {k}: {}", hex(&buf[..k.min(512)]));
                    if let Some(f) = c2s.as_mut() {
                        let _ = f.write_all(&buf[..k]);
                        let _ = f.flush();
                    }
                    if sw.write_all(&buf[..k]).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = sw.shutdown().await;
    });
    let down = tokio::spawn(async move {
        let mut buf = vec![0u8; 65536];
        loop {
            match sr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(k) => {
                    info!("#{n} s->c {k}: {}", hex(&buf[..k.min(512)]));
                    if let Some(f) = s2c.as_mut() {
                        let _ = f.write_all(&buf[..k]);
                        let _ = f.flush();
                    }
                    if cw.write_all(&buf[..k]).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = cw.shutdown().await;
    });
    let _ = tokio::join!(up, down);
    info!("#{n} relay closed");
}
