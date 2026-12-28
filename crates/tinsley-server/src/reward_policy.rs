//! Read-only server application of the shared reward policy.
//!
//! Blueprint writes `<data_dir>/blueprint/reward_policy.json` (the same
//! `PolicyStore` JSON). This module loads the active version, caches it by
//! path+mtime+size and evaluates reward lists with the shared `tinsley-policy`
//! crate. A missing, corrupt or unsupported-schema file falls back to the
//! identity policy with one warning per file state and never panics.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;
use tinsley_policy::{EvalContext, PolicyStore, RewardPolicy};

#[derive(Clone, Debug)]
struct LoadedPolicy {
    version: u64,
    active: bool,
    policy: RewardPolicy,
}

impl Default for LoadedPolicy {
    fn default() -> Self {
        let mut policy = RewardPolicy::default();
        policy.normalize();
        Self {
            version: 0,
            active: false,
            policy,
        }
    }
}

impl LoadedPolicy {
    fn identity() -> Self {
        Self::default()
    }
}

#[derive(Default)]
struct PolicyCache {
    path: Option<PathBuf>,
    exists: bool,
    mtime: Option<SystemTime>,
    size: u64,
    loaded: Option<LoadedPolicy>,
    warned: bool,
}

fn policy_cache() -> &'static Mutex<PolicyCache> {
    static CACHE: OnceLock<Mutex<PolicyCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(PolicyCache::default()))
}

fn parse_policy_store(raw: &[u8]) -> Result<LoadedPolicy, String> {
    let store: PolicyStore = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    if store.schema != 1 {
        return Err(format!(
            "unsupported reward policy schema {} (expected 1)",
            store.schema
        ));
    }
    let Some(mut cur) = store.current else {
        return Err("reward policy file has no current version".to_string());
    };
    cur.policy.normalize();
    Ok(LoadedPolicy {
        version: cur.version,
        active: true,
        policy: cur.policy,
    })
}

/// Load the active reward policy for `data_dir`, cached by path+mtime+size.
/// Missing/corrupt/unsupported files resolve to the identity policy.
fn load_policy(data_dir: &Path) -> LoadedPolicy {
    if crate::g3::db_mode_active() {
        // Database mode resolves policy only from the active persisted admin
        // document (or identity when none). Never fall back to a local
        // blueprint/reward_policy.json file in DB mode.
        let Some(doc) = crate::g3::reward_policy_doc() else {
            return LoadedPolicy::identity();
        };
        let version = doc.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
        let parsed = doc
            .get("policy")
            .cloned()
            .map(serde_json::from_value::<RewardPolicy>);
        return match parsed {
            Some(Ok(mut policy)) => {
                policy.normalize();
                LoadedPolicy {
                    version,
                    active: true,
                    policy,
                }
            }
            _ => {
                tracing::warn!(
                    "reward policy: active database row is corrupt; using identity policy (rewards unchanged)"
                );
                LoadedPolicy::identity()
            }
        };
    }
    let path = data_dir.join("blueprint").join("reward_policy.json");
    let mut cache = policy_cache().lock().unwrap_or_else(|e| e.into_inner());
    let meta = std::fs::metadata(&path);
    let (exists, mtime, size) = match &meta {
        Ok(m) => (true, m.modified().ok(), m.len()),
        Err(_) => (false, None, 0),
    };
    if cache.path.as_deref() == Some(path.as_path())
        && cache.exists == exists
        && cache.mtime == mtime
        && cache.size == size
    {
        return cache.loaded.clone().unwrap_or_default();
    }
    cache.path = Some(path.clone());
    cache.exists = exists;
    cache.mtime = mtime;
    cache.size = size;
    cache.warned = false;
    cache.loaded = Some(LoadedPolicy::identity());
    if !exists {
        if !cache.warned {
            tracing::warn!(
                "reward policy: {} missing; using identity policy (rewards unchanged)",
                path.display()
            );
            cache.warned = true;
        }
        return cache.loaded.clone().unwrap_or_default();
    }
    match std::fs::read(&path) {
        Ok(raw) => match parse_policy_store(&raw) {
            Ok(loaded) => {
                tracing::info!(
                    "reward policy loaded: version {} from {}",
                    loaded.version,
                    path.display()
                );
                cache.loaded = Some(loaded.clone());
                loaded
            }
            Err(e) => {
                if !cache.warned {
                    tracing::warn!(
                        "reward policy: ignoring {}: {e}; using identity policy (rewards unchanged)",
                        path.display()
                    );
                    cache.warned = true;
                }
                cache.loaded.clone().unwrap_or_default()
            }
        },
        Err(e) => {
            if !cache.warned {
                tracing::warn!(
                    "reward policy: cannot read {}: {e}; using identity policy (rewards unchanged)",
                    path.display()
                );
                cache.warned = true;
            }
            cache.loaded.clone().unwrap_or_default()
        }
    }
}

fn is_currency_item(item_id: &str) -> bool {
    let Ok(iid) = item_id.parse::<u32>() else {
        return false;
    };
    let Some(tb) = crate::progression::tables() else {
        return false;
    };
    tb.item_use_type(iid) == 9 || tb.money_type_for_item(iid).is_some()
}

fn item_exists(item_id: &str) -> bool {
    let Ok(iid) = item_id.parse::<u32>() else {
        return false;
    };
    match crate::progression::tables() {
        Some(tb) => tb.item(iid).is_some() || tb.money_type_for_item(iid).is_some(),
        None => true,
    }
}

#[derive(Clone, Debug)]
pub struct AppliedRewards {
    pub rewards: Vec<(u32, u32)>,
    pub policy_version: u64,
    pub warnings: Vec<String>,
}

/// Apply the active policy to an authored `(item_id, count)` reward list.
/// Identity/missing policy returns the input unchanged in its original order.
/// Otherwise final counts are the shared evaluator's deterministic output
/// (sorted by numeric item id, zero entries dropped, clamped to u32).
pub fn apply_reward_policy(
    data_dir: &Path,
    source: &str,
    category: &str,
    list: &[(u32, u32)],
) -> AppliedRewards {
    let loaded = load_policy(data_dir);
    if list.is_empty() || !loaded.active || loaded.policy.is_identity() {
        return AppliedRewards {
            rewards: list.to_vec(),
            policy_version: loaded.version,
            warnings: Vec::new(),
        };
    }
    let base: Vec<(String, u64)> = list
        .iter()
        .map(|(id, count)| (id.to_string(), u64::from(*count)))
        .collect();
    let ctx = EvalContext {
        is_currency: &is_currency_item,
        item_exists: Some(&item_exists),
    };
    let out = tinsley_policy::evaluate_policy(
        &loaded.policy,
        loaded.version,
        source,
        category,
        &base,
        &ctx,
    );
    let rewards: Vec<(u32, u32)> = out
        .final_rewards
        .iter()
        .filter_map(|r| {
            let id = r.item_id.parse::<u32>().ok()?;
            let count = r.count.min(u64::from(u32::MAX)) as u32;
            (count > 0).then_some((id, count))
        })
        .collect();
    if !out.warnings.is_empty() {
        tracing::debug!(
            "reward policy v{} source={} category={} warnings={:?}",
            loaded.version,
            source,
            category,
            out.warnings
        );
    }
    tracing::debug!(
        "reward policy v{} applied to source={} category={}: {} -> {} entries",
        loaded.version,
        source,
        category,
        list.len(),
        rewards.len()
    );
    AppliedRewards {
        rewards,
        policy_version: loaded.version,
        warnings: out.warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Once;

    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
    static TABLES_INIT: Once = Once::new();

    fn ensure_tables() {
        TABLES_INIT.call_once(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            if crate::progression::tables().is_none() {
                crate::progression::init(&root);
            }
        });
    }

    fn temp_data_dir(name: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let base = std::env::var_os("TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "tinsley_policy_test_{}_{}_{}",
            name,
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("blueprint")).unwrap();
        dir
    }

    fn write_policy(dir: &Path, version: u64, policy: serde_json::Value) {
        let store = serde_json::json!({
            "schema": 1,
            "current": {
                "version": version,
                "updated_at_ms": 1000,
                "policy": policy,
                "updated_by": "test",
                "reason": "test"
            },
            "history": []
        });
        std::fs::write(
            dir.join("blueprint").join("reward_policy.json"),
            serde_json::to_vec(&store).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn identity_default_leaves_rewards_unchanged() {
        ensure_tables();
        let dir = temp_data_dir("identity");
        let list = vec![(101, 3), (770004, 2)];
        let r = apply_reward_policy(&dir, "quest", "main_quest", &list);
        assert_eq!(r.rewards, list);
        assert_eq!(r.policy_version, 0);
        assert!(r.warnings.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn x2_main_quest_multiplies_counts_and_skips_protected() {
        ensure_tables();
        let dir = temp_data_dir("x2");
        write_policy(
            &dir,
            7,
            serde_json::json!({
                "global": {"item_multiplier": 2.0},
                "categories": {},
                "sources": {},
                "protected_item_ids": []
            }),
        );
        let list = vec![(101, 3), (770004, 2), (770001, 5)];
        let r = apply_reward_policy(&dir, "quest", "main_quest", &list);
        assert_eq!(r.policy_version, 7);
        let get = |id: u32| r.rewards.iter().find(|(i, _)| *i == id).map(|(_, c)| *c);
        assert_eq!(get(101), Some(6));
        assert_eq!(get(770004), Some(4));
        // 770001 is a default progression-critical currency: never multiplied.
        assert_eq!(get(770001), Some(5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn category_override_does_not_stack_with_global() {
        ensure_tables();
        let dir = temp_data_dir("category");
        write_policy(
            &dir,
            3,
            serde_json::json!({
                "global": {"item_multiplier": 2.0},
                "categories": {"main_quest": 1.5},
                "sources": {},
                "protected_item_ids": []
            }),
        );
        let main = apply_reward_policy(&dir, "quest", "main_quest", &[(101, 2)]);
        assert_eq!(main.rewards, vec![(101, 3)]); // 2 * 1.5 = 3, not 2*2*1.5
        let side = apply_reward_policy(&dir, "quest", "side_quest", &[(101, 2)]);
        assert_eq!(side.rewards, vec![(101, 4)]); // falls back to global x2
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn source_additions_removals_replacements_apply_once() {
        ensure_tables();
        let dir = temp_data_dir("ops");
        write_policy(
            &dir,
            4,
            serde_json::json!({
                "global": {"item_multiplier": 1.0},
                "categories": {},
                "sources": {
                    "collection": {
                        "multiplier": 2.0,
                        "additions": [{"item_id": "770004", "count": 1}],
                        "removals": ["101"],
                        "replacements": [{"from_item_id": "102", "to_item_id": "103", "count": 2}]
                    }
                },
                "protected_item_ids": []
            }),
        );
        let r = apply_reward_policy(
            &dir,
            "collection",
            "collection",
            &[(101, 2), (102, 1)],
        );
        assert_eq!(r.rewards, vec![(103, 2), (770004, 1)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_or_unsupported_policy_falls_back_to_identity() {
        ensure_tables();
        let dir = temp_data_dir("corrupt");
        let list = vec![(101, 2)];
        std::fs::write(
            dir.join("blueprint").join("reward_policy.json"),
            b"{ not json",
        )
        .unwrap();
        let r = apply_reward_policy(&dir, "quest", "main_quest", &list);
        assert_eq!(r.rewards, list);
        assert_eq!(r.policy_version, 0);

        let schema_dir = temp_data_dir("schema");
        std::fs::write(
            schema_dir.join("blueprint").join("reward_policy.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema": 9,
                "current": {
                    "version": 2,
                    "updated_at_ms": 1,
                    "policy": {"global": {"item_multiplier": 5.0}}
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let r2 = apply_reward_policy(&schema_dir, "quest", "main_quest", &list);
        assert_eq!(r2.rewards, list);
        assert_eq!(r2.policy_version, 0);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&schema_dir);
    }

    #[test]
    fn currency_classification_uses_progression_money_table() {
        ensure_tables();
        // 1 and 770001 are money items in progression.json; 101 is not.
        assert!(is_currency_item("1"));
        assert!(is_currency_item("770001"));
        assert!(!is_currency_item("101"));
        assert!(!is_currency_item("not-an-id"));
    }

    #[tokio::test]
    async fn db_session_uses_cached_identity_doc_and_ignores_local_policy_file() {
        ensure_tables();
        let dir = temp_data_dir("dbsession");
        write_policy(
            &dir,
            5,
            serde_json::json!({
                "global": {"item_multiplier": 4.0},
                "categories": {},
                "sources": {},
                "protected_item_ids": []
            }),
        );
        let dir_task = dir.clone();
        let handle = crate::g3::new_handle();
        crate::g3::run_with_handle(handle, async move {
            crate::g3::begin_cache_only_for_test(crate::g3::default_test_envelope());
            // No active policy row in the DB session cache: identity policy is
            // used even though a local blueprint/reward_policy.json exists.
            let r = apply_reward_policy(&dir_task, "quest", "main_quest", &[(101, 2)]);
            assert_eq!(r.rewards, vec![(101, 2)]);
            assert_eq!(r.policy_version, 0);
        })
        .await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_reloads_when_file_changes() {
        ensure_tables();
        let dir = temp_data_dir("cache");
        let list = vec![(101, 1)];
        write_policy(
            &dir,
            1,
            serde_json::json!({"global": {"item_multiplier": 2.0}}),
        );
        let r1 = apply_reward_policy(&dir, "quest", "main_quest", &list);
        assert_eq!(r1.rewards, vec![(101, 2)]);
        // Different serialized size guarantees cache invalidation even if mtime
        // resolution is coarse on the host filesystem.
        write_policy(
            &dir,
            2,
            serde_json::json!({"global": {"item_multiplier": 3.0}, "sources": {}}),
        );
        let r2 = apply_reward_policy(&dir, "quest", "main_quest", &list);
        assert_eq!(r2.rewards, vec![(101, 3)]);
        assert_eq!(r2.policy_version, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
