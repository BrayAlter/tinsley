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
    pub task_id: u32,
    pub action_id: u64,
    pub recipient: u32,
    pub original_count: u32,
    pub remaining: u32,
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
    let path = store_path(data_dir, account);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Store>(&b).ok())
        .filter(|s| s.schema == 1)
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, account: &str, store: &Store) -> std::io::Result<()> {
    let path = store_path(data_dir, account);
    let bytes = serde_json::to_vec_pretty(store)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &path)
}

/// Prepare quotas for active type-53 actions on the current task step.
/// `actions` entries are `(action_id, target_type, recipient, count, map_id)`.
/// Returns the action ids whose prepared quota is satisfied (so the caller can
/// mark progress 1 on step entry). Existing quotas are never reset.
pub fn prepare_step(
    store: &mut Store,
    task_id: u32,
    current_map: u64,
    actions: &[(u64, u32, u32, u32, u64)],
) -> Vec<u64> {
    let mut satisfied = Vec::new();
    for &(action_id, target_type, recipient, count, map_id) in actions {
        if target_type != 53 || recipient == 0 {
            continue;
        }
        if map_id != 0 && map_id != current_map {
            continue;
        }
        let key = action_id.to_string();
        let entry = store.quotas.entry(key).or_insert_with(|| QuotaEntry {
            task_id,
            action_id,
            recipient,
            original_count: count.max(1),
            remaining: count.max(1),
            consumed: 0,
            prepared: true,
        });
        // Never rewrite the original grant on replay; only repair missing
        // metadata defensively for legacy rows.
        if entry.task_id == 0 {
            entry.task_id = task_id;
        }
        if entry.recipient == 0 {
            entry.recipient = recipient;
        }
        if entry.original_count == 0 {
            entry.original_count = count.max(1);
        }
        entry.prepared = true;
        satisfied.push(action_id);
    }
    satisfied
}

/// Type-42 condition: a real gift for `recipient` must have consumed at least
/// one allowance from a quota prepared by this task.
pub fn type42_satisfied(store: &Store, task_id: u32, recipient: u32) -> bool {
    store
        .quotas
        .values()
        .any(|q| q.task_id == task_id && q.recipient == recipient && q.consumed > 0)
}

/// Type-53 condition: the authored quota is prepared and persists.
pub fn type53_satisfied(store: &Store, action_id: u64) -> bool {
    store
        .quotas
        .get(&action_id.to_string())
        .map(|q| q.prepared && q.original_count > 0)
        .unwrap_or(false)
}

/// Consume one quest-gift allowance for the active task and recipient. The
/// official tutorial gift carried two items in one request while the authored
/// quota count is 1; the allowance therefore counts accepted gift requests,
/// not item quantities. Unrelated recipients and tasks never consume it.
pub fn consume_gift(store: &mut Store, task_id: u32, recipient: u32) -> Option<QuotaUse> {
    if task_id == 0 || recipient == 0 {
        return None;
    }
    let key = store
        .quotas
        .iter()
        .find(|(_, q)| q.task_id == task_id && q.recipient == recipient && q.remaining > 0)
        .map(|(k, _)| k.clone())?;
    let q = store.quotas.get_mut(&key)?;
    q.remaining -= 1;
    q.consumed = q.consumed.saturating_add(1);
    Some(QuotaUse {
        action_id: q.action_id,
        task_id: q.task_id,
        recipient: q.recipient,
        remaining: q.remaining,
    })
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
