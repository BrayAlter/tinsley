//! Server target type 2: atomic authored item-pair spend.
//!
//! `server_param1` is `itemId#count` pairs separated by `|`. The player must
//! own every component; the whole cost is deducted atomically or nothing is
//! deducted. Duplicate ids in one cost are aggregated.

use std::collections::BTreeMap;

pub fn parse_cost(param: &str) -> Vec<(u32, u32)> {
    let mut total: BTreeMap<u32, u32> = BTreeMap::new();
    for part in param.split('|') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (id_s, cnt_s) = match part.split_once('#') {
            Some((a, b)) => (a, b),
            None => (part, "1"),
        };
        let id = id_s.trim().parse::<u32>().unwrap_or(0);
        let cnt = cnt_s.trim().parse::<u32>().unwrap_or(0);
        if id == 0 || cnt == 0 {
            continue;
        }
        let e = total.entry(id).or_insert(0);
        *e = e.saturating_add(cnt);
    }
    total.into_iter().collect()
}

pub fn owns_all(items: &[(u32, u32)], cost: &[(u32, u32)]) -> bool {
    cost.iter()
        .all(|(id, cnt)| items.iter().filter(|(i, _)| i == id).map(|(_, c)| *c).sum::<u32>() >= *cnt)
}

/// Deduct the complete cost. On failure returns None with `items` untouched.
/// On success returns `(id, left)` for every changed bag stack.
pub fn spend(items: &mut Vec<(u32, u32)>, cost: &[(u32, u32)]) -> Option<Vec<(u32, u32)>> {
    if cost.is_empty() || !owns_all(items, cost) {
        return None;
    }
    let mut changed: Vec<(u32, u32)> = Vec::new();
    for &(id, cnt) in cost {
        let mut left = cnt;
        let mut i = 0usize;
        while i < items.len() && left > 0 {
            if items[i].0 == id {
                let take = items[i].1.min(left);
                items[i].1 -= take;
                left -= take;
                let remaining = items[i].1;
                if remaining == 0 {
                    items.remove(i);
                    changed.push((id, 0));
                    continue;
                } else {
                    changed.push((id, remaining));
                }
            }
            i += 1;
        }
        if left > 0 {
            // Defensive: owns_all guarantees this cannot happen.
            return None;
        }
    }
    Some(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_aggregates_authored_cost() {
        assert_eq!(parse_cost("21400001#1|21400002#1|21400003#1|21400004#1"), vec![
            (21400001, 1), (21400002, 1), (21400003, 1), (21400004, 1)
        ]);
        assert_eq!(parse_cost("21400012#1"), vec![(21400012, 1)]);
        assert_eq!(parse_cost("21400001#2|21400001#1|x|0#5"), vec![(21400001, 3)]);
        assert!(parse_cost("").is_empty());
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
        assert!(changed.contains(&(21400001, 3)) || changed.iter().any(|(i, _)| *i == 21400001));
        assert_eq!(items2.iter().filter(|(i, _)| *i == 21400001).map(|(_, c)| *c).sum::<u32>(), 3);
        assert_eq!(items2.iter().find(|(i, _)| *i == 21400002).unwrap().1, 4);
        assert_eq!(items2.iter().find(|(i, _)| *i == 999).unwrap().1, 1);
    }
}
