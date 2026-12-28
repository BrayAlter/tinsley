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
            let f = parse_fields(body);
            let mut nb = Vec::new();
            for (field, wt, varint, bytes) in &f {
                if *field == 1 || *field == 8 || *field == 9 {
                    continue;
                }
                match wt {
                    0 => put_varint_field(&mut nb, *field, *varint),
                    2 => put_bytes_field(&mut nb, *field, bytes),
                    _ => {}
                }
            }
            put_bytes_field(&mut nb, 1, &acct);
            *body = nb;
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
