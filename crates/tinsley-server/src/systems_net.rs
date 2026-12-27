//! Gameplay system handlers for the live-session systems.
//!
//! Every handler validates inputs, applies the whole transaction to a cloned
//! account state, commits atomically through `progression_net::commit` and
//! emits the client notifications observed in the official recording.

use crate::progression::{self as pg, ActivityTaskState, SignGiftState, SigninState, State};
use crate::progression_net::{self as pn, Ctx};
use crate::proto::{
    self, field_bytes, field_varint, parse_fields, put_bytes_field_always, put_varint,
    put_varint_field, Field,
};
use crate::systems::{self as gp, fval, listv, row_items, u32v};
use serde_json::Value;
use std::collections::BTreeMap;

pub const CMD_SC_PROFILE_FULL: u32 = 23901;
pub const CMD_SC_LEVEL_REWARD_DATA: u32 = 23931;
pub const CMD_SC_LEVEL_REWARD_CLAIM: u32 = 23933;
pub const CMD_SC_PROFILE_QUERY: u32 = 23903;
pub const CMD_SC_PROFILE_HEAD_ICON: u32 = 23905;
pub const CMD_SC_PROFILE_HEAD_FRAME: u32 = 23907;
pub const CMD_SC_PROFILE_TITLE: u32 = 23909;
pub const CMD_SC_PROFILE_DECORATION: u32 = 23911;
pub const CMD_SC_PROFILE_INTRO: u32 = 23913;
pub const CMD_SC_PROFILE_DISPLAY: u32 = 23915;
pub const CMD_SC_SIGNIN_DATA: u32 = 20752;
pub const CMD_SC_SIGNIN_REWARD: u32 = 20754;
pub const CMD_SC_SIGN_GIFT_LIST: u32 = 20851;
pub const CMD_SC_SIGN_GIFT_CLAIM: u32 = 20853;

pub fn handle(cmd: u32, body: &[u8], ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    match cmd {
        23930 => Some((CMD_SC_LEVEL_REWARD_DATA, level_reward_data(ctx))),
        23932 => Some((CMD_SC_LEVEL_REWARD_CLAIM, level_reward_claim(ctx))),
        23900 => Some((CMD_SC_PROFILE_FULL, profile_full(ctx))),
        23902 => Some((CMD_SC_PROFILE_QUERY, profile_query(body, ctx))),
        23904 => Some((CMD_SC_PROFILE_HEAD_ICON, profile_change(ctx, 0, body))),
        23906 => Some((CMD_SC_PROFILE_HEAD_FRAME, profile_change(ctx, 1, body))),
        23908 => Some((CMD_SC_PROFILE_TITLE, profile_change(ctx, 2, body))),
        23910 => Some((CMD_SC_PROFILE_DECORATION, profile_change(ctx, 3, body))),
        23912 => Some((CMD_SC_PROFILE_INTRO, profile_intro(body, ctx))),
        23914 => Some((CMD_SC_PROFILE_DISPLAY, profile_display(body, ctx))),
        20751 => Some((CMD_SC_SIGNIN_DATA, signin_data(body, ctx))),
        20753 => Some((CMD_SC_SIGNIN_REWARD, signin_reward(body, ctx))),
        20850 => Some((CMD_SC_SIGN_GIFT_LIST, sign_gift_list(ctx))),
        20852 => Some((CMD_SC_SIGN_GIFT_CLAIM, sign_gift_claim(body, ctx))),
        _ => crate::systems_extras::handle(cmd, body, ctx),
    }
}

fn put_packed_u32(out: &mut Vec<u8>, field: u32, vals: &[u32]) {
    if vals.is_empty() {
        return;
    }
    let mut b = Vec::new();
    for &v in vals {
        put_varint(&mut b, v as u64);
    }
    put_bytes_field_always(out, field, &b);
}

fn put_item_id_count(out: &mut Vec<u8>, field: u32, items: &[(u32, u32)]) {
    for &(id, cnt) in items {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        put_varint_field(&mut e, 2, cnt as u64);
        put_bytes_field_always(out, field, &e);
    }
}

// ---------------------------------------------------------------------------
// Player level rewards
// ---------------------------------------------------------------------------

fn milestone_levels() -> Vec<u32> {
    let mut out = Vec::new();
    if let Some(pt) = pg::tables() {
        for (_k, row) in pt.columns("world_level") {
            let need = u32v(row, "require_team_level");
            if need > 0 {
                out.push(need);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn level_reward_data(ctx: &mut Ctx) -> Vec<u8> {
    let Some(pt) = pg::tables() else { return Vec::new() };
    let team_level = ctx.state.team_level.max(1);
    let max_level = pt.max_team_level();
    let milestones = milestone_levels();
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for lv in 1..=max_level {
        let mut n = Vec::new();
        put_varint_field(&mut n, 1, lv as u64);
        if milestones.contains(&lv) {
            put_varint_field(&mut n, 2, 1);
        }
        let state = if ctx.state.claimed_levels.contains(&lv) {
            3
        } else if lv <= team_level {
            2
        } else {
            1
        };
        put_varint_field(&mut n, 3, state);
        put_bytes_field_always(&mut out, 2, &n);
    }
    out
}

fn level_reward_claim(ctx: &mut Ctx) -> Vec<u8> {
    let Some(pt) = pg::tables() else { return Vec::new() };
    let team_level = ctx.state.team_level.max(1);
    let mut claim: Vec<u32> = Vec::new();
    for lv in 1..=team_level {
        if !ctx.state.claimed_levels.contains(&lv) {
            claim.push(lv);
        }
    }
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    if claim.is_empty() {
        return reply;
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    for &lv in &claim {
        let drop_id = pt
            .team_level(lv)
            .map(|r| pg::json_u32(r.get("reward_drop"), 0))
            .filter(|&v| v != 0)
            .unwrap_or(99_011_000 + lv);
        let mut got = gp::drop_items(drop_id);
        if got.is_empty() {
            // Reward drop rows may hold direct items in the progression data.
            if let Some(v) = pt.get("level_rewards", lv) {
                got = row_items(v, &["AwardList"], &["AwardCount"]);
            }
        }
        for (id, cnt) in got {
            if let Some(slot) = rewards.iter_mut().find(|(i, _)| *i == id) {
                slot.1 = slot.1.saturating_add(cnt);
            } else {
                rewards.push((id, cnt));
            }
        }
        st.claimed_levels.push(lv);
    }
    let mut frames = Vec::new();
    if !rewards.is_empty() {
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 112, 1, &mut frames);
    }
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut packed = Vec::new();
    for &lv in &claim {
        put_varint(&mut packed, lv as u64);
    }
    put_bytes_field_always(&mut reply, 2, &packed);
    let _ = put_packed_u32;
    reply
}

// ---------------------------------------------------------------------------
// Sign-in activities
// ---------------------------------------------------------------------------

/// `ENM_TEXT_SIGNIN_ACTIVITY_ID_INVALID` from comm_macro.proto: activity id has
/// no authored sign-in reward table rows.
const SIGNIN_ACTIVITY_ID_INVALID: u64 = 3205;

/// Both SC_SignIn_Activity_Data (20752) and SC_SignIn_Activity_Reward (20754)
/// carry `int32 result = 1`. Reject an unknown activity id directly, without
/// writing state or emitting frames.
fn signin_invalid_activity() -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, SIGNIN_ACTIVITY_ID_INVALID);
    b
}

fn signin_table(activity_id: u32) -> Vec<(u32, Vec<(u32, u32)>)> {
    let mut rows: Vec<(u32, Vec<(u32, u32)>)> = Vec::new();
    if let Some(g) = gp::tables() {
        for (_k, r) in g.rows("p_signinactivityrewardtable") {
            if u32v(r, "ActivityID") == activity_id {
                rows.push((u32v(r, "Day"), row_items(r, &[], &[])));
            }
        }
    }
    rows.sort_by_key(|(d, _)| *d);
    rows
}

fn ensure_signed(entry: &mut SigninState, max_day: u32) {
    let today = gp::day_key();
    if entry.activity_id == 0 {
        entry.activity_id = entry.activity_id.max(0);
    }
    if entry.signed_day == 0 {
        entry.signed_day = 1.min(max_day.max(1));
        entry.last_sign_day = today;
        return;
    }
    if entry.last_sign_day != today && entry.signed_day < max_day {
        entry.signed_day += 1;
        entry.last_sign_day = today;
    }
}

fn signin_payload(ctx: &Ctx, activity_id: u32, st: &State) -> Vec<u8> {
    let rows = signin_table(activity_id);
    let max_day = rows.iter().map(|(d, _)| *d).max().unwrap_or(7);
    let mut entry = st
        .activity
        .signed_in
        .get(&activity_id.to_string())
        .cloned()
        .unwrap_or_default();
    ensure_signed(&mut entry, max_day);
    let mut data = Vec::new();
    put_varint_field(&mut data, 1, activity_id as u64);
    for (day, _) in &rows {
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, *day as u64);
        if *day <= entry.signed_day {
            put_varint_field(&mut d, 2, 1);
        }
        if entry.claimed_days.contains(day) {
            put_varint_field(&mut d, 3, 1);
        }
        put_bytes_field_always(&mut data, 2, &d);
    }
    for (day, items) in &rows {
        let mut c = Vec::new();
        put_varint_field(&mut c, 1, *day as u64);
        put_item_id_count(&mut c, 2, items);
        put_bytes_field_always(&mut data, 3, &c);
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_bytes_field_always(&mut out, 2, &data);
    let _ = ctx;
    out
}

fn signin_data(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let activity = field_varint(&f, 1).unwrap_or(1001) as u32;
    let rows = signin_table(activity);
    if rows.is_empty() {
        return signin_invalid_activity();
    }
    let max_day = rows.iter().map(|(d, _)| *d).max().unwrap_or(7);
    let mut st = ctx.state.clone();
    // Auto-sign the current day and persist it. Reuse signin_payload's rule.
    let mut entry = st
        .activity
        .signed_in
        .get(&activity.to_string())
        .cloned()
        .unwrap_or_default();
    entry.activity_id = activity;
    let before = (entry.signed_day, entry.last_sign_day.clone());
    ensure_signed(&mut entry, max_day);
    if (entry.signed_day, &entry.last_sign_day) != (before.0, &before.1) {
        st.activity.signed_in.insert(activity.to_string(), entry);
        if let Err(_) = st.save(ctx.data_dir, ctx.account) {
            return Vec::new();
        }
        *ctx.state = st.clone();
    }
    signin_payload(ctx, activity, &st)
}

fn signin_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let activity = field_varint(&f, 1).unwrap_or(1001) as u32;
    let rows = signin_table(activity);
    if rows.is_empty() {
        return signin_invalid_activity();
    }
    let max_day = rows.iter().map(|(d, _)| *d).max().unwrap_or(7);
    let mut st = ctx.state.clone();
    let mut entry = st
        .activity
        .signed_in
        .get(&activity.to_string())
        .cloned()
        .unwrap_or_default();
    entry.activity_id = activity;
    ensure_signed(&mut entry, max_day);
    let mut claim_days: Vec<u32> = Vec::new();
    for (day, _) in &rows {
        if *day <= entry.signed_day && !entry.claimed_days.contains(day) {
            claim_days.push(*day);
        }
    }
    if claim_days.is_empty() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        put_varint_field(&mut b, 2, activity as u64);
        return b;
    }
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    for (day, items) in &rows {
        if claim_days.contains(day) {
            for &(id, cnt) in items {
                if let Some(slot) = rewards.iter_mut().find(|(i, _)| *i == id) {
                    slot.1 = slot.1.saturating_add(cnt);
                } else {
                    rewards.push((id, cnt));
                }
            }
            entry.claimed_days.push(*day);
        }
    }
    let highest = *claim_days.iter().max().unwrap_or(&1);
    st.activity.signed_in.insert(activity.to_string(), entry);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 32, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, activity as u64);
    put_varint_field(&mut b, 3, highest as u64);
    put_item_id_count(&mut b, 4, &rewards);
    b
}

// ---------------------------------------------------------------------------
// Cumulative sign gift
// ---------------------------------------------------------------------------

fn sign_gift_info(g: &gp::Gameplay, gift_id: u32, st: &State) -> Vec<u8> {
    let Some(row) = g.row("p_cumulativesigngifttable", gift_id) else { return Vec::new() };
    let state = st
        .activity
        .sign_gifts
        .get(&gift_id.to_string())
        .cloned()
        .unwrap_or_default();
    let mut rewards: Vec<(u32, Vec<(u32, u32)>)> = Vec::new();
    for (_k, r) in g.rows("p_cumulativesigngiftrewardtable") {
        if u32v(r, "GiftID") == gift_id {
            rewards.push((u32v(r, "Day"), row_items(r, &[], &[])));
        }
    }
    rewards.sort_by_key(|(d, _)| *d);
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, gift_id as u64);
    for k in ["OnShelfTime", "PurchaseEndTime", "TakeDownTime"] {
        let s = crate::systems::strv(row, k);
        if !s.is_empty() {
            let ts = gp::ts_to_secs(s);
            if ts != 0 {
                let field = match k {
                    "OnShelfTime" => 2,
                    "PurchaseEndTime" => 3,
                    _ => 4,
                };
                put_varint_field(&mut b, field, ts);
            }
        }
    }
    if state.purchased {
        put_varint_field(&mut b, 5, 1);
        if state.purchase_time != 0 {
            put_varint_field(&mut b, 6, state.purchase_time);
        }
    }
    let total_days = {
        let mut m = 0;
        for s in st.activity.signed_in.values() {
            m = m.max(s.signed_day);
        }
        m.max(state.total_days)
    };
    if total_days > 0 {
        put_varint_field(&mut b, 7, total_days as u64);
    }
    for (day, items) in rewards {
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, day as u64);
        put_item_id_count(&mut d, 2, &items);
        if state.claimed_days.contains(&day) {
            put_varint_field(&mut d, 3, 1);
        }
        put_bytes_field_always(&mut b, 8, &d);
    }
    b
}

fn sign_gift_list(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let Some(g) = gp::tables() else { return out };
    let mut ids: Vec<u32> = g
        .rows("p_cumulativesigngifttable")
        .iter()
        .filter_map(|(k, _)| k.parse().ok())
        .collect();
    ids.sort();
    for id in ids {
        let info = sign_gift_info(g, id, ctx.state);
        if !info.is_empty() {
            put_bytes_field_always(&mut out, 2, &info);
        }
    }
    out
}

fn sign_gift_claim(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let gift_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    if g.row("p_cumulativesigngifttable", gift_id).is_none() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    let mut st = ctx.state.clone();
    let mut entry = st
        .activity
        .sign_gifts
        .get(&gift_id.to_string())
        .cloned()
        .unwrap_or_default();
    // SC_Sign_Gift_Deliver_Ntf marks the purchase delivery and the client only
    // offers/requests claims for a purchased gift (SignGiftInfo.purchased).
    // Reject unpurchased claims before computing or committing any reward.
    if !entry.purchased {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        put_bytes_field_always(&mut b, 2, &sign_gift_info(g, gift_id, &st));
        return b;
    }
    let total_days = st.activity.signed_in.values().map(|s| s.signed_day).max().unwrap_or(0).max(entry.total_days);
    entry.total_days = total_days;
    let mut got: Vec<(u32, u32)> = Vec::new();
    for (_k, r) in g.rows("p_cumulativesigngiftrewardtable") {
        if u32v(r, "GiftID") == gift_id {
            let day = u32v(r, "Day");
            if day <= total_days && !entry.claimed_days.contains(&day) {
                for (id, cnt) in row_items(r, &[], &[]) {
                    if let Some(slot) = got.iter_mut().find(|(i, _)| *i == id) {
                        slot.1 = slot.1.saturating_add(cnt);
                    } else {
                        got.push((id, cnt));
                    }
                }
                entry.claimed_days.push(day);
            }
        }
    }
    if got.is_empty() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        put_bytes_field_always(&mut b, 2, &sign_gift_info(g, gift_id, &st));
        return b;
    }
    st.activity.sign_gifts.insert(gift_id.to_string(), entry);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &got, 32, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &sign_gift_info(g, gift_id, ctx.state));
    put_item_id_count(&mut b, 3, &got);
    b
}

// ---------------------------------------------------------------------------
// Profile
// ---------------------------------------------------------------------------

fn profile_state(ctx: &mut Ctx) -> pg::ProfileState {
    let mut p = ctx.state.profile.clone();
    if p.head_icon_id == 0 {
        p.head_icon_id = 22_210_001;
    }
    if p.head_frame_id == 0 {
        p.head_frame_id = 22_220_001;
    }
    if p.decoration_id == 0 {
        p.decoration_id = 22_240_001;
    }
    if p.unlocked_heads.is_empty() {
        p.unlocked_heads = vec![22_210_001, 22_210_002, 22_210_003, 22_210_004];
    }
    if p.unlocked_frames.is_empty() {
        p.unlocked_frames = vec![22_220_001];
    }
    if p.unlocked_decos.is_empty() {
        p.unlocked_decos = vec![22_240_001];
    }
    p
}

fn display_brief(ctx: &Ctx, inst: u64) -> Option<Vec<u8>> {
    let cid = proto::owned_character_id(inst)?;
    if !ctx.roster.contains(&cid) {
        return None;
    }
    let cs = ctx.state.char_get(inst);
    let constellation = ctx
        .state
        .constellation
        .activated
        .get(&cid.to_string())
        .map(|v| v.len() as u32)
        .unwrap_or(0);
    let mut d = Vec::new();
    put_varint_field(&mut d, 1, inst);
    put_varint_field(&mut d, 2, cid as u64);
    put_varint_field(&mut d, 3, cs.map(|c| c.level.max(1)).unwrap_or(1) as u64);
    if constellation > 0 {
        put_varint_field(&mut d, 4, constellation as u64);
    }
    if let Some(c) = cs {
        if c.skin_id != 0 {
            put_varint_field(&mut d, 5, c.skin_id as u64);
        }
    }
    Some(d)
}

fn display_insts(ctx: &Ctx, prof: &pg::ProfileState) -> Vec<u64> {
    let mut out: Vec<u64> = prof.display_chars.iter().copied().filter(|i| display_brief(ctx, *i).is_some()).collect();
    if out.is_empty() {
        for &cid in ctx.roster.iter().take(3) {
            out.push(proto::owned_inst_id(cid));
        }
    }
    out
}

fn profile_data(ctx: &mut Ctx) -> Vec<u8> {
    let prof = profile_state(ctx);
    let pt = pg::tables();
    let low = 0u32;
    let mid = 0u32;
    let high = 0u32;
    let _ = pt;
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, ctx.role_id);
    if !ctx.role_name.is_empty() {
        put_bytes_field_always(&mut b, 2, &ctx.role_name);
    }
    put_varint_field(&mut b, 3, 34407);
    put_varint_field(&mut b, 4, ctx.state.team_level.max(1) as u64);
    put_varint_field(&mut b, 5, prof.head_icon_id as u64);
    put_varint_field(&mut b, 6, prof.head_frame_id as u64);
    if prof.title_id != 0 {
        put_varint_field(&mut b, 7, prof.title_id as u64);
    }
    put_varint_field(&mut b, 8, prof.decoration_id as u64);
    if !prof.introduction.is_empty() {
        put_bytes_field_always(&mut b, 9, prof.introduction.as_bytes());
    }
    for inst in display_insts(ctx, &prof) {
        if let Some(d) = display_brief(ctx, inst) {
            put_bytes_field_always(&mut b, 10, &d);
        }
    }
    if prof.show_progress {
        put_varint_field(&mut b, 11, 1);
    }
    put_varint_field(&mut b, 12, ctx.state.world_level_max.max(1) as u64);
    put_varint_field(&mut b, 13, ctx.roster.len() as u64);
    let motive_unique: std::collections::BTreeSet<u32> = ctx.state.motives.values().map(|m| m.motive_id).collect();
    put_varint_field(&mut b, 14, motive_unique.len() as u64);
    put_varint_field(&mut b, 15, ctx.state.intel.level.max(1) as u64);
    put_varint_field(&mut b, 16, ctx.state.house.level.max(1) as u64);
    put_varint_field(&mut b, 17, low as u64);
    put_varint_field(&mut b, 18, mid as u64);
    put_varint_field(&mut b, 19, high as u64);
    if ctx.role_gender != 0 {
        put_varint_field(&mut b, 22, ctx.role_gender);
    }
    b
}

fn profile_full(ctx: &mut Ctx) -> Vec<u8> {
    let prof = profile_state(ctx);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_bytes_field_always(&mut out, 2, &profile_data(ctx));
    let mut heads: Vec<u32> = prof.unlocked_heads.iter().map(|&v| v as u32).collect();
    heads.sort();
    put_packed_u32(&mut out, 4, &heads);
    let mut frames: Vec<u32> = prof.unlocked_frames.iter().map(|&v| v as u32).collect();
    frames.sort();
    put_packed_u32(&mut out, 5, &frames);
    let mut titles: Vec<u32> = prof.unlocked_titles.iter().map(|&v| v as u32).collect();
    titles.sort();
    put_packed_u32(&mut out, 6, &titles);
    let mut decos: Vec<u32> = prof.unlocked_decos.iter().map(|&v| v as u32).collect();
    decos.sort();
    put_packed_u32(&mut out, 7, &decos);
    out
}

fn profile_query(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut uids: Vec<u64> = Vec::new();
    for fl in &f {
        match fl {
            Field::Varint(1, v) => uids.push(*v),
            Field::Bytes(1, b) => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    uids.push(v);
                }
            }
            _ => {}
        }
    }
    if uids.is_empty() {
        uids.push(ctx.role_id);
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for uid in uids {
        let mut entry = Vec::new();
        if uid == ctx.role_id {
            put_varint_field(&mut entry, 1, 0);
            put_bytes_field_always(&mut entry, 2, &profile_data(ctx));
        } else {
            put_varint_field(&mut entry, 1, 1);
        }
        put_bytes_field_always(&mut out, 2, &entry);
    }
    out
}

fn profile_change(ctx: &mut Ctx, kind: u8, body: &[u8]) -> Vec<u8> {
    let f = parse_fields(body);
    let id = field_varint(&f, 1).unwrap_or(0) as i32;
    let mut st = ctx.state.clone();
    let mut p = profile_state(ctx);
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    match kind {
        0 => {
            if !p.unlocked_heads.contains(&id) {
                put_varint_field(&mut reply, 2, p.head_icon_id as u64);
                return reply;
            }
            p.head_icon_id = id;
            put_varint_field(&mut reply, 2, id as u64);
        }
        1 => {
            if !p.unlocked_frames.contains(&id) {
                put_varint_field(&mut reply, 2, p.head_frame_id as u64);
                return reply;
            }
            p.head_frame_id = id;
            put_varint_field(&mut reply, 2, id as u64);
        }
        2 => {
            if id != 0 && !p.unlocked_titles.contains(&id) {
                put_varint_field(&mut reply, 2, p.title_id as u64);
                return reply;
            }
            p.title_id = id;
            put_varint_field(&mut reply, 2, id as u64);
        }
        _ => {
            if !p.unlocked_decos.contains(&id) {
                put_varint_field(&mut reply, 2, p.decoration_id as u64);
                return reply;
            }
            p.decoration_id = id;
            put_varint_field(&mut reply, 2, id as u64);
        }
    }
    st.profile = p;
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    reply
}

fn profile_intro(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let text = field_bytes(&f, 1).unwrap_or(b"").to_vec();
    if text.len() > 256 {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    let mut st = ctx.state.clone();
    let mut p = profile_state(ctx);
    p.introduction = String::from_utf8_lossy(&text).to_string();
    st.profile = p;
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &text);
    b
}

fn profile_display(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut insts: Vec<u64> = Vec::new();
    for fl in &f {
        match fl {
            Field::Varint(1, v) => insts.push(*v),
            Field::Bytes(1, b) => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    insts.push(v);
                }
            }
            _ => {}
        }
    }
    if insts.len() > 3 {
        insts.truncate(3);
    }
    for &i in &insts {
        if display_brief(ctx, i).is_none() {
            return Vec::new();
        }
    }
    let mut st = ctx.state.clone();
    let mut p = profile_state(ctx);
    p.display_chars = insts.clone();
    st.profile = p;
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for i in insts {
        if let Some(d) = display_brief(ctx, i) {
            put_bytes_field_always(&mut b, 2, &d);
        }
    }
    b
}

// Keep imports used while systems grow.
#[allow(dead_code)]
fn _unused(_: Option<ActivityTaskState>, _: Option<SignGiftState>, _: Option<BTreeMap<String, Value>>, _: Option<&Value>, _: fn(&Value)->u32) {
    let _ = listv;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progression::SigninState;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn ensure_tables() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if pg::tables().is_none() {
            assert!(dir.join("progression.json").exists(), "data/progression.json missing");
            assert!(pg::init(&dir), "progression tables failed to load");
        }
        if gp::tables().is_none() {
            assert!(dir.join("gameplay.json").exists(), "data/gameplay.json missing");
            assert!(crate::systems::init(&dir), "gameplay tables failed to load");
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_signgift_{tag}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
        fn new(tag: &str, state: State) -> Self {
            let dir = temp_dir(tag);
            let account = format!("sg_{tag}");
            state.save(&dir, &account).unwrap();
            pg::save_bag(&dir, &account, &[]).unwrap();
            pg::save_roster_file(&dir, &account, &[]).unwrap();
            TestEnv {
                dir,
                account,
                state,
                items: Vec::new(),
                roster: Vec::new(),
                extra: Vec::new(),
            }
        }

        fn send(&mut self, cmd: u32, body: &[u8]) -> (u32, Vec<u8>) {
            let task_state: Option<crate::tasks::TaskState> = None;
            let mut extra = Vec::new();
            let (rcmd, resp) = {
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
            (rcmd, resp)
        }
    }

    fn gift_body(gift_id: u64) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, gift_id);
        b
    }

    fn result_of(resp: &[u8]) -> u64 {
        field_varint(&parse_fields(resp), 1).unwrap_or(0)
    }

    fn got_items(resp: &[u8]) -> Vec<(u32, u32)> {
        let f = parse_fields(resp);
        let mut out = Vec::new();
        for fl in &f {
            if let Field::Bytes(3, b) = fl {
                let e = parse_fields(b);
                let id = field_varint(&e, 1).unwrap_or(0) as u32;
                let cnt = field_varint(&e, 2).unwrap_or(0) as u32;
                if id != 0 && cnt != 0 {
                    out.push((id, cnt));
                }
            }
        }
        out
    }

    fn signed_day(day: u32) -> State {
        let mut st = State::default();
        let mut si = SigninState::default();
        si.activity_id = 1001;
        si.signed_day = day;
        si.last_sign_day = gp::day_key();
        st.activity.signed_in.insert("1001".to_string(), si);
        st
    }

    fn signin_body(activity_id: u64) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, activity_id);
        b
    }

    #[test]
    fn signin_data_unknown_activity_returns_invalid_id_error_without_side_effects() {
        ensure_tables();
        for unknown in [9999u64, 424242u64] {
            assert!(signin_table(unknown as u32).is_empty(), "fixture id must be unknown");
            let mut env = TestEnv::new(&format!("signin_data_invalid_{unknown}"), State::default());
            let before = (
                std::fs::read(pg::state_file(&env.dir, &env.account)).unwrap(),
                std::fs::read(env.dir.join(crate::progress::Progress::file_for(&env.account))).unwrap(),
            );

            let (cmd, resp) = env.send(20751, &signin_body(unknown));
            assert_eq!(cmd, CMD_SC_SIGNIN_DATA, "direct reply to an invalid sign-in query");
            assert_eq!(result_of(&resp), 3205, "ENM_TEXT_SIGNIN_ACTIVITY_ID_INVALID");
            let fields = parse_fields(&resp);
            assert_eq!(fields.len(), 1, "error reply carries only the result field");
            assert!(field_bytes(&fields, 2).is_none(), "invalid activity must not carry activity_data");
            assert!(env.items.is_empty(), "no bag items may be granted");
            assert!(env.state.motives.is_empty(), "no motives may be granted");
            assert!(env.state.activity.signed_in.is_empty(), "no sign-in state may be recorded");
            assert!(env.extra.is_empty(), "no frames may be emitted");

            let after = (
                std::fs::read(pg::state_file(&env.dir, &env.account)).unwrap(),
                std::fs::read(env.dir.join(crate::progress::Progress::file_for(&env.account))).unwrap(),
            );
            assert_eq!(before, after, "invalid sign-in query must not write state or bag");

            let (_, resp2) = env.send(20751, &signin_body(unknown));
            assert_eq!(result_of(&resp2), 3205);
            assert!(env.extra.is_empty());
        }
    }

    #[test]
    fn signin_reward_unknown_activity_returns_invalid_id_error_without_claim() {
        ensure_tables();
        for unknown in [9999u64, 424242u64] {
            assert!(signin_table(unknown as u32).is_empty(), "fixture id must be unknown");
            // A known ledger at day 3 would have a claimable day if the invalid
            // id were silently treated as the default activity 1001.
            let mut env = TestEnv::new(&format!("signin_reward_invalid_{unknown}"), signed_day(3));
            let before = (
                std::fs::read(pg::state_file(&env.dir, &env.account)).unwrap(),
                std::fs::read(env.dir.join(crate::progress::Progress::file_for(&env.account))).unwrap(),
            );

            let (cmd, resp) = env.send(20753, &signin_body(unknown));
            assert_eq!(cmd, CMD_SC_SIGNIN_REWARD, "direct reply to an invalid sign-in claim");
            assert_eq!(result_of(&resp), 3205, "ENM_TEXT_SIGNIN_ACTIVITY_ID_INVALID");
            let fields = parse_fields(&resp);
            assert_eq!(fields.len(), 1, "error reply carries only the result field");
            assert!(
                fields.iter().all(|fl| !matches!(fl, Field::Bytes(4, _))),
                "no reward_items may be returned"
            );
            assert!(env.items.is_empty(), "no bag items may be granted");
            assert!(env.state.motives.is_empty(), "no motives may be granted");
            assert!(env.extra.is_empty(), "no frames may be emitted");

            let ledger = env.state.activity.signed_in.get("1001").expect("known ledger untouched");
            assert_eq!(ledger.signed_day, 3);
            assert!(ledger.claimed_days.is_empty());
            assert_eq!(env.state.activity.signed_in.len(), 1, "no ledger row for invalid activity");

            let after = (
                std::fs::read(pg::state_file(&env.dir, &env.account)).unwrap(),
                std::fs::read(env.dir.join(crate::progress::Progress::file_for(&env.account))).unwrap(),
            );
            assert_eq!(before, after, "invalid sign-in claim must not write state or bag");

            let (_, resp2) = env.send(20753, &signin_body(unknown));
            assert_eq!(result_of(&resp2), 3205);
            assert!(env.items.is_empty() && env.extra.is_empty());
        }
    }

    #[test]
    fn unpurchased_sign_gift_claim_is_rejected_before_commit() {
        ensure_tables();
        // Three signed days would unlock every authored reward row, but the
        // cumulative sign gift is a purchased entitlement.
        let mut env = TestEnv::new("unpurchased", signed_day(3));
        let before = (
            std::fs::read(pg::state_file(&env.dir, &env.account)).unwrap(),
            std::fs::read(env.dir.join(crate::progress::Progress::file_for(&env.account))).unwrap(),
        );

        let (cmd, resp) = env.send(20852, &gift_body(1001));
        assert_eq!(cmd, CMD_SC_SIGN_GIFT_CLAIM);
        assert_eq!(result_of(&resp), 4, "unpurchased gift must not be claimable");
        let f = parse_fields(&resp);
        assert!(field_bytes(&f, 2).is_some(), "rejection still carries gift info");
        assert!(field_bytes(&f, 2).map(|g| field_varint(&parse_fields(g), 5).unwrap_or(0)).unwrap_or(1) == 0);
        assert!(got_items(&resp).is_empty());
        assert!(env.items.is_empty(), "no bag items may be granted");
        assert!(env.state.motives.is_empty(), "no motives may be granted");
        assert!(env.extra.is_empty(), "no reward frames may be emitted");
        assert!(env.state.activity.sign_gifts.is_empty(), "claim ledger untouched");

        let after = (
            std::fs::read(pg::state_file(&env.dir, &env.account)).unwrap(),
            std::fs::read(env.dir.join(crate::progress::Progress::file_for(&env.account))).unwrap(),
        );
        assert_eq!(before, after, "rejected claim must not write state or bag");

        let (_, resp2) = env.send(20852, &gift_body(1001));
        assert_eq!(result_of(&resp2), 4);
        assert!(env.items.is_empty() && env.state.motives.is_empty());
    }

    #[test]
    fn purchased_sign_gift_claim_grants_once_and_persists() {
        ensure_tables();
        // Post-entitlement fixture only: the gift starts already purchased
        // (gift.purchased = true). This exercises the claim path after
        // entitlement; no local fiat payment or fulfillment is simulated.
        let mut st = signed_day(1);
        let mut gift = SignGiftState::default();
        gift.purchased = true;
        gift.purchase_time = 1;
        gift.total_days = 1;
        st.activity.sign_gifts.insert("1001".to_string(), gift);
        let mut env = TestEnv::new("purchased", st);

        let (cmd, resp) = env.send(20852, &gift_body(1001));
        assert_eq!(cmd, CMD_SC_SIGN_GIFT_CLAIM);
        assert_eq!(result_of(&resp), 0);
        assert_eq!(got_items(&resp), vec![(12051001, 1), (12230001, 3)]);

        let f = parse_fields(&resp);
        let gf = parse_fields(field_bytes(&f, 2).expect("gift state"));
        assert_eq!(field_varint(&gf, 1), Some(1001));
        assert_eq!(field_varint(&gf, 5), Some(1), "purchased flag stays set");
        assert_eq!(field_varint(&gf, 7), Some(1), "total signed days");

        // 12051001 is a use_type 7 motive grant; 12230001 stays in the bag.
        assert_eq!(env.state.motives.len(), 1);
        assert_eq!(pg::bag_count(&env.items, 12230001), 3);
        assert_eq!(pg::bag_count(&env.items, 12051001), 0);

        let saved = State::load(&env.dir, &env.account).expect("persisted state");
        let saved_gift = saved.activity.sign_gifts.get("1001").expect("gift ledger");
        assert!(saved_gift.purchased);
        assert_eq!(saved_gift.claimed_days, vec![1]);

        // Repeating the claim must not duplicate rewards.
        let (_, resp2) = env.send(20852, &gift_body(1001));
        assert_eq!(result_of(&resp2), 4);
        assert!(got_items(&resp2).is_empty());
        assert_eq!(env.state.motives.len(), 1);
        assert_eq!(pg::bag_count(&env.items, 12230001), 3);
    }
}
