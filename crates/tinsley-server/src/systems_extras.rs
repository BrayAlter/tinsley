//! Gameplay system handlers: activities, daily missions, red points, limits,
//! settings and guide reads. All state lives in the account progression file.

use crate::progression::{self as pg, ActivityTaskState, DailyState, State};
use crate::progression_net::{self as pn, Ctx};
use crate::proto::{self, field_varint, parse_fields, put_bytes_field_always, put_varint, put_varint_field, Field};
use crate::systems::{self as gp, day_key, row_items, u32v};
use serde_json::Value;
use std::sync::OnceLock;

pub const CMD_SC_ACTIVITY_LIST: u32 = 21701;
pub const CMD_SC_DAILY_QUERY: u32 = 21151;
pub const CMD_SC_DAILY_ACTIVE_CLAIM: u32 = 21153;
pub const CMD_SC_DAILY_REWARD_CLAIM: u32 = 21155;
pub const CMD_SC_ACTIVITY_TASK_DATA: u32 = 23201;
pub const CMD_SC_ACTIVITY_TASK_REWARD: u32 = 23203;
pub const CMD_SC_ACTIVITY_TASK_CLAIM_ALL: u32 = 23205;
pub const CMD_SC_REDPOINT_LIST: u32 = 10741;
pub const CMD_SC_REDPOINT_READ: u32 = 10743;
pub const CMD_SC_LIMIT_GROUP: u32 = 21401;
pub const CMD_SC_SETTING: u32 = 21801;
pub const CMD_SC_SET_SETTING: u32 = 21803;
pub const CMD_SC_REDPOINT_NTF: u32 = 10744;

pub fn handle(cmd: u32, body: &[u8], ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    if let Some(r) = crate::systems_gacha::handle(cmd, body, ctx) {
        return Some(r);
    }
    match cmd {
        21700 => Some((CMD_SC_ACTIVITY_LIST, activity_list(ctx))),
        21704 => Some((21705, activity_unlock(body, ctx))),
        23200 => Some((CMD_SC_ACTIVITY_TASK_DATA, activity_task_data(body, ctx))),
        23202 => Some((CMD_SC_ACTIVITY_TASK_REWARD, activity_task_reward(body, ctx))),
        23204 => Some((CMD_SC_ACTIVITY_TASK_CLAIM_ALL, activity_task_claim_all(body, ctx))),
        21150 => Some((CMD_SC_DAILY_QUERY, daily_query(ctx))),
        21152 => Some((CMD_SC_DAILY_ACTIVE_CLAIM, daily_active_claim(ctx))),
        21154 => Some((CMD_SC_DAILY_REWARD_CLAIM, daily_reward_claim(ctx))),
        10740 => Some((CMD_SC_REDPOINT_LIST, redpoint_list(ctx))),
        10742 => Some((CMD_SC_REDPOINT_READ, redpoint_read(body, ctx))),
        21400 => Some((CMD_SC_LIMIT_GROUP, limit_group())),
        21800 => Some((CMD_SC_SETTING, setting_data())),
        21802 => Some((CMD_SC_SET_SETTING, set_setting(body, ctx))),
        21303 => Some((21304, read_guide(body, ctx))),
        24032 => Some((24033, friend_settings())),
        24034 => Some((24035, friend_update_setting(body, ctx))),
        _ => crate::systems_store::handle(cmd, body, ctx)
            .or_else(|| crate::systems_world::handle(cmd, body, ctx)),
    }
}

pub fn put_packed_u32(out: &mut Vec<u8>, field: u32, vals: &[u32]) {
    if vals.is_empty() {
        return;
    }
    let mut b = Vec::new();
    for &v in vals {
        put_varint(&mut b, v as u64);
    }
    put_bytes_field_always(out, field, &b);
}

pub fn put_item_id_count(out: &mut Vec<u8>, field: u32, items: &[(u32, u32)]) {
    for &(id, cnt) in items {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        put_varint_field(&mut e, 2, cnt as u64);
        put_bytes_field_always(out, field, &e);
    }
}

pub fn event_add(st: &mut State, subtype: u32, amount: u32) {
    let today = day_key();
    if st.activity.daily.day_key != today {
        st.activity.daily = DailyState { day_key: today, ..Default::default() };
    }
    *st.activity.daily.progress.entry(subtype.to_string()).or_insert(0) += amount;
}

pub fn event_value(st: &State, ctx: &Ctx, subtype: u32, _args: &[String]) -> u32 {
    match subtype {
        3 => st.team_level.max(1),
        21 => 1,
        9 => st.house.owned.len() as u32,
        44 => ctx
            .task_state
            .as_ref()
            .map(|t| t.finished.len() as u32 + st.side_tasks.values().filter(|x| !x.finished.is_empty()).count() as u32)
            .unwrap_or(0),
        11 => st.team_level.max(1),
        _ => st
            .activity
            .daily
            .progress
            .get(&subtype.to_string())
            .copied()
            .unwrap_or(0),
    }
}

fn row_progress(st: &State, ctx: &Ctx, row: &Value) -> u32 {
    let sub = u32v(row, "SubType");
    let need = u32v(row, "NeedCount").max(1);
    let args = gp::listv_str(row, "Args");
    event_value(st, ctx, sub, &args).min(need)
}

#[derive(Clone)]
struct ActivityCfg {
    activity_id: u32,
    activity_type: u32,
    start_time: u64,
    end_time: u64,
    sort_id: u32,
    show_level: u32,
    open_level: u32,
    lock_display: u32,
    permanent: bool,
    required_tasks: Vec<(u32, u32)>,
}

fn activity_cfgs() -> &'static Vec<ActivityCfg> {
    static CFG: OnceLock<Vec<ActivityCfg>> = OnceLock::new();
    CFG.get_or_init(|| {
        let path = gp::data_path("activity_list.json");
        let Ok(s) = std::fs::read_to_string(path) else { return Vec::new() };
        let Ok(v) = serde_json::from_str::<Value>(&s) else { return Vec::new() };
        let mut out = Vec::new();
        for a in v.get("activities").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            let required = a
                .get("open_required_tasks")
                .and_then(|x| x.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            let t = e.as_array()?;
                            Some((t.first()?.as_u64()? as u32, t.get(1)?.as_u64()? as u32))
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.push(ActivityCfg {
                activity_id: u32v(&a, "activity_id"),
                activity_type: u32v(&a, "activity_type"),
                start_time: a.get("start_time").and_then(|x| x.as_u64()).unwrap_or(0),
                end_time: a.get("end_time").and_then(|x| x.as_u64()).unwrap_or(0),
                sort_id: u32v(&a, "sort_id"),
                show_level: u32v(&a, "show_level"),
                open_level: u32v(&a, "open_level"),
                lock_display: u32v(&a, "lock_display"),
                permanent: a.get("permanent").and_then(|x| x.as_bool()).unwrap_or(false),
                required_tasks: required,
            });
        }
        out
    })
}

fn activity_state(st: &State, ctx: &Ctx, a: &ActivityCfg) -> u32 {
    let now = pg::now_secs();
    if !a.permanent {
        if a.start_time != 0 && now < a.start_time {
            return 2;
        }
        if a.end_time != 0 && now > a.end_time {
            return 5;
        }
    }
    if a.open_level > st.team_level.max(1) {
        return 1;
    }
    if !a.required_tasks.is_empty() {
        let finished: Vec<u32> = ctx
            .task_state
            .as_ref()
            .map(|t| t.finished.iter().map(|(id, _)| *id).collect())
            .unwrap_or_default();
        if !a.required_tasks.iter().all(|(tid, _)| finished.contains(tid)) {
            return 1;
        }
    }
    if st.activity.claimed.contains(&a.activity_id) {
        4
    } else {
        3
    }
}

fn encode_activity(a: &ActivityCfg, st: &State, ctx: &Ctx) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, a.activity_id as u64);
    put_varint_field(&mut b, 2, a.activity_type as u64);
    if a.start_time != 0 {
        put_varint_field(&mut b, 3, a.start_time);
    }
    if a.end_time != 0 {
        put_varint_field(&mut b, 4, a.end_time);
    }
    put_varint_field(&mut b, 5, activity_state(st, ctx, a) as u64);
    put_varint_field(&mut b, 6, a.sort_id as u64);
    if a.show_level != 0 {
        put_varint_field(&mut b, 7, a.show_level as u64);
    }
    if a.open_level != 0 {
        put_varint_field(&mut b, 8, a.open_level as u64);
    }
    for &(tid, ttype) in &a.required_tasks {
        let mut t = Vec::new();
        put_varint_field(&mut t, 1, tid as u64);
        put_varint_field(&mut t, 2, ttype as u64);
        put_bytes_field_always(&mut b, 9, &t);
    }
    put_bytes_field_always(&mut b, 10, &[]);
    put_bytes_field_always(&mut b, 12, &[]);
    if a.permanent {
        put_varint_field(&mut b, 15, 1);
    }
    if a.lock_display != 0 {
        put_varint_field(&mut b, 16, a.lock_display as u64);
    }
    b
}

fn activity_list(ctx: &mut Ctx) -> Vec<u8> {
    let mut infos = Vec::new();
    for a in activity_cfgs() {
        infos.push(encode_activity(a, &ctx.state, ctx));
    }
    let mut inner = Vec::new();
    for i in infos {
        put_bytes_field_always(&mut inner, 1, &i);
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_bytes_field_always(&mut out, 2, &inner);
    out
}

fn activity_unlock(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let aid = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(cfg) = activity_cfgs().iter().find(|a| a.activity_id == aid).cloned() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        put_varint_field(&mut b, 2, aid as u64);
        return b;
    };
    let st = ctx.state.clone();
    if activity_state(&st, ctx, &cfg) == 2 {
        let finished: Vec<u32> = ctx
            .task_state
            .as_ref()
            .map(|t| t.finished.iter().map(|(id, _)| *id).collect())
            .unwrap_or_default();
        if !cfg.required_tasks.iter().all(|(tid, _)| finished.contains(tid)) {
            let mut b = Vec::new();
            put_varint_field(&mut b, 1, 2);
            put_varint_field(&mut b, 2, aid as u64);
            return b;
        }
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, aid as u64);
    b
}

fn activity_group_for(aid: u32) -> u32 {
    gp::tables()
        .and_then(|g| g.rows_where("p_activitytaskgrouptable", "ActivityId", aid).first().copied())
        .map(|r| u32v(r, "ID"))
        .unwrap_or(0)
}

fn activity_tasks(aid: u32) -> Vec<(u32, Value)> {
    let group = activity_group_for(aid);
    if group == 0 {
        return Vec::new();
    }
    let mut rows: Vec<(u32, Value)> = gp::tables()
        .map(|g| {
            g.rows_where("p_activitytasktable", "GroupId", group)
                .into_iter()
                .map(|r| (u32v(r, "ID"), r.clone()))
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by_key(|(id, _)| *id);
    rows
}

fn task_state_for(st: &State, aid: u32) -> ActivityTaskState {
    st.activity.tasks.get(&aid.to_string()).cloned().unwrap_or_default()
}

fn task_row_progress(st: &State, ctx: &Ctx, aid: u32, task_id: u32, row: &Value) -> u32 {
    let saved = task_state_for(st, aid).progress.get(&task_id.to_string()).copied().unwrap_or(0) as u32;
    if saved > 0 {
        return saved.min(u32v(row, "NeedCount").max(1));
    }
    row_progress(st, ctx, row)
}

fn activity_task_data(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let aid = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, aid as u64);
    let state = task_state_for(&ctx.state, aid);
    let rows = activity_tasks(aid);
    for (tid, row) in rows.into_iter().rev() {
        let need = u32v(&row, "NeedCount").max(1);
        let prog = task_row_progress(&ctx.state, ctx, aid, tid, &row);
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, tid as u64);
        if prog > 0 {
            put_varint_field(&mut d, 2, prog as u64);
        }
        if prog >= need {
            put_varint_field(&mut d, 3, 1);
        }
        if state.claimed.contains(&tid) {
            put_varint_field(&mut d, 4, 1);
        }
        put_bytes_field_always(&mut out, 3, &d);
    }
    out
}

fn activity_task_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let task_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    put_varint_field(&mut reply, 2, task_id as u64);
    let Some(g) = gp::tables() else { put_varint_field(&mut reply, 1, 1); return reply };
    let Some(row) = g.row("p_activitytasktable", task_id).cloned() else {
        put_varint_field(&mut reply, 1, 1);
        return reply;
    };
    let aid = g
        .rows("p_activitytaskgrouptable")
        .iter()
        .find(|(_, r)| u32v(r, "ID") == u32v(&row, "GroupId"))
        .and_then(|(_, r)| r.get("ActivityId").and_then(|v| v.as_u64()))
        .unwrap_or(0) as u32;
    let need = u32v(&row, "NeedCount").max(1);
    let prog = task_row_progress(&ctx.state, ctx, aid, task_id, &row);
    if prog < need || task_state_for(&ctx.state, aid).claimed.contains(&task_id) {
        put_varint_field(&mut reply, 1, 4);
        return reply;
    }
    let rewards = row_items(&row, &["RewardList"], &["RewardCount"]);
    let mut st = ctx.state.clone();
    let mut entry = st.activity.tasks.get(&aid.to_string()).cloned().unwrap_or_default();
    entry.claimed.push(task_id);
    st.activity.tasks.insert(aid.to_string(), entry);
    let Some(pt) = pg::tables() else { return reply };
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    if !rewards.is_empty() {
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 16, 1, &mut frames);
    }
    if !pn::commit(ctx, st, items, roster, frames, true) {
        put_varint_field(&mut reply, 1, 1);
        return reply;
    }
    put_item_id_count(&mut reply, 3, &rewards);
    reply
}

fn activity_task_claim_all(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let aid = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut claim = Vec::new();
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    let state = task_state_for(&ctx.state, aid);
    for (tid, row) in activity_tasks(aid) {
        let need = u32v(&row, "NeedCount").max(1);
        if task_row_progress(&ctx.state, ctx, aid, tid, &row) >= need && !state.claimed.contains(&tid) {
            claim.push(tid);
            for (id, cnt) in row_items(&row, &["RewardList"], &["RewardCount"]) {
                if let Some(slot) = rewards.iter_mut().find(|(i, _)| *i == id) {
                    slot.1 = slot.1.saturating_add(cnt);
                } else {
                    rewards.push((id, cnt));
                }
            }
        }
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, aid as u64);
    put_packed_u32(&mut out, 3, &claim);
    if claim.is_empty() {
        return out;
    }
    let mut st = ctx.state.clone();
    let mut entry = state;
    entry.claimed.extend(claim.iter().copied());
    st.activity.tasks.insert(aid.to_string(), entry);
    let Some(pt) = pg::tables() else { return out };
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 16, 1, &mut frames);
    let _ = pn::commit(ctx, st, items, roster, frames, true);
    out
}

fn daily_state(ctx: &Ctx) -> DailyState {
    let today = day_key();
    let mut d = ctx.state.activity.daily.clone();
    if d.day_key != today {
        d = DailyState { day_key: today, ..Default::default() };
    }
    d
}

fn encode_daily_data(ctx: &Ctx, d: &DailyState) -> Vec<u8> {
    let mut data = Vec::new();
    if d.active_point != 0 {
        put_varint_field(&mut data, 1, d.active_point as u64);
    }
    let mut ml = Vec::new();
    if let Some(g) = gp::tables() {
        let mut rows: Vec<(u32, Value)> = g
            .rows("p_dailymissiontable")
            .into_iter()
            .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
            .collect();
        rows.sort_by_key(|(id, _)| *id);
        for (id, row) in rows.into_iter().rev() {
            let prog = row_progress(&ctx.state, ctx, &row);
            let mut item = Vec::new();
            put_varint_field(&mut item, 1, id as u64);
            if prog > 0 {
                put_varint_field(&mut item, 2, prog as u64);
            }
            if d.claimed_missions.contains(&id) {
                put_varint_field(&mut item, 3, 1);
            }
            put_bytes_field_always(&mut ml, 1, &item);
        }
    }
    put_bytes_field_always(&mut data, 2, &ml);
    let mut rd = Vec::new();
    put_packed_u32(&mut rd, 1, &d.claimed_rewards);
    put_bytes_field_always(&mut data, 3, &rd);
    data
}

fn daily_query(ctx: &mut Ctx) -> Vec<u8> {
    let d = daily_state(ctx);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_bytes_field_always(&mut out, 2, &encode_daily_data(ctx, &d));
    out
}

fn daily_active_claim(ctx: &mut Ctx) -> Vec<u8> {
    let mut st = ctx.state.clone();
    let mut d = daily_state(ctx);
    let Some(g) = gp::tables() else { return Vec::new() };
    let mut claimed_items: Vec<Vec<u8>> = Vec::new();
    let mut added = 0u32;
    let mut rows: Vec<(u32, Value)> = g
        .rows("p_dailymissiontable")
        .into_iter()
        .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    for (id, row) in rows {
        let need = u32v(&row, "NeedCount").max(1);
        let prog = row_progress(&ctx.state, ctx, &row);
        if prog >= need && !d.claimed_missions.contains(&id) {
            d.claimed_missions.push(id);
            added = added.saturating_add(u32v(&row, "ActivePoint"));
            let mut item = Vec::new();
            put_varint_field(&mut item, 1, id as u64);
            put_varint_field(&mut item, 2, prog as u64);
            put_varint_field(&mut item, 3, 1);
            claimed_items.push(item);
        }
    }
    d.active_point = d.active_point.saturating_add(added);
    st.activity.daily = d.clone();
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, d.active_point as u64);
    for item in claimed_items {
        put_bytes_field_always(&mut out, 3, &item);
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if pn::commit(ctx, st, items, roster, Vec::new(), false) {
        let mut ntf = Vec::new();
        put_bytes_field_always(&mut ntf, 1, &encode_daily_data(ctx, &d));
        ctx.extra.push((21156, ntf));
    } else {
        put_varint_field(&mut out, 1, 1);
    }
    out
}

fn daily_reward_claim(ctx: &mut Ctx) -> Vec<u8> {
    let mut st = ctx.state.clone();
    let mut d = daily_state(ctx);
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    let mut rows: Vec<(u32, Value)> = g
        .rows("p_dailymissionrewardtable")
        .into_iter()
        .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    for (id, row) in rows {
        let need = u32v(&row, "NeedActivePoint");
        if d.active_point >= need && !d.claimed_rewards.contains(&id) {
            for (iid, cnt) in row_items(&row, &[], &[]) {
                if let Some(slot) = rewards.iter_mut().find(|(i, _)| *i == iid) {
                    slot.1 = slot.1.saturating_add(cnt);
                } else {
                    rewards.push((iid, cnt));
                }
            }
            d.claimed_rewards.push(id);
        }
    }
    if rewards.is_empty() {
        let mut out = Vec::new();
        put_varint_field(&mut out, 1, 4);
        return out;
    }
    st.activity.daily = d.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 1, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        let mut out = Vec::new();
        put_varint_field(&mut out, 1, 1);
        return out;
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut rd = Vec::new();
    put_packed_u32(&mut rd, 1, &d.claimed_rewards);
    put_bytes_field_always(&mut out, 2, &rd);
    out
}

/// Current state-driven red-dot set. Static points are leaf ids with no
/// business id (mail 2002, achievements 2004); dynamic points carry the
/// concrete claimable business ids (unclaimed level numbers for 28001).
/// Everything is derived from persisted gameplay state, never hardcoded on.
pub fn active_redpoints(
    st: &State,
    data_dir: &std::path::Path,
    account: &str,
) -> (Vec<u32>, Vec<(u32, Vec<u64>)>) {
    let mut static_ids: Vec<u32> = Vec::new();
    if crate::gateway::mail_has_claimable(data_dir, account) {
        static_ids.push(2002);
    }
    let ach = crate::achievements::State::load(data_dir, account);
    if ach.completed.iter().any(|id| !ach.claimed.contains(id)) {
        static_ids.push(2004);
    }
    let mut dynamic: Vec<(u32, Vec<u64>)> = Vec::new();
    let max_lv = st.team_level.max(1);
    let levels: Vec<u64> = (1..=max_lv)
        .filter(|lv| !st.claimed_levels.contains(lv))
        .filter(|lv| {
            !st.red_points
                .dynamic_read
                .contains(&(28001, u64::from(*lv)))
        })
        .map(u64::from)
        .collect();
    if !levels.is_empty() {
        dynamic.push((28001, levels));
    }
    (static_ids, dynamic)
}

fn encode_dynamic_into(out: &mut Vec<u8>, field: u32, list: &[(u32, Vec<u64>)]) {
    for (id, ids) in list {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *id as u64);
        if !ids.is_empty() {
            // DynamicRedPointData.bussiness_ids is packed repeated uint64.
            let mut packed = Vec::new();
            for &bid in ids {
                put_varint(&mut packed, bid);
            }
            put_bytes_field_always(&mut e, 2, &packed);
        }
        put_bytes_field_always(out, field, &e);
    }
}

fn redpoint_list(ctx: &mut Ctx) -> Vec<u8> {
    let (static_ids, dynamic) = active_redpoints(&ctx.state, ctx.data_dir, ctx.account);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if !static_ids.is_empty() {
        put_packed_u32(&mut out, 2, &static_ids);
    }
    encode_dynamic_into(&mut out, 3, &dynamic);
    out
}

fn parse_dynamic_list(f: &[Field], num: u32) -> Vec<(u32, Vec<u64>)> {
    let mut out = Vec::new();
    for fl in f {
        if let Field::Bytes(n, b) = fl {
            if *n != num {
                continue;
            }
            let e = parse_fields(b);
            let id = field_varint(&e, 1).unwrap_or(0) as u32;
            let mut ids = Vec::new();
            for x in &e {
                if let Field::Bytes(2, bytes) = x {
                    let mut i = 0;
                    while let Some(v) = proto::get_varint(bytes, &mut i) {
                        ids.push(v);
                    }
                } else if let Field::Varint(2, v) = x {
                    ids.push(*v);
                }
            }
            out.push((id, ids));
        }
    }
    out
}

fn redpoint_read(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut static_read = Vec::new();
    for fl in &f {
        match fl {
            Field::Varint(1, v) => static_read.push(*v as u32),
            Field::Bytes(1, b) => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    static_read.push(v as u32);
                }
            }
            _ => {}
        }
    }
    let dynamic = parse_dynamic_list(&f, 2);
    let mut st = ctx.state.clone();
    let mut newly_static = Vec::new();
    for id in &static_read {
        if *id != 0 && !st.red_points.static_read.contains(id) {
            st.red_points.static_read.push(*id);
            newly_static.push(*id);
        }
    }
    let mut newly_dynamic: Vec<(u32, Vec<u64>)> = Vec::new();
    for (id, bids) in &dynamic {
        if *id == 0 {
            continue;
        }
        let mut fresh = Vec::new();
        for &bid in bids {
            if !st.red_points.dynamic_read.contains(&(*id, bid)) {
                st.red_points.dynamic_read.push((*id, bid));
                fresh.push(bid);
            }
        }
        if !fresh.is_empty() {
            newly_dynamic.push((*id, fresh));
        }
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if !newly_static.is_empty() {
        put_packed_u32(&mut out, 2, &newly_static);
    }
    encode_dynamic_into(&mut out, 3, &newly_dynamic);
    out
}

/// Build a 10744 red-point update notification. notify_type 1 adds points,
/// 2 removes them. Fields 2 (static packed ids) and 3 (dynamic entries) only
/// appear when non-empty, matching the official wire shape.
pub fn redpoint_notify_frames(
    notify_type: u32,
    static_ids: &[u32],
    dynamic: &[(u32, Vec<u64>)],
) -> Vec<(u32, Vec<u8>)> {
    if static_ids.is_empty() && dynamic.is_empty() {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, u64::from(notify_type));
    if !static_ids.is_empty() {
        put_packed_u32(&mut b, 2, static_ids);
    }
    encode_dynamic_into(&mut b, 3, dynamic);
    vec![(CMD_SC_REDPOINT_NTF, b)]
}

pub fn redpoint_update_frames(
    st: &State,
    data_dir: &std::path::Path,
    account: &str,
) -> Vec<(u32, Vec<u8>)> {
    let (static_ids, dynamic) = active_redpoints(st, data_dir, account);
    redpoint_notify_frames(1, &static_ids, &dynamic)
}

fn limit_group() -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if let Some(g) = gp::tables() {
        let count = g.rows("p_limitgrouptable").len() + 2;
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, 1);
        put_varint_field(&mut e, 2, count as u64);
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn setting_data() -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for mt in 1..=8u32 {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, mt as u64);
        if mt == 1 || mt == 5 {
            put_varint_field(&mut e, 3, 1);
        }
        put_bytes_field_always(&mut out, 2, &e);
    }
    put_varint_field(&mut out, 4, 1);
    out
}

fn set_setting(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if let Some(v) = field_varint(&f, 1) {
        put_varint_field(&mut out, 2, v);
    }
    let _ = ctx;
    out
}

fn friend_settings() -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for (id, val) in [(1u32, 1u32), (2, 1), (3, 0), (4, 0)] {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        put_varint_field(&mut e, 2, val as u64);
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn friend_update_setting(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let id = field_varint(&f, 1).unwrap_or(0) as u32;
    let val = field_varint(&f, 2).unwrap_or(0);
    // SC_Friend_Update_Setting_Rsp.setting_data is a FriendSettingData
    // submessage. Writing the type as a bare varint made the client's
    // OnBroadCastMsg decode return nil (Lua error at every map enter).
    let mut inner = Vec::new();
    put_varint_field(&mut inner, 1, id as u64);
    if val != 0 {
        put_varint_field(&mut inner, 2, val);
    }
    let mut out = Vec::new();
    if id != 0 {
        put_bytes_field_always(&mut out, 2, &inner);
    }
    let _ = ctx;
    out
}

fn read_guide(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let gid = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut st = ctx.state.clone();
    if gid != 0 && !st.guide_reads.contains(&gid) {
        st.guide_reads.push(gid);
        let items = ctx.items.clone();
        let roster = ctx.roster.clone();
        let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, gid as u64);
    out
}

#[cfg(test)]
mod redpoint_tests {
    use super::*;

    #[test]
    fn redpoints_are_state_driven_and_read_filters_dynamic_ids() {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_rp_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let account = "rp_test";
        // All default mails claimed -> mail 2002 absent.
        std::fs::write(dir.join(format!("mail_{account}.json")), r#"{"claimed":[1,2,3,4,5,6,7],"deleted":[],"delivered":[1,2,3,4,5,6,7]}"#).unwrap();
        let mut ach = crate::achievements::State::load(&dir, account);
        ach.completed.insert(1001);
        ach.save(&dir, account);
        let mut st = State::default();
        st.team_level = 3;
        let (static_ids, dynamic) = active_redpoints(&st, &dir, account);
        assert_eq!(static_ids, vec![2004]);
        assert_eq!(dynamic, vec![(28001, vec![1, 2, 3])]);

        st.red_points.dynamic_read.push((28001, 1));
        let (_, dynamic) = active_redpoints(&st, &dir, account);
        assert_eq!(dynamic, vec![(28001, vec![2, 3])]);

        st.claimed_levels = vec![2, 3];
        let (static_ids, dynamic) = active_redpoints(&st, &dir, account);
        assert_eq!(static_ids, vec![2004]);
        assert!(dynamic.is_empty());

        ach.claimed.insert(1001);
        ach.save(&dir, account);
        let (static_ids, _) = active_redpoints(&st, &dir, account);
        assert!(static_ids.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
