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
    if crate::g3::db_mode_active() {
        return crate::g3::get_document("story_letters")
            .and_then(|v| serde_json::from_value::<LetterStore>(v).ok())
            .filter(|s| s.schema == 1)
            .unwrap_or_default();
    }
    let path = store_path(data_dir, account);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<LetterStore>(&b).ok())
        .filter(|s| s.schema == 1)
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, account: &str, store: &LetterStore) -> std::io::Result<()> {
    if crate::g3::db_mode_active() {
        let v = serde_json::to_value(store)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        if crate::g3::set_document("story_letters", v) {
            return Ok(());
        }
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            "database-mode game session context unavailable",
        ));
    }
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

/// Resolve the unique reply option authored for a letter from raw gameplay
/// tables. Requires the letter row's `ReplyTemp` and exactly one distinct
/// non-zero `p_letter_replycontent.OptionId` for that template. Missing
/// letter/tables, absent/zero ReplyTemp, zero option or more than one option
/// all return `None` so wait predicates fail closed instead of guessing
/// "any reply".
pub fn single_reply_option_in_value(gameplay: &Value, letter_id: u32) -> Option<u32> {
    if letter_id == 0 {
        return None;
    }
    let letter = gameplay
        .get("p_letters")?
        .get("rows")?
        .get(letter_id.to_string())?;
    let temp = letter.get("ReplyTemp")?.as_u64()?;
    if temp == 0 || temp > u32::MAX as u64 {
        return None;
    }
    let rows = gameplay
        .get("p_letter_replycontent")?
        .get("rows")?
        .as_object()?;
    let mut found: Option<u32> = None;
    for (_k, row) in rows {
        if row.get("TempId").and_then(|v| v.as_u64()) != Some(temp) {
            continue;
        }
        let oid = row.get("OptionId").and_then(|v| v.as_u64()).unwrap_or(0);
        if oid == 0 || oid > u32::MAX as u64 {
            return None;
        }
        let oid = oid as u32;
        match found {
            None => found = Some(oid),
            Some(prev) if prev == oid => {}
            Some(_) => return None,
        }
    }
    found
}

/// Table-backed `single_reply_option_in_value` over `data/gameplay.json`.
pub fn single_reply_option(letter_id: u32) -> Option<u32> {
    if letter_id == 0 {
        return None;
    }
    let g = crate::systems::tables()?;
    let letter = g.row("p_letters", letter_id)?;
    let temp = crate::systems::u32v(letter, "ReplyTemp");
    if temp == 0 {
        return None;
    }
    let mut found: Option<u32> = None;
    for (_k, row) in g.rows("p_letter_replycontent") {
        if crate::systems::u32v(row, "TempId") != temp {
            continue;
        }
        let oid = crate::systems::u32v(row, "OptionId");
        if oid == 0 {
            return None;
        }
        match found {
            None => found = Some(oid),
            Some(prev) if prev == oid => {}
            Some(_) => return None,
        }
    }
    found
}

/// Narrow type41 letter-reply wait predicate. A non-zero authored `p2`
/// requires that exact `(letter, option)` reply. `p2=0` is resolved only via
/// the letter's authored single-option `ReplyTemp` (`single_option`); an
/// unknown or multi-option template stays unsatisfied. Option id 0 is never
/// matched literally.
pub fn type41_wait_satisfied(
    replied: &[(u32, u32)],
    letter: u32,
    opt: u32,
    single_option: Option<u32>,
) -> bool {
    if letter == 0 {
        return false;
    }
    let want = if opt != 0 {
        opt
    } else {
        match single_option {
            Some(x) if x != 0 => x,
            _ => return false,
        }
    };
    replied.iter().any(|(l, o)| *l == letter && *o == want)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn single_reply_option_requires_unique_nonzero_authored_option() {
        let g = json!({
            "p_letters": { "rows": {
                "31150009": {"ID": 31150009, "Event": 3, "TriggerIntArgs": [1, 111001], "ReplyTemp": 46},
                "31150008": {"ID": 31150008, "Event": 3, "TriggerIntArgs": [1, 41002], "ReplyTemp": 6},
                "31150087": {"ID": 31150087, "ReplyTemp": 14},
                "31150090": {"ID": 31150090},
                "31150091": {"ID": 31150091, "ReplyTemp": 99},
                "31150093": {"ID": 31150093, "ReplyTemp": 7}
            }},
            "p_letter_replycontent": { "rows": {
                "31160070": {"ID": 31160070, "TempId": 46, "OptionId": 46001, "OptionType": 1},
                "31160071": {"ID": 31160071, "TempId": 6, "OptionId": 6001, "OptionType": 1},
                "31160072": {"ID": 31160072, "TempId": 14, "OptionId": 14001, "OptionType": 1},
                "31160073": {"ID": 31160073, "TempId": 14, "OptionId": 14002, "OptionType": 1},
                "31160074": {"ID": 31160074, "TempId": 7, "OptionId": 0, "OptionType": 1}
            }}
        });
        assert_eq!(single_reply_option_in_value(&g, 31150009), Some(46001));
        assert_eq!(single_reply_option_in_value(&g, 31150008), Some(6001));
        assert_eq!(single_reply_option_in_value(&g, 31150087), None, "multi-option template must fail closed");
        assert_eq!(single_reply_option_in_value(&g, 31150090), None, "missing ReplyTemp must fail closed");
        assert_eq!(single_reply_option_in_value(&g, 31150091), None, "missing content must fail closed");
        assert_eq!(single_reply_option_in_value(&g, 31150093), None, "zero OptionId must fail closed");
        assert_eq!(single_reply_option_in_value(&g, 31159999), None, "unknown letter must fail closed");
        assert_eq!(single_reply_option_in_value(&g, 0), None);
    }

    #[test]
    fn type41_p2_zero_rejects_multi_option_and_requires_exact_single_option() {
        let g = json!({
            "p_letters": { "rows": {
                "31150087": {"ID": 31150087, "ReplyTemp": 14},
                "31150009": {"ID": 31150009, "ReplyTemp": 46}
            }},
            "p_letter_replycontent": { "rows": {
                "1": {"ID": 1, "TempId": 14, "OptionId": 14001},
                "2": {"ID": 2, "TempId": 14, "OptionId": 14002},
                "3": {"ID": 3, "TempId": 46, "OptionId": 46001}
            }}
        });
        let multi = single_reply_option_in_value(&g, 31150087);
        assert_eq!(multi, None);
        let any_multi_reply = vec![(31150087, 14001), (31150087, 14002)];
        assert!(
            !type41_wait_satisfied(&any_multi_reply, 31150087, 0, multi),
            "p2=0 on a multi-option letter must stay unsatisfied"
        );
        let single = single_reply_option_in_value(&g, 31150009);
        assert_eq!(single, Some(46001));
        assert!(type41_wait_satisfied(&[(31150009, 46001)], 31150009, 0, single));
        assert!(!type41_wait_satisfied(&[(31150009, 5001)], 31150009, 0, single));
        assert!(!type41_wait_satisfied(&[(31150009, 0)], 31150009, 0, single));
        assert!(type41_wait_satisfied(&[(31150009, 46001)], 31150009, 46001, None));
        assert!(!type41_wait_satisfied(&[(31150009, 5001)], 31150009, 46001, None));
        assert!(!type41_wait_satisfied(&[(31150008, 6001)], 31150009, 0, single));
        assert!(!type41_wait_satisfied(&[(31150009, 46001)], 0, 0, single));
    }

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
