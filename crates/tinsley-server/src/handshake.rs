//! Gate protocol: framing, handshake v2 and channel encryption (server side).
//!
//! Reversed from the live client's gate plugin (see docs/PROTOCOL.md).
//!
//! Frame layout:
//!   [u8 msgType][u32 BE payloadLen][payload]
//! Total frame size = 5 + payloadLen.
//!
//! Handshake messages:
//!   msgType 1 client hello  : payload = [u16 BE version=1][32-byte X25519 client pubkey]
//!   msgType 2 server hello  : payload = [u16 BE version=1][u32 BE 0][u64 BE connid]
//!                                      [u16 BE udpPort][32-byte X25519 server pubkey]
//!   msgType 3 client finished: payload = [u64 LE seq][u32 0][AES-256-GCM ct+tag]
//!   msgType 4 server finished: same envelope, server -> client key
//!   msgType 6 data          : same envelope as 3/4
//!
//! Keys:
//!   shared      = X25519(server_sk, client_pk)
//!   h           = BLAKE2b-512(shared || client_pk || server_pk)
//!   rx          = h[0..32]  (client receive key = server -> client base)
//!   tx          = h[32..64] (client send key = client -> server base)
//!   transcript  = BLAKE2b-256(client_hello_payload || server_hello_payload)
//!   k_c2s_tcp   = BLAKE2b-256(key = tx, "silver-gate-v1/tcp" || transcript)
//!   k_s2c_tcp   = BLAKE2b-256(key = rx, "silver-gate-v1/tcp" || transcript)
//!   k_c2s_udp   = BLAKE2b-256(key = tx, "silver-gate-v1/udp" || transcript)
//!   k_s2c_udp   = BLAKE2b-256(key = rx, "silver-gate-v1/udp" || transcript)
//!
//! AEAD envelope: AES-256-GCM, nonce = seq.to_le_bytes() || [0u8; 4], AAD = the
//! 5-byte frame header, 16-byte tag appended to the ciphertext.

use std::fs;
use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use blake2::digest::consts::U32;
use blake2::digest::{Digest, Mac};
use blake2::{Blake2b512, Blake2bMac};
use tracing::info;
use x25519_dalek::{PublicKey, StaticSecret};

pub const MT_CLIENT_HELLO: u8 = 1;
pub const MT_SERVER_HELLO: u8 = 2;
pub const MT_CLIENT_FINISHED: u8 = 3;
pub const MT_SERVER_FINISHED: u8 = 4;
pub const MT_DATA: u8 = 6;

pub const LABEL_TCP: &[u8] = b"silver-gate-v1/tcp";
pub const LABEL_UDP: &[u8] = b"silver-gate-v1/udp";

pub const HEADER_LEN: usize = 5;
pub const PREFIX_LEN: usize = 12;
pub const TAG_LEN: usize = 16;

pub struct Frame {
    pub msg_type: u8,
    pub payload: Vec<u8>,
}

/// Try to parse one frame from `buf`. Returns None when more bytes are needed.
pub fn parse_frame(buf: &[u8]) -> Option<(Frame, usize)> {
    if buf.len() < HEADER_LEN {
        return None;
    }
    let msg_type = buf[0];
    let len = u32::from_be_bytes(buf[1..5].try_into().unwrap()) as usize;
    let total = HEADER_LEN + len;
    if total < HEADER_LEN || buf.len() < total {
        return None;
    }
    let payload = buf[HEADER_LEN..total].to_vec();
    Some((Frame { msg_type, payload }, total))
}

/// Build an unencrypted frame: [u8 msgType][u32 BE len][payload].
pub fn build_plain_frame(msg_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.push(msg_type);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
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

/// ServerHello payload (48 bytes): version 1 | u32 0 | connid | udpPort | server pubkey.
pub fn server_hello_payload(key: &ServerKey, conn_id: u64, udp_port: u16) -> Vec<u8> {
    let mut payload = Vec::with_capacity(48);
    payload.extend_from_slice(&1u16.to_be_bytes());
    payload.extend_from_slice(&[0u8; 4]);
    payload.extend_from_slice(&conn_id.to_be_bytes());
    payload.extend_from_slice(&udp_port.to_be_bytes());
    payload.extend_from_slice(key.public.as_bytes());
    payload
}

/// ClientHello payload: [u16 BE version][32-byte client pubkey].
pub fn parse_client_hello(payload: &[u8]) -> Option<[u8; 32]> {
    if payload.len() < 34 {
        return None;
    }
    let mut pk = [0u8; 32];
    pk.copy_from_slice(&payload[payload.len() - 32..]);
    Some(pk)
}

pub struct SessionKeys {
    pub c2s_tcp: [u8; 32],
    pub s2c_tcp: [u8; 32],
    pub c2s_udp: [u8; 32],
    pub s2c_udp: [u8; 32],
    pub rx: [u8; 32],
    pub tx: [u8; 32],
    pub transcript: [u8; 32],
}

fn blake2b_keyed(key: &[u8; 32], msg: &[u8]) -> [u8; 32] {
    let mut mac = <Blake2bMac<U32> as Mac>::new_from_slice(key).expect("32-byte blake2b key");
    mac.update(msg);
    mac.finalize().into_bytes().into()
}

fn derive_channel(base: &[u8; 32], label: &[u8], transcript: &[u8; 32]) -> [u8; 32] {
    let mut msg = Vec::with_capacity(label.len() + transcript.len());
    msg.extend_from_slice(label);
    msg.extend_from_slice(transcript);
    blake2b_keyed(base, &msg)
}

/// Derive the four channel keys from the X25519 exchange and the hello transcript.
pub fn derive_keys(
    client_pk: &[u8; 32],
    server: &ServerKey,
    ch_payload: &[u8],
    sh_payload: &[u8],
) -> SessionKeys {
    let shared = server
        .secret
        .diffie_hellman(&PublicKey::from(*client_pk))
        .to_bytes();
    let mut h = Blake2b512::new();
    h.update(shared);
    h.update(client_pk);
    h.update(server.public.as_bytes());
    let h = h.finalize();
    let mut rx = [0u8; 32];
    let mut tx = [0u8; 32];
    rx.copy_from_slice(&h[0..32]);
    tx.copy_from_slice(&h[32..64]);

    let mut t = blake2::Blake2b::<U32>::new();
    t.update(ch_payload);
    t.update(sh_payload);
    let t = t.finalize();
    let mut transcript = [0u8; 32];
    transcript.copy_from_slice(&t[0..32]);

    SessionKeys {
        c2s_tcp: derive_channel(&tx, LABEL_TCP, &transcript),
        s2c_tcp: derive_channel(&rx, LABEL_TCP, &transcript),
        c2s_udp: derive_channel(&tx, LABEL_UDP, &transcript),
        s2c_udp: derive_channel(&rx, LABEL_UDP, &transcript),
        rx,
        tx,
        transcript,
    }
}

fn nonce_for(seq: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[0..8].copy_from_slice(&seq.to_le_bytes());
    n
}

/// Seal `plaintext` into an encrypted frame: [header][seq LE][0;4][ct][tag].
pub fn seal_frame(key: &[u8; 32], msg_type: u8, seq: u64, plaintext: &[u8]) -> Option<Vec<u8>> {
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
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .ok()?;
    payload.extend_from_slice(&ct);
    let mut out = header;
    out.extend_from_slice(&payload);
    Some(out)
}

/// Open an encrypted frame payload (after the 5-byte header). Returns (seq, plaintext).
pub fn open_frame(key: &[u8; 32], header: &[u8], payload: &[u8]) -> Option<(u64, Vec<u8>)> {
    if payload.len() < PREFIX_LEN + TAG_LEN {
        return None;
    }
    let mut seq_bytes = [0u8; 8];
    seq_bytes.copy_from_slice(&payload[0..8]);
    let seq = u64::from_le_bytes(seq_bytes);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let pt = cipher
        .decrypt(
            Nonce::from_slice(&nonce_for(seq)),
            Payload {
                msg: &payload[PREFIX_LEN..],
                aad: header,
            },
        )
        .ok()?;
    Some((seq, pt))
}

/// Persist handshake material (used for offline checks / debugging).
/// Authentication and session secrets (server_sk, rx/tx, transcript, derived
/// channel keys) are deliberately omitted; only public metadata is written.
pub fn save_handshake(
    log_dir: &Path,
    n: u64,
    client_pk: &[u8; 32],
    key: &ServerKey,
    conn_id: u64,
    _keys: &SessionKeys,
) -> std::io::Result<()> {
    let path = log_dir.join(format!("hs-{n}.txt"));
    let body = format!(
        "client_pk={}\nserver_pk={}\nconnid={}\nnote=authentication/session key material omitted\n",
        hex(client_pk),
        hex(key.public.as_bytes()),
        conn_id,
    );
    fs::write(&path, body)?;
    info!("#{n} handshake metadata (secrets omitted) -> {}", path.display());
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod handshake_log_tests {
    use super::*;

    #[test]
    fn saved_handshake_metadata_omits_secret_key_material() {
        let root = std::env::temp_dir().join(format!(
            "tinsley-handshake-redaction-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let key = ServerKey::generate();
        let sk = SessionKeys {
            c2s_tcp: [0x11; 32],
            s2c_tcp: [0x22; 32],
            c2s_udp: [0x33; 32],
            s2c_udp: [0x44; 32],
            rx: [0x55; 32],
            tx: [0x66; 32],
            transcript: [0x77; 32],
        };
        let client_pk = [0x88u8; 32];
        save_handshake(&root, 9, &client_pk, &key, 0x1234, &sk).unwrap();
        let saved = std::fs::read_to_string(root.join("hs-9.txt")).unwrap();
        assert!(saved.contains(&format!("client_pk={}", hex(&client_pk))));
        assert!(saved.contains(&format!("server_pk={}", hex(key.public.as_bytes()))));
        assert!(saved.contains("connid=4660"));
        let forbidden = [
            hex(&key.secret.to_bytes()),
            hex(&sk.rx),
            hex(&sk.tx),
            hex(&sk.transcript),
            hex(&sk.c2s_tcp),
            hex(&sk.s2c_tcp),
            hex(&sk.c2s_udp),
            hex(&sk.s2c_udp),
            "server_sk=".to_string(),
            "transcript=".to_string(),
        ];
        for needle in forbidden {
            assert!(!saved.contains(&needle), "secret material leaked: {needle}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
