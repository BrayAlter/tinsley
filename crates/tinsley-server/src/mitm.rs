//! MITM relay for the gate protocol.
//!
//! Terminates the client's handshake as a server, opens its own handshake to
//! the upstream gate as a client, and re-seals every frame in both directions
//! so the plaintext of every app message can be logged.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use blake2::digest::consts::U32;
use blake2::digest::{Digest, Mac};
use blake2::{Blake2b, Blake2b512, Blake2bMac};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tracing::{info, warn};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::handshake::{self, SessionKeys};
use crate::proto;

const MT_CLIENT_HELLO: u8 = 1;
const MT_SERVER_HELLO: u8 = 2;
const MT_CLIENT_FINISHED: u8 = 3;
const MT_SERVER_FINISHED: u8 = 4;
const MT_APP: u8 = 5;
const MT_DATA: u8 = 6;
const LABEL_TCP: &[u8] = b"silver-gate-v1/tcp";
const LABEL_UDP: &[u8] = b"silver-gate-v1/udp";
const HEADER_LEN: usize = 5;
const PREFIX_LEN: usize = 12;
const TAG_LEN: usize = 16;

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

fn blake2b_keyed(key: &[u8; 32], msg: &[u8]) -> [u8; 32] {
    let mut mac = <Blake2bMac<U32> as Mac>::new_from_slice(key).expect("32-byte blake2b key");
    mac.update(msg);
    mac.finalize().into_bytes().into()
}

fn nonce_for(seq: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[0..8].copy_from_slice(&seq.to_le_bytes());
    n
}

fn build_plain_frame(msg_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.push(msg_type);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn seal_frame(key: &[u8; 32], msg_type: u8, seq: u64, plaintext: &[u8]) -> Option<Vec<u8>> {
    let payload_len = PREFIX_LEN + plaintext.len() + TAG_LEN;
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.push(msg_type);
    header.extend_from_slice(&(payload_len as u32).to_be_bytes());
    let mut payload = Vec::with_capacity(payload_len);
    payload.extend_from_slice(&seq.to_le_bytes());
    payload.extend_from_slice(&[0u8; 4]);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce_for(seq)),
            Payload { msg: plaintext, aad: &header },
        )
        .ok()?;
    payload.extend_from_slice(&ct);
    let mut out = header;
    out.extend_from_slice(&payload);
    Some(out)
}

fn open_frame(key: &[u8; 32], header: &[u8], payload: &[u8]) -> Option<(u64, Vec<u8>)> {
    if payload.len() < PREFIX_LEN + TAG_LEN {
        return None;
    }
    let seq = u64::from_le_bytes(payload[0..8].try_into().ok()?);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let pt = cipher
        .decrypt(
            Nonce::from_slice(&nonce_for(seq)),
            Payload { msg: &payload[PREFIX_LEN..], aad: header },
        )
        .ok()?;
    Some((seq, pt))
}

async fn read_frame_generic<R: AsyncReadExt + Unpin>(s: &mut R) -> Result<(u8, Vec<u8>, Vec<u8>), String> {
    let mut hdr = [0u8; HEADER_LEN];
    s.read_exact(&mut hdr).await.map_err(|e| format!("read header: {e}"))?;
    let len = u32::from_be_bytes(hdr[1..5].try_into().unwrap()) as usize;
    if len > 4 * 1024 * 1024 {
        return Err(format!("frame too large: {len}"));
    }
    let mut payload = vec![0u8; len];
    s.read_exact(&mut payload).await.map_err(|e| format!("read payload: {e}"))?;
    Ok((hdr[0], hdr.to_vec(), payload))
}

/// Server-side handshake with the client (we are the gate).
async fn handshake_with_client(
    sock: &mut TcpStream,
    udp_port: u16,
) -> Result<(SessionKeys, u64), String> {
    loop {
        let (mt, _hdr, payload) = read_frame_generic(sock).await?;
        if mt != MT_CLIENT_HELLO {
            continue;
        }
        let client_pk = handshake::parse_client_hello(&payload).ok_or("client hello too short")?;
        let k = handshake::ServerKey::generate();
        let conn_id: u64 = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1;
        let sh_payload = handshake::server_hello_payload(&k, conn_id, udp_port);
        let sk = handshake::derive_keys(&client_pk, &k, &payload, &sh_payload);
        sock.write_all(&build_plain_frame(MT_SERVER_HELLO, &sh_payload))
            .await
            .map_err(|e| format!("write server hello: {e}"))?;
        let (mt2, hdr2, payload2) = read_frame_generic(sock).await?;
        if mt2 != MT_CLIENT_FINISHED {
            return Err(format!("expected client finished, got {mt2}"));
        }
        if open_frame(&sk.c2s_tcp, &hdr2, &payload2).is_none() {
            return Err("client finished decrypt failed".into());
        }
        let f = seal_frame(&sk.s2c_tcp, MT_SERVER_FINISHED, 0, &vec![0u8; 20]).ok_or("seal failed")?;
        sock.write_all(&f).await.map_err(|e| format!("write server finished: {e}"))?;
        return Ok((sk, conn_id));
    }
}

struct UpKeys {
    c2s: [u8; 32],
    s2c: [u8; 32],
    c2s_udp: [u8; 32],
    s2c_udp: [u8; 32],
    conn_id: u64,
    udp_port: u16,
}

/// Client-side handshake with the upstream gate.
async fn handshake_with_upstream(sock: &mut TcpStream) -> Result<UpKeys, String> {
    let sk = StaticSecret::random();
    let pk = PublicKey::from(&sk);
    let mut ch = Vec::with_capacity(34);
    ch.extend_from_slice(&1u16.to_be_bytes());
    ch.extend_from_slice(pk.as_bytes());
    sock.write_all(&build_plain_frame(MT_CLIENT_HELLO, &ch))
        .await
        .map_err(|e| format!("up write hello: {e}"))?;
    let (mt, _hdr, payload) = read_frame_generic(sock).await?;
    if mt != MT_SERVER_HELLO || payload.len() < 48 {
        return Err(format!("up expected server hello, got {mt} len {}", payload.len()));
    }
    let sh = payload.clone();
    let conn_id = u64::from_be_bytes(sh[6..14].try_into().unwrap());
    let udp_port = u16::from_be_bytes(sh[14..16].try_into().unwrap());
    let spk: [u8; 32] = sh[16..48].try_into().unwrap();
    let shared = sk.diffie_hellman(&PublicKey::from(spk)).to_bytes();
    let mut h = Blake2b512::new();
    h.update(shared);
    h.update(pk.as_bytes());
    h.update(&spk);
    let h = h.finalize();
    let mut rx = [0u8; 32];
    let mut tx = [0u8; 32];
    rx.copy_from_slice(&h[0..32]);
    tx.copy_from_slice(&h[32..64]);
    let mut t = Blake2b::<U32>::new();
    t.update(&ch);
    t.update(&sh);
    let t = t.finalize();
    let mut transcript = [0u8; 32];
    transcript.copy_from_slice(&t[0..32]);
    let mut msg = Vec::with_capacity(LABEL_TCP.len() + 32);
    msg.extend_from_slice(LABEL_TCP);
    msg.extend_from_slice(&transcript);
    let c2s = blake2b_keyed(&tx, &msg);
    let s2c = blake2b_keyed(&rx, &msg);
    let mut umsg = Vec::with_capacity(LABEL_UDP.len() + 32);
    umsg.extend_from_slice(LABEL_UDP);
    umsg.extend_from_slice(&transcript);
    let c2s_udp = blake2b_keyed(&tx, &umsg);
    let s2c_udp = blake2b_keyed(&rx, &umsg);
    let mut fin = vec![0u8; 17];
    fin[0] = 1;
    let f = seal_frame(&c2s, MT_CLIENT_FINISHED, 0, &fin).ok_or("up seal finished failed")?;
    sock.write_all(&f).await.map_err(|e| format!("up write finished: {e}"))?;
    let (mt2, _h2, _p2) = read_frame_generic(sock).await?;
    if mt2 != MT_SERVER_FINISHED {
        return Err(format!("up expected server finished, got {mt2}"));
    }
    Ok(UpKeys { c2s, s2c, c2s_udp, s2c_udp, conn_id, udp_port })
}

/// Build a sealed UDP datagram: `[connid BE][counter LE][4 zero][ciphertext]`.
fn udp_seal(key: &[u8; 32], conn_id: u64, counter: u64, plaintext: &[u8]) -> Option<Vec<u8>> {
    let nonce = nonce_for(counter);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload { msg: plaintext, aad: &conn_id.to_be_bytes() },
        )
        .ok()?;
    let mut out = Vec::with_capacity(20 + ct.len());
    out.extend_from_slice(&conn_id.to_be_bytes());
    out.extend_from_slice(&counter.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&ct);
    Some(out)
}

/// Open a received UDP datagram into (conn_id, counter, plaintext).
fn udp_open(key: &[u8; 32], buf: &[u8]) -> Option<(u64, u64, Vec<u8>)> {
    if buf.len() < 36 {
        return None;
    }
    let conn_id = u64::from_be_bytes(buf[0..8].try_into().ok()?);
    let counter = u64::from_le_bytes(buf[8..16].try_into().ok()?);
    let nonce = nonce_for(counter);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let pt = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload { msg: &buf[20..], aad: &conn_id.to_be_bytes() },
        )
        .ok()?;
    Some((conn_id, counter, pt))
}

/// Optional recorder pause control file (`TINSLEY_RECORDER_CONTROL`).
/// The desktop recorder writes `RUN` or `PAUSE`; the relay keeps forwarding
/// and sealing every frame, but suppresses capture persistence while paused
/// and writes explicit `recorder_paused` / `recorder_resumed` marker lines.
static REC_CONTROL_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static REC_PAUSED: AtomicBool = AtomicBool::new(false);

fn control_path() -> Option<&'static PathBuf> {
    REC_CONTROL_PATH
        .get_or_init(|| {
            std::env::var("TINSLEY_RECORDER_CONTROL")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        })
        .as_ref()
}

fn control_wants_pause() -> bool {
    let Some(p) = control_path() else {
        return false;
    };
    match std::fs::read_to_string(p) {
        Ok(s) => {
            let t = s.trim().to_ascii_lowercase();
            t == "pause" || t == "paused" || t == "1" || t == "true"
        }
        Err(_) => false,
    }
}

fn recorder_paused() -> bool {
    REC_PAUSED.load(Ordering::Relaxed)
}

fn log_raw(file: &Arc<std::sync::Mutex<File>>, line: String) {
    if let Ok(mut f) = file.lock() {
        let _ = writeln!(f, "{line}");
        let _ = f.flush();
    }
}

fn log_msg(file: &Arc<std::sync::Mutex<File>>, line: String) {
    if recorder_paused() {
        return;
    }
    log_raw(file, line);
}

/// Messages captured so far in this session, for the live status line.
static REC_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Print a compact status line on stdout so a recording can be watched live.
fn status(dir: &str, cmd: u32, len: usize) {
    use std::sync::atomic::Ordering;
    let n = REC_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    if n % 100 == 0 {
        info!("[rec] {n} messages captured (last {dir} cmd={cmd} {len}B)");
    } else if len > 0 {
        info!("[rec] {dir} cmd={cmd} {len}B");
    } else {
        info!("[rec] {dir} cmd={cmd}");
    }
}

/// One recorded event as a JSON line. `body` is hex, so nothing needs quoting.
fn rec(
    file: &Arc<std::sync::Mutex<File>>,
    t0: &std::time::Instant,
    dir: &str,
    kind: &str,
    cmd: u32,
    body: &[u8],
) {
    let t_ms = t0.elapsed().as_millis() as u64;
    log_msg(
        file,
        format!(
            "{{\"t_ms\":{t_ms},\"dir\":\"{dir}\",\"kind\":\"{kind}\",\"cmd\":{cmd},\"len\":{},\"body\":\"{}\"}}",
            body.len(),
            hex(body)
        ),
    );
}

pub async fn run(
    mut client: TcpStream,
    peer: std::net::SocketAddr,
    target: String,
    log_dir: Arc<PathBuf>,
    n: u64,
) {
    let t0 = std::time::Instant::now();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let log_path = log_dir.join(format!("mitm-{stamp}-{n}.log"));
    let file = match File::create(&log_path) {
        Ok(f) => Arc::new(std::sync::Mutex::new(f)),
        Err(e) => {
            info!("#{n} mitm log create failed: {e}");
            return;
        }
    };
    log_msg(&file, format!("mitm #{n} from {peer} -> {target}"));

    // Answer the client's UDP heartbeats ourselves (they only carry timing),
    // so the game keeps its connection while we record the TCP channel.
    let mut udp_tasks: Vec<tokio::task::JoinHandle<()>> = Vec::new();
    let client_udp = UdpSocket::bind(("0.0.0.0", 0)).await.ok();
    let udp_port = client_udp
        .as_ref()
        .and_then(|u| u.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(0);
    let (ckeys, client_conn) = match handshake_with_client(&mut client, udp_port).await {
        Ok(k) => k,
        Err(e) => {
            log_msg(&file, format!("client handshake failed: {e}"));
            info!("#{n} mitm client handshake failed: {e}");
            return;
        }
    };
    log_msg(
        &file,
        format!(
            "{{\"t_ms\":{},\"dir\":\"sys\",\"kind\":\"client_handshake_ok\",\"cmd\":0,\"len\":0,\"body\":\"\"}}",
            t0.elapsed().as_millis()
        ),
    );
    // Read the client's UDP socket from the very first byte: the client starts
    // heartbeating as soon as its handshake lands, and anything that arrives
    // before the tunnel is up must not be lost or it drops the session.
    let (udp_tx, udp_rx) = tokio::sync::mpsc::channel::<(Vec<u8>, std::net::SocketAddr)>(256);
    let client_udp = client_udp.map(std::sync::Arc::new);
    if let Some(sock) = client_udp.clone() {
        let f = file.clone();
        udp_tasks.push(tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            loop {
                let Ok((nread, from)) = sock.recv_from(&mut buf).await else { break };
                log_msg(&f, format!("udp client {nread}B from {from}"));
                if udp_tx.send((buf[..nread].to_vec(), from)).await.is_err() {
                    break;
                }
            }
        }));
    }

    let mut upstream = match TcpStream::connect(&target).await {
        Ok(s) => s,
        Err(e) => {
            log_msg(&file, format!("upstream connect failed: {e}"));
            info!("#{n} mitm upstream connect failed: {e}");
            return;
        }
    };
    let ukeys = match handshake_with_upstream(&mut upstream).await {
        Ok(k) => k,
        Err(e) => {
            log_msg(&file, format!("upstream handshake failed: {e}"));
            info!("#{n} mitm upstream handshake failed: {e}");
            return;
        }
    };
    log_msg(
        &file,
        format!(
            "{{\"t_ms\":{},\"dir\":\"sys\",\"kind\":\"upstream_handshake_ok\",\"cmd\":0,\"len\":0,\"body\":\"conn=0x{:x};udp={}\"}}",
            t0.elapsed().as_millis(),
            ukeys.conn_id,
            ukeys.udp_port
        ),
    );
    info!(
        "#{n} recording {peer} <-> {target} -> {}",
        log_path.display()
    );

    // Pause/resume watcher: keeps forwarding untouched, flushes the capture
    // file and writes explicit markers at every control transition.
    let t0_watch = t0;
    let file_watch = file.clone();
    let initial_pause = control_wants_pause();
    REC_PAUSED.store(initial_pause, Ordering::Relaxed);
    let watch = tokio::spawn(async move {
        let mut last = initial_pause;
        if last {
            let m = format!(
                "{{\"t_ms\":{},\"dir\":\"sys\",\"kind\":\"recorder_paused\",\"cmd\":0,\"len\":0,\"body\":\"\"}}",
                t0_watch.elapsed().as_millis()
            );
            log_raw(&file_watch, m);
        }
        loop {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let now = control_wants_pause();
            if now != last {
                last = now;
                REC_PAUSED.store(now, Ordering::Relaxed);
                let kind = if now { "recorder_paused" } else { "recorder_resumed" };
                let m = format!(
                    "{{\"t_ms\":{},\"dir\":\"sys\",\"kind\":\"{kind}\",\"cmd\":0,\"len\":0,\"body\":\"\"}}",
                    t0_watch.elapsed().as_millis()
                );
                if let Ok(mut f) = file_watch.lock() {
                    let _ = writeln!(f, "{m}");
                    let _ = f.flush();
                }
            }
        }
    });

    // Tunnel the client's UDP channel to the live gate. The gate keeps its own
    // registration state, so the client's datagrams have to reach it and its
    // acknowledgements have to come back sealed for the client; a locally
    // invented ack leaves the channel dead and the client drops the session.
    {
        let up_port = ukeys.udp_port;
        let up_addr = if up_port == 0 {
            None
        } else {
            tokio::net::lookup_host((target.rsplit_once(':').map(|(h, _)| h).unwrap_or_default(), up_port))
                .await
                .ok()
                .and_then(|mut a| a.next())
        };
        match (&up_addr, up_port) {
            (Some(a), _) => info!("#{n} udp tunnel to {a}"),
            (None, p) => warn!("#{n} udp tunnel unavailable: upstream udp port {p}"),
        }
        let up_udp = match &up_addr {
            Some(_) => UdpSocket::bind(("0.0.0.0", 0)).await.ok(),
            None => None,
        };
        if let (Some(up_addr), Some(up_udp)) = (up_addr, up_udp) {
            let up_udp = std::sync::Arc::new(up_udp);
            let last_client: std::sync::Arc<std::sync::Mutex<Option<std::net::SocketAddr>>> =
                std::sync::Arc::new(std::sync::Mutex::new(None));

            // client -> gate
            {
                let f = file.clone();
                let u_udp = up_udp.clone();
                let last = last_client.clone();
                let k_in = ckeys.c2s_udp;
                let k_out = ukeys.c2s_udp;
                let up_conn = ukeys.conn_id;
                let t0_u = t0;
                let mut rx = udp_rx;
                udp_tasks.push(tokio::spawn(async move {
                    let mut seq: u64 = 1;
                    while let Some((bytes, from)) = rx.recv().await {
                        if let Ok(mut g) = last.lock() {
                            *g = Some(from);
                        }
                        let Some((_cid, _ctr, pt)) = udp_open(&k_in, &bytes) else {
                            log_msg(&f, format!("udp undecryptable {} bytes from {from}", bytes.len()));
                            continue;
                        };
                        rec(&f, &t0_u, "c2s", "udp", 0, &pt[..pt.len().min(64)]);
                        if let Some(d) = udp_seal(&k_out, up_conn, seq, &pt) {
                            seq += 1;
                            let _ = u_udp.send_to(&d, up_addr).await;
                        }
                    }
                }));
            }

            // gate -> client
            if let Some(c_udp) = client_udp.clone() {
                let f = file.clone();
                let u_udp = up_udp.clone();
                let last = last_client.clone();
                let k_in = ukeys.s2c_udp;
                let k_out = ckeys.s2c_udp;
                let cli_conn = client_conn;
                let t0_u = t0;
                udp_tasks.push(tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let mut seq: u64 = 1;
                    loop {
                        let Ok((nread, _from)) = u_udp.recv_from(&mut buf).await else { break };
                        let Some((_cid, _ctr, pt)) = udp_open(&k_in, &buf[..nread]) else {
                            log_msg(&f, format!("upstream udp undecryptable {nread} bytes"));
                            continue;
                        };
                        rec(&f, &t0_u, "s2c", "udp", 0, &pt[..pt.len().min(64)]);
                        let to = last.lock().ok().and_then(|g| *g);
                        if let Some(to) = to {
                            if let Some(d) = udp_seal(&k_out, cli_conn, seq, &pt) {
                                seq += 1;
                                let _ = c_udp.send_to(&d, to).await;
                            }
                        }
                    }
                }));
            }
        } else {
            // No tunnel: keep draining so the tap task is not blocked.
            udp_tasks.push(tokio::spawn(async move {
                let mut rx = udp_rx;
                while rx.recv().await.is_some() {}
            }));
        }
    }

    let (mut cr, mut cw) = client.into_split();
    let (mut ur, mut uw) = upstream.into_split();
    let f1 = file.clone();
    let f2 = file.clone();
    let t0_a = t0;
    let t0_b = t0;
    let c2s_key = ckeys.c2s_tcp;
    let s2c_key = ckeys.s2c_tcp;
    let up_c2s = ukeys.c2s;
    let up_s2c = ukeys.s2c;

    let a = tokio::spawn(async move {
        let mut tx_up: u64 = 1;
        loop {
            let (mt, hdr, payload) = match read_frame_generic(&mut cr).await {
                Ok(v) => v,
                Err(_) => {
                    info!("#{n} client side closed");
                    break;
                }
            };
            match mt {
                MT_APP | MT_DATA => {
                    let Some((seq, pt)) = open_frame(&c2s_key, &hdr, &payload) else {
                        log_msg(&f1, format!("c->u mt={mt} decrypt failed"));
                        break;
                    };
                    if mt == MT_APP {
                        match proto::parse_envelope(&pt) {
                            Some(env) => {
                                status("c2s", env.cmd, env.body.len());
                                rec(&f1, &t0_a, "c2s", "app", env.cmd, &env.body)
                            }
                            None => rec(&f1, &t0_a, "c2s", "app_unparsed", 0, &pt[..pt.len().min(120)]),
                        }
                    } else {
                        rec(&f1, &t0_a, "c2s", "data", 0, &pt[..pt.len().min(64)]);
                    }
                    let _ = seq;
                    let Some(f) = seal_frame(&up_c2s, mt, tx_up, &pt) else { break };
                    tx_up += 1;
                    if uw.write_all(&f).await.is_err() {
                        break;
                    }
                }
                other => {
                    log_msg(&f1, format!("c->u unexpected mt={other}"));
                    break;
                }
            }
        }
        let _ = uw.shutdown().await;
    });

    let b = tokio::spawn(async move {
        let mut tx_cl: u64 = 1;
        loop {
            let (mt, hdr, payload) = match read_frame_generic(&mut ur).await {
                Ok(v) => v,
                Err(_) => {
                    info!("#{n} gate side closed");
                    break;
                }
            };
            match mt {
                MT_APP | MT_DATA => {
                    let Some((seq, pt)) = open_frame(&up_s2c, &hdr, &payload) else {
                        log_msg(&f2, format!("u->c mt={mt} decrypt failed"));
                        break;
                    };
                    if mt == MT_APP {
                        match proto::parse_envelope(&pt) {
                            Some(env) => {
                                status("s2c", env.cmd, env.body.len());
                                rec(&f2, &t0_b, "s2c", "app", env.cmd, &env.body)
                            }
                            None => rec(&f2, &t0_b, "s2c", "app_unparsed", 0, &pt[..pt.len().min(120)]),
                        }
                    } else {
                        rec(&f2, &t0_b, "s2c", "data", 0, &pt[..pt.len().min(64)]);
                    }
                    let _ = seq;
                    let Some(f) = seal_frame(&s2c_key, mt, tx_cl, &pt) else { break };
                    tx_cl += 1;
                    if cw.write_all(&f).await.is_err() {
                        break;
                    }
                }
                other => {
                    log_msg(&f2, format!("u->c unexpected mt={other}"));
                    break;
                }
            }
        }
        let _ = cw.shutdown().await;
    });
    let _ = tokio::join!(a, b);
    watch.abort();
    for h in udp_tasks {
        h.abort();
    }
    if let Ok(mut f) = file.lock() {
        let _ = f.flush();
    }
    info!("#{n} mitm closed");
}
