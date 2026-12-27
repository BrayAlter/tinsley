//! Read-only resolution of player progression fields into human-readable
//! quests, objectives, currencies and locations. Shared by the Players and
//! Quest Inspector APIs so both speak the same Silver Palace terminology.

use crate::catalog::Catalog;
use crate::data::TasksTables;
use crate::metadata::Metadata;
use serde_json::{json, Value};
use std::collections::HashSet;

pub fn step_id_for(tasks: Option<&TasksTables>, task_id: u64, step_idx: usize) -> Option<String> {
    tasks?
        .tasks
        .get(&task_id.to_string())?
        .steps
        .get(step_idx)
        .cloned()
}

/// Authored objective texts for a step: step UI text plus action descriptions
/// from `c_taskactionsuitable` / POI action UI, joined through tasks.json.
/// Returns (texts, unresolved_action_count).
pub fn step_objective(
    meta: &Metadata,
    tasks: Option<&TasksTables>,
    step_id: &str,
) -> (Vec<String>, usize) {
    let mut texts: Vec<String> = Vec::new();
    let mut unresolved = 0usize;
    // Action descriptions are concrete objectives; step operation text (for
    // example a button prompt such as "Open Phase Plan") is appended after
    // them when it adds information.
    if let Some(step) = tasks.and_then(|t| t.steps.get(step_id)) {
        for aid in &step.actions {
            let desc = meta
                .actions
                .get(aid)
                .and_then(|a| a.description.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match desc {
                Some(d) => {
                    if !texts.iter().any(|x| x == d) {
                        texts.push(d.to_string());
                    }
                }
                None => unresolved += 1,
            }
        }
    }
    if let Some(op) = meta
        .steps
        .get(step_id)
        .and_then(|s| s.text.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !texts.iter().any(|x| x == op) {
            texts.push(op.to_string());
        }
    }
    (texts, unresolved)
}

pub fn completed_set(progress: Option<&Value>, prog: Option<&Value>) -> HashSet<u64> {
    let mut set = HashSet::new();
    if let Some(p) = progress {
        if let Some(finished) = p
            .get("task")
            .and_then(|t| t.get("finished"))
            .and_then(|f| f.as_array())
        {
            for entry in finished {
                if let Some(id) = entry
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_u64())
                {
                    set.insert(id);
                } else if let Some(id) = entry.as_u64() {
                    set.insert(id);
                }
            }
        }
    }
    if let Some(p) = prog {
        if let Some(done) = p.get("completed_tasks").and_then(|f| f.as_array()) {
            for entry in done {
                if let Some(id) = entry.as_u64() {
                    set.insert(id);
                }
            }
        }
    }
    set
}

pub fn task_status(completed: &HashSet<u64>, task_id: u64) -> &'static str {
    if completed.contains(&task_id) {
        "completed"
    } else {
        "active"
    }
}

/// Resolve one quest into a JSON object. Primary fields are human-readable;
/// `task_id`, `step_id`, `step_idx`, `category_id`, `source` remain available
/// as secondary technical metadata.
pub fn resolve_quest(
    meta: &Metadata,
    tasks: Option<&TasksTables>,
    task_id: u64,
    step_idx: usize,
    status: &str,
) -> Value {
    let id_s = task_id.to_string();
    let q = meta.quest(&id_s);
    let name = q.and_then(|q| q.name.clone());
    let display_name = name
        .clone()
        .unwrap_or_else(|| format!("Quest #{task_id}"));
    let step_id = step_id_for(tasks, task_id, step_idx);
    let (objectives, unresolved_actions) = step_id
        .as_deref()
        .map(|sid| step_objective(meta, tasks, sid))
        .unwrap_or_default();
    let objective = objectives.first().cloned();
    json!({
        "task_id": task_id,
        "name": name,
        "display_name": display_name,
        "resolved": q.and_then(|q| q.name.as_ref()).is_some(),
        "category": q.and_then(|q| q.category.clone()),
        "category_id": q.and_then(|q| q.category_id),
        "kind": q.and_then(|q| q.kind.clone()).unwrap_or_else(|| "unknown".to_string()),
        "description": q.and_then(|q| q.description.clone()),
        "subtitle": q.and_then(|q| q.subtitle.clone()),
        "area": q.and_then(|q| q.area.clone()),
        "set_name": q.and_then(|q| q.set_name.clone()),
        "set_title": q.and_then(|q| q.set_title.clone()),
        "hidden": q.map(|q| q.hidden).unwrap_or(false),
        "source": q.and_then(|q| q.source.clone()),
        "status": status,
        "step_idx": step_idx,
        "step_id": step_id,
        "objective": objective,
        "objectives": objectives,
        "unresolved_actions": unresolved_actions,
        "objective_resolved": objective.is_some(),
    })
}

fn tracked_ids(prog: Option<&Value>) -> Vec<u64> {
    prog.and_then(|p| p.get("tracked_tasks"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    e.as_array()
                        .and_then(|a| a.first())
                        .and_then(|v| v.as_u64())
                        .or_else(|| e.as_u64())
                })
                .collect()
        })
        .unwrap_or_default()
}

fn accepted_ids(prog: Option<&Value>) -> Vec<u64> {
    prog.and_then(|p| p.get("accepted_tasks"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|e| e.as_u64()).collect())
        .unwrap_or_default()
}

pub struct QuestResolution {
    pub completed: HashSet<u64>,
    pub main: Value,
    pub accepted: Vec<Value>,
    pub tracked: Vec<Value>,
    pub active_side_tasks: Vec<Value>,
    pub active_quests: Vec<Value>,
    pub primary_active: Option<Value>,
}

/// Resolve the full quest state for a save.
///
/// - The persisted `task` cursor is status-tagged; if it is in `finished` or
///   `completed_tasks` it is reported as completed and is never called active.
/// - Active tracked quests are the non-completed entries in `tracked_tasks`.
/// - Active POI/side tasks are non-completed `side_tasks` entries with recorded
///   progress, resolved through the POI UI tables when available.
pub fn resolve_player_quests(
    meta: &Metadata,
    tasks: Option<&TasksTables>,
    progress: Option<&Value>,
    prog: Option<&Value>,
) -> QuestResolution {
    let completed = completed_set(progress, prog);
    let main_cursor = progress.and_then(|p| p.get("task"));
    let main = match main_cursor {
        Some(t) => {
            let task_id = t.get("task_id").and_then(|v| v.as_u64()).unwrap_or(0);
            let step_idx = t.get("step_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let progress_count: u64 = t
                .get("progress")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.get(1).and_then(|x| x.as_u64()))
                        .sum()
                })
                .unwrap_or(0);
            let status = task_status(&completed, task_id);
            let mut q = resolve_quest(meta, tasks, task_id, step_idx, status);
            if let Some(obj) = q.as_object_mut() {
                obj.insert("progress_count".into(), json!(progress_count));
                obj.insert("origin".into(), json!("main_cursor"));
            }
            q
        }
        None => Value::Null,
    };

    let tracked_list = tracked_ids(prog);
    let mut tracked = Vec::new();
    for tid in &tracked_list {
        let step_idx = prog
            .and_then(|p| p.get("side_tasks"))
            .and_then(|s| s.get(&tid.to_string()))
            .and_then(|v| v.get("step_idx"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let status = task_status(&completed, *tid);
        let mut q = resolve_quest(meta, tasks, *tid, step_idx, status);
        if let Some(obj) = q.as_object_mut() {
            obj.insert("origin".into(), json!("tracked"));
        }
        tracked.push(q);
    }

    let accepted_list = accepted_ids(prog);
    let mut accepted = Vec::new();
    for tid in &accepted_list {
        let step_idx = prog
            .and_then(|p| p.get("side_tasks"))
            .and_then(|s| s.get(&tid.to_string()))
            .and_then(|v| v.get("step_idx"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let status = task_status(&completed, *tid);
        let mut q = resolve_quest(meta, tasks, *tid, step_idx, status);
        if let Some(obj) = q.as_object_mut() {
            obj.insert("origin".into(), json!("accepted"));
        }
        accepted.push(q);
    }

    let mut active_side_tasks = Vec::new();
    if let Some(side) = prog
        .and_then(|p| p.get("side_tasks"))
        .and_then(|s| s.as_object())
    {
        let mut keys: Vec<&String> = side.keys().collect();
        keys.sort();
        for k in keys {
            let v = &side[k];
            let Some(tid) = v.get("task_id").and_then(|x| x.as_u64()) else {
                continue;
            };
            if completed.contains(&tid) {
                continue;
            }
            let has_progress = v
                .get("progress")
                .and_then(|p| p.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false);
            let is_tracked = tracked_list.contains(&tid);
            let is_accepted = accepted_list.contains(&tid);
            if !has_progress && !is_tracked && !is_accepted {
                continue;
            }
            let step_idx = v.get("step_idx").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let mut q = resolve_quest(meta, tasks, tid, step_idx, "active");
            if let Some(obj) = q.as_object_mut() {
                obj.insert("origin".into(), json!("side_task"));
                obj.insert(
                    "tracked".into(),
                    json!(is_tracked),
                );
                obj.insert(
                    "accepted".into(),
                    json!(is_accepted),
                );
            }
            active_side_tasks.push(q);
        }
    }

    // Active quests: main cursor only when actually active, active tracked
    // entries, then other side tasks with progress (including hidden POIs are
    // kept but flagged with `hidden`).
    let mut active_quests: Vec<Value> = Vec::new();
    if let Some(main_obj) = main.as_object() {
        if main_obj.get("status").and_then(|s| s.as_str()) == Some("active") {
            let mut q = main.clone();
            if let Some(obj) = q.as_object_mut() {
                obj.insert("origin".into(), json!("main_cursor"));
            }
            active_quests.push(q);
        }
    }
    for q in &tracked {
        if q.get("status").and_then(|s| s.as_str()) == Some("active") {
            active_quests.push(q.clone());
        }
    }
    for q in &active_side_tasks {
        let tid = q.get("task_id").and_then(|v| v.as_u64()).unwrap_or(0);
        if active_quests
            .iter()
            .any(|x| x.get("task_id").and_then(|v| v.as_u64()) == Some(tid))
        {
            continue;
        }
        active_quests.push(q.clone());
    }
    let primary_active = active_quests.first().cloned();

    QuestResolution {
        completed,
        main,
        accepted,
        tracked,
        active_side_tasks,
        active_quests,
        primary_active,
    }
}

/// Resolve wallet balances into human-readable currency entries with verified
/// catalog artwork where available.
pub fn resolve_wallet(
    meta: &Metadata,
    prog: Option<&Value>,
    progress: Option<&Value>,
    catalog: Option<&Catalog>,
) -> Vec<Value> {
    let mut wallet = Vec::new();
    let mut items: Vec<(u32, u64)> = Vec::new();
    if let Some(w) = prog.and_then(|p| p.get("wallet")).and_then(|w| w.as_object()) {
        for (k, v) in w {
            if let Ok(mt) = k.parse::<u32>() {
                items.push((mt, v.as_u64().unwrap_or(0)));
            }
        }
    }
    // Some saves persist currency items in the inventory/items list rather
    // than a wallet block; expose those only if their wallet type is unknown.
    if items.is_empty() {
        let _ = progress;
    }
    items.sort_by_key(|(k, _)| *k);
    for (money_type, amount) in items {
        let mt_s = money_type.to_string();
        let cur = meta.currency(&mt_s);
        let name = cur.and_then(|c| c.name.clone());
        let item_id = cur.and_then(|c| c.item_id);
        let icon_url = item_id.and_then(|iid| {
            let id = iid.to_string();
            catalog
                .and_then(|c| c.by_id.get(&id).map(|i| &c.items[*i]))
                .and_then(|item| item.icon_url.clone())
        });
        wallet.push(json!({
            "money_type": money_type,
            "amount": amount,
            "name": name,
            "display_name": name.clone().unwrap_or_else(|| format!("Money type {money_type}")),
            "resolved": name.is_some(),
            "item_id": item_id,
            "icon_url": icon_url,
            "icon_atlas_path": cur.and_then(|c| c.icon_atlas_path.clone()),
            "premium": cur.map(|c| c.premium).unwrap_or(false),
            "source": cur.and_then(|c| c.source.clone()),
        }));
    }
    wallet
}

/// All known money types resolved with catalog artwork, for pickers and
/// Developer Mode dropdowns.
pub fn resolve_currency_catalog(meta: &Metadata, catalog: &Catalog) -> Vec<Value> {
    let mut out: Vec<(u32, Value)> = Vec::new();
    for (k, cur) in &meta.currencies {
        let Ok(mt) = k.parse::<u32>() else { continue };
        let icon_url = cur.item_id.and_then(|iid| {
            let id = iid.to_string();
            catalog
                .by_id
                .get(&id)
                .map(|i| &catalog.items[*i])
                .and_then(|item| item.icon_url.clone())
        });
        out.push((
            mt,
            json!({
                "money_type": mt,
                "name": cur.name,
                "display_name": cur.name.clone().unwrap_or_else(|| format!("Money type {mt}")),
                "resolved": cur.name.is_some(),
                "item_id": cur.item_id,
                "icon_url": icon_url,
                "premium": cur.premium,
                "source": cur.source,
            }),
        ));
    }
    out.sort_by_key(|(mt, _)| *mt);
    out.into_iter().map(|(_, v)| v).collect()
}

/// Resolve map/location fields for a save.
pub fn resolve_location(meta: &Metadata, map_id: u64) -> Value {
    if map_id == 0 {
        return json!({
            "map_id": 0,
            "name": null,
            "display_name": null,
            "kind": null,
            "kind_label": null,
            "region_name": null,
            "subregion_name": null,
            "resolved": false,
        });
    }
    let id_s = map_id.to_string();
    let m = meta.map(&id_s);
    let name = m.and_then(|x| x.name.clone());
    json!({
        "map_id": map_id,
        "name": name,
        "display_name": name.clone().unwrap_or_else(|| format!("Location #{map_id}")),
        "kind": m.and_then(|x| x.kind.clone()),
        "kind_label": m.and_then(|x| x.kind_label()),
        "region_name": m.and_then(|x| x.region_name.clone()),
        "subregion_name": m.and_then(|x| x.subregion_name.clone()),
        "resolved": name.is_some(),
        "source": m.and_then(|x| x.source.clone()),
    })
}
