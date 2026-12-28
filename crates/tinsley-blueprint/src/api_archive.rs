//! Archive (checkpoints): list, inspect, verify, create, clone and restore.
//! Protected snapshots/accounts are never overwritten or restored by Blueprint.
//!
//! Mutating archive operations (create/clone/restore) require both the game
//! gateway and recorder gateway to be stopped (offline/quiescence gate) and
//! additionally take a cross-process advisory lock under
//! `<data>/checkpoints/.checkpoint.lock` shared with
//! `tools/capture/checkpoint_manager.py`, so Blueprint and Python checkpoint
//! tooling cannot interleave checkpoint/target writes. See
//! `docs/operations/CHECKPOINT-SAFETY.md` for guarantees and limits.

use crate::auth::AuthUser;
use crate::data;
use crate::error::{ApiError, ApiResult};
use crate::sha256::sha256_file;
use crate::util::{atomic_write_bytes, is_safe_account, is_safe_name, now_ms, read_json};
use crate::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

/// Cross-process advisory lock directory under `data/checkpoints`. Shared with
/// `tools/capture/checkpoint_manager.py`: same directory name and `owner.json`
/// schema (`pid`, `host`, `acquired_ms`, `token`, `tool`).
pub const CHECKPOINT_LOCK_DIR_NAME: &str = ".checkpoint.lock";
const LOCK_OWNER_FILE: &str = "owner.json";
/// A lock directory whose owner metadata is missing/unreadable is only
/// reclaimed after this grace period (a holder may have created the directory
/// but not yet written `owner.json`).
const LOCK_UNREADABLE_STALE_MS: i64 = 60_000;
/// Absolute last-resort staleness fallback for a readable owner that is not a
/// dead same-host PID (covers PID reuse/reboot cases). Normal operations are
/// expected to finish far sooner.
const LOCK_MAX_AGE_MS: i64 = 12 * 60 * 60 * 1000;
const LOCK_ACQUIRE_ATTEMPTS: usize = 3;

/// Hostname used for same-host PID liveness checks in lock metadata. Mirrors
/// Python's `local_hostname()` (`COMPUTERNAME`/`HOSTNAME`, lowercased).
pub fn checkpoint_lock_hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
        .trim()
        .to_ascii_lowercase()
}

fn lock_pid_alive(pid: u32) -> Option<bool> {
    if pid == 0 {
        return Some(false);
    }
    #[cfg(windows)]
    {
        Some(crate::winprobe::alive(pid, None))
    }
    #[cfg(target_os = "linux")]
    {
        Some(FsPath::new(&format!("/proc/{pid}")).exists())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = pid;
        None
    }
}

fn read_lock_owner(lock_dir: &FsPath) -> Option<Value> {
    let raw = fs::read(lock_dir.join(LOCK_OWNER_FILE)).ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    v.is_object().then_some(v)
}

/// Returns `Some(reason)` only when the existing lock is provably stale:
/// the owner is a dead process on this host, the owner metadata is
/// missing/unreadable past the grace period, or the lock age exceeds the
/// absolute maximum. A lock owned by a live same-host PID is never reclaimed
/// early, so two active processes fail with "busy" instead of interleaving.
fn stale_lock_reason(lock_dir: &FsPath) -> Option<String> {
    let now = now_ms();
    if let Some(owner) = read_lock_owner(lock_dir) {
        let pid = owner
            .get("pid")
            .and_then(|v| v.as_u64())
            .map(|p| p.min(u32::MAX as u64) as u32);
        let host = owner
            .get("host")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let age = owner.get("acquired_ms").and_then(|v| v.as_i64()).map(|a| now - a);
        if let Some(age) = age {
            let same_host = !host.is_empty() && host == checkpoint_lock_hostname();
            if same_host {
                if let Some(pid) = pid {
                    if lock_pid_alive(pid) == Some(false) {
                        return Some(format!("owner pid {pid} is not running"));
                    }
                }
            }
            if age > LOCK_MAX_AGE_MS {
                return Some(format!(
                    "lock age {age}ms exceeds maximum {LOCK_MAX_AGE_MS}ms"
                ));
            }
            return None;
        }
    }
    // Missing/unreadable/incomplete owner metadata: only reclaim after grace,
    // measured from the owner file mtime when present, else the lock dir mtime.
    let mtime = crate::util::modified_ms(&lock_dir.join(LOCK_OWNER_FILE))
        .or_else(|| crate::util::modified_ms(lock_dir));
    match mtime {
        Some(m) if now - m > LOCK_UNREADABLE_STALE_MS => {
            Some("lock owner metadata missing or unreadable".to_string())
        }
        _ => None,
    }
}

fn lock_busy_error(lock_dir: &FsPath) -> ApiError {
    let detail = match read_lock_owner(lock_dir) {
        Some(owner) => format!(
            "pid {} on host {} since {}",
            owner.get("pid").map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
            owner.get("host").and_then(|v| v.as_str()).unwrap_or("?"),
            owner.get("acquired_ms").map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
        ),
        None => "owner metadata unavailable".to_string(),
    };
    ApiError::conflict(format!(
        "checkpoint lock busy: another checkpoint operation is in progress ({detail}); retry after it finishes, or remove the stale lock directory data/checkpoints/{CHECKPOINT_LOCK_DIR_NAME} manually if no such process exists"
    ))
}

/// Held cross-process advisory lock. Released on drop (including error and
/// panic/unwind paths).
pub struct CheckpointLock {
    dir: PathBuf,
    token: String,
    released: bool,
}

impl CheckpointLock {
    pub fn path(&self) -> &FsPath {
        &self.dir
    }

    fn release(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        // Only remove the lock if it is still ours (we may have been reclaimed
        // as stale by another process after an unexpectedly long operation).
        let ours = read_lock_owner(&self.dir)
            .and_then(|o| o.get("token").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .map(|t| t == self.token)
            .unwrap_or(false);
        if !ours {
            return;
        }
        let _ = fs::remove_file(self.dir.join(LOCK_OWNER_FILE));
        if fs::remove_dir(&self.dir).is_err() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

impl Drop for CheckpointLock {
    fn drop(&mut self) {
        self.release();
    }
}

/// Acquire the cross-process checkpoint lock (non-blocking). Fails with
/// `ApiError::conflict` (409 "checkpoint lock busy") instead of waiting, so
/// concurrent Blueprint/Python checkpoint operations cannot interleave
/// checkpoint or target writes. A stale lock (dead same-host owner, or
/// unreadable/metadata-expired lock) is atomically renamed aside and removed.
pub fn acquire_checkpoint_lock(checkpoints_root: &FsPath) -> ApiResult<CheckpointLock> {
    fs::create_dir_all(checkpoints_root)?;
    let dir = checkpoints_root.join(CHECKPOINT_LOCK_DIR_NAME);
    let token = crate::util::random_hex(16);
    let owner = json!({
        "pid": std::process::id(),
        "host": checkpoint_lock_hostname(),
        "acquired_ms": now_ms(),
        "token": token,
        "tool": "tinsley-blueprint",
    });
    let owner_bytes = serde_json::to_vec(&owner)
        .map_err(|e| ApiError::internal(format!("failed to encode checkpoint lock metadata: {e}")))?;
    for _ in 0..LOCK_ACQUIRE_ATTEMPTS {
        match fs::create_dir(&dir) {
            Ok(()) => {
                if let Err(e) = fs::write(dir.join(LOCK_OWNER_FILE), &owner_bytes) {
                    let _ = fs::remove_dir_all(&dir);
                    return Err(ApiError::internal(format!(
                        "failed to write checkpoint lock metadata: {e}"
                    )));
                }
                return Ok(CheckpointLock {
                    dir,
                    token,
                    released: false,
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let Some(reason) = stale_lock_reason(&dir) else {
                    return Err(lock_busy_error(&dir));
                };
                let stale = checkpoints_root.join(format!(
                    "{CHECKPOINT_LOCK_DIR_NAME}.stale.{}.{}",
                    std::process::id(),
                    crate::util::random_hex(4)
                ));
                // Atomic rename: only one contender can move the stale lock
                // aside; losers re-inspect/retry instead of deleting a fresh lock.
                if fs::rename(&dir, &stale).is_ok() {
                    tracing::warn!(
                        reason = %reason,
                        "reclaimed stale checkpoint lock"
                    );
                    let _ = fs::remove_dir_all(&stale);
                }
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(ApiError::internal(format!(
                    "failed to create checkpoint lock: {e}"
                )))
            }
        }
    }
    Err(lock_busy_error(&dir))
}

fn contains_protected_token(lower: &str, token: &str) -> bool {
    for (idx, _) in lower.match_indices(token) {
        let before_ok = lower[..idx]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        let after = &lower[idx + token.len()..];
        let after_ok = after
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

/// Protected names/accounts: case-insensitive substring matches for
/// pre_blueprint/tester5/protected, plus tester1..tester4 as delimited tokens
/// (exact, tester1_snap, qa_tester1; not tester10).
pub fn protected_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    if l.contains("pre_blueprint") || l.contains("tester5") || l.contains("protected") {
        return true;
    }
    ["tester1", "tester2", "tester3", "tester4"]
        .iter()
        .any(|token| contains_protected_token(&l, token))
}

/// Protection is the union of the naming rule and an explicit manifest
/// `protected: true`. A manifest `protected: false` never clears name
/// protection.
fn checkpoint_protected(name: &str, manifest: Option<&Value>) -> bool {
    if protected_name(name) {
        return true;
    }
    manifest
        .and_then(|m| m.get("protected"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn parse_created_ms(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    let s = v.as_str()?;
    if s.len() < 19 {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let mo: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    let h: i64 = s.get(11..13)?.parse().ok()?;
    let mi: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    let mut ms = (days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + sec) * 1000;
    // timezone suffix like +0800 / -0500
    if s.len() >= 24 {
        let tz = &s[19..];
        if let Some(sign_pos) = tz.rfind(['+', '-']) {
            let sign = if tz.as_bytes()[sign_pos] == b'+' { 1 } else { -1 };
            let digits: String = tz[sign_pos + 1..].chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() >= 4 {
                let hh: i64 = digits[0..2].parse().unwrap_or(0);
                let mm: i64 = digits[2..4].parse().unwrap_or(0);
                ms -= sign * (hh * 3600 + mm * 60) * 1000;
            }
        }
    }
    Some(ms)
}

fn manifest_files(manifest: &Value) -> Vec<(String, u64, String)> {
    let mut out = Vec::new();
    if let Some(arr) = manifest.get("files").and_then(|f| f.as_array()) {
        for f in arr {
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let size = f
                .get("size")
                .or_else(|| f.get("size_bytes"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let sha = f.get("sha256").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if !name.is_empty() {
                out.push((name, size, sha));
            }
        }
    }
    out
}

fn checkpoint_dir(cfg: &crate::config::Config, name: &str) -> ApiResult<PathBuf> {
    if !is_safe_name(name) || name.contains('/') || name.contains('\\') {
        return Err(ApiError::bad_request("invalid checkpoint name"));
    }
    Ok(cfg.checkpoints_dir().join(name))
}

fn checkpoint_manifest(dir: &FsPath) -> Option<Value> {
    read_json::<Value>(&dir.join("manifest.json"))
}

fn actual_file_path(dir: &FsPath, name: &str) -> Option<PathBuf> {
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return None;
    }
    let a = dir.join("files").join(name);
    if a.is_file() {
        return Some(a);
    }
    let b = dir.join(name);
    if b.is_file() {
        return Some(b);
    }
    None
}

fn dir_files(dir: &FsPath) -> Vec<(String, u64, String)> {
    let mut out = Vec::new();
    let files_dir = dir.join("files");
    let scan_dir = if files_dir.is_dir() { files_dir } else { dir.to_path_buf() };
    if let Ok(rd) = fs::read_dir(&scan_dir) {
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "manifest.json" || name == "SHA256SUMS.txt" {
                continue;
            }
            let sha = sha256_file(&e.path()).unwrap_or_default();
            out.push((name, meta.len(), sha));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn summary_of(cfg: &crate::config::Config, name: &str, dir: &FsPath) -> Option<Value> {
    if !dir.is_dir() {
        return None;
    }
    let manifest = checkpoint_manifest(dir);
    let (kind, files, size_bytes, created_ms, task_id, step_idx) = match &manifest {
        Some(m) => {
            let files = manifest_files(m);
            let count = files.len();
            let size: u64 = files.iter().map(|(_, s, _)| *s).sum();
            let kind = m
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let created = parse_created_ms(m.get("created_at_ms").or_else(|| m.get("created_at")))
                .or_else(|| crate::util::modified_ms(&dir.join("manifest.json")))
                .unwrap_or(0);
            let ss = m.get("state_summary");
            let task_id = ss.and_then(|s| s.get("task_id")).and_then(|v| v.as_u64());
            let step_idx = ss.and_then(|s| s.get("step_idx")).and_then(|v| v.as_u64());
            (kind, count, size, created, task_id, step_idx)
        }
        None => {
            let actual = dir_files(dir);
            let count = actual.len();
            let size: u64 = actual.iter().map(|(_, s, _)| *s).sum();
            let created = crate::util::modified_ms(dir).unwrap_or(0);
            ("unstructured".to_string(), count, size, created, None, None)
        }
    };
    let _ = cfg;
    let protected = checkpoint_protected(name, manifest.as_ref());
    Some(json!({
        "name": name,
        "kind": kind,
        "protected": protected,
        "source_immutable": true,
        "files": files,
        "size_bytes": size_bytes,
        "created_ms": created_ms,
        "task_id": task_id,
        "step_idx": step_idx,
    }))
}

pub async fn list(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    let base = st.cfg.checkpoints_dir();
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(&base) {
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            // Hidden entries include the cross-process lock directory
            // (`.checkpoint.lock`) and transient stale-lock renames.
            if name.starts_with('.') {
                continue;
            }
            if let Some(s) = summary_of(&st.cfg, &name, &e.path()) {
                items.push(s);
            }
        }
    }
    items.sort_by(|a, b| {
        let ca = a["created_ms"].as_i64().unwrap_or(0);
        let cb = b["created_ms"].as_i64().unwrap_or(0);
        cb.cmp(&ca)
            .then_with(|| a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or("")))
    });
    if let Some(rt) = &st.db {
        let snapshots = crate::db::list_account_snapshots(rt.pool(), None, 200).await?;
        return Ok(Json(json!({
            "checkpoints": items,
            "database_mode": true,
            "legacy_mode": "local_checkpoint_directory",
            "database_snapshots": {
                "available": true,
                "status": "metadata_only",
                "read_only": true,
                "metadata_only": true,
                "source": "game.v_account_snapshots",
                "items": snapshots,
                "reason": "Snapshot metadata is readable through game.v_account_snapshots (payload excluded); create/clone/restore remain server-owned and fail closed in Blueprint.",
                "mutations": "unavailable: server-owned",
            },
        })));
    }
    Ok(Json(json!({"checkpoints": items})))
}

pub async fn inspect(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(name): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    let dir = checkpoint_dir(&st.cfg, &name)?;
    if !dir.is_dir() {
        return Err(ApiError::not_found(format!("checkpoint '{name}' not found")));
    }
    let manifest = checkpoint_manifest(&dir);
    let protected = checkpoint_protected(&name, manifest.as_ref());
    let files: Vec<Value> = match &manifest {
        Some(m) if m.get("files").is_some() => manifest_files(m)
            .into_iter()
            .map(|(n, s, sha)| json!({"name": n, "size_bytes": s, "sha256": sha}))
            .collect(),
        _ => dir_files(&dir)
            .into_iter()
            .map(|(n, s, sha)| json!({"name": n, "size_bytes": s, "sha256": sha}))
            .collect(),
    };
    Ok(Json(json!({
        "name": name,
        "protected": protected,
        "source_immutable": true,
        "manifest": manifest,
        "files": files,
    })))
}

pub async fn verify(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Path(name): Path<String>,
) -> ApiResult<Json<Value>> {
    auth.require_gm()?;
    let dir = checkpoint_dir(&st.cfg, &name)?;
    if !dir.is_dir() {
        return Err(ApiError::not_found(format!("checkpoint '{name}' not found")));
    }
    Ok(Json(verify_checkpoint_dir(&dir)))
}

fn mismatch_entry(
    name: &str,
    expected: Option<&str>,
    actual: Option<&str>,
    reason: &str,
) -> Value {
    json!({
        "name": name,
        "expected_sha256": expected,
        "actual_sha256": actual,
        "reason": reason,
    })
}

fn is_safe_manifest_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && name != "manifest.json"
        && name != "SHA256SUMS.txt"
}

fn verify_result(mismatches: Vec<Value>) -> Value {
    json!({
        "ok": mismatches.is_empty(),
        "mismatches": mismatches,
    })
}

fn ensure_json_valid_if_save(file_name: &str, bytes: &[u8]) -> Result<(), String> {
    if file_name.ends_with(".json") || file_name.ends_with(".json.bak") {
        serde_json::from_slice::<Value>(bytes)
            .map(|_| ())
            .map_err(|e| format!("{file_name} is not valid JSON: {e}"))
    } else {
        Ok(())
    }
}

fn ensure_no_pending_txn(data_dir: &FsPath, account: &str) -> ApiResult<()> {
    let journal = data_dir.join(format!("txn_{account}_finalize.json"));
    if journal.exists() {
        return Err(ApiError::conflict(format!(
            "pending transaction journal txn_{account}_finalize.json exists; refusing archive operation"
        )));
    }
    Ok(())
}

/// Verify a checkpoint directory's files against its manifest (name, size,
/// SHA256, JSON validity), SHA256SUMS.txt when present, and reject unlisted
/// `files/` entries or ambiguous files/ + root duplicates. Shared by the
/// verify endpoint and clone/restore source checks.
pub fn verify_checkpoint_dir(dir: &FsPath) -> Value {
    let manifest_path = dir.join("manifest.json");
    if !manifest_path.is_file() {
        return verify_result(vec![mismatch_entry(
            "manifest.json",
            None,
            None,
            "manifest missing",
        )]);
    }
    let manifest: Value = match fs::read(&manifest_path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
    {
        Some(v) if v.is_object() => v,
        _ => {
            return verify_result(vec![mismatch_entry(
                "manifest.json",
                None,
                None,
                "manifest invalid",
            )]);
        }
    };
    let Some(arr) = manifest.get("files").and_then(|f| f.as_array()) else {
        return verify_result(vec![mismatch_entry(
            "manifest.json",
            None,
            None,
            "manifest invalid",
        )]);
    };
    if arr.is_empty() {
        return verify_result(vec![mismatch_entry(
            "manifest.json",
            None,
            None,
            "manifest lists no files",
        )]);
    }

    let mut mismatches: Vec<Value> = Vec::new();
    let mut listed: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for entry in arr {
        if !entry.is_object() {
            mismatches.push(mismatch_entry(
                "manifest.json",
                None,
                None,
                "invalid_manifest_entry",
            ));
            continue;
        }
        let expected = entry
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let size = entry
            .get("size")
            .or_else(|| entry.get("size_bytes"))
            .and_then(|v| v.as_u64());
        let Some(name) = entry.get("name").and_then(|v| v.as_str()) else {
            mismatches.push(mismatch_entry(
                "",
                Some(expected.as_str()),
                None,
                "invalid_manifest_entry",
            ));
            continue;
        };
        if !is_safe_manifest_file_name(name) {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                None,
                "unsafe_name",
            ));
            continue;
        }
        if listed.contains_key(name) {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                None,
                "duplicate_name",
            ));
            continue;
        }
        listed.insert(name.to_string(), expected.clone());

        let in_files = dir.join("files").join(name);
        let in_root = dir.join(name);
        let has_files = in_files.is_file();
        let has_root = in_root.is_file();
        if has_files && has_root {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                None,
                "duplicate_location",
            ));
            continue;
        }
        let path = if has_files {
            in_files
        } else if has_root {
            in_root
        } else {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                None,
                "missing",
            ));
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                None,
                "unreadable",
            ));
            continue;
        };
        let actual = crate::sha256::sha256_hex(&bytes);
        let actual_len = bytes.len() as u64;
        if actual.to_ascii_lowercase() != expected.to_ascii_lowercase() {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                Some(actual.as_str()),
                "sha256_mismatch",
            ));
        } else if size.unwrap_or(0) != actual_len {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                Some(actual.as_str()),
                "size_mismatch",
            ));
        }
        if ensure_json_valid_if_save(name, &bytes).is_err() {
            mismatches.push(mismatch_entry(
                name,
                Some(expected.as_str()),
                Some(actual.as_str()),
                "invalid_json",
            ));
        }
    }

    // Reject unlisted entries in files/ (manifest.json/SHA256SUMS.txt are not
    // valid there either).
    let files_dir = dir.join("files");
    if files_dir.is_dir() {
        let mut unlisted: Vec<String> = Vec::new();
        if let Ok(rd) = fs::read_dir(&files_dir) {
            for e in rd.flatten() {
                let fname = e.file_name().to_string_lossy().into_owned();
                if !listed.contains_key(&fname) {
                    unlisted.push(fname);
                }
            }
        }
        unlisted.sort();
        for fname in unlisted {
            let p = files_dir.join(&fname);
            let actual = if p.is_file() {
                sha256_file(&p).ok()
            } else {
                None
            };
            mismatches.push(mismatch_entry(
                &fname,
                None,
                actual.as_deref(),
                "unlisted",
            ));
        }
    }

    // Validate SHA256SUMS.txt when present: entries must match manifest names
    // and hashes exactly, with no extra or missing entries.
    let sums_path = dir.join("SHA256SUMS.txt");
    if sums_path.is_file() {
        let mut invalid = false;
        let mut sums: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        match fs::read_to_string(&sums_path) {
            Err(_) => invalid = true,
            Ok(text) => {
                for line in text.lines() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let Some((hash, rest)) = line.split_once(char::is_whitespace) else {
                        invalid = true;
                        break;
                    };
                    let hash = hash.trim();
                    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                        invalid = true;
                        break;
                    }
                    let rest = rest.trim_start();
                    let fname = rest.strip_prefix('*').unwrap_or(rest).trim();
                    if !is_safe_manifest_file_name(fname) || sums.contains_key(fname) {
                        invalid = true;
                        break;
                    }
                    sums.insert(fname.to_string(), hash.to_ascii_lowercase());
                }
            }
        }
        if invalid {
            mismatches.push(mismatch_entry(
                "SHA256SUMS.txt",
                None,
                None,
                "sha256sums_invalid",
            ));
        } else {
            for (fname, expected) in &listed {
                match sums.get(fname) {
                    None => mismatches.push(mismatch_entry(
                        fname,
                        Some(expected.as_str()),
                        None,
                        "sha256sums_missing",
                    )),
                    Some(actual) => {
                        if actual != &expected.to_ascii_lowercase() {
                            mismatches.push(mismatch_entry(
                                fname,
                                Some(expected.as_str()),
                                Some(actual.as_str()),
                                "sha256sums_mismatch",
                            ));
                        }
                    }
                }
            }
            for (fname, actual) in &sums {
                if !listed.contains_key(fname) {
                    mismatches.push(mismatch_entry(
                        fname,
                        None,
                        Some(actual.as_str()),
                        "sha256sums_extra",
                    ));
                }
            }
        }
    }

    verify_result(mismatches)
}

/// Captured pre-write state of a target path for rollback.
enum PrevState {
    Absent,
    File(Vec<u8>),
    Other,
}

fn capture_targets(writes: &[(PathBuf, Vec<u8>)]) -> ApiResult<Vec<PrevState>> {
    let mut prev = Vec::with_capacity(writes.len());
    for (dest, _) in writes {
        if dest.exists() {
            match fs::metadata(dest) {
                Ok(meta) if meta.is_file() => {
                    let bytes = fs::read(dest).map_err(|e| {
                        ApiError::internal(format!(
                            "failed to read existing target {}: {e}",
                            dest.display()
                        ))
                    })?;
                    prev.push(PrevState::File(bytes));
                }
                Ok(_) => prev.push(PrevState::Other),
                Err(e) => {
                    return Err(ApiError::internal(format!(
                        "failed to inspect existing target {}: {e}",
                        dest.display()
                    )));
                }
            }
        } else {
            prev.push(PrevState::Absent);
        }
    }
    Ok(prev)
}

fn rollback_targets(
    writes: &[(PathBuf, Vec<u8>)],
    prev: &[PrevState],
    count: usize,
) -> Result<(), String> {
    let mut errors = Vec::new();
    for i in (0..count).rev() {
        let dest = &writes[i].0;
        let res = match &prev[i] {
            PrevState::Absent => {
                if dest.exists() {
                    if dest.is_dir() {
                        Err("destination became a directory".to_string())
                    } else {
                        fs::remove_file(dest)
                            .map_err(|e| format!("remove new target {}: {e}", dest.display()))
                    }
                } else {
                    Ok(())
                }
            }
            PrevState::File(bytes) => atomic_write_bytes(dest, bytes, None)
                .map_err(|e| format!("restore target {}: {e}", dest.display())),
            PrevState::Other => Ok(()),
        };
        if let Err(e) = res {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Write all planned target files, capturing previous bytes/existence first.
/// Any write error, post-write byte verification failure, or `post_check`
/// failure rolls back all already-written destinations and returns an error.
fn write_targets_with_rollback<F>(
    st: &AppState,
    writes: &[(PathBuf, Vec<u8>)],
    op: &str,
    pre_checkpoint: Option<&str>,
    post_check: F,
) -> ApiResult<()>
where
    F: FnOnce() -> ApiResult<()>,
{
    let prev = capture_targets(writes)?;
    let mut written = 0usize;
    for (dest, bytes) in writes.iter() {
        match st.store.write_bytes(dest, bytes) {
            Ok(()) => written += 1,
            Err(e) => {
                let rollback = rollback_targets(writes, &prev, written);
                return Err(match rollback {
                    Ok(()) => ApiError::internal(format!(
                        "{op} write failed for {}: {e}; all prior target writes were rolled back",
                        dest.display()
                    )),
                    Err(re) => ApiError::internal(format!(
                        "{op} write failed for {}: {e}; rollback failed: {re}; manual recovery from the pre-{op} checkpoint is required (pre_checkpoint {})",
                        dest.display(),
                        pre_checkpoint.unwrap_or("none")
                    )),
                });
            }
        }
    }
    for (dest, bytes) in writes.iter() {
        let ok = fs::read(dest).map(|actual| actual == *bytes).unwrap_or(false);
        if !ok {
            let rollback = rollback_targets(writes, &prev, written);
            return Err(match rollback {
                Ok(()) => ApiError::internal(format!(
                    "{op} post-write verification failed for {}; target writes were rolled back",
                    dest.display()
                )),
                Err(re) => ApiError::internal(format!(
                    "{op} post-write verification failed for {}; rollback failed: {re}; manual recovery from the pre-{op} checkpoint is required (pre_checkpoint {})",
                    dest.display(),
                    pre_checkpoint.unwrap_or("none")
                )),
            });
        }
    }
    if let Err(e) = post_check() {
        let rollback = rollback_targets(writes, &prev, written);
        return Err(match rollback {
            Ok(()) => ApiError::new(
                e.status,
                &e.code,
                format!("{}; target writes were rolled back", e.message),
            ),
            Err(re) => ApiError::internal(format!(
                "{}; rollback failed: {re}; manual recovery from the pre-{op} checkpoint is required (pre_checkpoint {})",
                e.message,
                pre_checkpoint.unwrap_or("none")
            )),
        });
    }
    Ok(())
}

/// Create a checkpoint without taking the store lock (callers hold it).
pub(crate) fn create_checkpoint_at(
    cfg: &crate::config::Config,
    name: &str,
    account: &str,
    kind: &str,
) -> ApiResult<Value> {
    if !is_safe_name(name) || name.contains('/') || name.contains('\\') {
        return Err(ApiError::bad_request("invalid checkpoint name"));
    }
    if !is_safe_account(account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    ensure_no_pending_txn(&cfg.data_dir, account)?;
    let base = cfg.checkpoints_dir();
    let dir = base.join(name);
    if dir.exists() {
        return Err(ApiError::conflict(format!(
            "checkpoint '{name}' already exists and is never overwritten"
        )));
    }
    let files = data::account_checkpoint_files(&cfg.data_dir, account);
    if files.is_empty() {
        return Err(ApiError::not_found(format!(
            "no save files found for account '{account}'"
        )));
    }
    // Fail closed: read and validate every captured file before creating any
    // checkpoint directory or file.
    let mut captured: Vec<(String, Vec<u8>, String)> = Vec::with_capacity(files.len());
    for (fname, path, _size, _mtime) in files {
        if !is_safe_manifest_file_name(&fname) || !data::file_belongs_to_account(&fname, account)
        {
            return Err(ApiError::conflict(format!(
                "refusing to capture unsafe save file name '{fname}'"
            )));
        }
        let bytes = fs::read(&path)?;
        if let Err(e) = ensure_json_valid_if_save(&fname, &bytes) {
            return Err(ApiError::conflict(format!(
                "refusing to create checkpoint '{name}': {e}"
            )));
        }
        let sha = crate::sha256::sha256_hex(&bytes);
        captured.push((fname, bytes, sha));
    }
    let files_dir = dir.join("files");
    fs::create_dir_all(&files_dir)?;
    // From here the checkpoint directory is new and owned by this call. On any
    // failure remove the partial directory so no unverifiable checkpoint
    // artifact is left behind (callers hold the checkpoint locks throughout).
    let cleanup_dir = dir.clone();
    let result: ApiResult<Value> = (move || {
        let mut manifest_files = Vec::new();
        let mut sums = String::new();
        let mut total_size = 0u64;
        for (fname, bytes, sha) in captured {
            let dest = files_dir.join(&fname);
            atomic_write_bytes(&dest, &bytes, None)?;
            total_size += bytes.len() as u64;
            sums.push_str(&format!("{sha} *{fname}\n"));
            manifest_files.push(json!({
                "name": fname,
                "size": bytes.len(),
                "sha256": sha,
            }));
        }
        let progress = data::load_progress(&cfg.data_dir, account);
        let mut state_summary = json!({});
        if let Some(p) = &progress {
            let task = p.get("task");
            let task_id = task.and_then(|t| t.get("task_id")).and_then(|v| v.as_u64());
            let step_idx = task.and_then(|t| t.get("step_idx")).and_then(|v| v.as_u64());
            state_summary = json!({
                "task_id": task_id,
                "step_idx": step_idx,
                "map_id": p.get("map_id").and_then(|v| v.as_u64()),
                "role_id": p.get("role_id").and_then(|v| v.as_u64()),
                "role_name": p.get("role_name").and_then(|v| v.as_str()),
            });
        }
        let created_ms = now_ms();
        let protected = protected_name(name);
        let manifest = json!({
            "snapshot_version": 1,
            "name": name,
            "account": account,
            "kind": kind,
            "source": "blueprint",
            "created_at_ms": created_ms,
            "synthetic": data::is_synthetic(account),
            "protected": protected,
            "files": manifest_files,
            "state_summary": state_summary,
            "tools": {"format": "tinsley-account-checkpoint", "version": 1},
        });
        let mbytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| ApiError::internal(e.to_string()))?;
        atomic_write_bytes(&dir.join("manifest.json"), &mbytes, None)?;
        atomic_write_bytes(&dir.join("SHA256SUMS.txt"), sums.as_bytes(), None)?;
        Ok(json!({
            "name": name,
            "kind": kind,
            "protected": checkpoint_protected(name, Some(&manifest)),
            "files": manifest_files.len(),
            "size_bytes": total_size,
            "created_ms": created_ms,
            "task_id": state_summary.get("task_id").cloned().unwrap_or(Value::Null),
            "step_idx": state_summary.get("step_idx").cloned().unwrap_or(Value::Null),
            "account": account,
        }))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&cleanup_dir);
    }
    result
}

#[derive(Deserialize)]
pub struct CreateReq {
    pub name: String,
    pub account: String,
    #[serde(default)]
    pub kind: Option<String>,
}

pub async fn create(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<CreateReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    if st.db.is_some() {
        return Err(ApiError::unavailable(
            "local file checkpoint creation is unavailable in database mode; exact blockers: server/store snapshot create command API is not exposed and tinsley_blueprint has no write grant on game.account_snapshots; no local or database write was attempted",
        ));
    }
    if !is_safe_account(&req.account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    if !data::account_exists(&st.cfg.data_dir, &req.account) {
        return Err(ApiError::not_found("account not found"));
    }
    if !is_safe_name(&req.name) || req.name.contains('/') || req.name.contains('\\') {
        return Err(ApiError::bad_request("invalid checkpoint name"));
    }
    let kind = req.kind.unwrap_or_else(|| "manual".to_string());
    // Deterministic local checks precede the gateway probe so a pending journal
    // or an existing checkpoint refuses before any network probe/artifact.
    ensure_no_pending_txn(&st.cfg.data_dir, &req.account)?;
    if st.cfg.checkpoints_dir().join(&req.name).exists() {
        return Err(ApiError::conflict(format!(
            "checkpoint '{}' already exists and is never overwritten",
            req.name
        )));
    }
    // Checkpoint creation is an offline-only operation: an active game server
    // or recorder can still write/flush save files while they are captured.
    gateways_off(&st).await?;
    let _cl = acquire_checkpoint_lock(&st.cfg.checkpoints_dir())?;
    let _g = st.store.lock();
    // create_checkpoint_at re-checks the pending journal, validates every
    // captured file's JSON and refuses an existing directory before any
    // checkpoint directory/artifact is created.
    let summary = create_checkpoint_at(&st.cfg, &req.name, &req.account, &kind)?;
    drop(_g);
    drop(_cl);
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "archive.checkpoint_create",
        &req.name,
        "ok",
        &format!("account {} kind {} files {}", req.account, kind, summary["files"]),
    );
    Ok(Json(summary))
}

async fn gateways_off(st: &AppState) -> ApiResult<()> {
    let game = crate::services::tcp_open(st.cfg.game_gate_port).await;
    let rec = crate::services::tcp_open(st.cfg.recorder_gate_port).await;
    if game || rec {
        return Err(ApiError::conflict(format!(
            "game gateway must not be listening (game_gate:{}, recorder_gate:{})",
            game, rec
        )));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct CloneReq {
    pub checkpoint: String,
    pub target_account: String,
    pub confirm: String,
}

pub async fn clone_checkpoint(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<CloneReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    if st.db.is_some() {
        return Err(ApiError::unavailable(
            "local file checkpoint cloning is unavailable in database mode; exact blockers: server/store snapshot clone command API is not exposed and tinsley_blueprint has no write grant on game.account_snapshots; no local or database write was attempted",
        ));
    }
    if req.confirm != "CLONE" {
        return Err(ApiError::bad_request("confirm must be \"CLONE\""));
    }
    let target = req.target_account.trim();
    if !is_safe_account(target) {
        return Err(ApiError::bad_request("invalid target_account"));
    }
    let lower = target.to_ascii_lowercase();
    if !(lower.starts_with("qa_") || lower.starts_with("cp_") || lower.starts_with("auto_")) {
        return Err(ApiError::bad_request(
            "clone target_account must use a disposable prefix: qa_, cp_ or auto_",
        ));
    }
    if protected_name(target) {
        return Err(ApiError::forbidden(
            "protected account names (including tester1..tester4) cannot be clone targets",
        ));
    }
    ensure_no_pending_txn(&st.cfg.data_dir, target)?;
    let dir = checkpoint_dir(&st.cfg, &req.checkpoint)?;
    if !dir.is_dir() {
        return Err(ApiError::not_found("checkpoint not found"));
    }
    let manifest = checkpoint_manifest(&dir)
        .ok_or_else(|| ApiError::bad_request("checkpoint has no manifest; cannot clone"))?;
    let source_account = manifest
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if source_account.is_empty() || !is_safe_account(&source_account) {
        return Err(ApiError::bad_request("checkpoint manifest has no valid source account"));
    }
    let listed = manifest_files(&manifest);
    if listed.is_empty() {
        return Err(ApiError::bad_request("checkpoint manifest lists no files"));
    }
    let protected_source = checkpoint_protected(&req.checkpoint, Some(&manifest));
    ensure_no_pending_txn(&st.cfg.data_dir, &source_account)?;

    // Checkpoints (including protected ones) are read-only clone sources: the
    // source manifest/SHA256SUMS and every listed file must verify before any
    // target write, and must verify byte-for-byte unchanged afterwards.
    let pre_verify = verify_checkpoint_dir(&dir);
    if pre_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::conflict(format!(
            "checkpoint '{}' failed integrity verification; refusing to clone",
            req.checkpoint
        )));
    }
    let manifest_path = dir.join("manifest.json");
    let sums_path = dir.join("SHA256SUMS.txt");
    let manifest_sha_before = sha256_file(&manifest_path).unwrap_or_default();
    let sums_sha_before = sums_path
        .is_file()
        .then(|| sha256_file(&sums_path).unwrap_or_default());
    let mut source_file_hashes: Vec<(String, String)> = Vec::with_capacity(listed.len());
    let mut planned: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(listed.len());
    let mut new_names: Vec<String> = Vec::with_capacity(listed.len());
    let mut seen_dest: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (fname, _, expected_sha) in &listed {
        let Some(src_path) = actual_file_path(&dir, fname) else {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} is missing from checkpoint directory"
            )));
        };
        let bytes = fs::read(&src_path)?;
        let actual_sha = crate::sha256::sha256_hex(&bytes);
        source_file_hashes.push((fname.clone(), actual_sha.clone()));
        if expected_sha.is_empty()
            || actual_sha.to_ascii_lowercase() != expected_sha.to_ascii_lowercase()
        {
            return Err(ApiError::conflict(format!(
                "checkpoint file {fname} changed after source verification; refusing to clone"
            )));
        }
        if let Err(e) = ensure_json_valid_if_save(fname, &bytes) {
            return Err(ApiError::conflict(format!(
                "checkpoint file {e}; refusing to clone"
            )));
        }
        // Only write renamed target-account save files. A file that does not
        // belong to the exact source account is refused rather than copied
        // verbatim (which could overwrite live/source account data).
        let Some(new_name) = data::rename_file_for_account(fname, &source_account, target) else {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} is not owned by source account {source_account}; refusing unsafe clone path"
            )));
        };
        if new_name == *fname
            || !is_safe_manifest_file_name(&new_name)
            || !data::file_belongs_to_account(&new_name, target)
        {
            return Err(ApiError::internal("unsafe checkpoint file name"));
        }
        if !seen_dest.insert(new_name.clone()) {
            return Err(ApiError::internal(format!(
                "duplicate clone destination {new_name}; refusing ambiguous clone"
            )));
        }
        planned.push((st.cfg.data_dir.join(&new_name), bytes));
        new_names.push(new_name);
    }

    gateways_off(&st).await?;
    let _cl = acquire_checkpoint_lock(&st.cfg.checkpoints_dir())?;
    let _g = st.store.lock();
    // The source checkpoint could have been deleted or modified by another
    // Blueprint/Python process while this request planned its writes; re-verify
    // it under the cross-process lock before any pre-clone checkpoint/artifact.
    let locked_verify = verify_checkpoint_dir(&dir);
    if locked_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::conflict(format!(
            "checkpoint '{}' failed integrity verification under checkpoint lock; refusing to clone",
            req.checkpoint
        )));
    }
    let mut pre_checkpoint: Option<String> = None;
    if !data::account_checkpoint_files(&st.cfg.data_dir, target).is_empty() {
        let name = format!("auto_pre_clone_{}_{}", target, now_ms());
        create_checkpoint_at(&st.cfg, &name, target, "auto_pre_clone")?;
        pre_checkpoint = Some(name);
    }
    let cloned = planned.len();
    let pre_name_owned = pre_checkpoint.clone();
    let checkpoint_name = req.checkpoint.clone();
    write_targets_with_rollback(
        &st,
        &planned,
        "clone",
        pre_checkpoint.as_deref(),
        || {
            let post_verify = verify_checkpoint_dir(&dir);
            if post_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                return Err(ApiError::internal(format!(
                    "checkpoint '{checkpoint_name}' source failed integrity verification after clone"
                )));
            }
            let manifest_sha_after = sha256_file(&manifest_path).unwrap_or_default();
            let sums_sha_after = sums_path
                .is_file()
                .then(|| sha256_file(&sums_path).unwrap_or_default());
            let mut source_unchanged =
                manifest_sha_after == manifest_sha_before && sums_sha_after == sums_sha_before;
            if source_unchanged {
                for (fname, before) in &source_file_hashes {
                    match actual_file_path(&dir, fname) {
                        Some(p) if sha256_file(&p).unwrap_or_default() == *before => {}
                        _ => {
                            source_unchanged = false;
                            break;
                        }
                    }
                }
            }
            if !source_unchanged {
                return Err(ApiError::internal(format!(
                    "checkpoint '{checkpoint_name}' source changed during clone"
                )));
            }
            Ok(())
        },
    )?;
    drop(_g);
    drop(_cl);
    let pre_checkpoint = pre_name_owned;

    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "archive.clone",
        target,
        "ok",
        &format!(
            "cloned checkpoint {} ({}) to {} files {} pre_checkpoint {} source_immutable true protected {}",
            req.checkpoint,
            source_account,
            target,
            cloned,
            pre_checkpoint.as_deref().unwrap_or("none"),
            protected_source
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "checkpoint": req.checkpoint,
        "source_account": source_account,
        "target_account": target,
        "files_cloned": cloned,
        "files": new_names,
        "pre_checkpoint": pre_checkpoint,
        "protected": protected_source,
        "source_immutable": true,
        "source_verified": true,
    })))
}

#[derive(Deserialize)]
pub struct RestoreReq {
    pub checkpoint: String,
    pub account: String,
    pub confirm: String,
}

pub async fn restore(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Json(req): Json<RestoreReq>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    if st.db.is_some() {
        return Err(ApiError::unavailable(
            "local file checkpoint restore is unavailable in database mode; exact blockers: server/store snapshot restore command API is not exposed and tinsley_blueprint has no write grant on game.account_snapshots; no local or database write was attempted",
        ));
    }
    if req.confirm != "RESTORE" {
        return Err(ApiError::bad_request("confirm must be \"RESTORE\""));
    }
    if protected_name(&req.checkpoint) {
        return Err(ApiError::forbidden(
            "protected checkpoints (pre_blueprint, tester5, tester1..tester4, protected) cannot be restored by Blueprint",
        ));
    }
    let account = req.account.trim();
    if !is_safe_account(account) {
        return Err(ApiError::bad_request("invalid account"));
    }
    if protected_name(account) {
        return Err(ApiError::forbidden(
            "protected account state (pre_blueprint, tester5, tester1..tester4, protected) cannot be overwritten by Blueprint",
        ));
    }
    ensure_no_pending_txn(&st.cfg.data_dir, account)?;
    let dir = checkpoint_dir(&st.cfg, &req.checkpoint)?;
    if !dir.is_dir() {
        return Err(ApiError::not_found("checkpoint not found"));
    }
    let manifest = checkpoint_manifest(&dir)
        .ok_or_else(|| ApiError::bad_request("checkpoint has no manifest; cannot restore"))?;
    if checkpoint_protected(&req.checkpoint, Some(&manifest)) {
        return Err(ApiError::forbidden(
            "protected checkpoints (pre_blueprint, tester5, tester1..tester4, protected) cannot be restored by Blueprint",
        ));
    }
    let source_account = manifest
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if source_account.is_empty() || !is_safe_account(&source_account) {
        return Err(ApiError::bad_request("checkpoint manifest has no valid source account"));
    }
    let listed = manifest_files(&manifest);
    if listed.is_empty() {
        return Err(ApiError::bad_request("checkpoint manifest lists no files"));
    }

    // Verify the source checkpoint before any checkpoint or target write.
    let pre_verify = verify_checkpoint_dir(&dir);
    if pre_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::conflict(format!(
            "checkpoint '{}' failed integrity verification; refusing to restore",
            req.checkpoint
        )));
    }
    let manifest_path = dir.join("manifest.json");
    let sums_path = dir.join("SHA256SUMS.txt");
    let manifest_sha_before = sha256_file(&manifest_path).unwrap_or_default();
    let sums_sha_before = sums_path
        .is_file()
        .then(|| sha256_file(&sums_path).unwrap_or_default());
    let mut source_file_hashes: Vec<(String, String)> = Vec::with_capacity(listed.len());
    let mut planned: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(listed.len());
    let mut seen_dest: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (fname, _, expected_sha) in &listed {
        let Some(src_path) = actual_file_path(&dir, fname) else {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} is missing from checkpoint directory"
            )));
        };
        let bytes = fs::read(&src_path)?;
        let actual_sha = crate::sha256::sha256_hex(&bytes);
        source_file_hashes.push((fname.clone(), actual_sha.clone()));
        if expected_sha.is_empty()
            || actual_sha.to_ascii_lowercase() != expected_sha.to_ascii_lowercase()
        {
            return Err(ApiError::conflict(format!(
                "checkpoint file {fname} changed after source verification; refusing to restore"
            )));
        }
        if let Err(e) = ensure_json_valid_if_save(fname, &bytes) {
            return Err(ApiError::conflict(format!(
                "checkpoint file {e}; refusing to restore"
            )));
        }
        if !data::file_belongs_to_account(fname, &source_account) {
            return Err(ApiError::conflict(format!(
                "checkpoint file {fname} is not owned by source account {source_account}; refusing unsafe restore path"
            )));
        }
        let Some(new_name) = data::rename_file_for_account(fname, &source_account, account) else {
            return Err(ApiError::internal(format!(
                "cannot rename checkpoint file {fname} from source account {source_account} to target account {account}"
            )));
        };
        if new_name.is_empty()
            || new_name.contains('/')
            || new_name.contains('\\')
            || new_name.contains("..")
            || !is_safe_manifest_file_name(&new_name)
            || !data::file_belongs_to_account(&new_name, account)
        {
            return Err(ApiError::internal("unsafe checkpoint file name"));
        }
        if !seen_dest.insert(new_name.clone()) {
            return Err(ApiError::internal(format!(
                "duplicate restore destination {new_name}; refusing ambiguous restore"
            )));
        }
        planned.push((st.cfg.data_dir.join(&new_name), bytes));
    }

    gateways_off(&st).await?;
    let _cl = acquire_checkpoint_lock(&st.cfg.checkpoints_dir())?;
    let _g = st.store.lock();
    // Re-verify the source checkpoint under the cross-process lock: another
    // Blueprint/Python process may have deleted or modified it while this
    // request planned the restore. Refuse before any pre-restore checkpoint.
    let locked_verify = verify_checkpoint_dir(&dir);
    if locked_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::conflict(format!(
            "checkpoint '{}' failed integrity verification under checkpoint lock; refusing to restore",
            req.checkpoint
        )));
    }
    let mut pre_checkpoint: Option<String> = None;
    if !data::account_checkpoint_files(&st.cfg.data_dir, account).is_empty() {
        let name = format!("pre_restore_{}_{}", account, now_ms());
        create_checkpoint_at(&st.cfg, &name, account, "auto_pre_restore")?;
        pre_checkpoint = Some(name);
    }
    let restored = planned.len();
    let pre_name_owned = pre_checkpoint.clone();
    let checkpoint_name = req.checkpoint.clone();
    write_targets_with_rollback(
        &st,
        &planned,
        "restore",
        pre_checkpoint.as_deref(),
        || {
            let post_verify = verify_checkpoint_dir(&dir);
            if post_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                return Err(ApiError::internal(format!(
                    "checkpoint '{checkpoint_name}' source failed integrity verification after restore"
                )));
            }
            let manifest_sha_after = sha256_file(&manifest_path).unwrap_or_default();
            let sums_sha_after = sums_path
                .is_file()
                .then(|| sha256_file(&sums_path).unwrap_or_default());
            let mut source_unchanged =
                manifest_sha_after == manifest_sha_before && sums_sha_after == sums_sha_before;
            if source_unchanged {
                for (fname, before) in &source_file_hashes {
                    match actual_file_path(&dir, fname) {
                        Some(p) if sha256_file(&p).unwrap_or_default() == *before => {}
                        _ => {
                            source_unchanged = false;
                            break;
                        }
                    }
                }
            }
            if !source_unchanged {
                return Err(ApiError::internal(format!(
                    "checkpoint '{checkpoint_name}' source changed during restore"
                )));
            }
            Ok(())
        },
    )?;
    drop(_g);
    drop(_cl);
    let pre_checkpoint = pre_name_owned;
    st.store.append_audit(
        &auth.username,
        &auth.role_str,
        "archive.restore",
        account,
        "ok",
        &format!(
            "restored checkpoint {} (source {}) files {} pre_checkpoint {}",
            req.checkpoint,
            source_account,
            restored,
            pre_checkpoint.as_deref().unwrap_or("none")
        ),
    );
    Ok(Json(json!({
        "ok": true,
        "checkpoint": req.checkpoint,
        "account": account,
        "restored_files": restored,
        "pre_restore_checkpoint": pre_checkpoint,
    })))
}
