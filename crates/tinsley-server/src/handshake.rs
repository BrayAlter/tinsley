//! Gate protocol framing + handshake v2 (server side, in progress).
//!
//! Frame observed from the live client/server exchange:
//!   [u32 LE msgType][u16 LE len][u8 code][payload of len-2 bytes]
//! (total frame size = 5 + len)
//!
//! Handshake frames seen:
//!   msgType 1 (client hello)  : code 1, payload = 32-byte client X25519 pubkey
//!   msgType 2 (server hello)  : code 1, payload = 4 zero bytes | u64 BE connid |
//!                               u16 BE udpPort | 32-byte server X25519 pubkey
//!   msgType 3 (client finished): code 0, payload = 10 zero bytes + AEAD blob
//!   msgType 4 (server finished): code 0, payload = 10 zero bytes + AEAD blob
//!   msgType 6 (data)          : code 0, payload = 10 zero bytes + AEAD blob

use std::fs;
use std::path::Path;

use tracing::info;
use x25519_dalek::{PublicKey, StaticSecret};

pub const MT_CLIENT_HELLO: u32 = 1;
pub const MT_SERVER_HELLO: u32 = 2;
pub const MT_CLIENT_FINISHED: u32 = 3;
pub const MT_SERVER_FINISHED: u32 = 4;
pub const MT_DATA: u32 = 6;

pub struct Frame {
    pub msg_type: u32,
    pub code: u8,
    pub payload: Vec<u8>,
}

/// Try to parse one frame from `buf`. Returns None when more bytes are needed.
pub fn parse_frame(buf: &[u8]) -> Option<(Frame, usize)> {
    if buf.len() < 7 {
        return None;
    }
    let msg_type = u32::from_le_bytes(buf[0..4].try_into().unwrap());
    let len = u16::from_le_bytes(buf[4..6].try_into().unwrap()) as usize;
    let code = buf[6];
    let total = 5 + len;
    if total < 7 || buf.len() < total {
        return None;
    }
    let payload = buf[7..total].to_vec();
    Some((
        Frame {
            msg_type,
            code,
            payload,
        },
        total,
    ))
}

/// Build a frame: header + payload (len = payload.len() + 2).
pub fn build_frame(msg_type: u32, code: u8, payload: &[u8]) -> Vec<u8> {
    let len = (payload.len() + 2) as u16;
    let mut out = Vec::with_capacity(7 + payload.len());
    out.extend_from_slice(&msg_type.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.push(code);
    out.extend_from_slice(payload);
    out
}

pub struct ServerKey {
    pub secret: StaticSecret,
    pub public: PublicKey,
}

impl ServerKey {
    pub fn generate() -> Self {
        let secret = StaticSecret::random();
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }
}

pub fn build_server_hello(key: &ServerKey, conn_id: u64, udp_port: u16) -> Vec<u8> {
    let mut payload = Vec::with_capacity(46);
    payload.extend_from_slice(&[0u8; 4]);
    payload.extend_from_slice(&conn_id.to_be_bytes());
    payload.extend_from_slice(&udp_port.to_be_bytes());
    payload.extend_from_slice(key.public.as_bytes());
    build_frame(MT_SERVER_HELLO, 1, &payload)
}

pub fn parse_client_hello(payload: &[u8]) -> Option<[u8; 32]> {
    if payload.len() < 32 {
        return None;
    }
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&payload[payload.len() - 32..]);
    Some(pk)
}

/// Persist handshake material so the offline KDF search can use it.
pub fn save_handshake(
    log_dir: &Path,
    n: u64,
    client_pk: &[u8; 32],
    key: &ServerKey,
    conn_id: u64,
) -> std::io::Result<()> {
    let path = log_dir.join(format!("hs-{n}.txt"));
    let body = format!(
        "client_pk={}\nserver_sk={}\nserver_pk={}\nconnid={}\n",
        hex(client_pk),
        hex(&key.secret.to_bytes()),
        hex(key.public.as_bytes()),
        conn_id
    );
    fs::write(&path, body)?;
    info!("#{n} handshake material -> {}", path.display());
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
