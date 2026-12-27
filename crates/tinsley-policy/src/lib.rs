//! Shared, pure reward-policy engine and economy field helpers.
//!
//! This crate owns the single executable definition of the Phase II reward
//! policy model: precedence, protected items, deterministic evaluation,
//! validation, version snapshots and the tiny set of Vitality economy fields
//! the server applies from `economy_active.json`. It has no filesystem,
//! network, Tokio or server/Blueprint module dependencies.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub mod economy;

pub use economy::{
    apply_stamina_overrides, parse_stamina_field, profile_stamina_fields, StaminaFieldError,
    StaminaOverrides, StaminaValues, MAX_STAMINA_CEILING, MAX_STAMINA_FIELD,
    MAX_STAMINA_REGEN_INTERVAL_SECONDS, STAMINA_REGEN_INTERVAL_SECONDS_FIELD,
    STAMINA_REGEN_MAX_FIELD, SUPPORTED_STAMINA_FIELDS,
};

pub const DEFAULT_PROTECTED: [&str; 15] = [
    "1",
    "770001",
    "770002",
    "770003",
    "770005",
    "770006",
    "770007",
    "770008",
    "770009",
    "770013",
    "21000000",
    "21100003",
    "21100006",
    "21100008",
    "21100010",
];

/// Canonical reward source names shared by preview, server hooks and docs.
pub const SOURCE_QUEST: &str = "quest";
pub const SOURCE_QUEST_COMPLETION: &str = "quest_completion";
pub const SOURCE_COLLECTION: &str = "collection";

/// Canonical category names used by the server task reward hooks.
pub const CATEGORY_MAIN_QUEST: &str = "main_quest";
pub const CATEGORY_SIDE_QUEST: &str = "side_quest";
pub const CATEGORY_COLLECTION: &str = "collection";

/// Map a server grant `reason` integer to the canonical policy source name.
/// Unknown reasons return None so no policy is silently attached to an
/// unmapped source (callers may still apply global/category rules).
pub fn source_for_reason(reason: u32) -> Option<&'static str> {
    match reason {
        10 => Some(SOURCE_QUEST),
        9 => Some(SOURCE_QUEST_COMPLETION),
        12 => Some(SOURCE_COLLECTION),
        _ => None,
    }
}

fn one() -> f64 {
    1.0
}

fn default_max_multiplier() -> f64 {
    10000.0
}

/// Deserialize an id that may arrive as a JSON string or number into String.
pub fn de_id<'de, D>(d: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Value::deserialize(d)?;
    Ok(id_to_string(&v))
}

pub fn id_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => v.to_string(),
    }
}

fn de_id_list<'de, D>(d: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let v = Value::deserialize(d)?;
    let arr = v.as_array().cloned().unwrap_or_default();
    Ok(arr.iter().map(id_to_string).collect())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GlobalMultipliers {
    #[serde(default = "one")]
    pub item_multiplier: f64,
    #[serde(default = "one")]
    pub currency_multiplier: f64,
    #[serde(default = "one")]
    pub exp_multiplier: f64,
}

impl Default for GlobalMultipliers {
    fn default() -> Self {
        Self {
            item_multiplier: 1.0,
            currency_multiplier: 1.0,
            exp_multiplier: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RewardAmount {
    #[serde(deserialize_with = "de_id")]
    pub item_id: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replacement {
    #[serde(deserialize_with = "de_id")]
    pub from_item_id: String,
    #[serde(deserialize_with = "de_id")]
    pub to_item_id: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SourcePolicy {
    #[serde(default)]
    pub multiplier: Option<f64>,
    #[serde(default)]
    pub additions: Vec<RewardAmount>,
    #[serde(default, deserialize_with = "de_id_list")]
    pub removals: Vec<String>,
    #[serde(default)]
    pub replacements: Vec<Replacement>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PolicyLimits {
    #[serde(default = "default_max_multiplier")]
    pub max_multiplier: f64,
}

impl Default for PolicyLimits {
    fn default() -> Self {
        Self {
            max_multiplier: 10000.0,
        }
    }
}

fn default_protected() -> Vec<String> {
    DEFAULT_PROTECTED.iter().map(|s| s.to_string()).collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RewardPolicy {
    #[serde(default)]
    pub global: GlobalMultipliers,
    #[serde(default)]
    pub categories: BTreeMap<String, f64>,
    #[serde(default)]
    pub sources: BTreeMap<String, SourcePolicy>,
    #[serde(default = "default_protected", deserialize_with = "de_id_list")]
    pub protected_item_ids: Vec<String>,
    #[serde(default)]
    pub limits: PolicyLimits,
}

impl Default for RewardPolicy {
    fn default() -> Self {
        Self {
            global: GlobalMultipliers::default(),
            categories: BTreeMap::new(),
            sources: BTreeMap::new(),
            protected_item_ids: default_protected(),
            limits: PolicyLimits::default(),
        }
    }
}

impl RewardPolicy {
    pub fn normalize(&mut self) {
        // Built-in progression-critical items can never be unprotected.
        for id in DEFAULT_PROTECTED {
            if !self.protected_item_ids.iter().any(|x| x == id) {
                self.protected_item_ids.push(id.to_string());
            }
        }
        if !self.limits.max_multiplier.is_finite()
            || self.limits.max_multiplier <= 0.0
            || self.limits.max_multiplier > 10000.0
        {
            self.limits.max_multiplier = 10000.0;
        }
    }

    /// True when the policy multiplies nothing, adds/removes/replaces nothing
    /// and only carries the model defaults. Used for cheap identity bypass.
    pub fn is_identity(&self) -> bool {
        let mut p = self.clone();
        p.normalize();
        let g = &p.global;
        (g.item_multiplier - 1.0).abs() < 1e-12
            && (g.currency_multiplier - 1.0).abs() < 1e-12
            && (g.exp_multiplier - 1.0).abs() < 1e-12
            && p.categories.is_empty()
            && p.sources.is_empty()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PolicyVersion {
    pub version: u64,
    pub updated_at_ms: i64,
    pub policy: RewardPolicy,
    #[serde(default)]
    pub updated_by: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct PolicyStore {
    #[serde(default = "schema_one")]
    pub schema: u32,
    #[serde(default)]
    pub current: Option<PolicyVersion>,
    #[serde(default)]
    pub history: Vec<PolicyVersion>,
}

fn schema_one() -> u32 {
    1
}

impl PolicyStore {
    pub fn identity(schema: u32, now_ms: i64) -> Self {
        let mut policy = RewardPolicy::default();
        policy.normalize();
        let v = PolicyVersion {
            version: 1,
            updated_at_ms: now_ms,
            policy,
            updated_by: "system".into(),
            reason: "default identity policy".into(),
        };
        Self {
            schema,
            current: Some(v.clone()),
            history: vec![v],
        }
    }
}

/// Mark an indexed or interpolated category set. Blueprint passes the catalog
/// category ids; the server has no item-category table, so categories are
/// passed through only when a policy names them.
pub fn validate_policy<F>(
    policy: &RewardPolicy,
    valid_categories: &[&str],
    item_exists: F,
) -> Result<(), String>
where
    F: Fn(&str) -> bool,
{
    let max = if policy.limits.max_multiplier.is_finite() && policy.limits.max_multiplier > 0.0 {
        policy.limits.max_multiplier.min(10000.0)
    } else {
        return Err("limits.max_multiplier must be > 0".to_string());
    };
    let check_mult = |label: &str, v: f64| -> Result<(), String> {
        if !v.is_finite() || v <= 0.0 || v > max {
            Err(format!("{label} must be > 0 and <= {max} (got {v})"))
        } else {
            Ok(())
        }
    };
    check_mult("global.item_multiplier", policy.global.item_multiplier)?;
    check_mult("global.currency_multiplier", policy.global.currency_multiplier)?;
    check_mult("global.exp_multiplier", policy.global.exp_multiplier)?;
    for (cat, m) in &policy.categories {
        if !valid_categories.iter().any(|c| c == cat) {
            return Err(format!("unknown category '{cat}' in policy.categories"));
        }
        check_mult(&format!("categories.{cat}"), *m)?;
    }
    let check_item = |label: &str, id: &str| -> Result<(), String> {
        if !item_exists(id) {
            return Err(format!("{label} references unknown item {id}"));
        }
        Ok(())
    };
    for id in &policy.protected_item_ids {
        // Protected list may name items that were valid in an older dataset;
        // keep validation permissive for protected ids rather than fail.
        let _ = check_item("protected_item_ids", id);
    }
    for (src, sp) in &policy.sources {
        if let Some(m) = sp.multiplier {
            check_mult(&format!("sources.{src}.multiplier"), m)?;
        }
        for a in &sp.additions {
            check_item(&format!("sources.{src}.additions"), &a.item_id)?;
            if a.count == 0 || a.count > 999_999 {
                return Err(format!(
                    "sources.{src}.additions count for {} must be 1..=999999",
                    a.item_id
                ));
            }
        }
        for r in &sp.removals {
            check_item(&format!("sources.{src}.removals"), r)?;
        }
        for rp in &sp.replacements {
            check_item(&format!("sources.{src}.replacements.from"), &rp.from_item_id)?;
            check_item(&format!("sources.{src}.replacements.to"), &rp.to_item_id)?;
            if rp.count == 0 || rp.count > 999_999 {
                return Err(format!(
                    "sources.{src}.replacements count must be 1..=999999"
                ));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct PerItem {
    pub item_id: String,
    pub original_count: u64,
    pub final_count: u64,
    pub protected: bool,
    pub action: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PreviewResponse {
    pub original: Vec<RewardAmount>,
    pub effective_multiplier: f64,
    pub per_item: Vec<PerItem>,
    pub additions: Vec<RewardAmount>,
    pub removals: Vec<String>,
    pub replacements: Vec<Replacement>,
    pub final_rewards: Vec<RewardAmount>,
    pub policy_version: u64,
    pub warnings: Vec<String>,
}

/// Evaluation environment callbacks. Blueprint classifies currencies from its
/// catalog (`category == "currencies"`) and knows item existence from the
/// catalog; the server classifies from progression money/use-type tables.
pub struct EvalContext<'a> {
    pub is_currency: &'a dyn Fn(&str) -> bool,
    pub item_exists: Option<&'a dyn Fn(&str) -> bool>,
}

impl<'a> EvalContext<'a> {
    fn exists(&self, id: &str) -> bool {
        self.item_exists.map(|f| f(id)).unwrap_or(true)
    }
}

pub fn evaluate_policy(
    policy: &RewardPolicy,
    version: u64,
    source: &str,
    category: &str,
    base: &[(String, u64)],
    ctx: &EvalContext<'_>,
) -> PreviewResponse {
    let mut policies = policy.clone();
    policies.normalize();
    let protected: HashSet<String> = policies.protected_item_ids.iter().cloned().collect();
    let sp = policies.sources.get(source).cloned().unwrap_or_default();
    let mut warnings: Vec<String> = Vec::new();
    let mut finals: HashMap<String, u64> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut per_map: HashMap<String, PerItem> = HashMap::new();

    let category_override = policies.categories.get(category).copied();
    let effective_for = |is_currency: bool| -> f64 {
        if let Some(m) = sp.multiplier {
            return m;
        }
        if let Some(m) = category_override {
            return m;
        }
        if is_currency {
            policies.global.currency_multiplier
        } else {
            policies.global.item_multiplier
        }
    };

    let mut primary_effective = if base.is_empty() {
        sp.multiplier
            .or(category_override)
            .unwrap_or(policies.global.item_multiplier)
    } else {
        0.0
    };

    for (id, orig) in base {
        let is_cur = (ctx.is_currency)(id);
        let eff = effective_for(is_cur);
        if primary_effective == 0.0 {
            primary_effective = eff;
        }
        let is_prot = protected.contains(id);
        let final_count = if is_prot {
            if (eff - 1.0).abs() > 1e-9 {
                warnings.push(format!(
                    "protected item {id} is never multiplied; kept at original count {orig}"
                ));
            }
            *orig
        } else {
            let scaled = (*orig as f64 * eff).round() as u64;
            if *orig > 0 && scaled == 0 {
                1
            } else {
                scaled
            }
        };
        let action = if is_prot {
            "protected"
        } else if final_count != *orig {
            "multiplied"
        } else {
            "unchanged"
        };
        order.push(id.clone());
        finals.insert(id.clone(), final_count);
        per_map.insert(
            id.clone(),
            PerItem {
                item_id: id.clone(),
                original_count: *orig,
                final_count,
                protected: is_prot,
                action: action.to_string(),
            },
        );
        if !ctx.exists(id) {
            warnings.push(format!("item {id} is not present in the catalog"));
        }
    }

    // Removals (never apply to protected items).
    for rem in &sp.removals {
        if protected.contains(rem) {
            warnings.push(format!("removal of protected item {rem} skipped"));
            continue;
        }
        if finals.contains_key(rem) {
            finals.insert(rem.clone(), 0);
            if let Some(p) = per_map.get_mut(rem) {
                p.final_count = 0;
                p.action = "removed".into();
            }
        } else {
            warnings.push(format!("removal item {rem} was not present in rewards"));
        }
    }

    // Replacements: replace the source item with `count` of to_item_id.
    for rp in &sp.replacements {
        if protected.contains(&rp.from_item_id) {
            warnings.push(format!(
                "replacement of protected item {} skipped",
                rp.from_item_id
            ));
            continue;
        }
        let present = finals.get(&rp.from_item_id).copied().unwrap_or(0) > 0;
        if !present {
            warnings.push(format!(
                "replacement source {} was not present in rewards",
                rp.from_item_id
            ));
            continue;
        }
        finals.insert(rp.from_item_id.clone(), 0);
        if let Some(p) = per_map.get_mut(&rp.from_item_id) {
            p.final_count = 0;
            p.action = "replaced".into();
        }
        if !order.contains(&rp.to_item_id) {
            order.push(rp.to_item_id.clone());
        }
        *finals.entry(rp.to_item_id.clone()).or_insert(0) += rp.count;
    }

    // Additions (literal counts, never multiplied).
    for a in &sp.additions {
        if !ctx.exists(&a.item_id) {
            warnings.push(format!(
                "addition item {} is not present in the catalog",
                a.item_id
            ));
        }
        if !order.contains(&a.item_id) {
            order.push(a.item_id.clone());
        }
        *finals.entry(a.item_id.clone()).or_insert(0) += a.count;
    }

    // Refresh per_item final counts for base items affected by additions.
    for (id, p) in per_map.iter_mut() {
        if let Some(f) = finals.get(id) {
            if p.action == "unchanged" && *f != p.original_count {
                p.action = "added".into();
            }
            p.final_count = *f;
        }
    }

    let mut final_sorted: Vec<(String, u64)> = finals
        .into_iter()
        .filter(|(_, c)| *c > 0)
        .collect();
    final_sorted.sort_by(|a, b| {
        a.0.parse::<u64>()
            .ok()
            .cmp(&b.0.parse::<u64>().ok())
            .then_with(|| a.0.cmp(&b.0))
    });
    let per_item = order
        .iter()
        .filter_map(|id| per_map.get(id).cloned())
        .collect::<Vec<_>>();

    PreviewResponse {
        original: base
            .iter()
            .map(|(id, c)| RewardAmount {
                item_id: id.clone(),
                count: *c,
            })
            .collect(),
        effective_multiplier: primary_effective,
        per_item,
        additions: sp.additions.clone(),
        removals: sp.removals.clone(),
        replacements: sp.replacements.clone(),
        final_rewards: final_sorted
            .into_iter()
            .map(|(item_id, count)| RewardAmount { item_id, count })
            .collect(),
        policy_version: version,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> (Vec<String>, Vec<String>) {
        (
            vec![
                "5001".to_string(),
                "5002".to_string(),
                "6001".to_string(),
                "6002".to_string(),
                "1".to_string(),
                "770001".to_string(),
                "21100003".to_string(),
                "3001".to_string(),
            ],
            vec!["3001".to_string()],
        )
    }

    fn eval(
        policy: &RewardPolicy,
        source: &str,
        category: &str,
        base: &[(&str, u64)],
    ) -> PreviewResponse {
        let (_, cur) = items();
        let base_v: Vec<(String, u64)> = base
            .iter()
            .map(|(id, c)| (id.to_string(), *c))
            .collect();
        let is_currency = |id: &str| cur.iter().any(|c| c == id);
        let exists = |id: &str| !id.is_empty() && id != "999999";
        let ctx = EvalContext {
            is_currency: &is_currency,
            item_exists: Some(&exists),
        };
        evaluate_policy(policy, 7, source, category, &base_v, &ctx)
    }

    fn count(resp: &PreviewResponse, id: &str) -> Option<u64> {
        resp.final_rewards
            .iter()
            .find(|r| r.item_id == id)
            .map(|r| r.count)
    }

    #[test]
    fn identity_policy_leaves_rewards_unchanged() {
        let p = RewardPolicy::default();
        let r = eval(&p, "quest", "equipment", &[("5001", 2), ("1", 5), ("3001", 3)]);
        assert_eq!(count(&r, "5001"), Some(2));
        assert_eq!(count(&r, "1"), Some(5));
        assert_eq!(count(&r, "3001"), Some(3));
        assert_eq!(r.effective_multiplier, 1.0);
        assert!(r.warnings.is_empty());
        assert!(r.per_item.iter().any(|p| p.item_id == "1" && p.action == "protected"));
        assert!(p.is_identity());
    }

    #[test]
    fn precedence_override_does_not_stack_and_currency_class_is_separate() {
        let mut p = RewardPolicy::default();
        p.global.item_multiplier = 2.0;
        p.global.currency_multiplier = 5.0;
        p.categories.insert("equipment".into(), 1.5);
        p.sources.insert(
            "boss".into(),
            SourcePolicy {
                multiplier: Some(4.0),
                ..Default::default()
            },
        );

        // Category override replaces global for matching category, while
        // currency keeps using its own global unless category also matches.
        let r = eval(&p, "quest", "equipment", &[("5001", 2), ("3001", 3)]);
        assert_eq!(r.effective_multiplier, 1.5);
        assert_eq!(count(&r, "5001"), Some(3));
        assert_eq!(count(&r, "3001"), Some(5)); // 3 * 1.5 = 4.5 -> 5

        // No category override -> global item/currency multipliers.
        let r2 = eval(&p, "quest", "materials", &[("5001", 2), ("3001", 2)]);
        assert_eq!(r2.effective_multiplier, 2.0);
        assert_eq!(count(&r2, "5001"), Some(4));
        assert_eq!(count(&r2, "3001"), Some(10));

        // Source override replaces category and global, never compounds.
        let r3 = eval(&p, "boss", "equipment", &[("5001", 2), ("3001", 1)]);
        assert_eq!(r3.effective_multiplier, 4.0);
        assert_eq!(count(&r3, "5001"), Some(8));
        assert_eq!(count(&r3, "3001"), Some(4));
    }

    #[test]
    fn protected_items_are_never_multiplied_removed_or_replaced() {
        let mut p = RewardPolicy::default();
        p.global.item_multiplier = 10.0;
        p.sources.insert(
            "evil".into(),
            SourcePolicy {
                multiplier: Some(10.0),
                removals: vec!["1".into(), "770001".into()],
                replacements: vec![Replacement {
                    from_item_id: "21100003".into(),
                    to_item_id: "6001".into(),
                    count: 5,
                }],
                ..Default::default()
            },
        );
        // Explicitly try to unprotect defaults; normalize must restore union.
        p.protected_item_ids.clear();
        p.normalize();
        let r = eval(
            &p,
            "evil",
            "equipment",
            &[("1", 3), ("770001", 2), ("21100003", 4), ("5001", 1)],
        );
        assert_eq!(count(&r, "1"), Some(3));
        assert_eq!(count(&r, "770001"), Some(2));
        assert_eq!(count(&r, "21100003"), Some(4));
        assert_eq!(count(&r, "5001"), Some(10));
        assert_eq!(count(&r, "6001"), None);
        let warns = r.warnings.join("\n");
        assert!(warns.contains("removal of protected item 1 skipped"));
        assert!(warns.contains("removal of protected item 770001 skipped"));
        assert!(warns.contains("replacement of protected item 21100003 skipped"));
        for id in ["1", "770001", "21100003"] {
            let pi = r.per_item.iter().find(|x| x.item_id == id).unwrap();
            assert!(pi.protected);
            assert_eq!(pi.action, "protected");
        }
    }

    #[test]
    fn removals_then_replacements_then_additions_in_order() {
        let mut p = RewardPolicy::default();
        p.sources.insert(
            "boss".into(),
            SourcePolicy {
                multiplier: Some(2.0),
                additions: vec![RewardAmount {
                    item_id: "6001".into(),
                    count: 7,
                }],
                removals: vec!["5002".into()],
                replacements: vec![Replacement {
                    from_item_id: "6002".into(),
                    to_item_id: "6001".into(),
                    count: 9,
                }],
            },
        );
        let r = eval(
            &p,
            "boss",
            "equipment",
            &[("5001", 2), ("5002", 3), ("6002", 1)],
        );
        assert_eq!(count(&r, "5001"), Some(4));
        assert_eq!(count(&r, "5002"), None);
        assert_eq!(count(&r, "6002"), None);
        // authored 6002 -> 9, then literal addition 7 => 16
        assert_eq!(count(&r, "6001"), Some(16));
        let removed = r.per_item.iter().find(|x| x.item_id == "5002").unwrap();
        assert_eq!(removed.action, "removed");
        assert_eq!(removed.final_count, 0);
        let replaced = r.per_item.iter().find(|x| x.item_id == "6002").unwrap();
        assert_eq!(replaced.action, "replaced");
        assert_eq!(r.additions[0].item_id, "6001");
        assert_eq!(r.removals, vec!["5002"]);
        assert_eq!(r.replacements[0].count, 9);
    }

    #[test]
    fn rounding_uses_round_and_minimum_one_for_positive_originals() {
        let mut p = RewardPolicy::default();
        p.global.item_multiplier = 0.25;
        let r = eval(&p, "quest", "materials", &[("5001", 1), ("5002", 2), ("6002", 3)]);
        // 1*0.25 = 0.25 -> round 0 -> min 1
        assert_eq!(count(&r, "5001"), Some(1));
        // 2*0.25 = 0.5 -> round 1 (round half away from zero)
        assert_eq!(count(&r, "5002"), Some(1));
        // 3*0.25 = 0.75 -> round 1
        assert_eq!(count(&r, "6002"), Some(1));

        p.global.item_multiplier = 0.4;
        let r2 = eval(&p, "quest", "materials", &[("5001", 1), ("5002", 3)]);
        // 0.4 -> 0 -> min 1; 1.2 -> 1
        assert_eq!(count(&r2, "5001"), Some(1));
        assert_eq!(count(&r2, "5002"), Some(1));
    }

    #[test]
    fn normalize_clamps_multiplier_limit_and_restores_protected_union() {
        let mut p = RewardPolicy::default();
        p.limits.max_multiplier = 999_999.0;
        p.protected_item_ids = vec!["1".into()];
        p.normalize();
        assert_eq!(p.limits.max_multiplier, 10000.0);
        assert!(p.protected_item_ids.iter().any(|x| x == "770001"));
        assert!(p.protected_item_ids.iter().any(|x| x == "21100010"));
        // Duplicate-safe.
        let n = p.protected_item_ids.len();
        p.normalize();
        assert_eq!(p.protected_item_ids.len(), n);
    }

    #[test]
    fn validation_rules_match_contract_bounds() {
        let valid_cats = ["equipment", "currencies"];
        let exists = |id: &str| id != "999999";
        let mut p = RewardPolicy::default();
        assert!(validate_policy(&p, &valid_cats, exists).is_ok());

        p.global.item_multiplier = 0.0;
        assert!(validate_policy(&p, &valid_cats, exists).is_err());
        p.global.item_multiplier = 10001.0;
        assert!(validate_policy(&p, &valid_cats, exists).is_err());
        p.global.item_multiplier = 1.0;

        p.categories.insert("bogus".into(), 2.0);
        assert!(validate_policy(&p, &valid_cats, exists).is_err());
        p.categories.clear();

        p.sources.insert(
            "s".into(),
            SourcePolicy {
                additions: vec![RewardAmount {
                    item_id: "999999".into(),
                    count: 1,
                }],
                ..Default::default()
            },
        );
        assert!(validate_policy(&p, &valid_cats, exists).is_err());
        p.sources.clear();

        p.sources.insert(
            "s".into(),
            SourcePolicy {
                additions: vec![RewardAmount {
                    item_id: "5001".into(),
                    count: 0,
                }],
                ..Default::default()
            },
        );
        assert!(validate_policy(&p, &valid_cats, exists).is_err());
    }

    #[test]
    fn version_store_roundtrip_preserves_history_and_schema() {
        let mut store = PolicyStore::identity(1, 1234);
        let mut p = RewardPolicy::default();
        p.global.item_multiplier = 2.0;
        p.normalize();
        let v2 = PolicyVersion {
            version: 2,
            updated_at_ms: 2000,
            policy: p,
            updated_by: "owner".into(),
            reason: "scale".into(),
        };
        store.history.push(v2.clone());
        store.current = Some(v2);
        let text = serde_json::to_string(&store).unwrap();
        let back: PolicyStore = serde_json::from_str(&text).unwrap();
        assert_eq!(back.schema, 1);
        assert_eq!(back.current.unwrap().version, 2);
        assert_eq!(back.history.len(), 2);
        assert_eq!(back.history[0].version, 1);
        assert_eq!(back.history[1].policy.global.item_multiplier, 2.0);

        // Missing schema defaults to 1; absent current/history are empty.
        let minimal: PolicyStore = serde_json::from_str("{}").unwrap();
        assert_eq!(minimal.schema, 1);
        assert!(minimal.current.is_none());
        assert!(minimal.history.is_empty());

        // Numeric ids in JSON decode to strings, matching Blueprint API input.
        let policy: RewardPolicy = serde_json::from_str(
            r#"{"sources":{"boss":{"additions":[{"item_id":6001,"count":2}],"removals":[5002],"replacements":[{"from_item_id":6002,"to_item_id":6001,"count":1}]}}}"#,
        )
        .unwrap();
        let sp = policy.sources.get("boss").unwrap();
        assert_eq!(sp.additions[0].item_id, "6001");
        assert_eq!(sp.removals, vec!["5002"]);
        assert_eq!(sp.replacements[0].from_item_id, "6002");
    }

    #[test]
    fn source_reason_map_is_explicit() {
        assert_eq!(source_for_reason(10), Some(SOURCE_QUEST));
        assert_eq!(source_for_reason(9), Some(SOURCE_QUEST_COMPLETION));
        assert_eq!(source_for_reason(12), Some(SOURCE_COLLECTION));
        assert_eq!(source_for_reason(999), None);
    }
}
