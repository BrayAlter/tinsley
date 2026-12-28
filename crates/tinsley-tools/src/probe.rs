//! Official gate battle-data probe.
//!
//! Speaks the gate protocol as a client (handshake v2, sealed channel, app
//! envelope), logs in with an account, and asks for the battle data rows
//! (`CS_Get_Battle_Data_Req` -> `SC_Get_Battle_Data_Rsp`) so the encrypted
//! `P_SyncBattleDataSystem` rows can be recorded.
//!
//! Everything it receives is written to a JSON file; the account password is
//! never written anywhere.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use blake2::digest::consts::U32;
use blake2::digest::{Digest, Mac};
use blake2::{Blake2b, Blake2b512, Blake2bMac};
use serde_json::json;
use x25519_dalek::{PublicKey, StaticSecret};

const MT_CLIENT_HELLO: u8 = 1;
const MT_SERVER_HELLO: u8 = 2;
const MT_CLIENT_FINISHED: u8 = 3;
const MT_SERVER_FINISHED: u8 = 4;
const MT_APP: u8 = 5;
const MT_DATA: u8 = 6;
const LABEL_TCP: &[u8] = b"silver-gate-v1/tcp";
const HEADER_LEN: usize = 5;
const PREFIX_LEN: usize = 12;
const TAG_LEN: usize = 16;

const CMD_CS_ACCOUNT_LOGIN: u32 = 10001;
const CMD_SC_ACCOUNT_LOGIN: u32 = 10002;
const CMD_CS_ROLE_LOGIN: u32 = 10007;
const CMD_SC_ROLE_LOGIN: u32 = 10008;
const CMD_CS_ENTER_MAP: u32 = 10013;
const CMD_CS_FIN_ENTER_MAP: u32 = 10015;
const CMD_SC_FIN_ENTER_MAP: u32 = 10016;
const CMD_SC_ENTER_MAP: u32 = 10014;
const CMD_CS_ENTER_BATTLE: u32 = 20900;
const CMD_SC_ENTER_BATTLE: u32 = 20901;
const CMD_CS_START_BATTLE: u32 = 20906;
const CMD_SC_START_BATTLE: u32 = 20907;
const CMD_CS_GET_BATTLE_DATA_REQ: u32 = 20908;
const CMD_SC_GET_BATTLE_DATA_RSP: u32 = 20909;

pub struct Args {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub pass: Option<String>,
    pub version: String,
    pub out: std::path::PathBuf,
    pub battle_key: i64,
    pub battle_field: u64,
    pub map_id_override: u64,
    pub battle_type: u64,
    pub play_id: u64,
    pub attr_ids: Vec<u32>,
    pub monsters: Vec<i32>,
    /// Optional SDK login fields (CS_Account_Login 6..10).
    pub appid: String,
    pub channel_name: String,
    pub channel_token: String,
    pub hei_token: String,
    pub channel_uid: String,
    /// Other fields the real client sends with the login request.
    pub udid: String,
    pub dcsession_id: String,
    pub language: String,
    pub user_platform: String,
    pub auth_ver: String,
    pub plat_id: u64,
    pub device_info: String,
    pub game_version_code: String,
    pub ipv4: String,
}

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

fn open_frame(key: &[u8; 32], header: &[u8], payload: &[u8]) -> Option<(u64, Vec<u8>)> {
    if payload.len() < PREFIX_LEN + TAG_LEN {
        return None;
    }
    let seq = u64::from_le_bytes(payload[0..8].try_into().ok()?);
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

// ---- minimal protobuf helpers ------------------------------------------------

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn put_varint_field(out: &mut Vec<u8>, field: u32, v: u64) {
    put_varint(out, ((field as u64) << 3) | 0);
    put_varint(out, v);
}

fn put_bytes_field(out: &mut Vec<u8>, field: u32, data: &[u8]) {
    put_varint(out, ((field as u64) << 3) | 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn read_varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut s = 0;
    loop {
        let x = *b.get(*i)?;
        *i += 1;
        v |= ((x & 0x7f) as u64) << s;
        if x & 0x80 == 0 {
            return Some(v);
        }
        s += 7;
        if s > 63 {
            return None;
        }
    }
}

/// Returns (field, wire, varint value or bytes).
fn parse_fields(b: &[u8]) -> Vec<(u32, u8, u64, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let Some(k) = read_varint(b, &mut i) else { break };
        let f = (k >> 3) as u32;
        let w = (k & 7) as u8;
        match w {
            0 => {
                let Some(v) = read_varint(b, &mut i) else { break };
                out.push((f, w, v, Vec::new()));
            }
            2 => {
                let Some(l) = read_varint(b, &mut i) else { break };
                let l = l as usize;
                if i + l > b.len() {
                    break;
                }
                out.push((f, w, 0, b[i..i + l].to_vec()));
                i += l;
            }
            5 => {
                if i + 4 > b.len() {
                    break;
                }
                out.push((f, w, 0, b[i..i + 4].to_vec()));
                i += 4;
            }
            1 => {
                if i + 8 > b.len() {
                    break;
                }
                out.push((f, w, 0, b[i..i + 8].to_vec()));
                i += 8;
            }
            _ => break,
        }
    }
    out
}

fn fv(f: &[(u32, u8, u64, Vec<u8>)], field: u32) -> Option<u64> {
    f.iter().find(|x| x.0 == field && x.1 == 0).map(|x| x.2)
}

fn fb(f: &[(u32, u8, u64, Vec<u8>)], field: u32) -> Option<Vec<u8>> {
    f.iter().find(|x| x.0 == field && x.1 == 2).map(|x| x.3.clone())
}

fn build_envelope(cmd: u32, body: &[u8]) -> Vec<u8> {
    let mut hdr = Vec::new();
    put_varint_field(&mut hdr, 1, 1);
    put_varint_field(&mut hdr, 2, cmd as u64);
    put_varint_field(&mut hdr, 3, 1);
    let mut out = Vec::new();
    put_bytes_field(&mut out, 1, &hdr);
    put_bytes_field(&mut out, 2, body);
    out
}

fn parse_envelope(pt: &[u8]) -> Option<(u32, Vec<u8>)> {
    let f = parse_fields(pt);
    let hdr = fb(&f, 1)?;
    let hf = parse_fields(&hdr);
    let cmd = fv(&hf, 2)? as u32;
    let body = fb(&f, 2).unwrap_or_default();
    Some((cmd, body))
}

// ---- connection --------------------------------------------------------------

struct Conn {
    s: TcpStream,
    c2s: [u8; 32],
    s2c: [u8; 32],
    c2s_udp: [u8; 32],
    s2c_udp: [u8; 32],
    conn_id: u64,
    udp_port: u16,
    tx_seq: u64,
    rx_seq: Option<u64>,
    transcript: Vec<(String, u32, String)>,
}

impl Conn {
    fn write_frame(&mut self, f: &[u8]) -> Result<(), String> {
        self.s.write_all(f).map_err(|e| format!("write: {e}"))?;
        Ok(())
    }

    fn read_frame(&mut self) -> Result<(u8, Vec<u8>, Vec<u8>), String> {
        let mut hdr = [0u8; HEADER_LEN];
        self.s.read_exact(&mut hdr).map_err(|e| format!("read header: {e}"))?;
        let len = u32::from_be_bytes(hdr[1..5].try_into().unwrap()) as usize;
        if len > 4 * 1024 * 1024 {
            return Err(format!("frame too large: {len}"));
        }
        let mut payload = vec![0u8; len];
        self.s.read_exact(&mut payload).map_err(|e| format!("read payload: {e}"))?;
        Ok((hdr[0], hdr.to_vec(), payload))
    }

    fn send_app(&mut self, cmd: u32, body: &[u8]) -> Result<(), String> {
        let env = build_envelope(cmd, body);
        let f = seal_frame(&self.c2s, MT_APP, self.tx_seq, &env).ok_or("seal failed")?;
        self.tx_seq += 1;
        self.write_frame(&f)
    }

    /// Read frames until `want_cmd` arrives (or the read timeout hits), collecting
    /// every app message seen.
    fn wait_for(&mut self, want_cmd: u32) -> Result<Option<(u32, Vec<u8>)>, String> {
        loop {
            let (mt, hdr, payload) = match self.read_frame() {
                Ok(v) => v,
                Err(e) => {
                    // Windows reports a socket read timeout as WSAETIMEDOUT (10060),
                    // whose text does not contain "timed out".
                    if e.contains("timed out") || e.contains("WouldBlock") || e.contains("10060") || e.contains("10035") {
                        return Ok(None);
                    }
                    return Err(e);
                }
            };
            match mt {
                MT_APP => {
                    let Some((seq, pt)) = open_frame(&self.s2c, &hdr, &payload) else {
                        return Err("app frame decrypt failed".into());
                    };
                    self.rx_seq = Some(seq);
                    let Some((cmd, body)) = parse_envelope(&pt) else {
                        return Err("app envelope parse failed".into());
                    };
                    self.transcript
                        .push((format!("recv seq={seq}"), cmd, hex(&body)));
                    if cmd == want_cmd {
                        return Ok(Some((cmd, body)));
                    }
                }
                MT_DATA => {
                    // TCP heartbeat or empty data frame: log and continue.
                    if let Some((seq, pt)) = open_frame(&self.s2c, &hdr, &payload) {
                        self.rx_seq = Some(seq);
                        self.transcript.push((
                            format!("recv data seq={seq}"),
                            0,
                            hex(&pt[..pt.len().min(64)]),
                        ));
                    }
                }
                MT_SERVER_FINISHED => {
                    let _ = open_frame(&self.s2c, &hdr, &payload);
                }
                other => {
                    self.transcript
                        .push((format!("recv unknown mt={other}"), 0, hex(&payload[..payload.len().min(64)])));
                }
            }
        }
    }
}

fn handshake(s: TcpStream, verbose: bool) -> Result<Conn, String> {
    let mut conn = Conn {
        s,
        c2s: [0u8; 32],
        s2c: [0u8; 32],
        c2s_udp: [0u8; 32],
        s2c_udp: [0u8; 32],
        conn_id: 0,
        udp_port: 0,
        tx_seq: 0,
        rx_seq: None,
        transcript: Vec::new(),
    };
    let sk = StaticSecret::random();
    let pk = PublicKey::from(&sk);
    let mut ch = Vec::with_capacity(34);
    ch.extend_from_slice(&1u16.to_be_bytes());
    ch.extend_from_slice(pk.as_bytes());
    conn.write_frame(&build_plain_frame(MT_CLIENT_HELLO, &ch))?;

    let (mt, hdr, payload) = conn.read_frame()?;
    if mt != MT_SERVER_HELLO {
        return Err(format!("expected server hello, got msgType {mt} (hdr {})", hex(&hdr)));
    }
    if payload.len() < 48 {
        return Err(format!("server hello too short: {} bytes", payload.len()));
    }
    let sh = payload.clone();
    let connid = u64::from_be_bytes(sh[6..14].try_into().unwrap());
    let udp_port = u16::from_be_bytes(sh[14..16].try_into().unwrap());
    let spk: [u8; 32] = sh[16..48].try_into().unwrap();
    if verbose {
        println!("server hello: connid={connid} udpPort={udp_port} server_pk={}", hex(&spk));
    }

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
    conn.c2s = blake2b_keyed(&tx, &msg);
    conn.s2c = blake2b_keyed(&rx, &msg);
    let mut umsg = Vec::with_capacity(21 + 32);
    umsg.extend_from_slice(b"silver-gate-v1/udp");
    umsg.extend_from_slice(&transcript);
    conn.c2s_udp = blake2b_keyed(&tx, &umsg);
    conn.s2c_udp = blake2b_keyed(&rx, &umsg);
    conn.conn_id = connid;
    conn.udp_port = udp_port;

    // ClientFinished: seq 0, plaintext 01 followed by 16 zero bytes (17 bytes,
    // the exact payload the real client sends).
    let mut fin = vec![0u8; 17];
    fin[0] = 1;
    let f = seal_frame(&conn.c2s, MT_CLIENT_FINISHED, 0, &fin).ok_or("seal finished failed")?;
    conn.write_frame(&f)?;
    conn.tx_seq = 1;

    // ServerFinished (may be followed by other frames).
    let (mt, hdr, payload) = conn.read_frame()?;
    if mt != MT_SERVER_FINISHED {
        return Err(format!("expected server finished, got msgType {mt}"));
    }
    match open_frame(&conn.s2c, &hdr, &payload) {
        Some((seq, pt)) => {
            if verbose {
                println!("server finished: seq={seq} pt={}", hex(&pt));
            }
        }
        None => return Err("server finished decrypt failed".into()),
    }
    Ok(conn)
}

fn read_pass(args: &Args) -> Result<String, String> {
    if let Some(p) = &args.pass {
        if !p.is_empty() {
            return Ok(p.clone());
        }
    }
    if let Ok(p) = std::env::var("TINSLEY_PROBE_PASS") {
        if !p.is_empty() {
            return Ok(p);
        }
    }
    eprint!("account password for '{}': ", args.user);
    let _ = io::stderr().flush();
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|e| format!("read password: {e}"))?;
    let p = line.trim_end_matches(['\r', '\n']).to_string();
    if p.is_empty() {
        return Err("empty password".into());
    }
    Ok(p)
}

/// Send the first UDP heartbeat (implicit registration of the connection with
/// the gate's UDP channel, the same thing the client does right after the
/// handshake).
fn udp_register(host: &str, conn: &Conn) -> Result<(), String> {
    use std::net::UdpSocket;
    let udp_port = if conn.udp_port != 0 { conn.udp_port } else { 30033 };
    let addr = (host, udp_port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve udp {host}:{udp_port}: {e}"))?
        .next()
        .ok_or("no udp address")?;
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("udp bind: {e}"))?;
    sock.set_read_timeout(Some(Duration::from_secs(3))).ok();
    let sent_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut pt = vec![0u8; 17];
    pt[0] = 2;
    pt[1..9].copy_from_slice(&sent_ms.to_be_bytes());
    let counter = 0u64;
    let mut nonce = [0u8; 12];
    nonce[0..8].copy_from_slice(&counter.to_le_bytes());
    let mut dg = Vec::with_capacity(20 + pt.len() + 16);
    dg.extend_from_slice(&conn.conn_id.to_be_bytes());
    dg.extend_from_slice(&counter.to_le_bytes());
    dg.extend_from_slice(&[0u8; 4]);
    let cipher = Aes256Gcm::new_from_slice(&conn.c2s_udp).map_err(|_| "udp cipher")?;
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &pt,
                aad: &dg[0..8],
            },
        )
        .map_err(|_| "udp encrypt failed")?;
    dg.extend_from_slice(&ct);
    sock.send_to(&dg, addr).map_err(|e| format!("udp send: {e}"))?;
    let mut buf = [0u8; 512];
    match sock.recv_from(&mut buf) {
        Ok((n, from)) => {
            println!("udp heartbeat sent ({} bytes) to {addr}; reply {n} bytes from {from}", dg.len());
            if n >= 20 + 16 {
                let ctr = u64::from_le_bytes(buf[8..16].try_into().unwrap());
                let mut rn = [0u8; 12];
                rn[0..8].copy_from_slice(&ctr.to_le_bytes());
                let c2 = Aes256Gcm::new_from_slice(&conn.s2c_udp).map_err(|_| "udp cipher2")?;
                match c2.decrypt(Nonce::from_slice(&rn), Payload { msg: &buf[20..n], aad: &buf[0..8] }) {
                    Ok(p) => println!("udp ack pt ({} bytes): {}", p.len(), hex(&p)),
                    Err(_) => println!("udp ack decrypt failed"),
                }
            }
            Ok(())
        }
        Err(e) => Err(format!("udp reply: {e}")),
    }
}

pub fn run(args: Args) -> Result<(), String> {
    // SDK login (hei_token) does not use the password.
    let pass = if !args.hei_token.is_empty() && args.pass.as_deref().unwrap_or("").is_empty() {
        String::new()
    } else {
        read_pass(&args)?
    };
    let addr = (args.host.as_str(), args.port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve {}:{}: {e}", args.host, args.port))?
        .next()
        .ok_or("no address")?;
    println!("connecting to {addr}");
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(15))
        .map_err(|e| format!("connect: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(8))).ok();
    s.set_write_timeout(Some(Duration::from_secs(8))).ok();
    let mut conn = handshake(s, true)?;
    if let Err(e) = udp_register(&args.host, &conn) {
        println!("udp register: {e}");
    }

    let mut report = json!({
        "host": args.host,
        "port": args.port,
        "user": args.user,
        "steps": [],
        "battle_data": null,
    });

    // 1. CS_Account_Login: account/password, plus the SDK fields when given
    //    (the official gate answers 1805 "sdk login token wrong" without them).
    let mut body = Vec::new();
    // SDK login (captured from the real client) sends no userid/passwd.
    if args.hei_token.is_empty() {
        put_bytes_field(&mut body, 1, args.user.as_bytes());
        put_bytes_field(&mut body, 2, pass.as_bytes());
    }
    put_bytes_field(&mut body, 4, args.version.as_bytes());
    for (field, value) in [
        (6u32, &args.appid),
        (7, &args.channel_name),
        (8, &args.channel_token),
        (9, &args.hei_token),
        (10, &args.channel_uid),
        (11, &args.udid),
        (13, &args.auth_ver),
        (15, &args.game_version_code),
        (16, &args.user_platform),
        (21, &args.dcsession_id),
        (22, &args.ipv4),
        (24, &args.device_info),
        (25, &args.language),
    ] {
        if !value.is_empty() {
            put_bytes_field(&mut body, field, value.as_bytes());
        }
    }
    if args.plat_id != 0 {
        put_varint_field(&mut body, 18, args.plat_id);
    }
    conn.send_app(CMD_CS_ACCOUNT_LOGIN, &body)?;
    let Some((_, reply)) = conn.wait_for(CMD_SC_ACCOUNT_LOGIN)? else {
        return Err("no SC_Account_Login reply within timeout".into());
    };
    let f = parse_fields(&reply);
    let result = fv(&f, 1).unwrap_or(0);
    let world_id = fv(&f, 3).unwrap_or(0);
    let role_id = fb(&f, 6).and_then(|b| fv(&parse_fields(&b), 1)).unwrap_or(0);
    let errmsg = fb(&f, 7).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
    println!("SC_Account_Login: result={result} world_id={world_id} role_id={role_id} errormsg={errmsg:?}");
    report["steps"].as_array_mut().unwrap().push(json!({
        "cmd": CMD_SC_ACCOUNT_LOGIN, "result": result, "world_id": world_id, "role_id": role_id,
        "errormsg": errmsg, "body_hex": hex(&reply),
    }));
    if result != 0 {
        let _ = std::fs::write(&args.out, serde_json::to_string_pretty(&report).unwrap());
        return Err(format!("account login rejected: result={result} errmsg={errmsg:?}"));
    }

    // 2. CS_Role_Login
    let mut body = Vec::new();
    put_varint_field(&mut body, 1, role_id);
    conn.send_app(CMD_CS_ROLE_LOGIN, &body)?;
    let Some((_, reply)) = conn.wait_for(CMD_SC_ROLE_LOGIN)? else {
        return Err("no SC_Role_Login reply".into());
    };
    let f = parse_fields(&reply);
    let rres = fv(&f, 1).unwrap_or(0);
    let mut map_id = fv(&f, 5).unwrap_or(0);
    if args.map_id_override != 0 {
        map_id = args.map_id_override;
    }
    println!("SC_Role_Login: result={rres} map_id={map_id} is_inited_name={:?}", fv(&f, 9));
    report["steps"].as_array_mut().unwrap().push(json!({
        "cmd": CMD_SC_ROLE_LOGIN, "result": rres, "map_id": map_id, "body_hex": hex(&reply),
    }));
    if rres != 0 {
        let _ = std::fs::write(&args.out, serde_json::to_string_pretty(&report).unwrap());
        return Err(format!("role login rejected: result={rres}"));
    }

    // 3. CS_Enter_Map
    let mut body = Vec::new();
    put_varint_field(&mut body, 1, role_id);
    put_varint_field(&mut body, 2, map_id);
    conn.send_app(CMD_CS_ENTER_MAP, &body)?;
    match conn.wait_for(CMD_SC_ENTER_MAP)? {
        Some((_, reply)) => {
            let f = parse_fields(&reply);
            let mres = fv(&f, 1).unwrap_or(0);
            println!("SC_Enter_Map: result={mres} body={}", hex(&reply[..reply.len().min(64)]));
            report["steps"].as_array_mut().unwrap().push(json!({
                "cmd": CMD_SC_ENTER_MAP, "result": mres, "body_hex": hex(&reply),
            }));
        }
        None => println!("SC_Enter_Map: no reply"),
    }

    // 3b. CS_Fin_Enter_Map (the client reports the map finished loading).
    let mut body = Vec::new();
    put_varint_field(&mut body, 1, role_id);
    put_varint_field(&mut body, 2, map_id);
    put_varint_field(&mut body, 3, 0);
    conn.send_app(CMD_CS_FIN_ENTER_MAP, &body)?;
    match conn.wait_for(CMD_SC_FIN_ENTER_MAP)? {
        Some((_, reply)) => {
            println!("SC_Fin_Enter_Map: {} bytes", reply.len());
            report["steps"].as_array_mut().unwrap().push(json!({
                "cmd": CMD_SC_FIN_ENTER_MAP, "body_hex": hex(&reply),
            }));
        }
        None => println!("SC_Fin_Enter_Map: no reply"),
    }

    // 3c. CS_Enter_Battle -> SC_Enter_Battle (battle_uid)
    let mut body = Vec::new();
    put_varint_field(&mut body, 1, args.battle_type);
    put_varint_field(&mut body, 2, args.battle_field);
    put_varint_field(&mut body, 6, args.play_id);
    conn.send_app(CMD_CS_ENTER_BATTLE, &body)?;
    let mut battle_uid: u64 = 0;
    match conn.wait_for(CMD_SC_ENTER_BATTLE)? {
        Some((_, reply)) => {
            let f = parse_fields(&reply);
            let ret = fv(&f, 1).unwrap_or(0);
            battle_uid = fv(&f, 2).unwrap_or(0);
            println!("SC_Enter_Battle: ret={ret} battle_uid={battle_uid} field={:?} seed={:?}", fv(&f, 4), fv(&f, 5));
            report["steps"].as_array_mut().unwrap().push(json!({
                "cmd": CMD_SC_ENTER_BATTLE, "ret": ret, "battle_uid": battle_uid, "body_hex": hex(&reply),
            }));
        }
        None => println!("SC_Enter_Battle: no reply"),
    }

    // 4. CS_Get_Battle_Data_Req
    let mut play = Vec::new();
    put_varint_field(&mut play, 1, args.battle_type);
    put_varint_field(&mut play, 2, args.play_id);
    let mut mons = Vec::new();
    for m in &args.monsters {
        put_varint(&mut mons, *m as u64);
    }
    put_bytes_field(&mut play, 3, &mons);
    let mut attrs = Vec::new();
    for a in &args.attr_ids {
        put_varint(&mut attrs, *a as u64);
    }
    put_bytes_field(&mut play, 4, &attrs);
    let mut body = Vec::new();
    put_varint_field(&mut body, 1, args.battle_key as u64);
    put_bytes_field(&mut body, 2, &play);
    conn.s.set_read_timeout(Some(Duration::from_secs(25))).ok();
    conn.send_app(CMD_CS_GET_BATTLE_DATA_REQ, &body)?;
    match conn.wait_for(CMD_SC_GET_BATTLE_DATA_RSP)? {
        Some((_, reply)) => {
            let f = parse_fields(&reply);
            let res = fv(&f, 1).unwrap_or(0);
            let bk = fv(&f, 2).unwrap_or(0);
            let mut rows = Vec::new();
            for (field, w, _, val) in &f {
                if *field == 4 && *w == 2 {
                    let rf = parse_fields(val);
                    let rr = fv(&rf, 1).unwrap_or(0);
                    let attr = fv(&rf, 2).unwrap_or(0);
                    let data = fb(&rf, 3).unwrap_or_default();
                    println!("  battle row: attr_id={attr} result={rr} data_len={} data={}", data.len(), hex(&data[..data.len().min(96)]));
                    rows.push(json!({ "attr_id": attr, "result": rr, "data_hex": hex(&data) }));
                }
            }
            println!("SC_Get_Battle_Data_Rsp: result={res} battle_key={bk} rows={}", rows.len());
            report["battle_data"] = json!({
                "result": res, "battle_key": bk, "rows": rows, "body_hex": hex(&reply),
            });
        }
        None => println!("SC_Get_Battle_Data_Rsp: no reply within timeout"),
    }

    // 3d. CS_Start_Battle -> SC_Start_Battle
    if battle_uid != 0 {
        let mut body = Vec::new();
        put_varint_field(&mut body, 1, battle_uid);
        put_varint_field(&mut body, 2, args.battle_type);
        put_varint_field(&mut body, 3, args.battle_field);
        put_varint_field(&mut body, 4, args.battle_key as u64);
        conn.send_app(CMD_CS_START_BATTLE, &body)?;
        match conn.wait_for(CMD_SC_START_BATTLE)? {
            Some((_, reply)) => {
                let f = parse_fields(&reply);
                println!("SC_Start_Battle: ret={} uid={:?}", fv(&f, 1).unwrap_or(0), fv(&f, 2));
                report["steps"].as_array_mut().unwrap().push(json!({
                    "cmd": CMD_SC_START_BATTLE, "ret": fv(&f, 1).unwrap_or(0), "body_hex": hex(&reply),
                }));
            }
            None => println!("SC_Start_Battle: no reply"),
        }
    }


    report["transcript"] = conn
        .transcript
        .iter()
        .map(|(dir, cmd, body)| json!({ "dir": dir, "cmd": cmd, "body_hex": body }))
        .collect();
    std::fs::write(&args.out, serde_json::to_string_pretty(&report).unwrap())
        .map_err(|e| format!("write {}: {e}", args.out.display()))?;
    println!("wrote {}", args.out.display());
    Ok(())
}

// ---- replay (capture conformance harness) -----------------------------------

/// Replays a recorded client session against a gate and writes the replies.
///
/// The capture is the recorder's JSONL file. Only `kind: "app"` `c2s` frames are
/// sent. The login body is rebuilt for the given account: the user id field is
/// replaced and the SDK token fields (8, 9) are dropped, so no official
/// credentials ever leave the capture file.
pub struct ReplayArgs {
    pub host: String,
    pub port: u16,
    pub capture: String,
    pub out: String,
    pub account: String,
    pub wait_ms: u64,
    /// Environment variable holding the DB account password. When set, the
    /// rebuilt CS_Account_Login (10001) body carries field 2 from this env var
    /// and replaces any captured field 2. The value is never printed/logged.
    pub password_env: Option<String>,
    /// Optional delay between requests (milliseconds) for timing/concurrency tests.
    pub request_delay_ms: u64,
    /// Optional time to keep the connection open after the last request.
    pub hold_ms: u64,
}

fn rebuild_login_body(body: &[u8], acct: &[u8], password: Option<&[u8]>) -> Vec<u8> {
    let f = parse_fields(body);
    let mut nb = Vec::new();
    for (field, wt, varint, bytes) in &f {
        if *field == 1 || *field == 8 || *field == 9 {
            continue;
        }
        if *field == 2 && password.is_some() {
            continue;
        }
        match wt {
            0 => put_varint_field(&mut nb, *field, *varint),
            2 => put_bytes_field(&mut nb, *field, bytes),
            _ => {}
        }
    }
    put_bytes_field(&mut nb, 1, acct);
    if let Some(pw) = password {
        put_bytes_field(&mut nb, 2, pw);
    }
    nb
}

fn env_password(var: &str, label: &str) -> Result<Vec<u8>, String> {
    if var.trim().is_empty() {
        return Err(format!("{label}: --password-env must name an environment variable"));
    }
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => Ok(v.into_bytes()),
        Ok(_) => Err(format!("{label}: password environment variable {var} is empty")),
        Err(_) => Err(format!("{label}: password environment variable {var} is not set")),
    }
}

fn unhex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i + 1 < b.len() {
        let hi = (b[i] as char).to_digit(16);
        let lo = (b[i + 1] as char).to_digit(16);
        if let (Some(h), Some(l)) = (hi, lo) {
            out.push(((h << 4) | l) as u8);
        }
        i += 2;
    }
    out
}

fn is_timeout(e: &str) -> bool {
    e.contains("timed out") || e.contains("WouldBlock") || e.contains("10060") || e.contains("10035")
}

pub fn replay(args: ReplayArgs) -> Result<(), String> {
    let password = match args.password_env.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(var) => Some(env_password(var, "replay")?),
        None => None,
    };
    let raw = std::fs::read_to_string(&args.capture).map_err(|e| format!("read capture: {e}"))?;
    let mut reqs: Vec<(u32, Vec<u8>)> = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if v.get("kind").and_then(|x| x.as_str()) != Some("app") {
            continue;
        }
        if v.get("dir").and_then(|x| x.as_str()) != Some("c2s") {
            continue;
        }
        let cmd = v.get("cmd").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let body = v
            .get("body")
            .and_then(|x| x.as_str())
            .map(unhex)
            .unwrap_or_default();
        reqs.push((cmd, body));
    }
    let acct = args.account.as_bytes().to_vec();
    for (cmd, body) in reqs.iter_mut() {
        if *cmd == CMD_CS_ACCOUNT_LOGIN {
            *body = rebuild_login_body(body, &acct, password.as_deref());
        }
    }
    let addr = format!("{}:{}", args.host, args.port);
    let sock = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    sock.set_nodelay(true).ok();
    sock.set_read_timeout(Some(Duration::from_millis(3000))).ok();
    let mut conn = handshake(sock, true)?;
    let mut out = String::new();
    let mut total_replies = 0usize;
    let mut closed = false;
    for (i, (cmd, body)) in reqs.iter().enumerate() {
        if i > 0 && args.request_delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(args.request_delay_ms));
        }
        conn.s
            .set_read_timeout(Some(Duration::from_millis(args.wait_ms.max(1))))
            .ok();
        if let Err(e) = conn.send_app(*cmd, body) {
            eprintln!("send #{i} cmd={cmd} failed: {e}");
            closed = true;
            break;
        }
        let mut replies: Vec<(u32, Vec<u8>)> = Vec::new();
        loop {
            match conn.read_frame() {
                Ok((mt, hdr, payload)) => {
                    if mt == MT_APP {
                        if let Some((_seq, pt)) = open_frame(&conn.s2c, &hdr, &payload) {
                            if let Some((rcmd, rbody)) = parse_envelope(&pt) {
                                replies.push((rcmd, rbody));
                            }
                        }
                    }
                }
                Err(e) => {
                    if is_timeout(&e) {
                        break;
                    }
                    eprintln!("read error after #{i} cmd={cmd}: {e}");
                    closed = true;
                    break;
                }
            }
        }
        total_replies += replies.len();
        let mut line = format!("{{\"i\":{i},\"req\":{cmd},\"replies\":[");
        for (k, (rc, rb)) in replies.iter().enumerate() {
            if k > 0 {
                line.push(',');
            }
            line.push_str(&format!("{{\"cmd\":{rc},\"body\":\"{}\"}}", hex(rb)));
        }
        line.push_str("]}");
        out.push_str(&line);
        out.push('\n');
        if closed {
            break;
        }
    }
    std::fs::write(&args.out, out).map_err(|e| format!("write out: {e}"))?;
    println!(
        "replay: {} requests, {} replies -> {}",
        reqs.len(),
        total_replies,
        args.out
    );
    if args.hold_ms > 0 {
        std::thread::sleep(Duration::from_millis(args.hold_ms));
    }
    Ok(())
}

// ---- direct GM command client (private-server testing) ----------------------

pub struct GmArgs {
    pub host: String,
    pub port: u16,
    pub account: String,
    pub command: String,
}

/// Connect as `account`, do the normal 10001 login, send CS_REQ_GM (104) with
/// the command text and print the SC_NTF_GM_TEXT (105) reply. Commands are
/// handled by progression_net::gm_command, e.g. "grant 11201003 5",
/// "addmoney 1 50000", "addequip 71201011 1", "addmotive 12031001 1",
/// "setworld 2", "setlevel 1001 20".
pub fn gm(args: GmArgs) -> Result<(), String> {
    let addr = format!("{}:{}", args.host, args.port);
    let sock = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    sock.set_nodelay(true).ok();
    sock.set_read_timeout(Some(Duration::from_millis(800))).ok();
    let mut conn = handshake(sock, true)?;
    let mut login = Vec::new();
    put_bytes_field(&mut login, 1, args.account.as_bytes());
    conn.send_app(CMD_CS_ACCOUNT_LOGIN, &login)?;
    let _ = conn.wait_for(CMD_SC_ACCOUNT_LOGIN)?;
    let mut body = Vec::new();
    put_bytes_field(&mut body, 1, args.command.as_bytes());
    conn.send_app(104, &body)?;
    match conn.wait_for(105)? {
        Some((_, reply)) => {
            let f = parse_fields(&reply);
            let text = fb(&f, 1).unwrap_or_default();
            println!("{}", String::from_utf8_lossy(&text));
        }
        None => {
            // collect any late reply frames briefly
            println!("no GM reply (command may still have executed)");
        }
    }
    Ok(())
}

/// G4 live concurrency/crash session tool arguments.
pub struct G4SessionArgs {
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Environment variable holding the DB password (never a CLI password flag).
    pub password_env: String,
    pub label: String,
    pub script: Option<String>,
    pub out: Option<String>,
    /// Delay after login before ready/script in milliseconds.
    pub login_delay_ms: u64,
    /// Touch this file after a successful login (coordination barrier).
    pub ready_file: Option<String>,
    /// Wait for this file to exist before running script steps.
    pub wait_file: Option<String>,
    pub wait_file_timeout_ms: u64,
    /// Keep the connection open for this many milliseconds after the script.
    pub hold_ms: u64,
    /// Only perform CS_Account_Login (skip role login/list snapshot commands).
    pub login_only: bool,
    /// Default reply collection window per request in milliseconds.
    pub wait_ms: u64,
    /// Default delay before each scripted send in milliseconds.
    pub delay_ms: u64,
}

struct JsonlSink {
    file: Option<std::fs::File>,
}

impl JsonlSink {
    fn new(path: Option<&str>) -> Result<Self, String> {
        match path {
            None => Ok(Self { file: None }),
            Some(p) => {
                let path = std::path::Path::new(p);
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .map_err(|e| format!("open g4-session output {p}: {e}"))?;
                Ok(Self { file: Some(file) })
            }
        }
    }

    fn emit(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let line = serde_json::to_string(value).map_err(|e| format!("serialize event: {e}"))?;
        if let Some(f) = self.file.as_mut() {
            writeln!(f, "{line}").map_err(|e| format!("write g4-session output: {e}"))?;
            let _ = f.flush();
        } else {
            println!("{line}");
        }
        Ok(())
    }
}

fn g4_role_id_for(account: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in account.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    1_000_000_000 + (h % 3_000_000_000)
}

fn collect_app_replies(
    conn: &mut Conn,
    wait_ms: u64,
) -> (Vec<(u32, Vec<u8>)>, bool, Option<String>) {
    conn.s
        .set_read_timeout(Some(Duration::from_millis(wait_ms.max(1))))
        .ok();
    let mut replies = Vec::new();
    loop {
        match conn.read_frame() {
            Ok((mt, hdr, payload)) => {
                if mt == MT_APP {
                    if let Some((_seq, pt)) = open_frame(&conn.s2c, &hdr, &payload) {
                        if let Some((rcmd, rbody)) = parse_envelope(&pt) {
                            replies.push((rcmd, rbody));
                        }
                    }
                }
            }
            Err(e) => {
                if is_timeout(&e) {
                    return (replies, false, None);
                }
                return (replies, true, Some(e));
            }
        }
    }
}

fn replies_json(replies: &[(u32, Vec<u8>)]) -> Vec<serde_json::Value> {
    replies
        .iter()
        .map(|(c, b)| json!({"cmd": c, "body": hex(b)}))
        .collect()
}

fn encode_g4_action_body(action_id: u64, task_type: u64, progress: u64) -> Vec<u8> {
    let mut body = Vec::new();
    put_varint_field(&mut body, 1, action_id);
    put_varint_field(&mut body, 2, task_type);
    put_varint_field(&mut body, 3, progress);
    body
}

fn encode_g4_achievement_claim_body(id: u64) -> Vec<u8> {
    let mut inner = Vec::new();
    put_varint_field(&mut inner, 1, id);
    let mut body = Vec::new();
    put_bytes_field(&mut body, 1, &inner);
    body
}

fn g4_send_spec(send: &serde_json::Value) -> Result<(u32, Vec<u8>), String> {
    let obj = send.as_object().ok_or("send must be an object")?;
    let mut cmd = obj.get("cmd").and_then(|v| v.as_u64()).map(|v| v as u32);
    let body = if let Some(action) = obj.get("action") {
        let a = action.as_object().ok_or("send.action must be an object")?;
        let aid = a
            .get("action_id")
            .and_then(|v| v.as_u64())
            .ok_or("send.action.action_id (u64) is required")?;
        let task_type = a.get("task_type").and_then(|v| v.as_u64()).unwrap_or(1);
        let progress = a.get("progress").and_then(|v| v.as_u64()).unwrap_or(1);
        if cmd.is_none() {
            cmd = Some(10303);
        }
        encode_g4_action_body(aid, task_type, progress)
    } else if let Some(claim) = obj.get("claim") {
        let c = claim.as_object().ok_or("send.claim must be an object")?;
        let kind = c.get("kind").and_then(|v| v.as_str()).unwrap_or("achievement");
        let id = c
            .get("id")
            .and_then(|v| v.as_u64())
            .ok_or("send.claim.id (u64) is required")?;
        match kind {
            "achievement" => {
                if cmd.is_none() {
                    cmd = Some(20452);
                }
                encode_g4_achievement_claim_body(id)
            }
            "achievement_claim" => {
                if cmd.is_none() {
                    cmd = Some(20452);
                }
                encode_g4_achievement_claim_body(id)
            }
            other => return Err(format!("unknown send.claim.kind {other}")),
        }
    } else if let Some(h) = obj.get("body_hex").and_then(|v| v.as_str()) {
        unhex(h)
    } else {
        let mut body = Vec::new();
        if let Some(m) = obj.get("varint_fields").and_then(|v| v.as_object()) {
            for (k, v) in m {
                let field = k
                    .parse::<u32>()
                    .map_err(|_| format!("varint_fields key {k} must be a field number"))?;
                let n = v
                    .as_u64()
                    .ok_or_else(|| format!("varint_fields.{k} must be an unsigned integer"))?;
                put_varint_field(&mut body, field, n);
            }
        }
        if let Some(m) = obj.get("bytes_fields_hex").and_then(|v| v.as_object()) {
            for (k, v) in m {
                let field = k
                    .parse::<u32>()
                    .map_err(|_| format!("bytes_fields_hex key {k} must be a field number"))?;
                let s = v
                    .as_str()
                    .ok_or_else(|| format!("bytes_fields_hex.{k} must be a hex string"))?;
                put_bytes_field(&mut body, field, &unhex(s));
            }
        }
        body
    };
    let cmd = cmd.ok_or("send.cmd is required when no action/claim sets a default")?;
    Ok((cmd, body))
}

fn wait_for_file(path: &str, timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if std::path::Path::new(path).exists() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn touch_file(path: &str, content: &str) -> Result<(), String> {
    let p = std::path::Path::new(path);
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(p, content.as_bytes()).map_err(|e| format!("write {path}: {e}"))
}

fn g4_script_steps(script: Option<&str>) -> Result<Vec<serde_json::Value>, String> {
    let Some(path) = script else { return Ok(Vec::new()) };
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read script {path}: {e}"))?;
    let doc: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse script JSON: {e}"))?;
    if let Some(arr) = doc.as_array() {
        Ok(arr.clone())
    } else if let Some(arr) = doc.get("steps").and_then(|v| v.as_array()) {
        Ok(arr.clone())
    } else {
        Err("script must be a JSON array of step objects or {\"steps\":[...]}".into())
    }
}

/// Open a DB-authenticated gate session, optionally execute a JSON step script
/// (delays/barriers/selected post-login commands/crafted action or claim
/// requests), keep it connected, and emit JSONL evidence. The password is read
/// only from the named environment variable and is never printed/logged.
pub fn g4_session(args: G4SessionArgs) -> Result<(), String> {
    let password = env_password(&args.password_env, "g4-session")?;
    let script = g4_script_steps(args.script.as_deref())?;
    let mut sink = JsonlSink::new(args.out.as_deref())?;
    let addr = format!("{}:{}", args.host, args.port);
    let sock = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    sock.set_nodelay(true).ok();
    sock.set_read_timeout(Some(Duration::from_millis(3000))).ok();
    sock.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let mut conn = handshake(sock, false)?;
    sink.emit(&json!({
        "event": "connected",
        "label": args.label,
        "host": args.host,
        "port": args.port,
        "username": args.username,
        "pid": std::process::id(),
    }))?;

    let mut login: Vec<(u32, Vec<u8>, bool)> = Vec::new();
    let mut login_body = Vec::new();
    put_bytes_field(&mut login_body, 1, args.username.as_bytes());
    put_bytes_field(&mut login_body, 2, &password);
    login.push((CMD_CS_ACCOUNT_LOGIN, login_body, true));
    if !args.login_only {
        let rid = g4_role_id_for(&args.username);
        let mut role_body = Vec::new();
        put_varint_field(&mut role_body, 1, rid);
        login.push((CMD_CS_ROLE_LOGIN, role_body, false));
        login.push((10101, Vec::new(), false)); // character list
        login.push((10300, Vec::new(), false)); // task list
        login.push((10910, Vec::new(), false)); // unlock data
    }
    let login_wait = args.wait_ms.max(300);
    let mut login_accepted = false;
    for (idx, (cmd, body, redact_body)) in login.iter().enumerate() {
        if let Err(e) = conn.send_app(*cmd, body) {
            let _ = sink.emit(&json!({
                "event": "login_send_error", "label": args.label,
                "index": idx, "cmd": cmd, "error": e,
            }));
            return Err(format!("login send failed for cmd {cmd}: {e}"));
        }
        let wait_ms = if idx == 0 { login_wait.max(800) } else { login_wait };
        let (replies, closed, read_err) = collect_app_replies(&mut conn, wait_ms);
        let accepted = if *cmd == CMD_CS_ACCOUNT_LOGIN {
            replies
                .iter()
                .find(|(c, _)| *c == CMD_SC_ACCOUNT_LOGIN)
                .map(|(_, b)| fv(&parse_fields(b), 1).unwrap_or(0) == 0)
        } else {
            None
        };
        sink.emit(&json!({
            "event": "login_step",
            "label": args.label,
            "index": idx,
            "cmd": cmd,
            "login_request_body_redacted": redact_body,
            "replies": replies_json(&replies),
            "accepted": accepted,
            "closed": closed,
            "error": read_err,
        }))?;
        if *cmd == CMD_CS_ACCOUNT_LOGIN {
            match accepted {
                Some(true) => login_accepted = true,
                Some(false) => {
                    sink.emit(&json!({
                        "event": "summary", "label": args.label,
                        "login_ok": false, "commands_sent": 0, "closed": closed,
                        "error": "account_login_rejected",
                    }))?;
                    return Err("account login rejected".into());
                }
                None => {
                    sink.emit(&json!({
                        "event": "summary", "label": args.label,
                        "login_ok": false, "commands_sent": 0, "closed": closed,
                        "error": if closed { "connection_closed_during_login" } else { "no_sc_account_login_reply" },
                    }))?;
                    return Err("account login reply missing or connection closed".into());
                }
            }
        }
        if closed {
            sink.emit(&json!({
                "event": "summary", "label": args.label,
                "login_ok": login_accepted, "commands_sent": 0, "closed": true,
                "error": read_err.unwrap_or_else(|| "connection_closed".into()),
            }))?;
            return Err("connection closed during login".into());
        }
    }
    if !login_accepted {
        return Err("account login was not accepted".into());
    }
    if args.login_delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(args.login_delay_ms));
    }
    if let Some(path) = args.ready_file.as_deref() {
        touch_file(path, &format!("{}\n", std::process::id()))?;
        sink.emit(&json!({
            "event": "ready_file", "label": args.label, "path": path,
        }))?;
    }
    if let Some(path) = args.wait_file.as_deref() {
        let ok = wait_for_file(path, args.wait_file_timeout_ms);
        sink.emit(&json!({
            "event": "wait_file", "label": args.label, "path": path,
            "ok": ok, "timeout_ms": args.wait_file_timeout_ms,
        }))?;
        if !ok {
            let _ = sink.emit(&json!({
                "event": "summary", "label": args.label, "login_ok": true,
                "commands_sent": 0, "closed": false, "error": "wait_file_timeout",
            }));
            return Err(format!("timed out waiting for file {path}"));
        }
    }

    let mut commands_sent = 0usize;
    let mut conn_closed = false;
    let mut script_error: Option<String> = None;
    for (step_idx, step) in script.iter().enumerate() {
        let Some(obj) = step.as_object() else {
            script_error = Some(format!("script step {step_idx} is not an object"));
            break;
        };
        if let Some(ms) = obj.get("wait_ms").and_then(|v| v.as_u64()) {
            std::thread::sleep(Duration::from_millis(ms));
            let _ = sink.emit(&json!({
                "event": "wait", "label": args.label, "step": step_idx, "wait_ms": ms,
            }));
        }
        if let Some(path) = obj.get("wait_file").and_then(|v| v.as_str()) {
            let timeout = obj
                .get("timeout_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(args.wait_file_timeout_ms);
            let ok = wait_for_file(path, timeout);
            let _ = sink.emit(&json!({
                "event": "wait_file", "label": args.label, "step": step_idx,
                "path": path, "ok": ok, "timeout_ms": timeout,
            }));
            if !ok {
                script_error = Some(format!("step {step_idx}: wait_file timeout {path}"));
                break;
            }
        }
        if let Some(path) = obj.get("touch_file").and_then(|v| v.as_str()) {
            let content = obj.get("content").and_then(|v| v.as_str()).unwrap_or("");
            if let Err(e) = touch_file(path, content) {
                script_error = Some(format!("step {step_idx}: {e}"));
                break;
            }
            let _ = sink.emit(&json!({
                "event": "touch_file", "label": args.label, "step": step_idx, "path": path,
            }));
        }
        if obj.get("close").and_then(|v| v.as_bool()) == Some(true) {
            let _ = sink.emit(&json!({
                "event": "close", "label": args.label, "step": step_idx,
            }));
            conn_closed = true;
            break;
        }
        if let Some(ms) = obj.get("hold_ms").and_then(|v| v.as_u64()) {
            if ms > 0 {
                std::thread::sleep(Duration::from_millis(ms));
            }
            let _ = sink.emit(&json!({
                "event": "hold", "label": args.label, "step": step_idx, "hold_ms": ms,
            }));
        }
        if let Some(send) = obj.get("send") {
            let (cmd, body) = match g4_send_spec(send) {
                Ok(v) => v,
                Err(e) => {
                    script_error = Some(format!("step {step_idx}: {e}"));
                    break;
                }
            };
            let delay = obj
                .get("delay_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(args.delay_ms);
            let wait = obj
                .get("wait_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(args.wait_ms);
            let tag = obj.get("tag").and_then(|v| v.as_str()).unwrap_or("");
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            let started = std::time::Instant::now();
            if let Err(e) = conn.send_app(cmd, &body) {
                let _ = sink.emit(&json!({
                    "event": "send_error", "label": args.label, "step": step_idx,
                    "tag": tag, "cmd": cmd, "request_hex": hex(&body),
                    "delay_ms": delay, "error": e, "closed": true,
                }));
                conn_closed = true;
                break;
            }
            commands_sent += 1;
            let (replies, closed, read_err) = collect_app_replies(&mut conn, wait);
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let _ = sink.emit(&json!({
                "event": "send", "label": args.label, "step": step_idx, "tag": tag,
                "cmd": cmd, "request_hex": hex(&body),
                "delay_ms": delay, "wait_ms": wait,
                "replies": replies_json(&replies),
                "elapsed_ms": elapsed_ms,
                "closed": closed, "error": read_err,
            }));
            if closed {
                conn_closed = true;
                break;
            }
        }
    }
    if args.hold_ms > 0 && !conn_closed {
        std::thread::sleep(Duration::from_millis(args.hold_ms));
        let _ = sink.emit(&json!({
            "event": "hold", "label": args.label, "hold_ms": args.hold_ms,
        }));
    }
    if !conn_closed {
        // Dropping conn closes the TCP connection (connection-loss / clean end).
    }
    sink.emit(&json!({
        "event": "summary",
        "label": args.label,
        "login_ok": true,
        "commands_sent": commands_sent,
        "closed": conn_closed,
        "script_error": script_error,
        "hold_ms": args.hold_ms,
        "pid": std::process::id(),
    }))?;
    Ok(())
}

#[cfg(test)]
mod g4_tests {
    use super::*;

    #[test]
    fn login_body_rebuild_replaces_account_and_password() {
        let mut orig = Vec::new();
        put_bytes_field(&mut orig, 1, b"olduser");
        put_bytes_field(&mut orig, 2, b"oldpass");
        put_bytes_field(&mut orig, 8, b"sdk-token");
        put_bytes_field(&mut orig, 9, b"hei-token");
        put_varint_field(&mut orig, 5, 7);
        let rebuilt = rebuild_login_body(&orig, b"newuser", Some(b"dbpass"));
        let f = parse_fields(&rebuilt);
        assert_eq!(fb(&f, 1).as_deref(), Some(&b"newuser"[..]));
        assert_eq!(fb(&f, 2).as_deref(), Some(&b"dbpass"[..]));
        assert!(fb(&f, 8).is_none());
        assert!(fb(&f, 9).is_none());
        assert_eq!(fv(&f, 5), Some(7));
        // File-mode default: no password env -> existing field 2 preserved/absent.
        let file_mode = rebuild_login_body(&orig, b"newuser", None);
        let ff = parse_fields(&file_mode);
        assert_eq!(fb(&ff, 2).as_deref(), Some(&b"oldpass"[..]));
        let no_pass = rebuild_login_body(&[], b"acct", None);
        let nf = parse_fields(&no_pass);
        assert_eq!(fb(&nf, 1).as_deref(), Some(&b"acct"[..]));
        assert!(fb(&nf, 2).is_none());
    }

    #[test]
    fn g4_action_and_claim_bodies_match_client_encoders() {
        let body = encode_g4_action_body(11001001, 2, 1);
        let f = parse_fields(&body);
        assert_eq!(fv(&f, 1), Some(11001001));
        assert_eq!(fv(&f, 2), Some(2));
        assert_eq!(fv(&f, 3), Some(1));
        let claim = encode_g4_achievement_claim_body(10101);
        let cf = parse_fields(&claim);
        let inner = fb(&cf, 1).unwrap();
        assert_eq!(fv(&parse_fields(&inner), 1), Some(10101));
        let spec = json!({"claim": {"kind": "achievement", "id": 10101}});
        let (cmd, b) = g4_send_spec(&spec).unwrap();
        assert_eq!(cmd, 20452);
        assert_eq!(b, claim);
        let spec2 = json!({"action": {"action_id": 1234, "task_type": 1}});
        let (cmd2, b2) = g4_send_spec(&spec2).unwrap();
        assert_eq!(cmd2, 10303);
        assert_eq!(b2, encode_g4_action_body(1234, 1, 1));
        let spec3 = json!({"cmd": 20012, "varint_fields": {"1": 360}});
        let (cmd3, b3) = g4_send_spec(&spec3).unwrap();
        assert_eq!(cmd3, 20012);
        assert_eq!(fv(&parse_fields(&b3), 1), Some(360));
    }

    #[test]
    fn g4_role_id_matches_known_fnv_value() {
        // Same formula as tools/capture/test_integrated_gameplay.role_id_for.
        let mut h: u64 = 0xCBF29CE484222325;
        for b in b"qaudtest" {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x100000001B3);
        }
        let expected = 1_000_000_000 + (h % 3_000_000_000);
        assert_eq!(g4_role_id_for("qaudtest"), expected);
    }
}

/// Protocol-level authentication smoke test arguments.
pub struct AuthSmokeArgs {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    /// Keep the TCP connection (and therefore the DB session lease) open for
    /// this many milliseconds after the SC_Account_Login reply.
    pub hold_ms: u64,
}

/// Perform the stock gate handshake/envelope and send CS_Account_Login (10001)
/// with field 1 = username and field 2 = password, then print a single JSON
/// summary of the SC_Account_Login (10002) reply. The password is never
/// printed, stored or included in the output; only command/result/byte counts
/// and the echoed username match flag are reported.
pub fn auth_smoke(args: AuthSmokeArgs) -> Result<(), String> {
    let addr = format!("{}:{}", args.host, args.port);
    let sock = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    sock.set_nodelay(true).ok();
    sock.set_read_timeout(Some(Duration::from_secs(8))).ok();
    sock.set_write_timeout(Some(Duration::from_secs(8))).ok();
    let mut conn = handshake(sock, false)?;

    let mut body = Vec::new();
    put_bytes_field(&mut body, 1, args.username.as_bytes());
    put_bytes_field(&mut body, 2, args.password.as_bytes());
    conn.send_app(CMD_CS_ACCOUNT_LOGIN, &body)?;

    let outcome = match conn.wait_for(CMD_SC_ACCOUNT_LOGIN) {
        Ok(Some((_, reply))) => {
            let f = parse_fields(&reply);
            let result = fv(&f, 1).unwrap_or(0);
            let world_id = fv(&f, 3).unwrap_or(0);
            let role_id = fb(&f, 6)
                .and_then(|b| fv(&parse_fields(&b), 1))
                .unwrap_or(0);
            let echoed = fb(&f, 8).map(|b| String::from_utf8_lossy(&b).to_string());
            let echo_matches = echoed.as_deref() == Some(args.username.as_str());
            json!({
                "ok": true,
                "command": CMD_SC_ACCOUNT_LOGIN,
                "accepted": result == 0,
                "result": result,
                "world_id": world_id,
                "role_id": role_id,
                "username_echo_matches": echo_matches,
                "response_bytes": reply.len(),
            })
        }
        Ok(None) => json!({
            "ok": false,
            "command": CMD_SC_ACCOUNT_LOGIN,
            "accepted": false,
            "result": null,
            "error": "no_sc_account_login_reply_within_timeout",
            "response_bytes": 0,
        }),
        Err(e) => json!({
            "ok": false,
            "command": CMD_SC_ACCOUNT_LOGIN,
            "accepted": false,
            "result": null,
            "error": e,
            "response_bytes": 0,
        }),
    };
    println!("{outcome}");
    if args.hold_ms > 0 {
        std::thread::sleep(Duration::from_millis(args.hold_ms));
    }
    Ok(())
}
