//! Persisted affinity quest gift quota (server target types 53 and 42).
//!
//! Authored `41012` step `41012003` has action `4101200300` (type 53,
//! recipient 1004, count 1) and `4101200301` (type 42, recipient 1004).
//! Type 53 prepares a one-gift quota once when the step becomes active and is
//! persisted; replaying the step or relogging never creates a second quota.
//! Type 42 waits for a real `22306` gift request for the authored recipient
//! that consumes an allowance from that prepared quota. The client guide
//! acknowledgement is still required before the task step advances.
//!
//! The store is account-scoped and separate from progression state so the
//! quota cannot be lost or recreated by generic task reload.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct QuotaEntry {
    #[serde(default)]
    pub task_id: u32,
    #[serde(default)]
    pub action_id: u64,
    #[serde(default)]
    pub recipient: u32,
    /// Task step index that prepared this quota (`0` = step-agnostic legacy
    /// row prepared by the 4-argument `prepare_step` wrapper).
    #[serde(default)]
    pub step_idx: u32,
    #[serde(default)]
    pub original_count: u32,
    #[serde(default)]
    pub remaining: u32,
    #[serde(default)]
    pub consumed: u32,
    #[serde(default)]
    pub prepared: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Store {
    #[serde(default = "schema_version")]
    pub schema: u32,
    #[serde(default)]
    pub quotas: BTreeMap<String, QuotaEntry>,
}

fn schema_version() -> u32 {
    1
}

impl Default for Store {
    fn default() -> Self {
        Store {
            schema: schema_version(),
            quotas: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaUse {
    pub action_id: u64,
    pub task_id: u32,
    pub recipient: u32,
    pub step_idx: u32,
    pub remaining: u32,
}

fn safe_account(account: &str) -> String {
    account
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

pub fn store_path(data_dir: &Path, account: &str) -> PathBuf {
    data_dir.join(format!("affinity_quest_{}.json", safe_account(account)))
}

pub fn load(data_dir: &Path, account: &str) -> Store {
    if crate::g3::db_mode_active() {
        return crate::g3::get_document("affinity_quest")
            .and_then(|v| serde_json::from_value::<Store>(v).ok())
            .filter(|s| s.schema == 1)
            .unwrap_or_default();
    }
    let path = store_path(data_dir, account);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Store>(&b).ok())
        .filter(|s| s.schema == 1)
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, account: &str, store: &Store) -> std::io::Result<()> {
    if crate::g3::db_mode_active() {
        let v = serde_json::to_value(store)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        if crate::g3::set_document("affinity_quest", v) {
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

/// Backward-compatible wrapper for callers that only know the task id. It
/// records `step_idx = 0` (step-agnostic); use [`prepare_step_at`] when the
/// active step index is known.
pub fn prepare_step(
    store: &mut Store,
    task_id: u32,
    current_map: u64,
    actions: &[(u64, u32, u32, u32, u64)],
) -> Vec<u64> {
    prepare_step_at(store, task_id, 0, current_map, actions)
}

/// Prepare quotas for active type-53 actions on the current task step.
/// `actions` entries are `(action_id, target_type, recipient, count, map_id)`.
/// Returns the action ids whose prepared quota is satisfied (so the caller can
/// mark progress 1 on step entry). Existing quotas are never reset.
pub fn prepare_step_at(
    store: &mut Store,
    task_id: u32,
    step_idx: u32,
    current_map: u64,
    actions: &[(u64, u32, u32, u32, u64)],
) -> Vec<u64> {
    let mut satisfied = Vec::new();
    if task_id == 0 {
        return satisfied;
    }
    for &(action_id, target_type, recipient, count, map_id) in actions {
        if action_id == 0 || target_type != 53 || recipient == 0 {
            continue;
        }
        if map_id != 0 && map_id != current_map {
            continue;
        }
        let key = action_id.to_string();
        let grant = count.max(1);
        let entry = store.quotas.entry(key).or_insert_with(|| QuotaEntry {
            task_id,
            action_id,
            recipient,
            step_idx,
            original_count: grant,
            remaining: grant,
            consumed: 0,
            prepared: true,
        });
        // Never rewrite the original grant on replay; only repair missing
        // metadata defensively for legacy rows.
        if entry.task_id == 0 {
            entry.task_id = task_id;
        }
        if entry.action_id == 0 {
            entry.action_id = action_id;
        }
        if entry.recipient == 0 {
            entry.recipient = recipient;
        }
        if entry.step_idx == 0 && step_idx != 0 {
            entry.step_idx = step_idx;
        }
        if entry.original_count == 0 {
            entry.original_count = grant;
        }
        if entry.remaining > entry.original_count {
            entry.remaining = entry.original_count;
        }
        entry.prepared = true;
        satisfied.push(action_id);
    }
    satisfied
}

/// Type-42 condition: a real gift for `recipient` must have consumed at least
/// one allowance from a quota prepared by this task.
pub fn type42_satisfied(store: &Store, task_id: u32, recipient: u32) -> bool {
    if task_id == 0 || recipient == 0 {
        return false;
    }
    store
        .quotas
        .values()
        .any(|q| q.task_id == task_id && q.recipient == recipient && q.consumed > 0)
}

/// Type-53 condition: the authored quota is prepared and persists.
pub fn type53_satisfied(store: &Store, action_id: u64) -> bool {
    if action_id == 0 {
        return false;
    }
    store
        .quotas
        .get(&action_id.to_string())
        .map(|q| q.prepared && q.original_count > 0)
        .unwrap_or(false)
}

/// Consume one quest-gift allowance matching the active task, step and
/// recipient. `step_idx == 0` matches any step (legacy wrapper); otherwise an
/// exact step match is preferred and a legacy step-agnostic (`step_idx == 0`)
/// quota is used only as a fallback. The official tutorial gift carried two
/// items in one request while the authored quota count is 1; the allowance
/// therefore counts accepted gift requests, not item quantities.
pub fn consume_gift_for_step(
    store: &mut Store,
    task_id: u32,
    step_idx: u32,
    recipient: u32,
) -> Option<QuotaUse> {
    if task_id == 0 || recipient == 0 {
        return None;
    }
    let exact_key = store
        .quotas
        .iter()
        .find(|(_, q)| {
            q.action_id != 0
                && q.task_id == task_id
                && q.recipient == recipient
                && q.remaining > 0
                && (step_idx == 0 || q.step_idx == step_idx)
        })
        .map(|(k, _)| k.clone());
    let key = exact_key.or_else(|| {
        if step_idx == 0 {
            return None;
        }
        store
            .quotas
            .iter()
            .find(|(_, q)| {
                q.action_id != 0
                    && q.task_id == task_id
                    && q.recipient == recipient
                    && q.remaining > 0
                    && q.step_idx == 0
            })
            .map(|(k, _)| k.clone())
    })?;
    let q = store.quotas.get_mut(&key)?;
    if q.remaining == 0 {
        return None;
    }
    q.remaining = q.remaining.saturating_sub(1);
    q.consumed = q.consumed.saturating_add(1);
    Some(QuotaUse {
        action_id: q.action_id,
        task_id: q.task_id,
        recipient: q.recipient,
        step_idx: q.step_idx,
        remaining: q.remaining,
    })
}

/// Backward-compatible recipient/task wrapper (any step).
pub fn consume_gift(store: &mut Store, task_id: u32, recipient: u32) -> Option<QuotaUse> {
    consume_gift_for_step(store, task_id, 0, recipient)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_prepared_once_and_consumed_only_by_matching_gift() {
        let mut s = Store::default();
        let acts = [(4101200300u64, 53u32, 1004u32, 1u32, 0u64)];
        assert_eq!(prepare_step(&mut s, 41012, 0, &acts), vec![4101200300]);
        assert!(type53_satisfied(&s, 4101200300));
        assert!(!type42_satisfied(&s, 41012, 1004));
        // Replay at step entry must not recreate or reset the quota.
        assert_eq!(prepare_step(&mut s, 41012, 0, &acts), vec![4101200300]);
        assert_eq!(s.quotas.len(), 1);
        assert_eq!(s.quotas["4101200300"].remaining, 1);
        // Unrelated recipient and unrelated task cannot consume it.
        assert!(consume_gift(&mut s, 41012, 1501).is_none());
        assert!(consume_gift(&mut s, 42000, 1004).is_none());
        assert!(!type42_satisfied(&s, 41012, 1004));
        // Matching gift consumes once and satisfies type 42; replay cannot.
        let u = consume_gift(&mut s, 41012, 1004).expect("matching gift");
        assert_eq!(u.remaining, 0);
        assert!(type42_satisfied(&s, 41012, 1004));
        assert!(consume_gift(&mut s, 41012, 1004).is_none());
        // Re-entering the step after consumption must not grant a new quota.
        prepare_step(&mut s, 41012, 0, &acts);
        assert_eq!(s.quotas["4101200300"].remaining, 0);
        assert_eq!(s.quotas["4101200300"].consumed, 1);
    }

    #[test]
    fn quota_step_is_scoped_and_persisted() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_affq_step_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Store::default();
        // Two quotas for the same recipient on different steps of one task.
        let a3 = [(4101200300u64, 53u32, 1004u32, 1u32, 0u64)];
        let a4 = [(4101200400u64, 53u32, 1004u32, 1u32, 0u64)];
        assert_eq!(prepare_step_at(&mut s, 41012, 2, 0, &a3), vec![4101200300]);
        assert_eq!(prepare_step_at(&mut s, 41012, 3, 0, &a4), vec![4101200400]);
        assert_eq!(s.quotas["4101200300"].step_idx, 2);
        assert_eq!(s.quotas["4101200400"].step_idx, 3);
        save(&dir, "u_step", &s).unwrap();
        let mut loaded = load(&dir, "u_step");
        assert_eq!(loaded.quotas["4101200300"].step_idx, 2);
        assert_eq!(loaded.quotas["4101200400"].step_idx, 3);

        // Wrong step never consumes either quota; exact step consumes its own.
        assert!(consume_gift_for_step(&mut loaded, 41012, 1, 1004).is_none());
        let u3 = consume_gift_for_step(&mut loaded, 41012, 3, 1004).expect("step 3 quota");
        assert_eq!(u3.action_id, 4101200400);
        assert_eq!(u3.step_idx, 3);
        assert_eq!(loaded.quotas["4101200300"].remaining, 1);
        assert_eq!(loaded.quotas["4101200400"].remaining, 0);
        let u2 = consume_gift_for_step(&mut loaded, 41012, 2, 1004).expect("step 2 quota");
        assert_eq!(u2.action_id, 4101200300);
        // Defensive zero codes never consume or satisfy.
        assert!(consume_gift_for_step(&mut loaded, 0, 2, 1004).is_none());
        assert!(consume_gift_for_step(&mut loaded, 41012, 2, 0).is_none());
        assert!(!type42_satisfied(&loaded, 0, 1004));
        assert!(!type42_satisfied(&loaded, 41012, 0));
        assert!(!type53_satisfied(&loaded, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_row_without_step_loads_and_matches_any_step() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_affq_legacy_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        // Legacy schema-1 JSON written before step_idx existed.
        let legacy = r#"{"schema":1,"quotas":{"4101200300":{"task_id":41012,"action_id":4101200300,"recipient":1004,"original_count":1,"remaining":1,"consumed":0,"prepared":true}}}"#;
        std::fs::write(store_path(&dir, "u_legacy"), legacy).unwrap();
        let mut s = load(&dir, "u_legacy");
        assert_eq!(s.quotas.len(), 1);
        assert_eq!(s.quotas["4101200300"].step_idx, 0);
        let u = consume_gift_for_step(&mut s, 41012, 4, 1004).expect("legacy wildcard quota");
        assert_eq!(u.action_id, 4101200300);
        assert_eq!(u.step_idx, 0);
        assert!(consume_gift(&mut s, 41012, 1004).is_none());
        // prepare_step wrapper keeps working and records step 0.
        let mut s2 = Store::default();
        assert_eq!(
            prepare_step(&mut s2, 41012, 0, &[(4101200300, 53, 1004, 1, 0)]),
            vec![4101200300]
        );
        assert_eq!(s2.quotas["4101200300"].step_idx, 0);
        // Zero/invalid action rows are rejected defensively.
        assert!(prepare_step_at(&mut s2, 41012, 1, 0, &[(0, 53, 1004, 1, 0)]).is_empty());
        assert!(prepare_step_at(&mut s2, 0, 1, 0, &[(4101200999, 53, 1004, 1, 0)]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quota_writes_and_loads_atomically_per_account() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_affq_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Store::default();
        prepare_step(&mut s, 41012, 0, &[(4101200300, 53, 1004, 1, 0)]);
        consume_gift(&mut s, 41012, 1004);
        save(&dir, "u_aff", &s).unwrap();
        let loaded = load(&dir, "u_aff");
        assert_eq!(loaded.quotas.len(), 1);
        assert_eq!(loaded.quotas["4101200300"].remaining, 0);
        assert!(type42_satisfied(&loaded, 41012, 1004));
        assert!(load(&dir, "other").quotas.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
