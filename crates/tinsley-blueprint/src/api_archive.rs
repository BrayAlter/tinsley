//! Archive (checkpoints): list, inspect, verify, create, clone and restore.
//! Protected snapshots/accounts are never overwritten or restored by Blueprint.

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

pub fn protected_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("pre_blueprint") || l.contains("tester5") || l.contains("protected")
}

/// Protection flag comes from an explicit manifest `protected` boolean when
/// present, otherwise from the established checkpoint naming convention.
fn checkpoint_protected(name: &str, manifest: Option<&Value>) -> bool {
    if let Some(v) = manifest
        .and_then(|m| m.get("protected"))
        .and_then(|v| v.as_bool())
    {
        return v;
    }
    protected_name(name)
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

/// Verify a checkpoint directory's files against its manifest (name, size,
/// SHA256). Shared by the verify endpoint and clone source checks.
pub fn verify_checkpoint_dir(dir: &FsPath) -> Value {
    let Some(manifest) = checkpoint_manifest(dir) else {
        return json!({
            "ok": false,
            "mismatches": [{
                "name": "manifest.json",
                "expected_sha256": null,
                "actual_sha256": null,
                "reason": "manifest missing",
            }],
        });
    };
    let listed = manifest_files(&manifest);
    if listed.is_empty() {
        return json!({
            "ok": false,
            "mismatches": [{
                "name": "manifest.json",
                "expected_sha256": null,
                "actual_sha256": null,
                "reason": "manifest lists no files",
            }],
        });
    }
    let mut mismatches = Vec::new();
    for (fname, size, expected) in listed {
        match actual_file_path(dir, &fname) {
            None => mismatches.push(json!({
                "name": fname,
                "expected_sha256": expected,
                "actual_sha256": null,
                "reason": "missing",
            })),
            Some(p) => {
                let meta_len = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let actual = sha256_file(&p).unwrap_or_default();
                if actual.to_ascii_lowercase() != expected.to_ascii_lowercase() {
                    mismatches.push(json!({
                        "name": fname,
                        "expected_sha256": expected,
                        "actual_sha256": actual,
                        "reason": "sha256_mismatch",
                    }));
                } else if size != 0 && meta_len != size {
                    mismatches.push(json!({
                        "name": fname,
                        "expected_sha256": expected,
                        "actual_sha256": actual,
                        "reason": "size_mismatch",
                    }));
                }
            }
        }
    }
    json!({
        "ok": mismatches.is_empty(),
        "mismatches": mismatches,
    })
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
    let files_dir = dir.join("files");
    fs::create_dir_all(&files_dir)?;
    let mut manifest_files = Vec::new();
    let mut sums = String::new();
    let mut total_size = 0u64;
    for (fname, path, _size, _mtime) in files {
        let bytes = fs::read(&path)?;
        let sha = crate::sha256::sha256_hex(&bytes);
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
    let manifest = json!({
        "snapshot_version": 1,
        "name": name,
        "account": account,
        "kind": kind,
        "source": "blueprint",
        "created_at_ms": created_ms,
        "synthetic": data::is_synthetic(account),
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
        "protected": protected_name(name),
        "files": manifest_files.len(),
        "size_bytes": total_size,
        "created_ms": created_ms,
        "task_id": state_summary.get("task_id").cloned().unwrap_or(Value::Null),
        "step_idx": state_summary.get("step_idx").cloned().unwrap_or(Value::Null),
        "account": account,
    }))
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
    if !is_safe_account(&req.account) {
        return Err(ApiError::bad_request("invalid account name"));
    }
    if !data::account_exists(&st.cfg.data_dir, &req.account) {
        return Err(ApiError::not_found("account not found"));
    }
    let kind = req.kind.unwrap_or_else(|| "manual".to_string());
    let _g = st.store.lock();
    let summary = create_checkpoint_at(&st.cfg, &req.name, &req.account, &kind)?;
    drop(_g);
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
            "protected account names cannot be clone targets",
        ));
    }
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
    for (fname, _, _) in &listed {
        let Some(src_path) = actual_file_path(&dir, fname) else {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} is missing from checkpoint directory"
            )));
        };
        source_file_hashes.push((fname.clone(), sha256_file(&src_path).unwrap_or_default()));
    }

    gateways_off(&st).await?;
    let _g = st.store.lock();
    let mut pre_checkpoint: Option<String> = None;
    if !data::account_checkpoint_files(&st.cfg.data_dir, target).is_empty() {
        let name = format!("auto_pre_clone_{}_{}", target, now_ms());
        create_checkpoint_at(&st.cfg, &name, target, "auto_pre_clone")?;
        pre_checkpoint = Some(name);
    }
    let mut cloned = 0usize;
    let mut new_names = Vec::new();
    let source_marker = format!("_{source_account}");
    let target_marker = format!("_{target}");
    for (fname, _, expected_sha) in &listed {
        let Some(src_path) = actual_file_path(&dir, fname) else {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} is missing from checkpoint directory"
            )));
        };
        let bytes = fs::read(&src_path)?;
        if !expected_sha.is_empty()
            && crate::sha256::sha256_hex(&bytes).to_ascii_lowercase()
                != expected_sha.to_ascii_lowercase()
        {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} changed after source verification; refusing to clone"
            )));
        }
        // Only write renamed target-account save files. A file that does not
        // reference the source account is refused rather than copied verbatim
        // (which could overwrite live/source account data).
        if !fname.contains(&source_marker) {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} does not reference source account {source_account}; refusing unsafe clone path"
            )));
        }
        let new_name = fname.replacen(&source_marker, &target_marker, 1);
        if new_name == *fname
            || new_name.is_empty()
            || new_name.contains('/')
            || new_name.contains('\\')
            || new_name.contains("..")
            || !new_name.contains(&target_marker)
        {
            return Err(ApiError::internal("unsafe checkpoint file name"));
        }
        let dest = st.cfg.data_dir.join(&new_name);
        st.store.write_bytes(&dest, &bytes)?;
        new_names.push(new_name);
        cloned += 1;
    }
    drop(_g);

    let post_verify = verify_checkpoint_dir(&dir);
    if post_verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::internal(format!(
            "checkpoint '{}' source failed integrity verification after clone",
            req.checkpoint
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
            "checkpoint '{}' source changed during clone",
            req.checkpoint
        )));
    }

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
    if req.confirm != "RESTORE" {
        return Err(ApiError::bad_request("confirm must be \"RESTORE\""));
    }
    if protected_name(&req.checkpoint) {
        return Err(ApiError::forbidden(
            "protected checkpoints (pre_blueprint, tester5, protected) cannot be restored by Blueprint",
        ));
    }
    let account = req.account.trim();
    if !is_safe_account(account) {
        return Err(ApiError::bad_request("invalid account"));
    }
    if protected_name(account) {
        return Err(ApiError::forbidden(
            "protected account state cannot be overwritten by Blueprint",
        ));
    }
    let dir = checkpoint_dir(&st.cfg, &req.checkpoint)?;
    if !dir.is_dir() {
        return Err(ApiError::not_found("checkpoint not found"));
    }
    let manifest = checkpoint_manifest(&dir)
        .ok_or_else(|| ApiError::bad_request("checkpoint has no manifest; cannot restore"))?;
    if checkpoint_protected(&req.checkpoint, Some(&manifest)) {
        return Err(ApiError::forbidden(
            "protected checkpoints (pre_blueprint, tester5, protected) cannot be restored by Blueprint",
        ));
    }
    let source_account = manifest
        .get("account")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let listed = manifest_files(&manifest);
    if listed.is_empty() {
        return Err(ApiError::bad_request("checkpoint manifest lists no files"));
    }
    gateways_off(&st).await?;
    let _g = st.store.lock();
    let mut pre_checkpoint: Option<String> = None;
    if !data::account_checkpoint_files(&st.cfg.data_dir, account).is_empty() {
        let name = format!("pre_restore_{}_{}", account, now_ms());
        create_checkpoint_at(&st.cfg, &name, account, "auto_pre_restore")?;
        pre_checkpoint = Some(name);
    }
    let mut restored = 0usize;
    for (fname, _, _) in &listed {
        let Some(src_path) = actual_file_path(&dir, fname) else {
            return Err(ApiError::internal(format!(
                "checkpoint file {fname} is missing from checkpoint directory"
            )));
        };
        let bytes = fs::read(&src_path)?;
        let new_name = if source_account.is_empty() || source_account == account {
            fname.clone()
        } else {
            fname.replacen(&format!("_{source_account}"), &format!("_{account}"), 1)
        };
        if new_name.contains('/') || new_name.contains('\\') || new_name.contains("..") {
            return Err(ApiError::internal("unsafe checkpoint file name"));
        }
        let dest = st.cfg.data_dir.join(&new_name);
        st.store.write_bytes(&dest, &bytes)?;
        restored += 1;
    }
    drop(_g);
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
