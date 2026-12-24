//! Server target type 2: atomic authored item-pair spend.
//!
//! `server_param1` is `itemId#count` pairs separated by `|`. The player must
//! own every component; the whole cost is deducted atomically or nothing is
//! deducted. Duplicate ids in one cost are aggregated.
//!
//! Parsing is strict: every nonempty component must be a well-formed
//! `itemId#count` pair with both values positive. Malformed components are
//! reported by [`parse_cost_report`] and make [`parse_cost_checked`] return
//! `None` instead of silently dropping part of the authored cost.

use std::collections::BTreeMap;

/// Result of parsing an authored `itemId#count|...` cost parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostReport {
    /// Aggregated, sorted cost. Only populated when the parameter is valid.
    pub cost: Vec<(u32, u32)>,
    /// Nonempty components that were not well-formed (`id#count`, positive).
    pub malformed: Vec<String>,
    /// Number of components that were syntactically numeric but had a zero id
    /// or zero count. These are malformed and also counted in `malformed`.
    pub zero_components: usize,
}

impl CostReport {
    pub fn is_valid(&self) -> bool {
        self.malformed.is_empty()
    }

    /// True for a valid cost with no components (empty parameter).
    pub fn is_zero(&self) -> bool {
        self.is_valid() && self.cost.is_empty()
    }
}

/// Parse and report every malformed or zero-valued component. Empty
/// `p|x|` segments (from separators/whitespace) are ignored; any nonempty
/// segment must parse strictly.
pub fn parse_cost_report(param: &str) -> CostReport {
    let mut total: BTreeMap<u32, u32> = BTreeMap::new();
    let mut malformed: Vec<String> = Vec::new();
    let mut zero_components = 0usize;
    for raw in param.split('|') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        let Some((id_s, cnt_s)) = part.split_once('#') else {
            malformed.push(part.to_string());
            continue;
        };
        // Reject extra separators such as `1#2#3` and missing halves.
        if cnt_s.contains('#') {
            malformed.push(part.to_string());
            continue;
        }
        let id_s = id_s.trim();
        let cnt_s = cnt_s.trim();
        if id_s.is_empty() || cnt_s.is_empty() {
            malformed.push(part.to_string());
            continue;
        }
        let (Ok(id), Ok(cnt)) = (id_s.parse::<u32>(), cnt_s.parse::<u32>()) else {
            malformed.push(part.to_string());
            continue;
        };
        if id == 0 || cnt == 0 {
            zero_components += 1;
            malformed.push(part.to_string());
            continue;
        }
        match total.entry(id) {
            std::collections::btree_map::Entry::Vacant(v) => {
                v.insert(cnt);
            }
            std::collections::btree_map::Entry::Occupied(mut o) => {
                match o.get().checked_add(cnt) {
                    Some(sum) => {
                        *o.get_mut() = sum;
                    }
                    None => {
                        malformed.push(part.to_string());
                    }
                }
            }
        }
    }
    if !malformed.is_empty() {
        total.clear();
    }
    CostReport {
        cost: total.into_iter().collect(),
        malformed,
        zero_components,
    }
}

/// Strict parser: returns `Some` only when every nonempty component is a
/// valid positive `itemId#count` pair. Duplicate ids are aggregated.
pub fn parse_cost_checked(param: &str) -> Option<Vec<(u32, u32)>> {
    let report = parse_cost_report(param);
    if report.is_valid() {
        Some(report.cost)
    } else {
        None
    }
}

/// Backward-compatible wrapper used by gateway/tests. Malformed costs parse
/// to an empty vec, so `spend` fails and `owns_all` reports false.
pub fn parse_cost(param: &str) -> Vec<(u32, u32)> {
    parse_cost_checked(param).unwrap_or_default()
}

/// Normalize a cost slice defensively (aggregate duplicates, reject zero or
/// overflowing entries) so callers cannot bypass the parser invariants.
fn aggregate_cost(cost: &[(u32, u32)]) -> Option<Vec<(u32, u32)>> {
    if cost.is_empty() {
        return None;
    }
    let mut total: BTreeMap<u32, u32> = BTreeMap::new();
    for &(id, cnt) in cost {
        if id == 0 || cnt == 0 {
            return None;
        }
        match total.entry(id) {
            std::collections::btree_map::Entry::Vacant(v) => {
                v.insert(cnt);
            }
            std::collections::btree_map::Entry::Occupied(mut o) => {
                *o.get_mut() = o.get().checked_add(cnt)?;
            }
        }
    }
    Some(total.into_iter().collect())
}

pub fn owns_all(items: &[(u32, u32)], cost: &[(u32, u32)]) -> bool {
    let Some(agg) = aggregate_cost(cost) else {
        return false;
    };
    agg.iter().all(|(id, cnt)| {
        let owned: u64 = items
            .iter()
            .filter(|(i, _)| i == id)
            .map(|(_, c)| u64::from(*c))
            .sum();
        owned >= u64::from(*cnt)
    })
}

/// Deduct the complete cost. On failure returns None with `items` untouched.
/// On success returns `(id, left)` for every changed bag stack.
pub fn spend(items: &mut Vec<(u32, u32)>, cost: &[(u32, u32)]) -> Option<Vec<(u32, u32)>> {
    let Some(agg) = aggregate_cost(cost) else {
        return None;
    };
    if !owns_all(items, &agg) {
        return None;
    }
    // Work on a clone so even an unexpected shortfall cannot leave a partial
    // deduction behind.
    let mut working = items.clone();
    let mut changed: Vec<(u32, u32)> = Vec::new();
    for (id, cnt) in agg {
        let mut left = cnt;
        let mut i = 0usize;
        while i < working.len() && left > 0 {
            if working[i].0 == id {
                let take = working[i].1.min(left);
                working[i].1 -= take;
                left -= take;
                if working[i].1 == 0 {
                    working.remove(i);
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        if left > 0 {
            return None;
        }
        let remaining: u32 = working
            .iter()
            .filter(|(i, _)| *i == id)
            .map(|(_, c)| *c)
            .sum();
        changed.push((id, remaining));
    }
    *items = working;
    Some(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_aggregates_authored_cost() {
        assert_eq!(
            parse_cost("21400001#1|21400002#1|21400003#1|21400004#1"),
            vec![
                (21400001, 1),
                (21400002, 1),
                (21400003, 1),
                (21400004, 1)
            ]
        );
        assert_eq!(parse_cost("21400012#1"), vec![(21400012, 1)]);
        // Duplicate ids are aggregated before spending.
        assert_eq!(parse_cost("21400001#2|21400001#1"), vec![(21400001, 3)]);
        assert_eq!(
            parse_cost(" 21400001#2 | | 21400002#1 "),
            vec![(21400001, 2), (21400002, 1)]
        );
        assert!(parse_cost("").is_empty());
        assert!(parse_cost("   ").is_empty());
    }

    #[test]
    fn strict_parser_rejects_malformed_and_zero_components() {
        let cases = [
            "x",
            "21400001#1|x",
            "21400001#2|21400001#1|x|0#5",
            "0#5",
            "21400001#0",
            "21400001#",
            "#5",
            "21400001",
            "21400001#2#3",
            "21400001#-1",
            "abc#1",
            "21400001#1|1#4294967295|1#1",
        ];
        for c in cases {
            assert!(
                parse_cost_checked(c).is_none(),
                "strict parser accepted {c:?}"
            );
            assert!(
                parse_cost(c).is_empty(),
                "legacy wrapper must fail closed for {c:?}"
            );
            assert!(!parse_cost_report(c).is_valid());
        }
        let report = parse_cost_report("21400001#2|21400001#1|x|0#5");
        assert_eq!(report.zero_components, 1);
        assert!(report.cost.is_empty());
        assert_eq!(report.malformed.len(), 2);
        let zero = parse_cost_report("21400001#0");
        assert_eq!(zero.zero_components, 1);
        let empty = parse_cost_report("");
        assert!(empty.is_valid());
        assert!(empty.is_zero());
    }

    #[test]
    fn owns_all_is_false_for_empty_or_malformed_costs() {
        let items = vec![(21400001, 5)];
        assert!(!owns_all(&items, &[]));
        assert!(!owns_all(&items, &parse_cost("x")));
        assert!(!owns_all(&items, &[(0, 1)]));
        assert!(!owns_all(&items, &[(21400001, 0)]));
        assert!(owns_all(&items, &[(21400001, 5)]));
    }

    #[test]
    fn spend_aggregates_duplicate_ids_atomically() {
        // Two duplicate components exceed the owned stack: reject, untouched.
        let cost = parse_cost("21400001#2|21400001#2");
        assert_eq!(cost, vec![(21400001, 4)]);
        let mut items = vec![(21400001, 3), (999, 1)];
        let before = items.clone();
        assert!(spend(&mut items, &cost).is_none());
        assert_eq!(items, before);

        // Duplicate input slice passed directly must also aggregate.
        let raw = [(21400001, 2), (21400001, 1)];
        let mut items2 = vec![(21400001, 4), (999, 1)];
        let changed = spend(&mut items2, &raw).expect("3 of 4 available");
        assert_eq!(changed, vec![(21400001, 1)]);
        assert_eq!(items2, vec![(21400001, 1), (999, 1)]);

        // Malformed/empty cost never spends.
        let mut items3 = vec![(21400001, 1)];
        assert!(spend(&mut items3, &parse_cost("21400001#1|x")).is_none());
        assert_eq!(items3, vec![(21400001, 1)]);
    }

    #[test]
    fn spend_is_atomic_with_partial_stack_and_duplicate_ids() {
        let cost = parse_cost("21400001#3|21400002#1");
        let mut items = vec![(21400001, 2), (21400002, 5)];
        assert!(!owns_all(&items, &cost));
        let before = items.clone();
        assert!(spend(&mut items, &cost).is_none());
        assert_eq!(items, before, "failed spend must not deduct anything");
        // Prove no partial mutation occurred: still owns the 5 of 21400002.
        assert_eq!(items.iter().find(|(i, _)| *i == 21400002).unwrap().1, 5);

        let mut items2 = vec![(21400001, 2), (21400001, 4), (21400002, 5), (999, 1)];
        let changed = spend(&mut items2, &cost).expect("full cost available across stacks");
        assert_eq!(
            changed.iter().find(|(i, _)| *i == 21400001).copied(),
            Some((21400001, 3))
        );
        assert_eq!(
            items2
                .iter()
                .filter(|(i, _)| *i == 21400001)
                .map(|(_, c)| *c)
                .sum::<u32>(),
            3
        );
        assert_eq!(items2.iter().find(|(i, _)| *i == 21400002).unwrap().1, 4);
        assert_eq!(items2.iter().find(|(i, _)| *i == 999).unwrap().1, 1);
    }
}
