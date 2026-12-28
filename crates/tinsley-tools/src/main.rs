//! tinsley-tools: client package helpers.
//!
//! Subcommands:
//!   manifest   build data/manifest.json from the local downloaded packages
//!   guard      delete the client's fast-check cache and verify the manifest
//!   backup     hardlink mirror of the package folders into Saved/_tinsley_backup
//!   restore    put missing package files back from the hardlink mirror
//!   status     show live / backup file counts
//!
//! Paths come from environment variables (see `Env` below), never from tracked files.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use clap::{Parser, Subcommand};
use md5::{Digest, Md5};
use serde_json::{json, Map, Value};
use xxhash_rust::xxh3::Xxh3;

mod account;
mod probe;
mod tables;

const TARGET_VERSION: &str = "1.0.1.16";

#[derive(Clone)]
struct Env {
    project_dir: PathBuf,
    saved_dir: PathBuf,
    paks_dir: PathBuf,
    base_resource_dir: PathBuf,
    fast_cache: PathBuf,
    pak_prefix: String,
    cdn_addr: String,
}

fn var(name: &str) -> String {
    env::var(name).unwrap_or_default()
}

impl Env {
    fn from_env() -> Self {
        let project_dir = PathBuf::from(var("TINSLEY_PROJECT_DIR"));
        let saved = var("TINSLEY_SAVED_DIR");
        let saved_dir = if saved.is_empty() {
            project_dir.join("Saved")
        } else {
            PathBuf::from(saved)
        };
        let paks_dir = saved_dir.join("PersistentDownloadDir").join("Paks");
        let base_resource_dir = saved_dir.join("Paks").join("BaseResource");
        let fast_cache = saved_dir
            .join("FastCheckCache")
            .join("fast_check_cache.json");
        let cdn_addr = match var("TINSLEY_CDN_ADDR") {
            s if s.is_empty() => "http://127.0.0.1:8080/".to_string(),
            s => s,
        };
        Self {
            project_dir,
            saved_dir,
            paks_dir,
            base_resource_dir,
            fast_cache,
            pak_prefix: var("TINSLEY_PAK_PREFIX")
                .trim_matches('/')
                .trim_matches('\\')
                .to_string(),
            cdn_addr,
        }
    }

    fn require_saved(&self) -> Result<(), String> {
        if self.project_dir.as_os_str().is_empty()
            && env::var("TINSLEY_SAVED_DIR").unwrap_or_default().is_empty()
        {
            return Err("set TINSLEY_PROJECT_DIR (or TINSLEY_SAVED_DIR)".into());
        }
        Ok(())
    }
}

#[derive(Parser)]
#[command(name = "tinsley-tools", about = "Client package helpers for tinsley")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build data/manifest.json from the local downloaded packages
    Manifest {
        /// Output path (default: <repo>/data/manifest.json)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Delete the fast-check cache and verify the manifest against disk
    Guard,
    /// Hardlink-mirror the package folders into Saved/_tinsley_backup
    Backup,
    /// Restore missing package files from the hardlink mirror
    Restore,
    /// Show live and backup file counts
    Status,
    /// Regenerate the derived content tables from the client table dumps
    ///
    /// After a client update, re-extract the `*.data` table files from the new
    /// paks and run this to refresh `data/*.json` (tasks, teams, drops, npcs,
    /// unlock). Nothing here needs the game installed.
    Tables {
        /// Directory holding the extracted `<table>.data` files
        #[arg(long)]
        tables_dir: PathBuf,
        /// Output directory (default: <repo>/data)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Client package generation these tables come from (for example 1.0.1.16)
        #[arg(long)]
        content_generation: Option<String>,
    },
    /// Build the client patch pak (config override that points the client at the local server)
    Patch {
        /// Local server base URL written into the client config
        #[arg(long, default_value = "http://127.0.0.1:8080")]
        base_url: String,
        /// Keep the client's SDK login instead of switching to account/password.
        /// Needed when the patched client has to reach the live gate through the
        /// recorder: the live gate rejects password-mode logins.
        #[arg(long)]
        keep_auth: bool,
        /// Output pak path (default: <repo>/clientpatch/out/tinsley-patch_P.pak)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Probe a gate for battle data rows (logs in with an account, no SDK token)
    ProbeBattle {
        /// Gate host (required; no default is kept in the repository)
        #[arg(long)]
        host: String,
        /// Gate port
        #[arg(long, default_value_t = 30033)]
        port: u16,
        /// Account user id
        #[arg(long)]
        user: String,
        /// Account password (default: $TINSLEY_PROBE_PASS or prompt)
        #[arg(long)]
        pass: Option<String>,
        /// Client version string sent in the login request
        #[arg(long, default_value = "1.0.1.16")]
        version: String,
        /// Output JSON path
        #[arg(long, default_value = "recon/battle_probe.json")]
        out: PathBuf,
        /// battle_key in CS_Get_Battle_Data_Req
        #[arg(long, default_value_t = 1)]
        battle_key: i64,
        /// enter this map id instead of the role's current map
        #[arg(long, default_value_t = 0)]
        map_id: u64,
        /// battle_field_id (CS_Enter_Battle field 2)
        #[arg(long, default_value_t = 1000001)]
        battle_field: u64,
        /// play_data.type (EBattleType)
        #[arg(long, default_value_t = 4)]
        battle_type: u64,
        /// play_data.id (battle play id)
        #[arg(long, default_value_t = 100017601)]
        play_id: u64,
        /// Comma separated attr ids
        #[arg(long, default_value = "42011,42012,17,15")]
        attr_ids: String,
        /// Comma separated monster ids
        #[arg(long, default_value = "4201104,4201202,4201103,4201201,4201101,4201203,7010101")]
        monsters: String,
        /// SDK appid (CS_Account_Login field 6)
        #[arg(long, default_value = "")]
        appid: String,
        /// SDK channel name (field 7)
        #[arg(long, default_value = "")]
        channel_name: String,
        /// SDK channel token (field 8)
        #[arg(long, default_value = "")]
        channel_token: String,
        /// SDK hei token (field 9); env TINSLEY_PROBE_HEI_TOKEN also works
        #[arg(long, default_value = "")]
        hei_token: String,
        /// SDK channel uid (field 10)
        #[arg(long, default_value = "")]
        channel_uid: String,
        /// Device udid (field 11)
        #[arg(long, default_value = "")]
        udid: String,
        /// dcsession id (field 21)
        #[arg(long, default_value = "")]
        dcsession_id: String,
        /// Language key (field 25)
        #[arg(long, default_value = "en_US")]
        language: String,
        /// user_platform (field 16)
        #[arg(long, default_value = "windows_oversea_release")]
        user_platform: String,
        /// auth_ver (field 13)
        #[arg(long, default_value = "V3")]
        auth_ver: String,
        /// plat_id (field 18, 3 = PC)
        #[arg(long, default_value_t = 3)]
        plat_id: u64,
        /// Path to a device_info JSON blob (field 24)
        #[arg(long)]
        device_info_file: Option<PathBuf>,
        /// game_version_code (field 15)
        #[arg(long, default_value = "")]
        game_version_code: String,
        /// local ipv4 string (field 22)
        #[arg(long, default_value = "")]
        ipv4: String,
    },
    /// Replay a recorded client session against a local gate and log the replies
    Replay {
        /// Gate host
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Gate port
        #[arg(long, default_value_t = 40000)]
        port: u16,
        /// Recorded session file (JSONL from the recorder)
        #[arg(long)]
        capture: PathBuf,
        /// Output JSONL with the local server replies
        #[arg(long)]
        out: PathBuf,
        /// Account id to log in with (a fresh account starts fresh progress)
        #[arg(long)]
        account: String,
        /// Quiet window per request in milliseconds
        #[arg(long, default_value_t = 40)]
        wait_ms: u64,
        /// Environment variable holding the DB password for CS_Account_Login
        /// field 2 (never pass passwords on the command line or in logs).
        /// Empty keeps file-mode login bodies unchanged.
        #[arg(long, default_value = "")]
        password_env: String,
        /// Delay between requests in milliseconds (timing/concurrency tests)
        #[arg(long, default_value_t = 0)]
        request_delay_ms: u64,
        /// Keep the TCP connection open this many ms after the last request
        #[arg(long, default_value_t = 0)]
        hold_ms: u64,
    },
    /// Open a DB-authenticated session and run a JSON step script
    /// (delays/barriers/actions/claims; reusable for G4 concurrency/crash tests)
    G4Session {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 40000)]
        port: u16,
        #[arg(long)]
        username: String,
        /// Environment variable holding the DB password (default TINSLEY_G4_PASSWORD)
        #[arg(long, default_value = "TINSLEY_G4_PASSWORD")]
        password_env: String,
        /// Label written into every JSONL event
        #[arg(long, default_value = "")]
        label: String,
        /// JSON script file: array of step objects or {"steps":[...]}
        #[arg(long)]
        script: Option<PathBuf>,
        /// Output JSONL path (default: stdout)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Delay after login before ready/script in ms
        #[arg(long, default_value_t = 0)]
        login_delay_ms: u64,
        /// Touch this file after a successful login (coordination barrier)
        #[arg(long)]
        ready_file: Option<PathBuf>,
        /// Wait for this file before running script steps
        #[arg(long)]
        wait_file: Option<PathBuf>,
        #[arg(long, default_value_t = 30000)]
        wait_file_timeout_ms: u64,
        /// Hold the connection open this many ms after the script
        #[arg(long, default_value_t = 0)]
        hold_ms: u64,
        /// Only send CS_Account_Login (skip role login/list snapshot commands)
        #[arg(long)]
        login_only: bool,
        /// Default reply collection window per request in ms
        #[arg(long, default_value_t = 300)]
        wait_ms: u64,
        /// Default delay before each scripted send in ms
        #[arg(long, default_value_t = 0)]
        delay_ms: u64,
    },
    /// Send a private-server GM command (items, currency, equipment, testing)
    Gm {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 40000)]
        port: u16,
        #[arg(long)]
        account: String,
        /// Command text, e.g. "grant 11201003 5" or "addequip 71201011 1"
        command: String,
    },
    /// G2 account database operator/service commands and gate auth-smoke
    Account {
        #[command(subcommand)]
        cmd: account::AccountCmd,
    },
}

fn iter_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(dirs) = fs::read_dir(root) else {
        return out;
    };
    let mut dirs: Vec<_> = dirs.flatten().filter(|d| d.path().is_dir()).collect();
    dirs.sort_by_key(|d| d.file_name());
    for d in dirs {
        let Ok(files) = fs::read_dir(d.path()) else {
            continue;
        };
        let mut files: Vec<_> = files.flatten().filter(|f| f.path().is_file()).collect();
        files.sort_by_key(|f| f.file_name());
        let dname = d.file_name().to_string_lossy().into_owned();
        for f in files {
            let rel = format!("{}/{}", dname, f.file_name().to_string_lossy());
            out.push((rel, f.path()));
        }
    }
    out
}

fn mtime_secs(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

struct Hashes {
    size: u64,
    md5: String,
    xxh3: String,
    mtime: i64,
}

fn hash_file(path: &Path) -> io::Result<Hashes> {
    let meta = fs::metadata(path)?;
    let mut f = File::open(path)?;
    let mut md5 = Md5::new();
    let mut x3 = Xxh3::new();
    let mut buf = vec![0u8; 8 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        md5.update(&buf[..n]);
        x3.update(&buf[..n]);
    }
    Ok(Hashes {
        size: meta.len(),
        md5: format!("{:x}", md5.finalize()),
        xxh3: format!("{:016x}", x3.digest()),
        mtime: mtime_secs(&meta),
    })
}

fn load_cache(path: &Path) -> BTreeMap<String, Value> {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Map<String, Value>>(&b).ok())
        .map(|m| m.into_iter().collect())
        .unwrap_or_default()
}

fn cmd_manifest(env: &Env, out: Option<PathBuf>) -> Result<(), String> {
    env.require_saved()?;
    if !env.paks_dir.is_dir() {
        return Err(format!("paks dir not found: {}", env.paks_dir.display()));
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let out = out.unwrap_or_else(|| root.join("data").join("manifest.json"));
    let cache_path = root.join("recon").join("file_hashes.json");
    let mut cache = load_cache(&cache_path);

    let files = iter_files(&env.paks_dir);
    let mut hashes: BTreeMap<String, Hashes> = BTreeMap::new();
    let mut computed = 0usize;
    for (rel, full) in &files {
        let meta = match fs::metadata(full) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let mtime = mtime_secs(&meta);
        let cached = cache.get(rel).and_then(Value::as_array).and_then(|a| {
            Some((
                a.get(1)?.as_u64()?,
                a.get(2)?.as_str()?.to_string(),
                a.get(3)?.as_str()?.to_string(),
                a.get(4)?.as_i64()?,
            ))
        });
        if let Some((size, md5, xxh3, cm)) = cached {
            if size == meta.len() && cm == mtime {
                hashes.insert(
                    rel.clone(),
                    Hashes {
                        size,
                        md5,
                        xxh3,
                        mtime,
                    },
                );
                continue;
            }
        }
        match hash_file(full) {
            Ok(h) => {
                cache.insert(
                    rel.clone(),
                    json!([
                        Path::new(rel)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned()),
                        h.size,
                        h.md5,
                        h.xxh3,
                        h.mtime
                    ]),
                );
                hashes.insert(rel.clone(), h);
                computed += 1;
            }
            Err(e) => eprintln!("skip {rel}: {e}"),
        }
    }
    println!(
        "{} files in {} package dirs (hashed {computed})",
        hashes.len(),
        env.paks_dir.display()
    );

    let mut by_dir: BTreeMap<String, (Vec<Value>, Vec<Value>)> = BTreeMap::new();
    for (id, (rel, h)) in hashes.iter().enumerate() {
        let (dir, name) = rel.split_once('/').unwrap();
        let mut entry = Map::new();
        entry.insert("filename".into(), json!(name));
        entry.insert("path".into(), json!(""));
        entry.insert("MD5".into(), json!(h.md5));
        entry.insert("full_md5".into(), json!(h.md5));
        entry.insert("size".into(), json!(h.size));
        entry.insert("language".into(), json!(""));
        entry.insert("hash".into(), json!(h.xxh3));
        entry.insert("id".into(), json!(id));
        if name.to_lowercase().contains("-base-") {
            entry.insert("tag".into(), json!("BaseResource"));
        }
        let slot = by_dir.entry(dir.to_string()).or_default();
        slot.0.push(Value::Object(entry));
        slot.1.push(json!(name));
    }

    let mut fileinfo: Vec<Value> = Vec::new();
    let mut zipinfo: Vec<Value> = Vec::new();
    let mut total: u64 = 0;
    for (dir, (infos, paks)) in &by_dir {
        let mut size = 0u64;
        let mut seed = String::new();
        for e in infos {
            size += e["size"].as_u64().unwrap_or(0);
            seed.push_str(e["full_md5"].as_str().unwrap_or(""));
        }
        total += size;
        fileinfo.extend(infos.iter().cloned());
        let mut z = Map::new();
        z.insert("zip_name".into(), json!(format!("{dir}.zip")));
        z.insert("path".into(), json!(format!("private/{dir}/{dir}.zip")));
        z.insert("version".into(), json!(TARGET_VERSION));
        z.insert("size".into(), json!(size));
        z.insert(
            "full_md5".into(),
            json!(format!("{:x}", Md5::digest(seed.as_bytes()))),
        );
        z.insert("paks".into(), json!(paks));
        zipinfo.push(Value::Object(z));
    }

    let data = json!({
        "ver": TARGET_VERSION,
        "addr": env.cdn_addr,
        "addrs": [env.cdn_addr],
        "enableAuth": false,
        "hot_update": true,
        "audit": false,
        "hasPreDownload": false,
        "totalsize": total,
        "fileinfo": fileinfo,
        "zipinfo": zipinfo,
    });
    let rsp = json!({ "ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": [data] });
    if let Some(parent) = out.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&out, serde_json::to_vec(&rsp).map_err(|e| e.to_string())?)
        .map_err(|e| format!("write {}: {e}", out.display()))?;
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&cache_path, serde_json::to_vec(&cache).unwrap_or_default());
    println!(
        "wrote {} (fileinfo {}, zipinfo {})",
        out.display(),
        fileinfo.len(),
        zipinfo.len()
    );
    Ok(())
}

fn cmd_guard(env: &Env) -> Result<(), String> {
    if env.fast_cache.exists() {
        fs::remove_file(&env.fast_cache).map_err(|e| format!("remove fast cache: {e}"))?;
        println!("removed fast_check_cache.json");
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let manifest = root.join("data").join("manifest.json");
    let raw = fs::read(&manifest)
        .map_err(|_| "manifest.json missing (run: tinsley-tools manifest)".to_string())?;
    let payload: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let entry = &payload["Data"][0];
    let mut listed: BTreeMap<String, u64> = BTreeMap::new();
    for e in entry["fileinfo"].as_array().into_iter().flatten() {
        if let (Some(n), Some(s)) = (e["filename"].as_str(), e["size"].as_u64()) {
            listed.insert(n.to_string(), s);
        }
    }
    let mut zipped = std::collections::HashSet::new();
    for z in entry["zipinfo"].as_array().into_iter().flatten() {
        for p in z["paks"].as_array().into_iter().flatten() {
            if let Some(n) = p.as_str() {
                zipped.insert(n.to_string());
            }
        }
    }
    let files = iter_files(&env.paks_dir);
    if files.len() != listed.len() {
        return Err(format!(
            "file count mismatch: local={} manifest={}",
            files.len(),
            listed.len()
        ));
    }
    for (rel, full) in &files {
        let name = rel.split_once('/').map(|x| x.1).unwrap_or(rel.as_str());
        let size = fs::metadata(full).map(|m| m.len()).unwrap_or(0);
        match listed.get(name) {
            None => return Err(format!("local file not in manifest: {rel}")),
            Some(&s) if s != size => {
                return Err(format!("size mismatch: {rel} local={size} manifest={s}"))
            }
            _ => {}
        }
        if !zipped.contains(name) {
            return Err(format!("file not in any zipinfo: {name}"));
        }
    }
    println!("guard ok ({} files)", files.len());
    Ok(())
}

fn mirror_root(env: &Env) -> PathBuf {
    env.saved_dir.join("_tinsley_backup")
}

fn cmd_backup(env: &Env) -> Result<(), String> {
    env.require_saved()?;
    let sources = [
        ("PersistentDownloadDir/Paks", env.paks_dir.clone()),
        ("Paks/BaseResource", env.base_resource_dir.clone()),
    ];
    let (mut total, mut linked, mut skipped) = (0usize, 0usize, 0usize);
    for (name, src) in &sources {
        if !src.is_dir() {
            continue;
        }
        let dst_root = mirror_root(env).join(name);
        for (rel, full) in iter_files(src) {
            total += 1;
            let dst = dst_root.join(&rel);
            if let Some(p) = dst.parent() {
                let _ = fs::create_dir_all(p);
            }
            if dst.exists() {
                let same = fs::metadata(&dst).ok().map(|m| m.len())
                    == fs::metadata(&full).ok().map(|m| m.len());
                if same {
                    skipped += 1;
                    continue;
                }
                let _ = fs::remove_file(&dst);
            }
            if fs::hard_link(&full, &dst).is_err() {
                fs::copy(&full, &dst).map_err(|e| format!("copy {}: {e}", full.display()))?;
            }
            linked += 1;
        }
        println!("{name}: mirrored into {}", dst_root.display());
    }
    println!("backup: total={total} linked={linked} already={skipped}");
    Ok(())
}

fn cmd_restore(env: &Env) -> Result<(), String> {
    env.require_saved()?;
    let sources = [
        ("PersistentDownloadDir/Paks", env.paks_dir.clone()),
        ("Paks/BaseResource", env.base_resource_dir.clone()),
    ];
    let (mut restored, mut present) = (0usize, 0usize);
    for (name, dst_root) in &sources {
        let bak_root = mirror_root(env).join(name);
        if !bak_root.is_dir() {
            continue;
        }
        for (rel, bak) in iter_files(&bak_root) {
            let dst = dst_root.join(&rel);
            if dst.exists() {
                present += 1;
                continue;
            }
            if let Some(p) = dst.parent() {
                let _ = fs::create_dir_all(p);
            }
            if fs::hard_link(&bak, &dst).is_err() {
                fs::copy(&bak, &dst).map_err(|e| format!("copy {}: {e}", bak.display()))?;
            }
            restored += 1;
            println!("restored {name}/{rel}");
        }
    }
    println!("restore: restored={restored} present={present}");
    Ok(())
}

fn cmd_status(env: &Env) -> Result<(), String> {
    for (name, src) in [
        ("PersistentDownloadDir/Paks", env.paks_dir.clone()),
        ("Paks/BaseResource", env.base_resource_dir.clone()),
    ] {
        let live = iter_files(&src).len();
        let bak = iter_files(&mirror_root(env).join(name)).len();
        println!("{name}: live={live} backup={bak}");
    }
    Ok(())
}

fn repak_path() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    root.join("tools").join("bin").join("repak.exe")
}

fn rewrite_ini_urls(text: &str, base_url: &str) -> String {
    let url = format!("{}/query_client_url", base_url.trim_end_matches('/'));
    let base = base_url.trim_end_matches('/').to_string();
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("ClientUrlQueryUrl") {
            if let Some((key, _)) = line.split_once('=') {
                out.push_str(key);
                out.push_str("=\"");
                out.push_str(&url);
                out.push_str("\"\n");
                continue;
            }
        }
        if [
            "HotUpdateUrlTest=",
            "ServerUrlTest=",
            "AnnouncementUrlTest=",
            "GachaRecordUrlTest=",
        ]
        .iter()
        .any(|k| trimmed.starts_with(k))
        {
            if let Some((key, _)) = line.split_once('=') {
                out.push_str(key);
                out.push_str("=\"");
                out.push_str(&base);
                out.push_str("\"\n");
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

fn pak_entry(prefix: &str, rel: &str) -> String {
    if prefix.is_empty() {
        rel.to_string()
    } else {
        format!("{prefix}/{rel}")
    }
}

fn cmd_patch(
    env: &Env,
    base_url: &str,
    out: Option<PathBuf>,
    keep_auth: bool,
) -> Result<(), String> {
    let key = var("TINSLEY_PAK_KEY");
    if env.project_dir.as_os_str().is_empty() || key.is_empty() {
        return Err("set TINSLEY_PROJECT_DIR and TINSLEY_PAK_KEY".into());
    }
    let repak = repak_path();
    let pak = env
        .project_dir
        .join("Content")
        .join("Paks")
        .join("pakchunk0-Project-WindowsClient.pak");
    let get = |entry: &str| -> Result<String, String> {
        let o = std::process::Command::new(&repak)
            .args(["-a", &key, "get"])
            .arg(&pak)
            .arg(entry)
            .output()
            .map_err(|e| format!("run repak: {e}"))?;
        if !o.status.success() {
            return Err(format!(
                "repak get {entry} failed: {}",
                String::from_utf8_lossy(&o.stderr)
            ));
        }
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let base = get(&pak_entry(&env.pak_prefix, "Config/BaseVersion.ini"))?;
    let logv = get(&pak_entry(&env.pak_prefix, "Config/LogVerbosity.ini"))?;
    let base = if keep_auth {
        rewrite_ini_urls(&base, base_url)
    } else {
        rewrite_ini_urls(&base.replace("IsAuth=True", "IsAuth=False"), base_url)
    };
    let logv = logv.replace("BlockSavedLogFile=True", "BlockSavedLogFile=False");

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let out = out.unwrap_or_else(|| {
        root.join("clientpatch")
            .join("out")
            .join("tinsley-patch_P.pak")
    });
    let tmp = env::temp_dir().join(format!("tinsley-patch-{}", std::process::id()));
    let cfg = if env.pak_prefix.is_empty() {
        tmp.join("Config")
    } else {
        tmp.join(&env.pak_prefix).join("Config")
    };
    fs::create_dir_all(&cfg).map_err(|e| format!("mkdir: {e}"))?;
    fs::write(cfg.join("BaseVersion.ini"), base).map_err(|e| e.to_string())?;
    fs::write(cfg.join("LogVerbosity.ini"), logv).map_err(|e| e.to_string())?;
    if let Some(p) = out.parent() {
        let _ = fs::create_dir_all(p);
    }
    let status = std::process::Command::new(&repak)
        .args(["pack"])
        .arg(&tmp)
        .arg(&out)
        .args([
            "--version",
            "V11",
            "--mount-point",
            "../../../",
            "--path-hash-seed",
            "12345678",
        ])
        .status()
        .map_err(|e| format!("run repak pack: {e}"))?;
    let _ = fs::remove_dir_all(&tmp);
    if !status.success() {
        return Err("repak pack failed".into());
    }
    println!("wrote {}", out.display());
    Ok(())
}

fn main() {
    // Debug builds of the clap parser / tokio runtime can exceed the default
    // 1 MiB Windows main-thread stack (the release build optimizes this away).
    // Run the CLI on a worker thread with a fixed generous stack so debug and
    // release binaries behave identically.
    let worker = std::thread::Builder::new()
        .name("tinsley-tools".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(run_main)
        .expect("spawn tinsley-tools worker thread");
    if worker.join().is_err() {
        std::process::exit(101);
    }
}

fn run_main() {
    let cli = Cli::parse();
    let env = Env::from_env();
    let res = match cli.cmd {
        Cmd::Manifest { out } => cmd_manifest(&env, out),
        Cmd::Guard => cmd_guard(&env),
        Cmd::Backup => cmd_backup(&env),
        Cmd::Restore => cmd_restore(&env),
        Cmd::Status => cmd_status(&env),
        Cmd::Tables { tables_dir, out, content_generation } => {
            let out = out.unwrap_or_else(|| env.project_dir.join("data"));
            tables::run(&tables_dir, &out, content_generation.as_deref()).map(|lines| {
                for line in lines {
                    println!("{line}");
                }
                println!("derived tables written to {}", out.display());
            })
        }
        Cmd::Patch { base_url, out, keep_auth } => cmd_patch(&env, &base_url, out, keep_auth),
        Cmd::ProbeBattle { host, port, user, pass, version, out, battle_key, map_id, battle_field, battle_type, play_id, attr_ids, monsters, appid, channel_name, channel_token, hei_token, channel_uid, udid, dcsession_id, language, user_platform, auth_ver, plat_id, device_info_file, game_version_code, ipv4 } => {
            let parse_list = |s: &str| -> Vec<u64> {
                s.split(',').filter_map(|x| x.trim().parse::<u64>().ok()).collect()
            };
            let hei_token = if hei_token.is_empty() {
                std::env::var("TINSLEY_PROBE_HEI_TOKEN").unwrap_or_default()
            } else {
                hei_token
            };
            let device_info = device_info_file
                .and_then(|p| fs::read_to_string(p).ok())
                .unwrap_or_default();
            let a = probe::Args {
                host,
                port,
                user,
                pass,
                version,
                out,
                battle_key,
                map_id_override: map_id,
                battle_field,
                battle_type,
                play_id,
                attr_ids: parse_list(&attr_ids).into_iter().map(|x| x as u32).collect(),
                monsters: parse_list(&monsters).into_iter().map(|x| x as i32).collect(),
                appid,
                channel_name,
                channel_token,
                hei_token,
                channel_uid,
                udid,
                dcsession_id,
                language,
                user_platform,
                auth_ver,
                plat_id,
                device_info,
                game_version_code,
                ipv4,
            };
            probe::run(a)
        }
        Cmd::Replay { host, port, capture, out, account, wait_ms, password_env, request_delay_ms, hold_ms } => probe::replay(probe::ReplayArgs {
            host,
            port,
            capture: capture.to_string_lossy().into_owned(),
            out: out.to_string_lossy().into_owned(),
            account,
            wait_ms,
            password_env: if password_env.trim().is_empty() { None } else { Some(password_env) },
            request_delay_ms,
            hold_ms,
        }),
        Cmd::G4Session {
            host,
            port,
            username,
            password_env,
            label,
            script,
            out,
            login_delay_ms,
            ready_file,
            wait_file,
            wait_file_timeout_ms,
            hold_ms,
            login_only,
            wait_ms,
            delay_ms,
        } => probe::g4_session(probe::G4SessionArgs {
            host,
            port,
            username,
            password_env,
            label,
            script: script.map(|p| p.to_string_lossy().into_owned()),
            out: out.map(|p| p.to_string_lossy().into_owned()),
            login_delay_ms,
            ready_file: ready_file.map(|p| p.to_string_lossy().into_owned()),
            wait_file: wait_file.map(|p| p.to_string_lossy().into_owned()),
            wait_file_timeout_ms,
            hold_ms,
            login_only,
            wait_ms,
            delay_ms,
        }),
        Cmd::Gm { host, port, account, command } => probe::gm(probe::GmArgs {
            host,
            port,
            account,
            command,
        }),
        Cmd::Account { cmd } => account::run(cmd),
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
