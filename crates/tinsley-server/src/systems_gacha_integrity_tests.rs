//! Focused ordinary-recruitment integrity regressions for `systems_gacha`.
//!
//! Uses synthetic local `RulePool` values plus the tracked authored/local
//! progression tables (`data/progression.json`). No capture, official service,
//! or tester checkpoint is used. These tests cover ordinary randomized draws;
//! the deterministic tutorial slice is covered by `systems_gacha::tests`.

use super::*;
use crate::proto::Field;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn ensure_tables() -> Option<&'static pg::Tables> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    if !dir.join("progression.json").exists() {
        return None;
    }
    if pg::tables().is_none() {
        assert!(pg::init(&dir), "progression tables failed to load");
    }
    crate::systems::init(&dir);
    pg::tables()
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "tinsley_gacha_integrity_{}_{}_{}",
        tag,
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn gacha_body(pool_id: u32, is_mult: bool, action_id: u64) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, pool_id as u64);
    if is_mult {
        put_varint_field(&mut b, 2, 1);
    }
    put_varint_field(&mut b, 3, action_id);
    b
}

struct TestEnv {
    dir: PathBuf,
    account: String,
    state: State,
    items: Vec<(u32, u32)>,
    roster: Vec<u32>,
    extra: Vec<(u32, Vec<u8>)>,
}

impl TestEnv {
    fn new(tag: &str, state: State, items: Vec<(u32, u32)>, roster: Vec<u32>) -> Self {
        let dir = temp_dir(tag);
        let account = format!("gi_{tag}");
        state.save(&dir, &account).unwrap();
        pg::save_bag(&dir, &account, &items).unwrap();
        pg::save_roster_file(&dir, &account, &roster).unwrap();
        TestEnv {
            dir,
            account,
            state,
            items,
            roster,
            extra: Vec::new(),
        }
    }

    fn send_pool(
        &mut self,
        pool: &RulePool,
        pool_id: u32,
        is_mult: bool,
        action_id: u64,
    ) -> Vec<u8> {
        let tb = pg::tables().expect("progression tables");
        let body = gacha_body(pool_id, is_mult, action_id);
        let task_state: Option<crate::tasks::TaskState> = None;
        let mut extra = Vec::new();
        let resp = {
            let mut ctx = Ctx {
                data_dir: &self.dir,
                account: &self.account,
                state: &mut self.state,
                items: &mut self.items,
                roster: &mut self.roster,
                role_gender: 0,
                role_id: 0,
                role_name: Vec::new(),
                role_named: false,
                task_state: &task_state,
                engine: None,
                extra: &mut extra,
            };
            do_gacha_pool(pool, tb, &body, &mut ctx)
        };
        self.extra = extra;
        resp
    }

    fn state_bytes(&self) -> Vec<u8> {
        std::fs::read(pg::state_file(&self.dir, &self.account)).unwrap()
    }

    fn progress_path(&self) -> PathBuf {
        self.dir
            .join(crate::progress::Progress::file_for(&self.account))
    }

    fn roster_path(&self) -> PathBuf {
        pg::roster_file(&self.dir, &self.account)
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Unlocks ordinary pool `1002` without running the tutorial transaction by
/// seeding a completed draw on pool `1001`; the request itself targets `1002`.
fn seeded_state() -> State {
    let mut st = State::default();
    st.gacha.insert(
        "1001".to_string(),
        GachaPoolState {
            total_draws: 1,
            daily_draws: 1,
            first_single_done: true,
            ..Default::default()
        },
    );
    st
}

fn pool_for(id: u32, currency: u32) -> RulePool {
    RulePool {
        id,
        activity: id,
        currencies: vec![currency],
        single_cost: 1,
        ten_cost: 10,
        ssr_pity: 80,
        sr_pity: 10,
        featured_pity: 0,
        start: 0,
        end: 0,
        daily_limit: 9999,
        max_draws: 0,
        self_select_draws: 0,
        self_select_items: Vec::new(),
        featured_item: 0,
        is_open: true,
        duplicate: DuplicateRules::default(),
        rewards: Vec::new(),
    }
}

fn rw(item: u32, weight: u32, tier: &str) -> Reward {
    Reward {
        item,
        weight,
        tier: tier.to_string(),
        featured: false,
    }
}

fn bag_item_pool() -> RulePool {
    let mut p = pool_for(1002, 21100001);
    p.rewards = vec![rw(770003, 1, "r")];
    p
}

fn char_pool() -> RulePool {
    let mut p = pool_for(1002, 21100001);
    // 11041003 -> use_type 6, param [1003]; a normal SR character unlock.
    p.rewards = vec![rw(11041003, 1, "sr")];
    p
}

fn reply_code(body: &[u8]) -> u64 {
    let f = parse_fields(body);
    field_varint(&f, 1).unwrap_or(0)
}

fn reply_cost(body: &[u8]) -> Option<(u32, u32)> {
    let f = parse_fields(body);
    for fl in &f {
        if let Field::Bytes(2, b) = fl {
            let cf = parse_fields(b);
            return Some((
                field_varint(&cf, 1).unwrap_or(0) as u32,
                field_varint(&cf, 2).unwrap_or(0) as u32,
            ));
        }
    }
    None
}

fn parse_bag_change(body: &[u8]) -> (u32, Vec<(u32, u32)>) {
    let f = parse_fields(body);
    let reason = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut items = Vec::new();
    for fl in &f {
        if let Field::Bytes(2, b) = fl {
            let ef = parse_fields(b);
            items.push((
                field_varint(&ef, 1).unwrap_or(0) as u32,
                field_varint(&ef, 2).unwrap_or(0) as u32,
            ));
        }
    }
    (reason, items)
}

fn parse_award_items(body: &[u8]) -> Vec<(u32, u32, bool)> {
    let f = parse_fields(body);
    let mut items = Vec::new();
    for fl in &f {
        if let Field::Bytes(1, b) = fl {
            let ef = parse_fields(b);
            items.push((
                field_varint(&ef, 1).unwrap_or(0) as u32,
                field_varint(&ef, 2).unwrap_or(0) as u32,
                field_varint(&ef, 3).unwrap_or(0) != 0,
            ));
        }
    }
    items
}

#[derive(Debug, PartialEq)]
struct PreciousView {
    item_id: u32,
    is_new: bool,
    repeat: Vec<(u32, u32)>,
    extra: Vec<(u32, u32)>,
}

fn parse_precious(body: &[u8]) -> (u32, Vec<PreciousView>) {
    let f = parse_fields(body);
    let source = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut entries = Vec::new();
    for fl in &f {
        if let Field::Bytes(2, b) = fl {
            let ef = parse_fields(b);
            let mut entry = PreciousView {
                item_id: field_varint(&ef, 1).unwrap_or(0) as u32,
                is_new: field_varint(&ef, 2).unwrap_or(0) != 0,
                repeat: Vec::new(),
                extra: Vec::new(),
            };
            for e in &ef {
                match e {
                    Field::Bytes(3, rb) => {
                        let rf = parse_fields(rb);
                        entry.repeat.push((
                            field_varint(&rf, 1).unwrap_or(0) as u32,
                            field_varint(&rf, 2).unwrap_or(0) as u32,
                        ));
                    }
                    Field::Bytes(4, eb) => {
                        let cf = parse_fields(eb);
                        entry.extra.push((
                            field_varint(&cf, 1).unwrap_or(0) as u32,
                            field_varint(&cf, 2).unwrap_or(0) as u32,
                        ));
                    }
                    _ => {}
                }
            }
            entries.push(entry);
        }
    }
    (source, entries)
}

fn assert_failed_unchanged(
    env: &TestEnv,
    state_before: &[u8],
    progress_before: &[u8],
    roster_before: &[u8],
    items_before: &[(u32, u32)],
    roster_ids_before: &[u32],
) {
    assert_eq!(env.items, items_before, "bag must not change");
    assert_eq!(env.roster, roster_ids_before, "roster must not change");
    assert!(env.extra.is_empty(), "failed pull must emit no frames");
    assert_eq!(env.state_bytes(), state_before, "state file must not change");
    assert_eq!(
        std::fs::read(env.progress_path()).unwrap(),
        progress_before,
        "bag file must not change"
    );
    assert_eq!(
        std::fs::read(env.roster_path()).unwrap(),
        roster_before,
        "roster file must not change"
    );
}

#[test]
fn ordinary_single_pull_success_persists_and_reconnect_continues() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    let pool = bag_item_pool();
    let mut env = TestEnv::new(
        "ordinary_ok",
        seeded_state(),
        vec![(21100001, 2)],
        vec![1002],
    );

    let resp = env.send_pool(&pool, 1002, false, 42);
    assert_eq!(reply_code(&resp), 0);
    assert_eq!(reply_cost(&resp), Some((21100001, 1)));
    assert_eq!(pg::bag_count(&env.items, 21100001), 1);
    assert_eq!(pg::bag_count(&env.items, 770003), 1);

    let ps = env.state.gacha.get("1002").expect("pool 1002 state");
    assert_eq!(ps.total_draws, 1);
    assert_eq!(ps.daily_draws, 1);
    assert_eq!(ps.daily_key, gp::day_key());
    assert!(ps.first_single_done);
    assert!(!ps.first_mult_done);

    let bag46 = env
        .extra
        .iter()
        .filter(|(c, _)| *c == proto::CMD_SC_ITEM_BAG_CHANGE_NTF)
        .map(|(_, b)| parse_bag_change(b))
        .find(|(reason, _)| *reason == 46)
        .expect("cost bag change reason 46");
    assert_eq!(bag46.1, vec![(21100001, 1)]);
    let award = env
        .extra
        .iter()
        .find(|(c, _)| *c == proto::CMD_SC_AWARD_SHOW_NTF)
        .map(|(_, b)| parse_award_items(b))
        .expect("10217 award frame");
    assert!(award
        .iter()
        .any(|&(id, cnt, is_new)| id == 770003 && cnt == 1 && is_new));

    // Reload from disk as a reconnecting session would.
    let reloaded_state = State::load(&env.dir, &env.account).expect("state reload");
    let rps = reloaded_state.gacha.get("1002").expect("reloaded pool 1002");
    assert_eq!((rps.total_draws, rps.daily_draws), (1, 1));
    assert_eq!(rps.daily_key, gp::day_key());
    assert!(rps.first_single_done);
    let reloaded_progress =
        crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag reload");
    assert_eq!(pg::bag_count(&reloaded_progress.items, 21100001), 1);
    assert_eq!(pg::bag_count(&reloaded_progress.items, 770003), 1);
    let reloaded_roster: Vec<u32> = serde_json::from_str(
        &std::fs::read_to_string(env.roster_path()).expect("roster file"),
    )
    .expect("roster json");
    assert_eq!(reloaded_roster, vec![1002]);

    // Reconnect view continues from the persisted state with no replay.
    env.state = reloaded_state;
    env.items = reloaded_progress.items;
    env.roster = reloaded_roster;
    env.extra.clear();
    let second = env.send_pool(&pool, 1002, false, 42);
    assert_eq!(reply_code(&second), 0);
    assert_eq!(pg::bag_count(&env.items, 21100001), 0);
    assert_eq!(pg::bag_count(&env.items, 770003), 2);
    let ps = env.state.gacha.get("1002").unwrap();
    assert_eq!(ps.total_draws, 2);
    assert_eq!(ps.daily_draws, 2);
    assert_eq!(
        env.state.gacha.get("1001").unwrap().total_draws,
        1,
        "unrelated pool state preserved"
    );
}

#[test]
fn ordinary_new_character_grant_uses_item_table() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    let pool = char_pool();
    let mut env = TestEnv::new(
        "ordinary_char",
        seeded_state(),
        vec![(21100001, 1)],
        vec![1002],
    );
    let resp = env.send_pool(&pool, 1002, false, 7);
    assert_eq!(reply_code(&resp), 0);
    assert_eq!(reply_cost(&resp), Some((21100001, 1)));
    assert_eq!(pg::bag_count(&env.items, 21100001), 0);
    assert!(env.roster.contains(&1003));
    assert!(env.state.char_get(proto::owned_inst_id(1003)).is_some());
    assert!(env
        .extra
        .iter()
        .any(|(c, _)| *c == proto::CMD_SC_CHARACTER_NEWCOMER));
    let (source, entries) = env
        .extra
        .iter()
        .find(|(c, _)| *c == proto::CMD_SC_PRECIOUS_AWARD)
        .map(|(_, b)| parse_precious(b))
        .expect("10206 frame");
    assert_eq!(source, 18);
    assert_eq!(
        entries,
        vec![PreciousView {
            item_id: 11041003,
            is_new: true,
            repeat: Vec::new(),
            extra: Vec::new(),
        }]
    );
}

#[test]
fn local_default_rules_remain_accepted_by_ordinary_preflight() {
    let Some(tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    let Some(r) = rules() else {
        eprintln!("skip: data/gacha_rules.json missing");
        return;
    };
    assert!(!r.pools.is_empty());
    for p in &r.pools {
        assert!(!p.rewards.is_empty(), "pool {} has no rewards", p.id);
        let Some(&cur) = p.currencies.first() else {
            panic!("pool {} has no currency", p.id);
        };
        assert!(
            tb.item(cur).is_some() && tb.item_use_type(cur) == 0,
            "pool {} currency {cur} must remain a plain bag item",
            p.id
        );
        assert!(
            p.single_cost > 0 && p.ten_cost > 0,
            "pool {} cost must remain nonzero",
            p.id
        );
        for (label, id, cnt) in [
            ("character extra", p.duplicate.character.item, p.duplicate.character.count),
            ("motive extra", p.duplicate.motive.item, p.duplicate.motive.count),
        ] {
            if id != 0 || cnt != 0 {
                assert!(
                    item_grants_something(tb, id, cnt),
                    "pool {} {label} ({id} x{cnt}) must remain grantable",
                    p.id
                );
            }
        }
        for rew in &p.rewards {
            assert!(
                item_grants_something(tb, rew.item, 1),
                "pool {} reward {} must remain grantable",
                p.id,
                rew.item
            );
            if tb.item_use_type(rew.item) == 6 {
                let cid = tb.item_param(rew.item).first().copied().unwrap_or(0);
                let base = p.duplicate.character.constellation_base;
                if base != 0 {
                    let conv = base.saturating_add(cid.saturating_sub(1000));
                    assert!(
                        conv != 0
                            && tb.item(conv).is_some()
                            && item_grants_something(tb, conv, 1),
                        "pool {} duplicate conversion {conv} for {cid} must remain grantable",
                        p.id
                    );
                }
            }
        }
    }
}

#[test]
fn ordinary_draw_fails_closed_when_reward_list_is_empty_or_zero_weight() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    let variants: Vec<(&str, Vec<Reward>)> = vec![
        ("empty", Vec::new()),
        ("zero", vec![rw(770003, 0, "r")]),
    ];
    for (idx, (name, rewards)) in variants.into_iter().enumerate() {
        let mut pool = pool_for(1002, 21100001);
        pool.rewards = rewards;
        let items = vec![(21100001, 1)];
        let roster = vec![1002];
        let mut env = TestEnv::new(
            &format!("ordinary_empty{idx}"),
            seeded_state(),
            items.clone(),
            roster.clone(),
        );
        let state_before = env.state_bytes();
        let progress_before = std::fs::read(env.progress_path()).unwrap();
        let roster_before = std::fs::read(env.roster_path()).unwrap();
        let resp = env.send_pool(&pool, 1002, false, 0);
        assert_ne!(reply_code(&resp), 0, "variant {name} must fail closed");
        assert_eq!(reply_code(&resp), 4, "variant {name} error code");
        assert_failed_unchanged(
            &env,
            &state_before,
            &progress_before,
            &roster_before,
            &items,
            &roster,
        );
        assert!(
            !env.state.gacha.contains_key("1002"),
            "variant {name} must not record a draw"
        );
    }
}

#[test]
fn ordinary_ten_pull_fails_closed_when_any_draw_cannot_resolve_a_reward() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    // First R draw resolves; sr_pity=2 forces the second draw into a tier with
    // no configured rewards. The old path spent 10 and granted only 1.
    let mut pool = pool_for(1002, 21100001);
    pool.sr_pity = 2;
    pool.rewards = vec![rw(770003, 1, "r")];
    let items = vec![(21100001, 10)];
    let roster = vec![1002];
    let mut env = TestEnv::new(
        "ordinary_ten_partial",
        seeded_state(),
        items.clone(),
        roster.clone(),
    );
    let state_before = env.state_bytes();
    let progress_before = std::fs::read(env.progress_path()).unwrap();
    let roster_before = std::fs::read(env.roster_path()).unwrap();
    let resp = env.send_pool(&pool, 1002, true, 0);
    assert_eq!(reply_code(&resp), 4);
    assert_failed_unchanged(
        &env,
        &state_before,
        &progress_before,
        &roster_before,
        &items,
        &roster,
    );
    assert!(!env.state.gacha.contains_key("1002"));
}

#[test]
fn ordinary_duplicate_without_conversion_or_extra_fails_closed() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    // Pre-owned character reward + empty duplicate rule (no conversion item,
    // no extra): the old path debited 1 and granted nothing.
    let pool = char_pool();
    let items = vec![(21100001, 1)];
    let roster = vec![1002, 1003];
    let mut env = TestEnv::new(
        "ordinary_dup_empty",
        seeded_state(),
        items.clone(),
        roster.clone(),
    );
    let state_before = env.state_bytes();
    let progress_before = std::fs::read(env.progress_path()).unwrap();
    let roster_before = std::fs::read(env.roster_path()).unwrap();
    let resp = env.send_pool(&pool, 1002, false, 0);
    assert_eq!(reply_code(&resp), 4);
    assert_failed_unchanged(
        &env,
        &state_before,
        &progress_before,
        &roster_before,
        &items,
        &roster,
    );
    assert_eq!(env.state.wallet(7), 0);
    assert!(!env.state.gacha.contains_key("1002"));
}

#[test]
fn ordinary_duplicate_success_grants_conversion_and_extra() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    // Local-default duplicate rule: 1003 -> constellation base 11801000 + 3 =
    // 11801003 and character extra 21100003 x3 (money type 7).
    let mut pool = char_pool();
    pool.duplicate.character = DuplicateRule {
        item: 21100003,
        count: 3,
        constellation_base: 11801000,
    };
    let mut env = TestEnv::new(
        "ordinary_dup_ok",
        seeded_state(),
        vec![(21100001, 1)],
        vec![1002, 1003],
    );
    let resp = env.send_pool(&pool, 1002, false, 0);
    assert_eq!(reply_code(&resp), 0);
    assert_eq!(reply_cost(&resp), Some((21100001, 1)));
    assert_eq!(pg::bag_count(&env.items, 21100001), 0);
    assert_eq!(pg::bag_count(&env.items, 11801003), 1);
    assert_eq!(env.state.wallet(7), 3);
    assert_eq!(env.roster, vec![1002, 1003], "duplicate must not re-add roster");
    assert!(!env
        .extra
        .iter()
        .any(|(c, _)| *c == proto::CMD_SC_CHARACTER_NEWCOMER));
    let (source, entries) = env
        .extra
        .iter()
        .find(|(c, _)| *c == proto::CMD_SC_PRECIOUS_AWARD)
        .map(|(_, b)| parse_precious(b))
        .expect("10206 frame");
    assert_eq!(source, 18);
    assert_eq!(
        entries,
        vec![PreciousView {
            item_id: 11041003,
            is_new: false,
            repeat: vec![(11801003, 1)],
            extra: vec![(21100003, 3)],
        }]
    );
    let ps = env.state.gacha.get("1002").expect("pool 1002 state");
    assert_eq!(ps.total_draws, 1);
    assert!(ps.first_single_done);
}

#[test]
fn ordinary_invalid_price_inputs_and_insufficient_currency_fail_closed() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };

    // (label, pool, bag, expected error)
    let mut no_currency = pool_for(1002, 21100001);
    no_currency.currencies.clear();
    let mut non_bag_currency = pool_for(1002, 11041004);
    non_bag_currency.rewards = vec![rw(770003, 1, "r")];
    let mut unknown_currency = pool_for(1002, 99999999);
    unknown_currency.rewards = vec![rw(770003, 1, "r")];
    let mut zero_cost = pool_for(1002, 21100001);
    zero_cost.single_cost = 0;
    zero_cost.rewards = vec![rw(770003, 1, "r")];
    let mut no_currency_reward = no_currency;
    no_currency_reward.rewards = vec![rw(770003, 1, "r")];

    let cases: Vec<(&str, RulePool, Vec<(u32, u32)>, u64)> = vec![
        ("no_currency", no_currency_reward, vec![(21100001, 1)], 4),
        ("non_bag_currency", non_bag_currency, vec![(11041004, 1)], 4),
        ("unknown_currency", unknown_currency, vec![(99999999, 1)], 4),
        ("zero_cost", zero_cost, vec![(21100001, 1)], 4),
        ("insufficient_empty", bag_item_pool(), Vec::new(), 7),
        (
            "insufficient_wrong_currency",
            bag_item_pool(),
            vec![(21100002, 1)],
            7,
        ),
    ];

    for (idx, (name, pool, items, expected)) in cases.into_iter().enumerate() {
        let roster = vec![1002];
        let mut env = TestEnv::new(
            &format!("ordinary_invalid{idx}"),
            seeded_state(),
            items.clone(),
            roster.clone(),
        );
        let state_before = env.state_bytes();
        let progress_before = std::fs::read(env.progress_path()).unwrap();
        let roster_before = std::fs::read(env.roster_path()).unwrap();
        let resp = env.send_pool(&pool, 1002, false, 0);
        assert_eq!(reply_code(&resp), expected, "case {name}");
        assert_failed_unchanged(
            &env,
            &state_before,
            &progress_before,
            &roster_before,
            &items,
            &roster,
        );
    }
}

#[test]
fn pool_1001_preowned_fallback_failure_does_not_mark_tutorial_first_single() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    // Pool 1001 is tutorial-ineligible when 1004 is already owned (the
    // retained provisional behavior), so this request reaches the ordinary
    // path. An unresolvable draw must not record first_single_done/total_draws
    // (which is the state legacy tutorial reconciliation keys off).
    let mut pool = pool_for(1001, 21100001);
    pool.rewards = Vec::new();
    let items = vec![(21100001, 1)];
    let roster = vec![1002, 1004];
    let mut env = TestEnv::new(
        "pool1001_fallback_fail",
        State::default(),
        items.clone(),
        roster.clone(),
    );
    let state_before = env.state_bytes();
    let progress_before = std::fs::read(env.progress_path()).unwrap();
    let roster_before = std::fs::read(env.roster_path()).unwrap();
    let resp = env.send_pool(&pool, 1001, false, 0);
    assert_eq!(reply_code(&resp), 4);
    assert_failed_unchanged(
        &env,
        &state_before,
        &progress_before,
        &roster_before,
        &items,
        &roster,
    );
    assert!(
        env.state.gacha.is_empty(),
        "failed ordinary fallback must not create pool-1001 draw state"
    );
    assert_eq!(env.state.wallet(7), 0);
}

#[test]
fn ordinary_commit_failure_rolls_back_files_state_bag_roster_and_frames() {
    let Some(_tb) = ensure_tables() else {
        eprintln!("skip: data/progression.json missing");
        return;
    };
    let pool = bag_item_pool();
    let items = vec![(21100001, 1)];
    let roster = vec![1002];
    let mut env = TestEnv::new(
        "ordinary_commitfail",
        seeded_state(),
        items.clone(),
        roster.clone(),
    );
    let state_before = env.state_bytes();
    let progress_before = std::fs::read(env.progress_path()).unwrap();
    // Force roster save failure: replace the roster file with a directory.
    std::fs::remove_file(env.roster_path()).unwrap();
    std::fs::create_dir(env.roster_path()).unwrap();

    let resp = env.send_pool(&pool, 1002, false, 0);
    assert_eq!(reply_code(&resp), 8, "commit failure returns nonzero");
    assert_eq!(env.items, items);
    assert_eq!(env.roster, roster);
    assert!(env.extra.is_empty(), "failed commit must emit no frames");
    assert_eq!(env.state_bytes(), state_before, "state restored");
    assert_eq!(
        std::fs::read(env.progress_path()).unwrap(),
        progress_before,
        "bag restored"
    );
    assert_eq!(pg::bag_count(&env.items, 21100001), 1);
    assert!(!env.state.gacha.contains_key("1002"));
    assert_eq!(env.state.wallet(7), 0);
}
