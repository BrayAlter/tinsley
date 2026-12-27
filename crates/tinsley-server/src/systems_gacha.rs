//! Gacha engine. Banner identities, item pools and live costs come from the
//! client tables and the official recording; draw weights and duplicate
//! conversion come from data/gacha_rules.json and are explicitly local
//! defaults because the client tables do not ship official probabilities.

use crate::progression::{self as pg, GachaPoolState, State};
use crate::progression_net::{self as pn, Ctx};
use crate::proto::{self, field_varint, parse_fields, put_bytes_field_always, put_varint, put_varint_field, Field};
use crate::systems::{self as gp, drop_items};
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Deserialize)]
struct Reward {
    item: u32,
    weight: u32,
    tier: String,
    #[serde(default)]
    featured: bool,
}

#[derive(Clone, Deserialize, Default)]
struct DuplicateRule {
    #[serde(default)]
    item: u32,
    #[serde(default)]
    count: u32,
    #[serde(default)]
    constellation_base: u32,
}

#[derive(Clone, Deserialize, Default)]
struct DuplicateRules {
    #[serde(default)]
    character: DuplicateRule,
    #[serde(default)]
    motive: DuplicateRule,
}

#[derive(Clone, Deserialize)]
struct RulePool {
    id: u32,
    activity: u32,
    currencies: Vec<u32>,
    single_cost: u32,
    ten_cost: u32,
    ssr_pity: u32,
    sr_pity: u32,
    featured_pity: u32,
    #[serde(default)]
    start: u64,
    #[serde(default)]
    end: u64,
    daily_limit: u32,
    #[serde(default)]
    max_draws: u32,
    #[serde(default)]
    self_select_draws: u32,
    #[serde(default)]
    self_select_items: Vec<u32>,
    #[serde(rename = "featured_item", default)]
    featured_item: u32,
    #[serde(default, rename = "open")]
    is_open: bool,
    #[serde(default)]
    duplicate: DuplicateRules,
    rewards: Vec<Reward>,
}

#[derive(Deserialize)]
struct RulesDoc {
    pools: Vec<RulePool>,
}

struct Rules {
    pools: Vec<RulePool>,
}

static RULES: OnceLock<Option<Rules>> = OnceLock::new();

fn rules() -> Option<&'static Rules> {
    RULES
        .get_or_init(|| {
            let path = gp::data_path("gacha_rules.json");
            let s = std::fs::read_to_string(path).ok()?;
            let d: RulesDoc = serde_json::from_str(&s).ok()?;
            Some(Rules { pools: d.pools })
        })
        .as_ref()
}

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
        x ^= x >> 30;
        x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x ^= x >> 27;
        x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^= x >> 31;
        Rng(x.max(1))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u32) -> u32 {
        if n == 0 { 0 } else { (self.next() % u64::from(n)) as u32 }
    }
}

pub fn handle(cmd: u32, body: &[u8], ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    match cmd {
        10722 => Some((10723, pool_info(body, ctx))),
        10720 => Some((10721, do_gacha(body, ctx))),
        10724 => Some((10725, rebate_claim(body, ctx))),
        10726 => Some((10727, self_select_claim(body, ctx))),
        _ => None,
    }
}

fn pool_state(ctx: &Ctx, p: &RulePool) -> GachaPoolState {
    let today = gp::day_key();
    let mut s = ctx.state.gacha.get(&p.id.to_string()).cloned().unwrap_or_default();
    if s.ssr_left == 0 {
        s.ssr_left = p.ssr_pity;
    }
    if s.ssrup_left == 0 {
        s.ssrup_left = p.featured_pity;
    }
    if s.sr_left == 0 {
        s.sr_left = p.sr_pity.max(1);
    }
    if s.daily_key != today {
        s.daily_key = today;
        s.daily_draws = 0;
    }
    s
}

fn is_open(p: &RulePool) -> bool {
    if !p.is_open {
        return false;
    }
    let now = pg::now_secs();
    (p.start == 0 || now >= p.start) && (p.end == 0 || now <= p.end)
}

fn any_draw_done(ctx: &Ctx) -> bool {
    ctx.state.gacha.values().any(|s| s.total_draws > 0)
}

fn pool_unlocked(p: &RulePool, ctx: &Ctx) -> bool {
    is_open(p) && (any_draw_done(ctx) || p.id == 1001)
}

fn encode_pool_info(p: &RulePool, ctx: &Ctx) -> Vec<u8> {
    let s = pool_state(ctx, p);
    let open = pool_unlocked(p, ctx);
    let mut b = Vec::new();
    if !open {
        put_varint_field(&mut b, 1, 1);
    }
    put_varint_field(&mut b, 2, p.id as u64);
    put_varint_field(&mut b, 3, p.activity as u64);
    if !p.currencies.is_empty() {
        let mut packed = Vec::new();
        for &c in &p.currencies {
            put_varint(&mut packed, c as u64);
        }
        put_bytes_field_always(&mut b, 4, &packed);
    }
    if p.single_cost != 0 {
        put_varint_field(&mut b, 5, p.single_cost as u64);
    }
    if p.ten_cost != 0 {
        put_varint_field(&mut b, 6, p.ten_cost as u64);
    }
    if p.start != 0 {
        put_varint_field(&mut b, 7, p.start);
    }
    if p.end != 0 {
        put_varint_field(&mut b, 8, p.end);
    }
    if p.daily_limit != 0 {
        put_varint_field(&mut b, 9, p.daily_limit.saturating_sub(s.daily_draws) as u64);
    }
    if p.ssr_pity != 0 {
        put_varint_field(&mut b, 10, s.ssr_left.max(1) as u64);
    }
    if p.featured_pity != 0 {
        put_varint_field(&mut b, 11, s.ssrup_left.max(1) as u64);
    }
    if p.max_draws != 0 {
        put_varint_field(&mut b, 12, p.max_draws as u64);
    }
    if s.take_rebate_max_draws != 0 {
        put_varint_field(&mut b, 13, s.take_rebate_max_draws as u64);
    }
    if p.self_select_draws != 0 {
        put_varint_field(&mut b, 14, p.self_select_draws as u64);
    }
    if s.self_select_claimed {
        put_varint_field(&mut b, 15, 1);
    }
    if !p.self_select_items.is_empty() {
        let mut packed = Vec::new();
        for &i in &p.self_select_items {
            put_varint(&mut packed, i as u64);
        }
        put_bytes_field_always(&mut b, 16, &packed);
    }
    if s.total_draws != 0 {
        put_varint_field(&mut b, 17, s.total_draws as u64);
    }
    b
}

fn parse_u32_list(f: &[Field], num: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for fl in f {
        match fl {
            Field::Varint(n, v) if *n == num => out.push(*v as u32),
            Field::Bytes(n, b) if *n == num => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    out.push(v as u32);
                }
            }
            _ => {}
        }
    }
    out
}

fn all_first_flags(ctx: &Ctx) -> (bool, bool) {
    let any_total = ctx.state.gacha.values().any(|s| s.total_draws > 0);
    let any_mult = ctx.state.gacha.values().any(|s| s.first_mult_done);
    let _ = any_mult;
    (!any_total, !any_mult)
}

fn pool_info(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(r) = rules() else {
        let mut out = Vec::new();
        put_varint_field(&mut out, 1, 1);
        return out;
    };
    let f = parse_fields(body);
    let req = parse_u32_list(&f, 1);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut any_total = false;
    let mut any_mult = false;
    for p in &r.pools {
        if !req.is_empty() && !req.contains(&p.id) {
            continue;
        }
        // Official 10723 lists only open repertoire pools (1001, 1002, 2001,
        // 3001, 4001); phantom local pools hidden. A capped pool disappears
        // after reaching max_draws (official 4001 at 50 draws).
        if !p.is_open {
            continue;
        }
        let ps = pool_state(ctx, p);
        if p.max_draws != 0 && ps.total_draws >= p.max_draws {
            continue;
        }
        any_total |= ctx.state.gacha.get(&p.id.to_string()).map(|s| s.total_draws > 0).unwrap_or(false);
        any_mult |= ctx.state.gacha.get(&p.id.to_string()).map(|s| s.first_mult_done).unwrap_or(false);
        put_bytes_field_always(&mut out, 2, &encode_pool_info(p, ctx));
    }
    if !any_total {
        put_varint_field(&mut out, 3, 1);
    }
    if !any_mult {
        put_varint_field(&mut out, 4, 1);
    }
    out
}

fn pick_weighted<'a>(r: &'a RulePool, rng: &mut Rng, filter: impl Fn(&Reward) -> bool) -> Option<&'a Reward> {
    let choices: Vec<&Reward> = r.rewards.iter().filter(|x| filter(x)).collect();
    let total: u32 = choices.iter().map(|x| x.weight).sum();
    if total == 0 {
        return None;
    }
    let mut n = rng.below(total);
    for c in choices {
        if n < c.weight {
            return Some(c);
        }
        n -= c.weight;
    }
    None
}

fn spend_item(
    tb: &pg::Tables,
    items: &mut Vec<(u32, u32)>,
    id: u32,
    count: u32,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> bool {
    let have = pg::bag_count(items, id);
    if have < count {
        return false;
    }
    let left = have - count;
    pg::bag_set_count(items, id, left);
    // Official gacha cost notification uses reason 46 (ENM_ITEM_CHANGE_GACHA_COST).
    frames.push(pn::bag_change_frame(46, &[(id, left)]));
    // Keep the compiler honest about the table dependency; currencies here
    // are bag items, checked by UseType 0 before spending.
    let _ = tb;
    true
}

/// Whether `grant_items` can actually deliver a reward for this item/count.
/// `grant_items` silently ignores id/count zero and skips use_type 6/7/13
/// entries whose table target is missing, so ordinary draw preflight must use
/// the same table rules before debiting currency; otherwise a pull can spend
/// and grant nothing (or advertise a reward it never delivered).
fn item_grants_something(tb: &pg::Tables, item_id: u32, count: u32) -> bool {
    if item_id == 0 || count == 0 || tb.item(item_id).is_none() {
        return false;
    }
    match tb.item_use_type(item_id) {
        6 => {
            let cid = tb.item_param(item_id).first().copied().unwrap_or(0);
            cid != 0 && tb.character(cid).is_some()
        }
        7 => {
            let mid = tb.item_param(item_id).first().copied().unwrap_or(0);
            mid != 0 && tb.motive(mid).is_some()
        }
        13 => {
            let eid = tb.item_param(item_id).first().copied().unwrap_or(0);
            eid != 0 && (tb.main_equipment(eid).is_some() || tb.sub_equipment(eid).is_some())
        }
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// Deterministic tutorial recruitment (captured fresh-account first pull only).
//
// Evidence: docs/TUTORIAL-RECRUITMENT-NEXT-SLICE.md sections 2, 4 and 5
// (docs/TUTORIAL-GACHA-CONFORMANCE.md:5-11, capture mitm-1797997335-1;
// docs/TESTER5-QA-REVELATION-FIX.md:15,21-23). Only the exact captured case is
// encoded here: a fresh account's first single pull on pool 1001 costs
// 21100001 x1 and grants item 11041004 (character resolved from the item
// table's use_type 6 param, not hardcoded) with the captured extra
// 21100003 x3. Draw weights, pity and duplicate rules are deliberately not
// consulted for this transaction; those remain local-default-not-official
// for ordinary randomized gacha. action_id is opaque correlation data.
//
// Interaction with the retained provisional step-entry unlock: entering
// task 11002's final step 11002061 can grant 1004 before any pull
// (gateway::grant_step_scripted_characters). Preflight excludes an already
// owned target with FallThrough, so dispatch then keeps the existing ordinary
// gacha path for the user-requested pull (normal cost debit; no tutorial
// extra/newcomer/10206 shape). The deterministic branch is reachable for a
// fresh pool-1001 single pull before that ownership exists. Tutorial
// duplicate conversion is not evidenced, so it is deliberately not guessed
// here, and the provisional helper remains unchanged in this slice.
// ---------------------------------------------------------------------------
mod tutorial_recruitment {
    use super::*;

    // docs/TUTORIAL-RECRUITMENT-NEXT-SLICE.md section 5 "Allowed changes" /
    // "Required invariants": tutorial pool, single pull, captured cost,
    // guaranteed tutorial item, and captured character extra.
    pub(super) const POOL_ID: u32 = 1001;
    pub(super) const COST_ITEM: u32 = 21100001;
    pub(super) const COST_COUNT: u32 = 1;
    pub(super) const REWARD_ITEM: u32 = 11041004;
    pub(super) const REWARD_COUNT: u32 = 1;
    pub(super) const EXTRA_ITEM: u32 = 21100003;
    pub(super) const EXTRA_COUNT: u32 = 3;

    pub(super) trait TutorialTables {
        fn item_exists(&self, item_id: u32) -> bool;
        fn item_use_type(&self, item_id: u32) -> i32;
        fn item_param(&self, item_id: u32) -> Vec<u32>;
        fn character_exists(&self, character_id: u32) -> bool;
    }

    impl TutorialTables for pg::Tables {
        fn item_exists(&self, item_id: u32) -> bool {
            self.item(item_id).is_some()
        }
        fn item_use_type(&self, item_id: u32) -> i32 {
            pg::Tables::item_use_type(self, item_id)
        }
        fn item_param(&self, item_id: u32) -> Vec<u32> {
            pg::Tables::item_param(self, item_id)
        }
        fn character_exists(&self, character_id: u32) -> bool {
            self.character(character_id).is_some()
        }
    }

    pub(super) enum Preflight {
        FallThrough,
        Reject(u32),
        Ready { character_id: u32 },
    }

    pub(super) enum Outcome {
        FallThrough,
        Reject(u32),
        Done(Vec<u8>),
    }

    /// Resolve the fixed tutorial reward through the client item table. The
    /// reward item must be the captured use_type 6 character unlock with a
    /// nonzero character param that exists in the character table; the
    /// captured extra item must also exist. Missing/mismatched tables fail
    /// closed before any bag/state mutation.
    pub(super) fn validate_spec<T: TutorialTables>(tables: &T) -> Option<u32> {
        if !tables.item_exists(REWARD_ITEM) {
            return None;
        }
        if tables.item_use_type(REWARD_ITEM) != 6 {
            return None;
        }
        let character_id = *tables.item_param(REWARD_ITEM).first()?;
        if character_id == 0 || !tables.character_exists(character_id) {
            return None;
        }
        if !tables.item_exists(EXTRA_ITEM) {
            return None;
        }
        Some(character_id)
    }

    /// Pool metadata, when used, must agree with the captured pool-1001 cost
    /// (21100001 x1). Rewards/pity/duplicate fields are intentionally ignored.
    pub(super) fn pool_metadata_matches(pool: &RulePool) -> bool {
        pool.id == POOL_ID
            && pool.currencies.as_slice() == [COST_ITEM]
            && pool.single_cost == COST_COUNT
    }

    /// Pure validation for the narrow captured tutorial case. No mutation.
    /// Ordering matters: a fresh matching request with broken tutorial
    /// spec/tables/currency/pool-cost fails closed (Reject) instead of
    /// falling through to randomized gacha or spending. A target character
    /// that is already owned is not eligible for the deterministic tutorial
    /// transaction: this returns FallThrough so dispatch preserves the
    /// existing ordinary gacha path (including its normal cost debit), and
    /// does not invent unevidenced tutorial duplicate conversion. Direct
    /// `attempt` callers see FallThrough with no mutation at all.
    pub(super) fn preflight<T: TutorialTables>(
        request_pool_id: u32,
        is_mult: bool,
        pool: &RulePool,
        tables: &T,
        pool_state: &GachaPoolState,
        other_pool_has_draw: bool,
        items: &[(u32, u32)],
        roster: &[u32],
    ) -> Preflight {
        if request_pool_id != POOL_ID
            || is_mult
            || pool_state.total_draws != 0
            || pool_state.first_single_done
            || other_pool_has_draw
        {
            return Preflight::FallThrough;
        }
        let Some(character_id) = validate_spec(tables) else {
            return Preflight::Reject(1);
        };
        if !pool_metadata_matches(pool) {
            return Preflight::Reject(1);
        }
        if roster.contains(&character_id) {
            return Preflight::FallThrough;
        }
        if pg::bag_count(items, COST_ITEM) < COST_COUNT {
            return Preflight::Reject(7);
        }
        Preflight::Ready { character_id }
    }

    /// Run the deterministic tutorial transaction. All validation and cloning
    /// happen before spending; failure returns a nonzero gacha error with no
    /// bag/roster/state mutation and no frames. The existing atomic
    /// progression_net::commit contract rolls back on save failure.
    pub(super) fn attempt(
        request_pool_id: u32,
        is_mult: bool,
        pool: &RulePool,
        tables: &pg::Tables,
        ctx: &mut Ctx,
    ) -> Outcome {
        let key = POOL_ID.to_string();
        let raw_state = ctx.state.gacha.get(&key).cloned().unwrap_or_default();
        let other_pool_has_draw = ctx
            .state
            .gacha
            .iter()
            .any(|(k, s)| k != &key && s.total_draws > 0);
        let character_id = match preflight(
            request_pool_id,
            is_mult,
            pool,
            tables,
            &raw_state,
            other_pool_has_draw,
            ctx.items,
            ctx.roster,
        ) {
            Preflight::FallThrough => return Outcome::FallThrough,
            Preflight::Reject(code) => return Outcome::Reject(code),
            Preflight::Ready { character_id } => character_id,
        };

        let mut st = ctx.state.clone();
        let mut items = ctx.items.clone();
        let mut roster = ctx.roster.clone();
        let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
        if !spend_item(tables, &mut items, COST_ITEM, COST_COUNT, &mut frames) {
            return Outcome::Reject(7);
        }

        // One tutorial item grant through the existing use_type 6 routing
        // (10107 character newcomer) plus the captured extra 21100003 x3.
        let grants = [(REWARD_ITEM, REWARD_COUNT), (EXTRA_ITEM, EXTRA_COUNT)];
        pg::grant_items_without_precious(tables, &mut st, &mut items, &mut roster, &grants, 18, 1, &mut frames);

        // Fixed 10206 presentation shape: one entry, is_new=true, no repeat
        // conversion, captured extra. It must precede 10217 and 10721.
        let precious = [proto::PreciousAwardEntry {
            item_id: REWARD_ITEM,
            is_new: true,
            repeat_convert: Vec::new(),
            extra_items: vec![(EXTRA_ITEM, EXTRA_COUNT)],
        }];
        let precious_frame = (
            proto::CMD_SC_PRECIOUS_AWARD,
            proto::sc_precious_award_entries(&precious, 18),
        );
        if let Some(pos) = frames
            .iter()
            .position(|(c, _)| *c == proto::CMD_SC_AWARD_SHOW_NTF)
        {
            frames.insert(pos, precious_frame);
        } else {
            frames.push(precious_frame);
        }

        // Set only the recorded post-pull pool flags. Pity counters
        // (sr_left/ssr_left/ssrup_left) are neither consulted nor modified;
        // their official post-pull values are not evidenced. first_mult_done
        // is not set.
        let mut ps = raw_state;
        ps.total_draws = 1;
        ps.daily_draws = 1;
        ps.daily_key = gp::day_key();
        ps.first_single_done = true;
        st.gacha.insert(key, ps);

        // 20802 attribute updates for the newly owned character instance.
        if roster.contains(&character_id) {
            let inst = proto::owned_inst_id(character_id);
            frames.extend(pn::attrib_ntf_for_state(&st, &[inst]));
        }

        if !pn::commit(ctx, st, items, roster, frames, true) {
            return Outcome::Reject(8);
        }
        let mut out = Vec::new();
        put_varint_field(&mut out, 1, 0);
        let mut cost = Vec::new();
        put_varint_field(&mut cost, 1, COST_ITEM as u64);
        put_varint_field(&mut cost, 2, COST_COUNT as u64);
        put_bytes_field_always(&mut out, 2, &cost);
        put_bytes_field_always(&mut out, 3, &encode_pool_info(pool, ctx));
        Outcome::Done(out)
    }
}

fn do_gacha(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let pool_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(r) = rules() else { return gacha_error(1) };
    let Some(p) = r.pools.iter().find(|p| p.id == pool_id) else { return gacha_error(2) };
    let Some(pt) = pg::tables() else { return gacha_error(1) };
    do_gacha_pool(p, pt, body, ctx)
}

fn gacha_error(code: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, code as u64);
    b
}

fn do_gacha_pool(p: &RulePool, pt: &pg::Tables, body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let pool_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let is_mult = field_varint(&f, 2).unwrap_or(0) != 0;
    let action_id = field_varint(&f, 3).unwrap_or(0);
    let error = |code: u32| -> Vec<u8> { gacha_error(code) };
    if !pool_unlocked(p, ctx) {
        return error(3);
    }
    // Official capture 1797997335: first single pull on beginner pool 1001 is
    // the deterministic tutorial recruitment case. Dispatch before any Rng,
    // weight, pity or duplicate-rule logic and before spending. Missing or
    // mismatched tutorial spec/tables fail closed with no mutation/frames.
    if pool_id == tutorial_recruitment::POOL_ID && !is_mult {
        match tutorial_recruitment::attempt(pool_id, is_mult, p, pt, ctx) {
            tutorial_recruitment::Outcome::FallThrough => {}
            tutorial_recruitment::Outcome::Reject(code) => return error(code),
            tutorial_recruitment::Outcome::Done(reply) => return reply,
        }
    }
    let count = if is_mult { p.ten_cost } else { p.single_cost };
    if count == 0 {
        return error(4);
    }
    let draws: u32 = if is_mult { 10 } else { 1 };
    let cost_per: u32 = if is_mult {
        // ten_cost is the total price of a ten-pull (10 tickets normally, 8
        // for the discounted beginner banner); if it is below 10 it is total.
        if p.ten_cost >= draws { p.ten_cost / draws } else { p.ten_cost }
    } else {
        p.single_cost
    };
    let total_cost: u32 = if is_mult && p.ten_cost < draws {
        p.ten_cost
    } else {
        cost_per.saturating_mul(draws)
    };
    let Some(&cur) = p.currencies.first() else { return error(4) };
    // Ordinary draw preflight: the configured cost currency must be a real
    // plain bag item (UseType 0), matching spend_item's contract. Missing or
    // non-currency cost ids fail closed before any debit or state mutation.
    if total_cost == 0 || pt.item(cur).is_none() || pt.item_use_type(cur) != 0 {
        return error(4);
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut ps = pool_state(ctx, p);
    if p.daily_limit != 0 && ps.daily_draws.saturating_add(draws) > p.daily_limit {
        return error(5);
    }
    if p.max_draws != 0 && ps.total_draws.saturating_add(draws) > p.max_draws {
        return error(6);
    }
    if pg::bag_count(&items, cur) < total_cost {
        return error(7);
    }

    let mut rng = Rng::new(
        pg::now_millis()
            ^ (action_id.wrapping_mul(0x9e37_79b9_7f4a_7c15))
            ^ (u64::from(pool_id) << 32)
            ^ u64::from(ps.total_draws),
    );
    let mut chosen: Vec<u32> = Vec::new();
    let mut sr_or_better = false;
    for _ in 0..draws {
        ps.total_draws = ps.total_draws.saturating_add(1);
        ps.daily_draws = ps.daily_draws.saturating_add(1);
        ps.ssr_left = ps.ssr_left.saturating_sub(1);
        ps.sr_left = ps.sr_left.saturating_sub(1);
        if p.featured_pity != 0 {
            ps.ssrup_left = ps.ssrup_left.saturating_sub(1);
        }
        let force_featured = p.featured_pity != 0 && ps.ssrup_left == 0 && p.featured_item != 0;
        let force_ssr = p.ssr_pity != 0 && ps.ssr_left == 0;
        let force_sr = p.sr_pity != 0 && ps.sr_left == 0;
        let reward = if force_featured {
            pick_weighted(p, &mut rng, |x| x.item == p.featured_item)
                .or_else(|| pick_weighted(p, &mut rng, |x| x.tier == "ssr"))
        } else if force_ssr {
            pick_weighted(p, &mut rng, |x| x.tier == "ssr")
        } else if force_sr {
            pick_weighted(p, &mut rng, |x| x.tier == "sr" || x.tier == "ssr")
        } else {
            pick_weighted(p, &mut rng, |_| true)
        };
        // Fail closed: never debit a pull whose outcome cannot be resolved.
        let Some(rew) = reward else { return error(4) };
        if !item_grants_something(pt, rew.item, 1) {
            return error(4);
        }
        if rew.tier != "r" {
            sr_or_better = true;
        }
        chosen.push(rew.item);
        if rew.tier == "ssr" {
            ps.ssr_left = p.ssr_pity;
            ps.sr_left = p.sr_pity.max(1);
            if p.featured_pity != 0 {
                ps.ssrup_left = p.featured_pity;
            }
        } else if rew.tier == "sr" {
            ps.sr_left = p.sr_pity.max(1);
        }
    }
    // Ten-pull guarantee: at least one SR-or-better result.
    if is_mult && !sr_or_better {
        if let Some(rew) = pick_weighted(p, &mut rng, |x| x.tier == "sr") {
            if !item_grants_something(pt, rew.item, 1) {
                return error(4);
            }
            if let Some(last) = chosen.last_mut() {
                *last = rew.item;
            }
        }
    }

    // Resolve each draw into (a) actual grants and (b) the official 10206
    // presentation entry. Character duplicates convert into a constellation
    // item plus the character extra rule; motives are always granted and carry
    // the motive extra rule; is_new marks the first acquisition per account.
    let mut sim_roster: HashSet<u32> = roster.iter().copied().collect();
    let mut sim_motives: HashSet<u32> = st.motives.values().map(|m| m.motive_id).collect();
    let mut final_rewards: Vec<(u32, u32)> = Vec::new();
    let mut new_chars: Vec<u32> = Vec::new();
    let mut precious: Vec<proto::PreciousAwardEntry> = Vec::new();
    let char_extra: Vec<(u32, u32)> = if p.duplicate.character.item != 0 && p.duplicate.character.count != 0 {
        vec![(p.duplicate.character.item, p.duplicate.character.count)]
    } else {
        Vec::new()
    };
    let motive_extra: Vec<(u32, u32)> = if p.duplicate.motive.item != 0 && p.duplicate.motive.count != 0 {
        vec![(p.duplicate.motive.item, p.duplicate.motive.count)]
    } else {
        Vec::new()
    };
    let extras_grantable =
        |extras: &[(u32, u32)]| extras.iter().all(|&(eid, ec)| item_grants_something(pt, eid, ec));
    for item in chosen {
        let ut = pt.item_use_type(item);
        match ut {
            6 => {
                let cid = pt.item_param(item).first().copied().unwrap_or(0);
                if cid == 0 || pt.character(cid).is_none() {
                    return error(4);
                }
                if !extras_grantable(&char_extra) {
                    return error(4);
                }
                if sim_roster.contains(&cid) {
                    let mut repeat = Vec::new();
                    let base = p.duplicate.character.constellation_base;
                    if base != 0 {
                        let conv = base.saturating_add(cid.saturating_sub(1000));
                        if conv == 0 || pt.item(conv).is_none() || !item_grants_something(pt, conv, 1) {
                            return error(4);
                        }
                        repeat.push((conv, 1));
                        final_rewards.push((conv, 1));
                    }
                    if repeat.is_empty() && char_extra.is_empty() {
                        // Duplicate conversion is local-default policy, but a
                        // duplicate draw must never debit currency and grant
                        // nothing.
                        return error(4);
                    }
                    for &(eid, ec) in &char_extra {
                        final_rewards.push((eid, ec));
                    }
                    precious.push(proto::PreciousAwardEntry {
                        item_id: item,
                        is_new: false,
                        repeat_convert: repeat,
                        extra_items: char_extra.clone(),
                    });
                } else {
                    sim_roster.insert(cid);
                    new_chars.push(cid);
                    final_rewards.push((item, 1));
                    for &(eid, ec) in &char_extra {
                        final_rewards.push((eid, ec));
                    }
                    precious.push(proto::PreciousAwardEntry {
                        item_id: item,
                        is_new: true,
                        repeat_convert: Vec::new(),
                        extra_items: char_extra.clone(),
                    });
                }
            }
            7 => {
                let mid = pt.item_param(item).first().copied().unwrap_or(0);
                if mid == 0 || pt.motive(mid).is_none() || !extras_grantable(&motive_extra) {
                    return error(4);
                }
                let is_new = !sim_motives.contains(&mid);
                sim_motives.insert(mid);
                final_rewards.push((item, 1));
                for &(eid, ec) in &motive_extra {
                    final_rewards.push((eid, ec));
                }
                precious.push(proto::PreciousAwardEntry {
                    item_id: item,
                    is_new,
                    repeat_convert: Vec::new(),
                    extra_items: motive_extra.clone(),
                });
            }
            13 => {
                let eid = pt.item_param(item).first().copied().unwrap_or(0);
                let valid = eid != 0
                    && (pt.main_equipment(eid).is_some() || pt.sub_equipment(eid).is_some());
                if !valid {
                    return error(4);
                }
                final_rewards.push((item, 1));
                precious.push(proto::PreciousAwardEntry {
                    item_id: item,
                    is_new: false,
                    repeat_convert: Vec::new(),
                    extra_items: Vec::new(),
                });
            }
            _ => {
                final_rewards.push((item, 1));
                precious.push(proto::PreciousAwardEntry {
                    item_id: item,
                    is_new: false,
                    repeat_convert: Vec::new(),
                    extra_items: Vec::new(),
                });
            }
        }
    }
    // Only debit after every draw has resolved to at least one real grant;
    // failures above return a nonzero error with zero mutation/frames.
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if !spend_item(pt, &mut items, cur, total_cost, &mut frames) {
        return error(7);
    }
    pg::grant_items_without_precious(pt, &mut st, &mut items, &mut roster, &final_rewards, 18, 1, &mut frames);
    // 10206 drives the gacha ceremony/result screen on the client; it must
    // travel with (and before) the 10217 summary and the 10721 result.
    let precious_frame = (
        proto::CMD_SC_PRECIOUS_AWARD,
        proto::sc_precious_award_entries(&precious, 18),
    );
    if let Some(pos) = frames
        .iter()
        .position(|(c, _)| *c == proto::CMD_SC_AWARD_SHOW_NTF)
    {
        frames.insert(pos, precious_frame);
    } else {
        frames.push(precious_frame);
    }
    if is_mult {
        ps.first_mult_done = true;
    } else {
        ps.first_single_done = true;
    }
    st.gacha.insert(pool_id.to_string(), ps);
    // Attribute updates for every character granted in this pull.
    for &cid in &new_chars {
        if roster.contains(&cid) {
            let inst = proto::owned_inst_id(cid);
            frames.extend(pn::attrib_ntf_for_state(&st, &[inst]));
        }
    }
    let _ = drop_items;
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return error(8);
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut c = Vec::new();
    put_varint_field(&mut c, 1, cur as u64);
    put_varint_field(&mut c, 2, total_cost as u64);
    put_bytes_field_always(&mut out, 2, &c);
    put_bytes_field_always(&mut out, 3, &encode_pool_info(p, ctx));
    out
}

fn rebate_claim(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let pool_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let trigger = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(r) = rules() else { return Vec::new() };
    let Some(p) = r.pools.iter().find(|p| p.id == pool_id) else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let ps = pool_state(ctx, p);
    if trigger == 0 || trigger > ps.total_draws || trigger <= ps.take_rebate_max_draws {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    }
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    for (_k, row) in g.rows("c_gacharebatetable") {
        let group = row.get("GroupId").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let need = row.get("CountTrigger").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if group != pool_id && group != p.activity {
            continue;
        }
        if need > ps.take_rebate_max_draws && need <= trigger {
            let ids = row.get("TriggerRewardItemid").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let cnts = row.get("TriggerRewardItemCount").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            for (i, id) in ids.iter().enumerate() {
                let iid = id.as_u64().unwrap_or(0) as u32;
                let cnt = cnts.get(i).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if iid != 0 && cnt != 0 {
                    rewards.push((iid, cnt));
                }
            }
        }
    }
    if rewards.is_empty() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    }
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items_without_precious(pt, &mut st, &mut items, &mut roster, &rewards, 18, 1, &mut frames);
    let entry = st.gacha.entry(pool_id.to_string()).or_default();
    entry.take_rebate_max_draws = trigger;
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    b
}

fn self_select_claim(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let pool_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let selected = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(r) = rules() else { return Vec::new() };
    let Some(p) = r.pools.iter().find(|p| p.id == pool_id) else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let ps = pool_state(ctx, p);
    let already = st.gacha.get(&pool_id.to_string()).map(|s| s.self_select_claimed).unwrap_or(false);
    if already || p.self_select_draws == 0 || ps.total_draws < p.self_select_draws || !p.self_select_items.contains(&selected) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    }
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items_without_precious(pt, &mut st, &mut items, &mut roster, &[(selected, 1)], 18, 1, &mut frames);
    let entry = st.gacha.entry(pool_id.to_string()).or_insert_with(Default::default);
    entry.self_select_claimed = true;
    entry.self_select_item_id = selected;
    if !pn::commit(ctx, st, items, roster, frames, false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    b
}

#[cfg(test)]
mod tests {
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
            "tinsley_gacha_{}_{}_{}",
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
            let account = format!("g_{tag}");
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

        fn send_cmd(&mut self, cmd: u32, body: &[u8]) -> (u32, Vec<u8>) {
            let task_state: Option<crate::tasks::TaskState> = None;
            let mut extra = Vec::new();
            let result = {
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
                handle(cmd, body, &mut ctx).expect("handler returned None")
            };
            self.extra = extra;
            result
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

        fn call_attempt(&mut self, pool: &RulePool) -> tutorial_recruitment::Outcome {
            let tb = pg::tables().expect("progression tables");
            let task_state: Option<crate::tasks::TaskState> = None;
            let mut extra = Vec::new();
            let outcome = {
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
                tutorial_recruitment::attempt(1001, false, pool, tb, &mut ctx)
            };
            self.extra = extra;
            outcome
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn valid_pool() -> RulePool {
        RulePool {
            id: 1001,
            activity: 1001,
            currencies: vec![21100001],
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

    fn benign_pool() -> RulePool {
        let mut p = valid_pool();
        p.rewards = vec![Reward {
            item: 770003,
            weight: 1,
            tier: "r".to_string(),
            featured: false,
        }];
        p
    }

    #[derive(Clone)]
    struct FakeTables {
        reward_present: bool,
        reward_use_type: i32,
        reward_param: Vec<u32>,
        character_present: bool,
        extra_present: bool,
    }

    impl Default for FakeTables {
        fn default() -> Self {
            FakeTables {
                reward_present: true,
                reward_use_type: 6,
                reward_param: vec![1004],
                character_present: true,
                extra_present: true,
            }
        }
    }

    impl tutorial_recruitment::TutorialTables for FakeTables {
        fn item_exists(&self, item_id: u32) -> bool {
            match item_id {
                11041004 => self.reward_present,
                21100003 => self.extra_present,
                _ => false,
            }
        }
        fn item_use_type(&self, item_id: u32) -> i32 {
            if item_id == 11041004 {
                self.reward_use_type
            } else {
                0
            }
        }
        fn item_param(&self, item_id: u32) -> Vec<u32> {
            if item_id == 11041004 {
                self.reward_param.clone()
            } else {
                Vec::new()
            }
        }
        fn character_exists(&self, character_id: u32) -> bool {
            self.character_present && character_id == 1004
        }
    }

    fn reply_code(body: &[u8]) -> u64 {
        let f = parse_fields(body);
        // Success result 0 is proto3 default and omitted on the wire.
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

    fn parse_newcomer(body: &[u8]) -> Option<(u64, u32, u32)> {
        let f = parse_fields(body);
        for fl in &f {
            if let Field::Bytes(1, b) = fl {
                let nf = parse_fields(b);
                return Some((
                    field_varint(&nf, 1)?,
                    field_varint(&nf, 2)? as u32,
                    field_varint(&nf, 3)? as u32,
                ));
            }
        }
        None
    }

    fn parse_attrib_inst(body: &[u8]) -> Option<u64> {
        let f = parse_fields(body);
        for fl in &f {
            if let Field::Bytes(1, b) = fl {
                let nf = parse_fields(b);
                return field_varint(&nf, 1);
            }
        }
        None
    }

    fn parse_pool_info(body: &[u8]) -> (Vec<(u32, u32)>, Option<u64>, Option<u64>) {
        let f = parse_fields(body);
        let mut pools = Vec::new();
        for fl in &f {
            if let Field::Bytes(2, b) = fl {
                let pf = parse_fields(b);
                pools.push((
                    field_varint(&pf, 2).unwrap_or(0) as u32,
                    field_varint(&pf, 1).unwrap_or(0) as u32,
                ));
            }
        }
        (pools, field_varint(&f, 3), field_varint(&f, 4))
    }

    fn assert_evidenced_tutorial_frames(extra: &[(u32, Vec<u8>)]) {
        // 10107 newcomer for character 1004, from the use_type 6 item route.
        let newcomer = extra
            .iter()
            .find(|(c, _)| *c == proto::CMD_SC_CHARACTER_NEWCOMER)
            .map(|(_, b)| parse_newcomer(b).expect("newcomer payload"))
            .expect("10107 frame missing");
        assert_eq!(newcomer.1, 1004);
        assert_eq!(newcomer.0, proto::owned_inst_id(1004));

        // Fixed 10206 presentation shape.
        let precious_pos = extra
            .iter()
            .position(|(c, _)| *c == proto::CMD_SC_PRECIOUS_AWARD)
            .expect("10206 frame missing");
        let (source, entries) = parse_precious(&extra[precious_pos].1);
        assert_eq!(source, 18);
        assert_eq!(
            entries,
            vec![PreciousView {
                item_id: 11041004,
                is_new: true,
                repeat: Vec::new(),
                extra: vec![(21100003, 3)],
            }]
        );

        // 10217 summary contains 11041004 and follows 10206.
        let award_pos = extra
            .iter()
            .position(|(c, _)| *c == proto::CMD_SC_AWARD_SHOW_NTF)
            .expect("10217 frame missing");
        assert!(precious_pos < award_pos, "10206 must precede 10217");
        let awards = parse_award_items(&extra[award_pos].1);
        assert!(
            awards
                .iter()
                .any(|&(id, cnt, is_new)| id == 11041004 && cnt == 1 && is_new),
            "10217 missing is_new 11041004: {awards:?}"
        );

        // Cost bag change uses reason 46 and leaves currency at 0.
        let bag46 = extra
            .iter()
            .filter(|(c, _)| *c == proto::CMD_SC_ITEM_BAG_CHANGE_NTF)
            .map(|(_, b)| parse_bag_change(b))
            .find(|(reason, _)| *reason == 46)
            .expect("reason 46 bag change missing");
        assert_eq!(bag46.1, vec![(21100001, 0)]);

        // 20802 for the new owned 1004 instance.
        let attrib_pos = extra
            .iter()
            .position(|(c, _)| *c == proto::CMD_SC_OUTSIDE_ATTRIB_NTF)
            .expect("20802 frame missing");
        assert_eq!(
            parse_attrib_inst(&extra[attrib_pos].1),
            Some(proto::owned_inst_id(1004))
        );

        // Official 1797997335 t=817598: 10107, 23916 head icon 22210003
        // (d3cbcb0a), 10206, 10217 including the verified head icon entry.
        let head_icon = extra
            .iter()
            .find(|(c, _)| *c == 23916)
            .map(|(_, b)| {
                parse_fields(b)
                    .into_iter()
                    .find_map(|fl| match fl {
                        Field::Varint(1, v) => Some(v as u32),
                        _ => None,
                    })
                    .expect("23916 head icon id")
            })
            .expect("23916 frame missing for evidenced character 1004");
        assert_eq!(head_icon, 22_210_003);
        assert!(
            awards.iter().any(|&(id, cnt, is_new)| id == 22_210_003 && cnt == 1 && is_new),
            "10217 missing verified head icon 22210003: {awards:?}"
        );
        let newcomer_pos = extra
            .iter()
            .position(|(c, _)| *c == proto::CMD_SC_CHARACTER_NEWCOMER)
            .expect("10107 frame missing");
        let head_pos = extra.iter().position(|(c, _)| *c == 23916).unwrap();
        assert!(newcomer_pos < head_pos && head_pos < precious_pos);
    }

    fn assert_fresh_unchanged(env: &TestEnv, items: &[(u32, u32)], roster: &[u32]) {
        assert_eq!(env.items, items);
        assert_eq!(env.roster, roster);
        assert!(env.extra.is_empty(), "failed tutorial must emit no frames");
        assert!(env.state.gacha.is_empty(), "tutorial state must stay untouched");
        assert_eq!(env.state.wallet(7), 0);
        assert!(env.state.char_get(proto::owned_inst_id(1004)).is_none());
    }

    #[test]
    fn tutorial_spec_validation_fails_closed_for_invalid_item_or_character_tables() {
        use tutorial_recruitment::{validate_spec, Preflight};

        let valid = FakeTables::default();
        assert_eq!(validate_spec(&valid), Some(1004));

        let mut missing_item = FakeTables::default();
        missing_item.reward_present = false;
        assert_eq!(validate_spec(&missing_item), None);

        let mut wrong_use_type = FakeTables::default();
        wrong_use_type.reward_use_type = 7;
        assert_eq!(validate_spec(&wrong_use_type), None);

        let mut zero_param = FakeTables::default();
        zero_param.reward_param = vec![0];
        assert_eq!(validate_spec(&zero_param), None);

        let mut missing_param = FakeTables::default();
        missing_param.reward_param = Vec::new();
        assert_eq!(validate_spec(&missing_param), None);

        let mut missing_char = FakeTables::default();
        missing_char.character_present = false;
        assert_eq!(validate_spec(&missing_char), None);

        let mut missing_extra = FakeTables::default();
        missing_extra.extra_present = false;
        assert_eq!(validate_spec(&missing_extra), None);

        // Every broken tutorial table/spec variant must fail preflight
        // closed; the immutable inputs stay unchanged and no cost is debited.
        let pool = valid_pool();
        let state = GachaPoolState::default();
        let items = vec![(21100001, 1)];
        let roster = vec![1002];
        for broken in [
            &missing_item,
            &wrong_use_type,
            &zero_param,
            &missing_param,
            &missing_char,
            &missing_extra,
        ] {
            let pre = tutorial_recruitment::preflight(
                1001,
                false,
                &pool,
                broken,
                &state,
                false,
                &items,
                &roster,
            );
            assert!(matches!(pre, Preflight::Reject(1)));
            assert_eq!(items, vec![(21100001, 1)]);
            assert_eq!(roster, vec![1002]);
        }
    }

    #[test]
    fn tutorial_preflight_is_strict_and_does_not_mutate() {
        use tutorial_recruitment::{preflight, Preflight};

        let pool = valid_pool();
        let tables = FakeTables::default();
        let fresh = GachaPoolState::default();

        // Exact captured case is ready.
        let p = preflight(
            1001,
            false,
            &pool,
            &tables,
            &fresh,
            false,
            &[(21100001, 1)],
            &[1002],
        );
        assert!(matches!(p, Preflight::Ready { character_id: 1004 }));

        // Pool metadata must agree with captured currency/cost.
        let mut bad_currency = valid_pool();
        bad_currency.currencies = vec![21100002];
        assert!(matches!(
            preflight(
                1001,
                false,
                &bad_currency,
                &tables,
                &fresh,
                false,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::Reject(1)
        ));
        let mut bad_cost = valid_pool();
        bad_cost.single_cost = 2;
        assert!(matches!(
            preflight(
                1001,
                false,
                &bad_cost,
                &tables,
                &fresh,
                false,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::Reject(1)
        ));

        // Insufficient currency fails closed.
        assert!(matches!(
            preflight(1001, false, &pool, &tables, &fresh, false, &[], &[1002]),
            Preflight::Reject(7)
        ));
        assert!(matches!(
            preflight(
                1001,
                false,
                &pool,
                &tables,
                &fresh,
                false,
                &[(21100002, 1)],
                &[1002]
            ),
            Preflight::Reject(7)
        ));

        // Any non-tutorial eligibility state falls through, not Ready.
        let mut drawn = GachaPoolState::default();
        drawn.total_draws = 1;
        assert!(matches!(
            preflight(
                1001,
                false,
                &pool,
                &tables,
                &drawn,
                false,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::FallThrough
        ));
        let mut first_done = GachaPoolState::default();
        first_done.first_single_done = true;
        assert!(matches!(
            preflight(
                1001,
                false,
                &pool,
                &tables,
                &first_done,
                false,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::FallThrough
        ));
        assert!(matches!(
            preflight(
                1001,
                false,
                &pool,
                &tables,
                &fresh,
                true,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::FallThrough
        ));
        assert!(matches!(
            preflight(
                1001,
                true,
                &pool,
                &tables,
                &fresh,
                false,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::FallThrough
        ));
        assert!(matches!(
            preflight(
                1002,
                false,
                &pool,
                &tables,
                &fresh,
                false,
                &[(21100001, 1)],
                &[1002]
            ),
            Preflight::FallThrough
        ));
        assert!(matches!(
            preflight(
                1001,
                false,
                &pool,
                &tables,
                &fresh,
                false,
                &[(21100001, 1)],
                &[1002, 1004]
            ),
            Preflight::FallThrough
        ));
    }

    #[test]
    fn tutorial_first_single_grants_evidenced_reward_frames_and_pool_state() {
        let Some(_tb) = ensure_tables() else {
            eprintln!("skip: data/progression.json missing");
            return;
        };
        let mut env = TestEnv::new(
            "happy",
            State::default(),
            vec![(21100001, 1)],
            vec![1002, 1006],
        );
        // Local-default policy omits 11041004 and has empty duplicate rules;
        // the deterministic tutorial grant must not depend on either.
        let pool = valid_pool();
        let resp = env.send_pool(&pool, 1001, false, 1_798_120_000_000);

        assert_eq!(reply_code(&resp), 0);
        assert_eq!(reply_cost(&resp), Some((21100001, 1)));
        assert_eq!(pg::bag_count(&env.items, 21100001), 0);
        assert!(env.roster.contains(&1004));
        assert!(env.state.char_get(proto::owned_inst_id(1004)).is_some());
        // Character extra 21100003 x3 is money type 7 via the item table.
        assert_eq!(env.state.wallet(7), 3);

        let ps = env.state.gacha.get("1001").expect("pool 1001 state");
        assert_eq!(ps.total_draws, 1);
        assert_eq!(ps.daily_draws, 1);
        assert_eq!(ps.daily_key, gp::day_key());
        assert!(ps.first_single_done);
        assert!(!ps.first_mult_done);
        // Pity counters were not consulted or modified by tutorial path.
        assert_eq!(ps.sr_left, 0);
        assert_eq!(ps.ssr_left, 0);
        assert_eq!(ps.ssrup_left, 0);

        assert_evidenced_tutorial_frames(&env.extra);
    }

    #[test]
    fn tutorial_grant_is_independent_of_local_default_rewards_and_duplicate_rule() {
        let Some(_tb) = ensure_tables() else {
            eprintln!("skip: data/progression.json missing");
            return;
        };
        // Regression for the old in-loop find(p.rewards == 11041004) defect:
        // omitting the reward or zeroing its weight must still grant 11041004
        // and 21100003 x3, with duplicate.character empty/zero.
        let variants: Vec<(&str, Vec<Reward>)> = vec![
            ("omit", Vec::new()),
            (
                "zero",
                vec![Reward {
                    item: 11041004,
                    weight: 0,
                    tier: "sr".to_string(),
                    featured: false,
                }],
            ),
        ];
        for (idx, (name, rewards)) in variants.into_iter().enumerate() {
            let mut pool = valid_pool();
            pool.rewards = rewards;
            pool.duplicate = DuplicateRules::default();
            let mut env = TestEnv::new(
                &format!("indep{idx}"),
                State::default(),
                vec![(21100001, 1)],
                vec![1002],
            );
            let resp = env.send_pool(&pool, 1001, false, 0);
            assert_eq!(reply_code(&resp), 0, "variant {name} failed: {resp:?}");
            assert_eq!(reply_cost(&resp), Some((21100001, 1)));
            assert!(env.roster.contains(&1004), "variant {name} missing 1004");
            assert_eq!(env.state.wallet(7), 3, "variant {name} missing extra");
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
                    item_id: 11041004,
                    is_new: true,
                    repeat: Vec::new(),
                    extra: vec![(21100003, 3)],
                }],
                "variant {name} 10206 shape"
            );
        }
    }

    #[test]
    fn tutorial_invalid_pool_metadata_and_insufficient_currency_fail_closed() {
        let Some(_tb) = ensure_tables() else {
            eprintln!("skip: data/progression.json missing");
            return;
        };

        for (idx, (currencies, single_cost)) in [
            (vec![21100002], 1u32),
            (vec![21100001, 21100002], 1u32),
            (vec![21100001], 2u32),
        ]
        .into_iter()
        .enumerate()
        {
            let mut pool = valid_pool();
            pool.currencies = currencies;
            pool.single_cost = single_cost;
            let mut env = TestEnv::new(
                &format!("badmeta{idx}"),
                State::default(),
                vec![(21100001, 1)],
                vec![1002],
            );
            let state_path = pg::state_file(&env.dir, &env.account);
            let state_before = std::fs::read(&state_path).unwrap();
            let resp = env.send_pool(&pool, 1001, false, 0);
            assert_ne!(reply_code(&resp), 0);
            assert_fresh_unchanged(&env, &[(21100001, 1)], &[1002]);
            assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        }

        for (idx, items) in [
            Vec::<(u32, u32)>::new(),
            vec![(21100002, 1)],
        ]
        .into_iter()
        .enumerate()
        {
            let pool = valid_pool();
            let mut env = TestEnv::new(
                &format!("poor{idx}"),
                State::default(),
                items.clone(),
                vec![1002],
            );
            let state_path = pg::state_file(&env.dir, &env.account);
            let state_before = std::fs::read(&state_path).unwrap();
            let resp = env.send_pool(&pool, 1001, false, 0);
            assert_eq!(reply_code(&resp), 7);
            assert_fresh_unchanged(&env, &items, &[1002]);
            assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        }
    }

    #[test]
    fn tutorial_commit_failure_rolls_back_files_state_bag_roster_and_frames() {
        let Some(_tb) = ensure_tables() else {
            eprintln!("skip: data/progression.json missing");
            return;
        };
        let pool = valid_pool();
        let mut env = TestEnv::new(
            "commitfail",
            State::default(),
            vec![(21100001, 1)],
            vec![1002],
        );
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let state_before = std::fs::read(&state_path).unwrap();
        let progress_before = std::fs::read(&progress_path).ok();
        let roster_path = pg::roster_file(&env.dir, &env.account);
        std::fs::remove_file(&roster_path).unwrap();
        std::fs::create_dir(&roster_path).unwrap();

        let resp = env.send_pool(&pool, 1001, false, 0);
        assert_eq!(reply_code(&resp), 8, "commit failure returns nonzero");
        assert_fresh_unchanged(&env, &[(21100001, 1)], &[1002]);
        assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        assert_eq!(std::fs::read(&progress_path).ok(), progress_before);

        // Even on commit failure no cost/roster/state mutation may be staged.
        assert_eq!(pg::bag_count(&env.items, 21100001), 1);
        assert!(!env.roster.contains(&1004));
        assert!(!env.state.gacha.contains_key("1001"));
    }

    #[test]
    fn tutorial_no_repeat_or_duplicate_path_consumes_tutorial_state() {
        let Some(_tb) = ensure_tables() else {
            eprintln!("skip: data/progression.json missing");
            return;
        };
        let pool = benign_pool();

        // Direct attempt on a second single (already drawn) must not run the
        // deterministic transaction or mutate anything.
        let mut second = TestEnv::new(
            "repeat_attempt",
            State::default(),
            vec![(21100001, 1)],
            vec![1002, 1004],
        );
        second.state.gacha.insert(
            "1001".to_string(),
            GachaPoolState {
                total_draws: 1,
                daily_draws: 1,
                first_single_done: true,
                ..Default::default()
            },
        );
        let out = second.call_attempt(&pool);
        assert!(matches!(out, tutorial_recruitment::Outcome::FallThrough));
        assert_eq!(second.items, vec![(21100001, 1)]);
        assert_eq!(second.roster, vec![1002, 1004]);
        assert!(second.extra.is_empty());
        assert_eq!(second.state.gacha.len(), 1);
        assert_eq!(second.state.gacha.get("1001").unwrap().total_draws, 1);
        assert_eq!(second.state.wallet(7), 0);

        // Pre-owned 1004 before any draw is not eligible either: direct
        // attempt falls through and does not consume tutorial state.
        let mut preowned = TestEnv::new(
            "preowned_attempt",
            State::default(),
            vec![(21100001, 1)],
            vec![1002, 1004],
        );
        let out = preowned.call_attempt(&pool);
        assert!(matches!(out, tutorial_recruitment::Outcome::FallThrough));
        assert_eq!(preowned.items, vec![(21100001, 1)]);
        assert!(preowned.state.gacha.is_empty());
        assert!(preowned.extra.is_empty());
        assert_eq!(preowned.state.wallet(7), 0);

        // Through dispatch, pre-owned falls back to the existing ordinary
        // randomized gacha path: that user-requested pull is debited by the
        // ordinary engine (not the tutorial transaction), with no tutorial
        // grant/extra/frame; the synthetic pool has no 11041004. No tutorial
        // duplicate-conversion semantics are guessed here.
        let mut fallback = TestEnv::new(
            "preowned_fallback",
            State::default(),
            vec![(21100001, 1)],
            vec![1002, 1004],
        );
        let resp = fallback.send_pool(&pool, 1001, false, 0);
        assert_eq!(reply_code(&resp), 0);
        assert_eq!(pg::bag_count(&fallback.items, 21100001), 0);
        assert_eq!(pg::bag_count(&fallback.items, 770003), 1);
        assert_eq!(fallback.state.wallet(7), 0, "no tutorial extra on duplicate");
        assert_eq!(
            fallback.state.gacha.get("1001").map(|s| (s.total_draws, s.first_single_done)),
            Some((1, true)),
            "ordinary pull progression, not a tutorial transaction"
        );
        assert!(
            !fallback
                .extra
                .iter()
                .any(|(c, _)| *c == proto::CMD_SC_CHARACTER_NEWCOMER),
            "pre-owned duplicate must not emit 10107 tutorial newcomer"
        );
        for (c, b) in &fallback.extra {
            if *c == proto::CMD_SC_PRECIOUS_AWARD {
                let (_, entries) = parse_precious(b);
                assert!(
                    entries.iter().all(|e| e.item_id != 11041004
                        && !e.extra.contains(&(21100003, 3))),
                    "duplicate must not claim tutorial precious shape"
                );
            }
        }

        // Second single after a successful tutorial is ordinary too.
        let mut after = TestEnv::new(
            "repeat_after",
            State::default(),
            vec![(21100001, 1)],
            vec![1002],
        );
        let first = after.send_pool(&valid_pool(), 1001, false, 0);
        assert_eq!(reply_code(&first), 0);
        assert_eq!(after.state.wallet(7), 3);
        after.extra.clear();
        after.items = vec![(21100001, 1)];
        let second = after.send_pool(&pool, 1001, false, 0);
        assert_eq!(reply_code(&second), 0);
        assert_eq!(after.state.wallet(7), 3, "no repeated tutorial extra");
        assert_eq!(after.state.gacha.get("1001").unwrap().total_draws, 2);
        assert_eq!(after.roster.iter().filter(|&&c| c == 1004).count(), 1);
        assert!(
            !after
                .extra
                .iter()
                .any(|(c, _)| *c == proto::CMD_SC_CHARACTER_NEWCOMER),
            "second single must not re-emit tutorial 10107"
        );
        for (c, b) in &after.extra {
            if *c == proto::CMD_SC_PRECIOUS_AWARD {
                let (_, entries) = parse_precious(b);
                assert!(entries.iter().all(|e| e.item_id != 11041004));
            }
        }
    }

    #[test]
    fn tutorial_pool_info_before_after_matches_recorded_10723_shape() {
        let Some(_tb) = ensure_tables() else {
            eprintln!("skip: data/progression.json missing");
            return;
        };
        let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !data_dir.join("gacha_rules.json").exists() || !data_dir.join("gameplay.json").exists() {
            eprintln!("skip: generated local data tables missing");
            return;
        }
        let mut env = TestEnv::new(
            "poolinfo",
            State::default(),
            vec![(21100001, 1)],
            vec![1002],
        );

        let (cmd, before) = env.send_cmd(10722, b"");
        assert_eq!(cmd, 10723);
        let (pools, f3, f4) = parse_pool_info(&before);
        assert_eq!(
            pools,
            vec![(1001, 0), (1002, 1), (2001, 1), (3001, 1), (4001, 1)],
            "pre-tutorial 10723 pool states"
        );
        assert_eq!((f3, f4), (Some(1), Some(1)));

        let (cmd, resp) = env.send_cmd(10720, &gacha_body(1001, false, 1_798_120_000_000));
        assert_eq!(cmd, 10721);
        assert_eq!(reply_code(&resp), 0);
        assert_eq!(reply_cost(&resp), Some((21100001, 1)));
        assert!(env.roster.contains(&1004));

        let (cmd, after) = env.send_cmd(10722, b"");
        assert_eq!(cmd, 10723);
        let (pools, f3, f4) = parse_pool_info(&after);
        assert_eq!(
            pools,
            vec![(1001, 0), (1002, 0), (2001, 0), (3001, 0), (4001, 0)],
            "post-tutorial 10723 opens all five official pools; 2002/3002 absent"
        );
        assert_eq!(f3, None, "is_first_gacha absent after first draw");
        assert_eq!(f4, Some(1), "is_first_mult=1");
        assert!(!pools.iter().any(|(id, _)| *id == 2002 || *id == 3002));

        // 4001 disappears at its 50-draw cap; behavior unchanged.
        env.state.gacha.insert(
            "4001".to_string(),
            GachaPoolState {
                total_draws: 50,
                first_single_done: true,
                ..Default::default()
            },
        );
        let (_, capped) = env.send_cmd(10722, b"");
        let (pools, _, _) = parse_pool_info(&capped);
        assert_eq!(
            pools,
            vec![(1001, 0), (1002, 0), (2001, 0), (3001, 0)],
            "capped 4001 omitted; others unchanged"
        );
    }
}

#[cfg(test)]
#[path = "systems_gacha_integrity_tests.rs"]
mod integrity_tests;
