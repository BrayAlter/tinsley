//! Derive the server's content tables from client table dumps.
//!
//! The client ships its tables as length-delimited protobuf files under
//! `Content/TableData/Binary/...` and inside the table paks. Each file has the
//! schema in field 1 and the ARRAY message in field 2; the ARRAY holds the
//! rows. The server never ships the raw tables, only the JSON derived here, so
//! after a client update the operator re-extracts the tables from the new paks
//! and runs `tinsley-tools tables` to regenerate `data/*.json`.
//!
//! Derived files:
//!
//!   tasks.json       story task chain (tasks, steps, actions)
//!   tmp_teams.json   story temporary teams keyed by persistent object id
//!   drops.json       fixed drops (item=count pairs) per drop id
//!   npcs.json        functional NPC placements per map
//!   unlock.json      unlock events, conditions and features
//!
//! All of these are game data and stay out of the repository.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One decoded row: field number -> values in wire order.
pub struct Row {
    fields: BTreeMap<u32, Vec<Val>>,
}

#[derive(Clone)]
enum Val {
    Num(u64),
    Blob(Vec<u8>),
}

// ---------------------------------------------------------------------------
// protobuf wire reading
// ---------------------------------------------------------------------------

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        out |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Some(out);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

/// Decode one message into (field, value) pairs. Fixed-width fields are
/// skipped: none of the tables we read use them.
fn decode(buf: &[u8]) -> Vec<(u32, Val)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < buf.len() {
        let Some(tag) = read_varint(buf, &mut pos) else { break };
        let field = (tag >> 3) as u32;
        let wire = tag & 7;
        match wire {
            0 => {
                let Some(v) = read_varint(buf, &mut pos) else { break };
                out.push((field, Val::Num(v)));
            }
            2 => {
                let Some(len) = read_varint(buf, &mut pos) else { break };
                let len = len as usize;
                if pos + len > buf.len() {
                    break;
                }
                out.push((field, Val::Blob(buf[pos..pos + len].to_vec())));
                pos += len;
            }
            1 => pos += 8,
            5 => pos += 4,
            _ => break,
        }
    }
    out
}

/// Rows of a table file. `rows_at_field1` selects the layout: the task tables
/// wrap their rows in `ARRAY { repeated items = 1 }`, the others repeat the
/// rows directly inside the array message.
fn load_rows(path: &Path, rows_at_field1: bool) -> Vec<Row> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let top = decode(&bytes);
    let arr = top
        .iter()
        .filter_map(|(f, v)| match (f, v) {
            (2, Val::Blob(b)) => Some(b.clone()),
            _ => None,
        })
        .last();
    let Some(arr) = arr else { return Vec::new() };
    let mut rows = Vec::new();
    for (field, val) in decode(&arr) {
        let Val::Blob(row) = val else { continue };
        if rows_at_field1 && field != 1 {
            continue;
        }
        let mut fields: BTreeMap<u32, Vec<Val>> = BTreeMap::new();
        for (f, v) in decode(&row) {
            fields.entry(f).or_default().push(v);
        }
        rows.push(Row { fields });
    }
    rows
}

impl Row {
    fn has(&self, f: u32) -> bool {
        self.fields.contains_key(&f)
    }

    /// Last scalar of a field (protobuf "last wins"), or `default`.
    fn num(&self, f: u32, default: u64) -> u64 {
        match self.fields.get(&f).and_then(|v| v.last()) {
            Some(Val::Num(n)) => *n,
            _ => default,
        }
    }

    /// Every scalar of a repeated field.
    fn nums(&self, f: u32) -> Vec<u64> {
        self.fields
            .get(&f)
            .map(|v| {
                v.iter()
                    .filter_map(|x| match x {
                        Val::Num(n) => Some(*n),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every value of a repeated field rendered as text (numbers as written,
    /// bytes as UTF-8 when possible and hex otherwise).
    fn texts(&self, f: u32) -> Vec<String> {
        self.fields
            .get(&f)
            .map(|v| v.iter().map(val_text).collect())
            .unwrap_or_default()
    }

    fn first_text(&self, f: u32) -> String {
        self.texts(f).into_iter().next().unwrap_or_default()
    }
}

fn val_text(v: &Val) -> String {
    match v {
        Val::Num(n) => n.to_string(),
        Val::Blob(b) => match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => b.iter().map(|x| format!("{x:02x}")).collect(),
        },
    }
}

/// Decode a `StringList` sub-message (`repeated bytes items = 1`).
fn string_list(blob: &[u8]) -> Vec<String> {
    decode(blob)
        .into_iter()
        .filter_map(|(f, v)| match (f, v) {
            (1, Val::Blob(b)) => Some(String::from_utf8_lossy(&b).to_string()),
            _ => None,
        })
        .collect()
}

/// `["FVector", x, y, z]` -> `[x, y, z]` scaled by 100 (client fixed point).
fn fixed3(items: &[String]) -> Vec<i64> {
    let mut out: Vec<i64> = items
        .iter()
        .skip(1)
        .take(3)
        .map(|s| {
            s.trim()
                .parse::<f64>()
                .map(|v| (v * 100.0).round() as i64)
                .unwrap_or(0)
        })
        .collect();
    while out.len() < 3 {
        out.push(0);
    }
    out
}

// ---------------------------------------------------------------------------
// generators
// ---------------------------------------------------------------------------

/// Story task chain from the QuestMain task tables.
pub fn tasks(tables: &Path) -> Value {
    let mut task_map = Map::new();
    for row in load_rows(&tables.join("p_taskslist_questmain.data"), true) {
        task_map.insert(
            row.num(1, 0).to_string(),
            json!({
                "task_type": row.num(2, 1),
                "steps": row.nums(5).iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                "next": row.nums(6),
                "reward": row.num(7, 0),
                "active": row.num(9, 0),
            }),
        );
    }

    let mut step_map = Map::new();
    for row in load_rows(&tables.join("p_tasksteps_questmain.data"), true) {
        step_map.insert(
            row.num(1, 0).to_string(),
            json!({
                "task_id": row.num(3, 0),
                "task_type": row.num(2, 1),
                "actions": row.nums(5).iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                "fail_action": row.num(8, 0),
                "rollback_step": row.num(10, 0),
            }),
        );
    }

    let mut action_map = Map::new();
    for row in load_rows(&tables.join("p_taskactions_questmain.data"), true) {
        action_map.insert(
            row.num(1, 0).to_string(),
            json!({
                "task_type": row.num(2, 1),
                "step_id": row.num(3, 0).to_string(),
                "necessary": row.num(4, 0) != 0,
                "target_type": row.num(5, 0),
                "server_target_type": row.num(6, 0),
                "client_param1": row.first_text(7),
                "client_param2": row.first_text(8),
                "client_param3": row.first_text(9),
                "client_param4": row.first_text(10),
                "server_param1": row.first_text(11),
                "server_param2": row.first_text(12),
                "server_param3": row.first_text(13),
                "map_id": row.num(15, 0),
            }),
        );
    }

    json!({ "tasks": task_map, "steps": step_map, "actions": action_map })
}

/// Story temporary teams: persistent AreaControl object -> P_TmpTeamTable ->
/// P_TmpCharacterTable. The key is the source id the client asks for.
pub fn tmp_teams(tables: &Path) -> Value {
    const AREA_CONTROL: u64 = 12;

    let chars: BTreeMap<u64, Row> = load_rows(&tables.join("p_tmpcharactertable.data"), false)
        .into_iter()
        .map(|r| (r.num(1, 0), r))
        .collect();
    let teams: BTreeMap<u64, Row> = load_rows(&tables.join("p_tmpteamtable.data"), false)
        .into_iter()
        .map(|r| (r.num(1, 0), r))
        .collect();

    let mut out = Map::new();
    for row in load_rows(&tables.join("p_taskpersistenttable_questmain.data"), false) {
        if row.num(8, 0) != AREA_CONTROL {
            continue;
        }
        let param = row.first_text(14);
        let Ok(team_id) = param.trim().parse::<u64>() else {
            continue;
        };
        let Some(team) = teams.get(&team_id) else { continue };

        let mut members = Vec::new();
        for tc_id in team.nums(2) {
            let Some(tc) = chars.get(&tc_id) else { continue };
            members.push(json!({
                "tmp_char_id": tc_id,
                "character_id": tc.num(2, 0),
                "gender_adaptive": tc.num(3, 0),
            }));
        }
        if members.is_empty() {
            continue;
        }

        let select_main = match team.num(6, 0) {
            0 => 1,
            v => v,
        };
        out.insert(
            row.num(1, 0).to_string(),
            json!({
                "team_id": team_id,
                "task_id": row.num(3, 0),
                "step_start": row.num(5, 0),
                "step_end": row.num(6, 0),
                "map_id": row.num(7, 0),
                "select_main": select_main,
                "members": members,
            }),
        );
    }
    json!({ "teams": out })
}

/// `item=count` (or `item:count`) entries of a FixedDrop / RewardShow field.
fn parse_pairs(entries: &[String]) -> Vec<Value> {
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let Some(split) = entry.find('=').or_else(|| entry.find(':')) else {
            continue;
        };
        let (a, b) = entry.split_at(split);
        let b = &b[1..];
        let (Ok(item), Ok(count)) = (a.trim().parse::<u64>(), b.trim().parse::<u64>()) else {
            continue;
        };
        if item > 0 && count > 0 {
            out.push(json!([item, count]));
        }
    }
    out
}

/// Fixed drops from the system, normal and mono drop tables, in that order.
pub fn drops(tables: &Path) -> Value {
    let mut out: Map<String, Value> = Map::new();
    for table in ["p_droptable_system", "p_droptable", "p_droptable_mono"] {
        for row in load_rows(&tables.join(format!("{table}.data")), false) {
            let id = row.num(1, 0);
            if id == 0 {
                continue;
            }
            let key = id.to_string();
            let fixed = parse_pairs(&row.texts(4));
            // Later tables win: the normal table overrides ids that the system
            // table also defines, and the mono table overrides both. This is
            // the order the reference extraction used, so the derived data
            // stays identical.
            out.insert(
                key,
                json!({
                    "fixed": fixed,
                    "show": parse_pairs(&row.texts(6)),
                    "subdrops": row.nums(2),
                    "groups": row.nums(3),
                }),
            );
        }
    }
    Value::Object(out)
}

/// Functional NPC placements per map (position and rotation in 1/100 units).
pub fn npcs(tables: &Path) -> Value {
    let mut list = Vec::new();
    for row in load_rows(&tables.join("p_functionalnpctable.data"), false) {
        if !row.has(1) || !row.has(2) {
            continue;
        }
        let pos = row
            .fields
            .get(&3)
            .and_then(|v| v.first())
            .and_then(|v| match v {
                Val::Blob(b) => Some(fixed3(&string_list(b))),
                _ => None,
            })
            .unwrap_or_else(|| vec![0, 0, 0]);
        let rot = row
            .fields
            .get(&4)
            .and_then(|v| v.first())
            .and_then(|v| match v {
                Val::Blob(b) => Some(fixed3(&string_list(b))),
                _ => None,
            })
            .unwrap_or_else(|| vec![0, 0, 0]);
        list.push(json!({
            "id": row.num(1, 0),
            "map_id": row.num(2, 0),
            "pos": pos,
            "rot": rot,
            "type": row.num(5, 0),
            "template_id": row.num(6, 0),
            "npc_info_id": row.num(7, 0),
        }));
    }
    json!({ "npcs": list })
}

/// Unlock events, conditions and feature gates.
pub fn unlock(tables: &Path) -> Value {
    let mut events = Map::new();
    for row in load_rows(&tables.join("p_globaleventfinish_unlock.data"), false) {
        if !row.has(1) {
            continue;
        }
        events.insert(
            row.num(1, 0).to_string(),
            json!({
                "sub": row.num(2, 0),
                "need": row.num(3, 1),
                "args": row.texts(4),
            }),
        );
    }

    let mut conditions = Map::new();
    for row in load_rows(&tables.join("p_unlockconditiontable.data"), false) {
        if !row.has(1) {
            continue;
        }
        conditions.insert(
            row.num(1, 0).to_string(),
            json!({
                "type": row.num(2, 0),
                "events": row.nums(3),
            }),
        );
    }

    let mut features = Map::new();
    for row in load_rows(&tables.join("p_unlockfeaturetable.data"), false) {
        if !row.has(1) {
            continue;
        }
        let mut subs = Vec::new();
        for base in [10u32, 13, 16] {
            if row.has(base) {
                subs.push(json!({
                    "sub": row.num(base, 0),
                    "need": row.num(base + 1, 1),
                    "args": row.texts(base + 2),
                }));
            }
        }
        features.insert(
            row.num(1, 0).to_string(),
            json!({
                "client_system": row.num(2, 0),
                "server_system": row.num(3, 0),
                "subs": subs,
                "need_red_dot": row.num(9, 0) != 0,
            }),
        );
    }

    json!({ "events": events, "conditions": conditions, "features": features })
}

// ---------------------------------------------------------------------------
// command
// ---------------------------------------------------------------------------

/// Regenerate every derived content file. Returns one line per file written.
/// When `generation` is given it is recorded as `data/.content_generation`, the
/// marker the server compares against the installed client packages.
pub fn run(tables_dir: &Path, out_dir: &Path, generation: Option<&str>) -> Result<Vec<String>, String> {
    if !tables_dir.is_dir() {
        return Err(format!(
            "tables directory not found: {}",
            tables_dir.display()
        ));
    }
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let mut written = Vec::new();
    let outputs: [(&str, Value); 5] = [
        ("tasks.json", tasks(tables_dir)),
        ("tmp_teams.json", tmp_teams(tables_dir)),
        ("drops.json", drops(tables_dir)),
        ("npcs.json", npcs(tables_dir)),
        ("unlock.json", unlock(tables_dir)),
    ];
    for (name, value) in outputs {
        let path: PathBuf = out_dir.join(name);
        let text = serde_json::to_string(&value).map_err(|e| format!("serialize {name}: {e}"))?;
        std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
        written.push(format!("{} {}", name, summarize(name, &value)));
    }
    if let Some(version) = generation {
        let marker = out_dir.join(".content_generation");
        std::fs::write(&marker, version)
            .map_err(|e| format!("write {}: {e}", marker.display()))?;
        written.push(format!(".content_generation {version}"));
    }
    Ok(written)
}

fn summarize(name: &str, value: &Value) -> String {
    match name {
        "tasks.json" => format!(
            "{} tasks, {} steps, {} actions",
            value["tasks"].as_object().map(|m| m.len()).unwrap_or(0),
            value["steps"].as_object().map(|m| m.len()).unwrap_or(0),
            value["actions"].as_object().map(|m| m.len()).unwrap_or(0),
        ),
        "tmp_teams.json" => format!(
            "{} story teams",
            value["teams"].as_object().map(|m| m.len()).unwrap_or(0)
        ),
        "drops.json" => {
            let map = value.as_object().cloned().unwrap_or_default();
            let with_fixed = map
                .values()
                .filter(|v| !v["fixed"].as_array().map(|a| a.is_empty()).unwrap_or(true))
                .count();
            format!("{} drop ids, {} with fixed items", map.len(), with_fixed)
        }
        "npcs.json" => format!(
            "{} npcs",
            value["npcs"].as_array().map(|a| a.len()).unwrap_or(0)
        ),
        _ => format!(
            "{} events, {} conditions, {} features",
            value["events"].as_object().map(|m| m.len()).unwrap_or(0),
            value["conditions"].as_object().map(|m| m.len()).unwrap_or(0),
            value["features"].as_object().map(|m| m.len()).unwrap_or(0),
        ),
    }
}
