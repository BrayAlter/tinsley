//! tinsley-server: HTTP directory server + gateway skeleton.

mod account_api;
mod account_db;
mod achievements;
mod affinity_quest;
mod attributes;
mod battle_codec;
mod cases;
mod config;
mod encounter_rewards;
mod gateway;
mod g3;
mod handshake;
mod http_dir;
mod idempotency;
mod item_spend;
mod mitm;
mod progress;
mod progression;
mod progression_net;
mod reward_policy;
mod patrol;
mod proto;
mod systems;
mod systems_extras;
mod systems_gacha;
mod systems_store;
mod systems_world;
mod systems_net;
mod story_letters;
mod tasks;
mod temp_team_state;
mod tmp_teams;
mod unlock;
mod welcome_mail;

use account_db::{safe_startup_error, GatewayDb};
use config::{Config, DatabaseGate};
use std::sync::Arc;
use std::time::Duration;
use tinsley_store::{Store, StoreConfig};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("startup configuration error: {e}");
            eprintln!("tinsley-server: configuration error: {e}");
            std::process::exit(2);
        }
    };
    // Validate the explicit G2 database-mode gate before anything else. A
    // partial gate or invalid policy/lease value fails startup; there is no
    // silent fallback to file mode.
    let storage_gate = match cfg.database_gate() {
        Ok(g) => g,
        Err(e) => {
            tracing::error!("startup storage gate rejected: {e}");
            eprintln!("tinsley-server: {e}");
            std::process::exit(2);
        }
    };
    // Dev utility: replay a list of "<action_id> <task_type> <progress>" lines
    // through the task engine and print the resulting state, then exit.
    if let Ok(path) = std::env::var("TINSLEY_REPLAY_ACTIONS") {
        if let Some(engine) = tasks::TaskEngine::load(&cfg.data_dir) {
            if let Some(mut st) = tasks::TaskState::start(&engine.tables, tasks::FIRST_TASK_ID) {
                if let Ok(map) = std::env::var("TINSLEY_REPLAY_MAP") {
                    if let Ok(mid) = map.parse::<u64>() {
                        engine.on_enter_map(&mut st, mid);
                    }
                }
                if let Ok(text) = std::fs::read_to_string(&path) {
                    for line in text.lines() {
                        let mut it = line.split_whitespace();
                        let aid: u64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        let ttype: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        let prog: u32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        if aid != 0 {
                            engine.on_action_update(&mut st, aid, ttype, prog);
                        }
                    }
                }
                println!("task={} type={} step_idx={} step={:?}", st.task_id, st.task_type, st.step_idx, st.step_id(&engine.tables));
                println!("progress={:?}", st.progress);
                println!("finished={:?}", st.finished);
            }
        }
        return;
    }
    if let Err(e) = validate_critical_data(&cfg.data_dir) {
        tracing::error!("startup data validation failed: {e}");
        eprintln!("tinsley-server: startup data validation failed: {e}");
        std::process::exit(2);
    }
    progression::init(&cfg.data_dir);
    cases::init(&cfg.data_dir);
    systems::init(&cfg.data_dir);

    // G2 isolated database account-foundation mode. Connect, verify schema
    // fail-closed, register this server instance, clean stale sessions and
    // optionally spawn the loopback-only account HTTP API.
    let (gateway_db, api_task) = if let Some(gate) = storage_gate {
        match init_database_mode(&gate, &cfg).await {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("startup database initialization failed: {e}");
                eprintln!("tinsley-server: startup database initialization failed: {e}");
                std::process::exit(3);
            }
        }
    } else {
        (None, None)
    };

    let http_cfg = cfg.clone();
    let gate_cfg = cfg;

    let http = tokio::spawn(async move {
        if let Err(e) = http_dir::serve(http_cfg).await {
            tracing::error!("http dir failed: {e}");
        }
    });
    let gate = tokio::spawn(async move {
        if let Err(e) = gateway::serve(gate_cfg, gateway_db).await {
            tracing::error!("gateway failed: {e}");
        }
    });

    let _ = tokio::signal::ctrl_c().await;
    http.abort();
    gate.abort();
    if let Some(api) = api_task {
        api.abort();
    }
}

/// Connect to PostgreSQL (server role), verify schema, register the instance,
/// clean up stale sessions and optionally spawn the account API server.
/// Never logs the database URL or credentials.
async fn init_database_mode(
    gate: &DatabaseGate,
    cfg: &Config,
) -> Result<(Option<GatewayDb>, Option<tokio::task::JoinHandle<()>>), String> {
    let store = Store::connect(
        gate.url.expose(),
        StoreConfig::default().with_max_connections(8),
    )
    .await
    .map_err(|e| format!("database unavailable: {}", safe_startup_error(&e)))?;
    store
        .check_schema_version()
        .await
        .map_err(|e| format!("schema check failed (fail closed): {}", safe_startup_error(&e)))?;

    // Protected-account mutation protection is read from
    // TINSLEY_SERVER_PROTECTED_ACCOUNT_IDS by every authoritative store
    // mutation. Report its state without echoing the raw value.
    let protected = tinsley_store::accounts::ProtectedAccountsConfig::from_env();
    if let Some(error) = protected.error() {
        tracing::warn!(
            "protected account mutation protection fail-closed: {error}"
        );
    } else {
        tracing::info!(
            "protected account mutation protection active: count={}",
            protected.ids().len()
        );
    }

    let pid = std::process::id() as i32;
    let binary_sha = std::env::var("TINSLEY_BINARY_SHA256")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(sha) = &binary_sha {
        if !sha.is_ascii() || sha.len() > 128 {
            return Err("TINSLEY_BINARY_SHA256 must be ASCII and at most 128 bytes".into());
        }
    }
    let listen_ports = serde_json::json!({
        "gate": cfg.gate_port,
        "http": cfg.http_port,
        "account_api": gate.account_api_port,
    });
    let instance_id = store
        .register_server_instance("server", Some(pid), binary_sha.as_deref(), listen_ports)
        .await
        .map_err(|e| format!("server instance registration failed: {}", safe_startup_error(&e)))?;
    let stale_after = Duration::from_secs((gate.lease_secs.max(1) as u64).saturating_mul(3).max(600));
    let cleanup = store
        .cleanup_stale_sessions(stale_after)
        .await
        .map_err(|e| format!("startup session cleanup failed: {}", safe_startup_error(&e)))?;
    tracing::info!(
        "G2 database account mode active: schema_version_ok=true instance_id={instance_id} \
         lease_secs={} second_login_policy={:?} cleanup_revoked_sessions={} \
         cleanup_removed_instances={}",
        gate.lease_secs,
        gate.second_login_policy,
        cleanup.revoked_sessions,
        cleanup.removed_instances
    );

    let store = Arc::new(store);
    let db = GatewayDb {
        store: store.clone(),
        instance_id,
        second_login_policy: gate.second_login_policy,
        lease_secs: gate.lease_secs,
    };
    let api_task = if let Some(port) = gate.account_api_port {
        if !config::is_loopback_host(&gate.account_api_host) {
            return Err(format!(
                "account API host '{}' is not loopback; refusing to bind",
                gate.account_api_host
            ));
        }
        let host = gate.account_api_host.clone();
        let api_store = store.clone();
        tracing::info!(
            "account API enabled on loopback host={host} port={port}"
        );
        Some(tokio::spawn(async move {
            if let Err(e) = account_api::serve(api_store, &host, port).await {
                tracing::error!("account API failed: {e}");
            }
        }))
    } else {
        None
    };
    Ok((Some(db), api_task))
}

fn validate_critical_data(dir: &std::path::Path) -> Result<(), String> {
    let files = [
        "gameplay.json", "progression.json", "tasks.json", "drops.json",
        "case_catalog.json", "collection.json", "expose.json", "npcs.json",
        "patrol_monsters.json", "wind_roads.json", "business_rewards.json",
        "case_publish_tasks.json", "tmp_teams.json", "temporary_characters.json",
        "battle_attributes.json", "unlock.json",
    ];
    let mut parsed = std::collections::BTreeMap::<String, serde_json::Value>::new();
    for f in files {
        let path = dir.join(f);
        let raw = std::fs::read(&path)
            .map_err(|e| format!("missing required dataset {}: {e}", path.display()))?;
        let v: serde_json::Value = serde_json::from_slice(&raw)
            .map_err(|e| format!("invalid JSON dataset {}: {e}", path.display()))?;
        let nonempty = match &v {
            serde_json::Value::Object(m) => !m.is_empty(),
            serde_json::Value::Array(a) => !a.is_empty(),
            serde_json::Value::String(s) => !s.is_empty(),
            _ => false,
        };
        if !nonempty {
            return Err(format!("dataset {} is empty or not an object/array", path.display()));
        }
        parsed.insert(f.to_string(), v);
    }
    let g = parsed
        .get("gameplay.json")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "gameplay.json is not a JSON object".to_string())?;
    for key in [
        "p_observecollectiontable", "p_coffeestage", "p_coffeeingre", "p_coffeeaddins",
        "p_talentnodetable", "p_talenttemplatetable", "p_talentattributecontenttable",
        "p_talentskillcontenttable", "p_constellationtable", "p_outsidebufftable",
    ] {
        let rows = g
            .get(key)
            .and_then(|t| t.get("rows"))
            .and_then(|r| r.as_object())
            .ok_or_else(|| format!("gameplay.json missing table {key} rows"))?;
        if rows.is_empty() {
            return Err(format!("gameplay.json table {key} has zero rows"));
        }
    }
    let t = parsed
        .get("tasks.json")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "tasks.json is not a JSON object".to_string())?;
    for key in ["tasks", "steps", "actions"] {
        let m = t
            .get(key)
            .and_then(|v| v.as_object())
            .ok_or_else(|| format!("tasks.json missing object key {key}"))?;
        if m.is_empty() {
            return Err(format!("tasks.json key {key} is empty"));
        }
    }
    if !t.get("tasks").and_then(|v| v.get("10001")).is_some() {
        return Err("tasks.json missing first task 10001".to_string());
    }
    let pr = parsed
        .get("progression.json")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "progression.json is not a JSON object".to_string())?;
    for key in ["attr_enum", "items", "repeatable_dungeons"] {
        let m = pr
            .get(key)
            .and_then(|v| v.as_object())
            .ok_or_else(|| format!("progression.json missing object key {key}"))?;
        if m.is_empty() {
            return Err(format!("progression.json key {key} is empty"));
        }
    }
    if let Some(cases) = parsed.get("case_publish_tasks.json") {
        let ok = cases
            .get("cases")
            .and_then(|c| c.as_object())
            .map(|m| !m.is_empty())
            .unwrap_or(false);
        if !ok {
            return Err("case_publish_tasks.json has empty or missing cases".to_string());
        }
    }
    Ok(())
}
