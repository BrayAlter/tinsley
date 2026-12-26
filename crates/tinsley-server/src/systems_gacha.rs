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

fn do_gacha(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let pool_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let is_mult = field_varint(&f, 2).unwrap_or(0) != 0;
    let action_id = field_varint(&f, 3).unwrap_or(0);
    let error = |code: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        b
    };
    let Some(r) = rules() else { return error(1) };
    let Some(p) = r.pools.iter().find(|p| p.id == pool_id) else { return error(2) };
    let Some(pt) = pg::tables() else { return error(1) };
    if !pool_unlocked(p, ctx) {
        return error(3);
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
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut ps = pool_state(ctx, p);
    // Official capture 1797997335: the first single pull on the beginner pool
    // 1001 guarantees the tutorial character item 11041004 (character 1004),
    // which is the ownership wait for task 11002 step 11002061.
    let tutorial_first_single = pool_id == 1001 && !is_mult && !ps.first_single_done && ps.total_draws == 0;
    if p.daily_limit != 0 && ps.daily_draws.saturating_add(draws) > p.daily_limit {
        return error(5);
    }
    if p.max_draws != 0 && ps.total_draws.saturating_add(draws) > p.max_draws {
        return error(6);
    }
    let Some(&cur) = p.currencies.first() else { return error(4) };
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if !spend_item(pt, &mut items, cur, total_cost, &mut frames) {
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
    for draw_idx in 0..draws {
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
        let reward = if draw_idx == 0 && tutorial_first_single {
            p.rewards.iter().find(|x| x.item == 11041004)
        } else if force_featured {
            pick_weighted(p, &mut rng, |x| x.item == p.featured_item)
                .or_else(|| pick_weighted(p, &mut rng, |x| x.tier == "ssr"))
        } else if force_ssr {
            pick_weighted(p, &mut rng, |x| x.tier == "ssr")
        } else if force_sr {
            pick_weighted(p, &mut rng, |x| x.tier == "sr" || x.tier == "ssr")
        } else {
            pick_weighted(p, &mut rng, |_| true)
        };
        let Some(rew) = reward else { continue };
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
    for item in chosen {
        let ut = pt.item_use_type(item);
        match ut {
            6 => {
                let cid = pt.item_param(item).first().copied().unwrap_or(0);
                if cid != 0 && sim_roster.contains(&cid) {
                    let mut repeat = Vec::new();
                    let base = p.duplicate.character.constellation_base;
                    if base != 0 {
                        let conv = base.saturating_add(cid.saturating_sub(1000));
                        if conv != 0 && pt.item(conv).is_some() {
                            repeat.push((conv, 1));
                            final_rewards.push((conv, 1));
                        }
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
                    if cid != 0 {
                        sim_roster.insert(cid);
                        new_chars.push(cid);
                    }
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
                let is_new = mid != 0 && !sim_motives.contains(&mid);
                if mid != 0 {
                    sim_motives.insert(mid);
                }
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
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &final_rewards, 18, 1, &mut frames);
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
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 18, 1, &mut frames);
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
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &[(selected, 1)], 18, 1, &mut frames);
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
