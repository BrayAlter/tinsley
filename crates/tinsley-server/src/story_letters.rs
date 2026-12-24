//! Story letters triggered when a task is received (P_Letters Event=3).
//!
//! Official evidence: letter 31150007 (`Event=3`, TriggerIntArgs `[1, 41005]`)
//! is delivered as 23002 `SC_Letter_Recv_Ntf` when task 41005 starts, then read
//! and replied. We deliver each authored Event=3 letter once per account when
//! its trigger task is received/started, persist the delivered set, and expose
//! it so the letter list includes unread delivered letters.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::proto;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LetterStore {
    #[serde(default = "schema_version")]
    pub schema: u32,
    #[serde(default)]
    pub delivered: Vec<u32>,
}

impl Default for LetterStore {
    fn default() -> Self {
        LetterStore {
            schema: schema_version(),
            delivered: Vec::new(),
        }
    }
}

fn schema_version() -> u32 {
    1
}

fn safe_account(account: &str) -> String {
    account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

pub fn store_path(data_dir: &Path, account: &str) -> std::path::PathBuf {
    data_dir.join(format!("story_letters_{}.json", safe_account(account)))
}

pub fn load(data_dir: &Path, account: &str) -> LetterStore {
    let path = store_path(data_dir, account);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<LetterStore>(&b).ok())
        .filter(|s| s.schema == 1)
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, account: &str, store: &LetterStore) -> std::io::Result<()> {
    let path = store_path(data_dir, account);
    let bytes = serde_json::to_vec_pretty(store)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &path)
}

/// Extract Event=3 task-triggered letter ids from the `p_letters` table.
pub fn letters_for_task_in_value(gameplay: &Value, task_id: u32) -> Vec<u32> {
    let rows = gameplay
        .get("p_letters")
        .and_then(|v| v.get("rows"))
        .and_then(|v| v.as_object());
    let Some(rows) = rows else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, row) in rows {
        let id = row
            .get("ID")
            .and_then(|v| v.as_u64())
            .or_else(|| k.parse::<u64>().ok())
            .unwrap_or(0) as u32;
        if id == 0 {
            continue;
        }
        if row.get("Event").and_then(|v| v.as_i64()) != Some(3) {
            continue;
        }
        let triggered = row
            .get("TriggerIntArgs")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().any(|x| x.as_u64() == Some(task_id as u64)))
            .unwrap_or(false);
        if triggered {
            out.push(id);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Read-only lookup backed by data/gameplay.json. Missing tables mean no
/// story letters, never a fabricated delivery.
pub fn letters_for_task(data_dir: &Path, task_id: u32) -> Vec<u32> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<std::path::PathBuf, HashMap<u32, Vec<u32>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = data_dir.to_path_buf();
    {
        let guard = cache.lock().unwrap();
        if let Some(map) = guard.get(&key) {
            return map.get(&task_id).cloned().unwrap_or_default();
        }
    }
    let Ok(raw) = std::fs::read(data_dir.join("gameplay.json")) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&raw) else {
        return Vec::new();
    };
    let mut map: HashMap<u32, Vec<u32>> = HashMap::new();
    let rows = value
        .get("p_letters")
        .and_then(|v| v.get("rows"))
        .and_then(|v| v.as_object());
    if let Some(rows) = rows {
        for (k, row) in rows {
            let id = row
                .get("ID")
                .and_then(|v| v.as_u64())
                .or_else(|| k.parse::<u64>().ok())
                .unwrap_or(0) as u32;
            if id == 0 || row.get("Event").and_then(|v| v.as_i64()) != Some(3) {
                continue;
            }
            if let Some(args) = row.get("TriggerIntArgs").and_then(|v| v.as_array()) {
                for a in args {
                    if let Some(tid) = a.as_u64() {
                        if tid != 0 && tid <= u32::MAX as u64 {
                            let e = map.entry(tid as u32).or_default();
                            if !e.contains(&id) {
                                e.push(id);
                            }
                        }
                    }
                }
            }
        }
    }
    for v in map.values_mut() {
        v.sort_unstable();
    }
    let out = map.get(&task_id).cloned().unwrap_or_default();
    cache.lock().unwrap().insert(key, map);
    out
}

/// Warm the gameplay letter table cache at server startup so first task
/// receive does not pay table parse latency inside the reply window.
pub fn preload(data_dir: &Path) {
    let _ = letters_for_task(data_dir, 0);
}

pub fn letter_recv_frame(letter_id: u32, now_secs: u32) -> (u32, Vec<u8>) {
    let mut ld = Vec::new();
    proto::put_varint_field(&mut ld, 1, letter_id as u64);
    proto::put_varint_field(&mut ld, 2, 1); // EnmLetterState received
    proto::put_varint_field(&mut ld, 3, now_secs as u64);
    let mut body = Vec::new();
    proto::put_bytes_field_always(&mut body, 1, &ld);
    (23002, body)
}

/// Deliver undelivered Event=3 letters for a task start. Returns letter ids
/// newly delivered and appends 23002 frames to `extra` in sorted order.
pub fn deliver_for_task(
    data_dir: &Path,
    account: &str,
    task_id: u32,
    extra: &mut Vec<(u32, Vec<u8>)>,
) -> Vec<u32> {
    let ids = letters_for_task(data_dir, task_id);
    if ids.is_empty() || account.is_empty() {
        return Vec::new();
    }
    let mut store = load(data_dir, account);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let mut fresh = Vec::new();
    let mut new_frames = Vec::new();
    for id in ids {
        if store.delivered.contains(&id) {
            continue;
        }
        store.delivered.push(id);
        new_frames.push(letter_recv_frame(id, now));
        fresh.push(id);
    }
    if fresh.is_empty() {
        return Vec::new();
    }
    // Persist the delivered set BEFORE queueing/returning any 23002 frame so
    // a crash or save failure cannot announce a letter that is not durable.
    if save(data_dir, account, &store).is_err() {
        return Vec::new();
    }
    extra.extend(new_frames);
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn event3_task_trigger_selects_only_authored_letters() {
        let g = json!({
            "p_letters": { "rows": {
                "31150007": {"ID": 31150007, "Event": 3, "TriggerIntArgs": [1, 41005], "ReplyTemp": 5},
                "31150008": {"ID": 31150008, "Event": 3, "TriggerIntArgs": [1, 41002]},
                "31150092": {"ID": 31150092, "Event": 3, "TriggerIntArgs": [1, 11010]},
                "31150099": {"ID": 31150099, "Event": 1, "TriggerIntArgs": [1, 41005]}
            }}
        });
        assert_eq!(letters_for_task_in_value(&g, 41005), vec![31150007]);
        assert_eq!(letters_for_task_in_value(&g, 41002), vec![31150008]);
        assert_eq!(letters_for_task_in_value(&g, 11010), vec![31150092]);
        assert!(letters_for_task_in_value(&g, 99999).is_empty());
    }

    #[test]
    fn delivery_persists_and_never_duplicates_on_receive() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_letters_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let g = json!({"p_letters": {"rows": {
            "31150007": {"ID": 31150007, "Event": 3, "TriggerIntArgs": [1, 41005]}
        }}});
        std::fs::write(dir.join("gameplay.json"), serde_json::to_vec(&g).unwrap()).unwrap();
        let mut extra = Vec::new();
        let first = deliver_for_task(&dir, "u1", 41005, &mut extra);
        assert_eq!(first, vec![31150007]);
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0].0, 23002);
        let f = proto::parse_fields(&extra[0].1);
        let inner = proto::field_bytes(&f, 1).expect("letter_data field 1");
        let lf = proto::parse_fields(inner);
        assert_eq!(proto::field_varint(&lf, 1), Some(31150007));
        assert_eq!(proto::field_varint(&lf, 2), Some(1));
        let mut extra2 = Vec::new();
        let second = deliver_for_task(&dir, "u1", 41005, &mut extra2);
        assert!(second.is_empty());
        assert!(extra2.is_empty());
        assert_eq!(load(&dir, "u1").delivered, vec![31150007]);
        assert!(load(&dir, "u2").delivered.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delivery_save_failure_emits_no_frames_and_records_nothing() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_letters_fail_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let g = json!({"p_letters": {"rows": {
            "31150007": {"ID": 31150007, "Event": 3, "TriggerIntArgs": [1, 41005]}
        }}});
        std::fs::write(dir.join("gameplay.json"), serde_json::to_vec(&g).unwrap()).unwrap();
        // Force save() to fail: the atomic rename target is a directory.
        let target = store_path(&dir, "u_fail");
        std::fs::create_dir(&target).unwrap();
        let mut extra = Vec::new();
        let delivered = deliver_for_task(&dir, "u_fail", 41005, &mut extra);
        assert!(delivered.is_empty(), "no letter reported on save failure");
        assert!(extra.is_empty(), "no 23002 frame queued on save failure");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
