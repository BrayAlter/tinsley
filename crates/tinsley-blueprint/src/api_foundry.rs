//! Foundry: dataset metadata, blockers registry, recordings, compat report and
//! diagnostic bundle export.

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::sha256::sha256_file;
use crate::util::{modified_ms, now_ms};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Arc;

pub const DATASET_FILES: [&str; 14] = [
    "progression.json",
    "items.json",
    "tasks.json",
    "drops.json",
    "gameplay.json",
    "battle_attributes.json",
    "battle_data.json",
    "achievements.json",
    "activity_tasks.json",
    "case_publish_tasks.json",
    "case_catalog.json",
    "tmp_teams.json",
    "temporary_characters.json",
    "map_teams.json",
];

pub fn parse_blockers(repo_root: &Path) -> Vec<Value> {
    let path = repo_root.join("docs").join("EVIDENCE-BLOCKER-REGISTRY.md");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if !t.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = t
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_string())
            .collect();
        if cells.len() < 8 {
            continue;
        }
        if cells[0].eq_ignore_ascii_case("severity") {
            continue;
        }
        if cells.iter().all(|c| {
            c.chars()
                .all(|ch| ch == '-' || ch == ':' || ch.is_whitespace())
        }) {
            continue;
        }
        out.push(json!({
            "severity": cells[0],
            "system": cells[1],
            "affected": cells[2],
            "missing_mechanism": cells[3],
            "note": cells[3],
            "existing_evidence": cells[4],
            "why_speculation_required": cells[5],
            "additional_evidence_needed": cells[6],
            "alpha_impact": cells[7],
        }));
    }
    out
}

fn dataset_list(cfg: &crate::config::Config) -> Vec<Value> {
    let mut out = Vec::new();
    for name in DATASET_FILES {
        let p = cfg.data_dir.join(name);
        if let Ok(meta) = fs::metadata(&p) {
            if meta.is_file() {
                out.push(json!({
                    "name": name,
                    "size_bytes": meta.len(),
                    "sha256": sha256_file(&p).ok(),
                }));
            }
        }
    }
    out
}

fn walk_recordings(dir: &Path, base: &Path, out: &mut Vec<Value>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= limit {
            break;
        }
        let p = e.path();
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            walk_recordings(&p, base, out, limit);
        } else if meta.is_file() {
            let rel = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let kind = rel
                .split('/')
                .next()
                .filter(|_| rel.contains('/'))
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    Path::new(&rel)
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_else(|| "recording".to_string())
                });
            out.push(json!({
                "name": rel,
                "kind": kind,
                "size_bytes": meta.len(),
                "modified_ms": modified_ms(&p).unwrap_or(0),
            }));
        }
    }
}

fn recordings_list(cfg: &crate::config::Config) -> Vec<Value> {
    let dir = cfg.repo_root.join("recordings");
    let mut out = Vec::new();
    walk_recordings(&dir, &dir, &mut out, 500);
    out.sort_by(|a, b| {
        let ma = a["modified_ms"].as_i64().unwrap_or(0);
        let mb = b["modified_ms"].as_i64().unwrap_or(0);
        mb.cmp(&ma).then_with(|| {
            a["name"]
                .as_str()
                .unwrap_or("")
                .cmp(b["name"].as_str().unwrap_or(""))
        })
    });
    out
}

fn compat_report(cfg: &crate::config::Config) -> Value {
    let path = cfg
        .repo_root
        .join("docs")
        .join("reports")
        .join("quest-compatibility-report.json");
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    }
}

fn docs_list(cfg: &crate::config::Config) -> Vec<String> {
    let mut out = Vec::new();
    for rel in ["docs", "docs/blueprint", "docs/reports"] {
        let dir = cfg.repo_root.join(rel);
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".md") && e.path().is_file() {
                    out.push(format!("{rel}/{name}"));
                }
            }
        }
    }
    out.sort();
    out
}

pub async fn summary(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    let recordings: Vec<Value> = recordings_list(&st.cfg)
        .into_iter()
        .map(|r| json!({"name": r["name"], "size_bytes": r["size_bytes"], "modified_ms": r["modified_ms"]}))
        .collect();
    let blockers_short: Vec<Value> = parse_blockers(&st.cfg.repo_root)
        .into_iter()
        .map(|b| {
            json!({
                "severity": b["severity"],
                "system": b["system"],
                "affected": b["affected"],
                "note": b["note"],
            })
        })
        .collect();
    let compat = compat_report(&st.cfg);
    Ok(Json(json!({
        "commit": st.build.commit,
        "commit_short": st.build.commit_short,
        "commit_source": st.build.commit_source,
        "branch": st.build.branch,
        "repo_head": st.build.repo_head,
        "working_tree_dirty": st.build.working_tree_dirty,
        "build_time_ms": st.build.build_time_ms,
        "datasets": dataset_list(&st.cfg),
        "compat": if compat.is_null() { Value::Null } else { compat },
        "recordings": recordings,
        "blockers": blockers_short,
        "docs": docs_list(&st.cfg),
    })))
}

pub async fn blockers(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    let list = parse_blockers(&st.cfg.repo_root);
    Ok(Json(json!({
        "source": "docs/EVIDENCE-BLOCKER-REGISTRY.md",
        "count": list.len(),
        "blockers": list,
    })))
}

pub async fn recordings(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    Ok(Json(json!({"recordings": recordings_list(&st.cfg)})))
}

pub async fn build_bundle(st: &Arc<AppState>, limit: usize) -> ApiResult<Value> {
    let overview = crate::api_misc::overview_value(st).await?;
    let caps = crate::api_misc::capabilities_value();
    let services = crate::services::collect_services(&st.cfg).await;
    let mut audit = st.store.read_audit();
    audit.reverse();
    audit.truncate(50);
    let lim = limit.clamp(1, 500);
    let server_logs = crate::api_monitor::query_logs(st, "server", None, None, lim)?;
    let recorder_logs = crate::api_monitor::query_logs(st, "recorder", None, None, lim)?;
    let gateway_logs = crate::api_monitor::query_logs(st, "gateway", None, None, lim)?;
    Ok(json!({
        "kind": "foundry-diagnostic-bundle",
        "generated_at_ms": now_ms(),
        "build": {
            "commit": st.build.commit,
            "commit_short": st.build.commit_short,
            "commit_source": st.build.commit_source,
            "branch": st.build.branch,
            "repo_head": st.build.repo_head,
            "working_tree_dirty": st.build.working_tree_dirty,
            "build_time_ms": st.build.build_time_ms,
            "client_version": st.build.client_version,
            "dataset_version": st.build.dataset_version,
            "binary_sha256": st.build.binary_sha256,
            "verified_tag": st.build.verified_tag,
        },
        "overview": overview,
        "capabilities": caps,
        "services": services,
        "recent_audit": audit,
        "logs": {
            "server": server_logs,
            "recorder": recorder_logs,
            "gateway": gateway_logs,
        },
        "datasets": dataset_list(&st.cfg),
        "blockers": parse_blockers(&st.cfg.repo_root),
        "compat": compat_report(&st.cfg),
    }))
}

pub async fn diagnostic_bundle(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let parsed: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    };
    let limit = parsed
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(200);
    let bundle = build_bundle(&st, limit).await?;
    Ok(Json(bundle))
}
