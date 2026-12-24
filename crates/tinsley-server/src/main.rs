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
