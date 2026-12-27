//! tinsley-server: HTTP directory server + gateway skeleton.

mod achievements;
mod affinity_quest;
mod attributes;
mod battle_codec;
mod cases;
mod config;
mod gateway;
mod handshake;
mod http_dir;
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

use config::Config;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = Config::from_env();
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
    let http_cfg = cfg.clone();
    let gate_cfg = cfg;

    let http = tokio::spawn(async move {
        if let Err(e) = http_dir::serve(http_cfg).await {
            tracing::error!("http dir failed: {e}");
        }
    });
    let gate = tokio::spawn(async move {
        if let Err(e) = gateway::serve(gate_cfg).await {
            tracing::error!("gateway failed: {e}");
        }
    });

    let _ = tokio::signal::ctrl_c().await;
    http.abort();
    gate.abort();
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
