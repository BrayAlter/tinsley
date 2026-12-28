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

/// Daily Mission 2 (GES_StaminaCost, subtype 22) helper. Call inside the same
/// cloned-state transaction after the authored Vitality cost has been validated
/// and deducted, so a failed commit cannot leave mission progress behind.
pub fn event_add_stamina_cost(st: &mut State, amount: u32) {
    if amount != 0 {
        event_add(st, 22, amount);
    }
}

/// Daily Mission 8 (GES_RiskValueCost, subtype 114) helper. Coffee replay
/// claims record the authored p_coffeestage.ReplayRiskCost per claim; the
/// Free Time resource id/balance/debit remains unverified and is NOT deducted.
pub fn event_add_risk_value_cost(st: &mut State, amount: u32) {
    if amount != 0 {
        event_add(st, 114, amount);
    }
}

pub fn event_value(st: &State, ctx: &Ctx, subtype: u32, args: &[String]) -> u32 {
    match subtype {
        3 => st.team_level.max(1),
        21 => 1,
        9 => st.house.owned.len() as u32,
        // 29 GES_AddHouseAny: Phase Plan rows 103/706 count owned properties.
        29 => st.house.owned.len() as u32,
        44 => ctx
            .task_state
            .as_ref()
            .map(|t| t.finished.len() as u32 + st.side_tasks.values().filter(|x| !x.finished.is_empty()).count() as u32)
            .unwrap_or(0),
        11 => st.team_level.max(1),
        // 10 GES_DungeonCount: count persisted finishes of the authored
        // dungeon id (UpCharacterTrial tasks 10601-10604 / 10901-10904).
        10 => args
            .first()
            .and_then(|a| a.trim().parse::<u64>().ok())
            .and_then(|did| st.dungeon.finish_counts.get(&did.to_string()).copied())
            .unwrap_or(0),
        // 106 GES_CoffeeFinishLevel: authored p_coffeestage/p_coffeeaddins
        // conditions carry the stage id in Args; with no Args count all
        // completed stages. State-derived so day rollover cannot lose it.
        106 => match args.first().and_then(|a| a.trim().parse::<u32>().ok()) {
            Some(sid) => u32::from(st.coffee.best.contains_key(&sid)),
            None => st.coffee.best.len() as u32,
        },
        // Daily counter subtypes (e.g. 22 GES_StaminaCost, 114
        // GES_RiskValueCost) live in activity.daily and reset at day rollover.
        // Do not surface yesterday's counter under a stale day key; the
        // state-derived subtypes above intentionally survive rollover.
        _ => {
            if st.activity.daily.day_key == day_key() {
                st.activity
                    .daily
                    .progress
                    .get(&subtype.to_string())
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            }
        }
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
    feature_lock: u32,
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
                feature_lock: u32v(&a, "feature_lock"),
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
        return 4;
    }
    // Activity state COMPLETED (4) once every authored task is both complete
    // and claimed (e.g. an official 1008 row captured in state 4).
    let ts = task_state_for(st, a.activity_id);
    let rows = activity_tasks(a.activity_id);
    if !rows.is_empty()
        && rows.iter().all(|(tid, row)| {
            let need = u32v(row, "NeedCount").max(1);
            ts.claimed.contains(tid)
                && task_row_progress(st, ctx, a.activity_id, *tid, row) >= need
        })
    {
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
    if a.feature_lock != 0 {
        put_varint_field(&mut b, 17, a.feature_lock as u64);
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
    // Error replies carry only result (1) and activity id. Claimed task ids
    // (field 3) are reported only after the transaction commits, so the client
    // never marks unpersisted tasks as claimed.
    let error_reply = || -> Vec<u8> {
        let mut out = Vec::new();
        put_varint_field(&mut out, 1, 1);
        put_varint_field(&mut out, 2, aid as u64);
        out
    };
    if claim.is_empty() {
        let mut out = Vec::new();
        put_varint_field(&mut out, 1, 0);
        put_varint_field(&mut out, 2, aid as u64);
        return out;
    }
    let Some(pt) = pg::tables() else { return error_reply() };
    let mut st = ctx.state.clone();
    let mut entry = state;
    entry.claimed.extend(claim.iter().copied());
    st.activity.tasks.insert(aid.to_string(), entry);
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 16, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return error_reply();
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, aid as u64);
    put_packed_u32(&mut out, 3, &claim);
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
/// concrete business ids and always exclude ids the player marked read.
/// Official 10741/10744 evidence:
///   7001  TaskPanel_Item            active task ids
///   19001 ActivityCenter_Tab_Normal claimable activity ids (sign-in / tasks)
///   19002 ActivityCenter_Tab_New    currently open activity ids
///   5001  Mail_Item                 unclaimed mail ids
///   28001 LevelReward_Reward        unclaimed level numbers
///   3004  Bag_Tab_Item_New          newly acquired bag item ids
///   11001 Character_Head_New        newly unlocked character inst ids
///   11401..11404 Character_Constellation_Activatable_1..4
///                                    character inst ids whose authored
///                                    Awaken_Item_Id is owned and whose next
///                                    constellation point is activatable
pub fn active_redpoints(
    st: &State,
    data_dir: &std::path::Path,
    account: &str,
    task_state: Option<&crate::tasks::TaskState>,
) -> (Vec<u32>, Vec<(u32, Vec<u64>)>) {
    let mut static_ids: Vec<u32> = Vec::new();
    if crate::gateway::mail_has_claimable(data_dir, account) {
        static_ids.push(2002);
    }
    let ach = crate::achievements::State::load(data_dir, account);
    if ach.completed.iter().any(|id| !ach.claimed.contains(id)) {
        static_ids.push(2004);
    }
    let read = |pid: u32, bid: u64| st.red_points.dynamic_read.contains(&(pid, bid));
    let mut dynamic: Vec<(u32, Vec<u64>)> = Vec::new();
    let max_lv = st.team_level.max(1);
    let levels: Vec<u64> = (1..=max_lv)
        .filter(|lv| !st.claimed_levels.contains(lv))
        .filter(|lv| !read(28001, u64::from(*lv)))
        .map(u64::from)
        .collect();
    if !levels.is_empty() {
        dynamic.push((28001, levels));
    }
    // 7001 TaskPanel_Item: every active task (main, side, accepted).
    let mut task_ids: Vec<u64> = Vec::new();
    if let Some(ts) = task_state {
        if !ts.finished.iter().any(|(id, _)| *id == ts.task_id) {
            task_ids.push(u64::from(ts.task_id));
        }
    }
    for k in st.side_tasks.keys() {
        if let Ok(id) = k.parse::<u32>() {
            task_ids.push(u64::from(id));
        }
    }
    for id in &st.accepted_tasks {
        task_ids.push(u64::from(*id));
    }
    task_ids.retain(|id| !st.completed_tasks.contains(&(*id as u32)) && !read(7001, *id));
    task_ids.sort_unstable();
    task_ids.dedup();
    if !task_ids.is_empty() {
        dynamic.push((7001, task_ids));
    }
    // 19001 / 19002 ActivityCenter: activity configs plus persisted sign-in
    // and activity task progress. Business ids are activity ids.
    let today = day_key();
    let finished_tasks: Vec<u32> = task_state
        .map(|t| t.finished.iter().map(|(id, _)| *id).collect())
        .unwrap_or_default();
    let mut open_ids: Vec<u64> = Vec::new();
    let mut claimable_ids: Vec<u64> = Vec::new();
    for a in activity_cfgs() {
        let open_now = {
            let now = pg::now_secs();
            let time_ok = a.permanent
                || ((a.start_time == 0 || now >= a.start_time)
                    && (a.end_time == 0 || now <= a.end_time));
            let level_ok = a.open_level <= st.team_level.max(1);
            let task_ok = a.required_tasks.is_empty()
                || a.required_tasks.iter().all(|(tid, _)| finished_tasks.contains(tid));
            time_ok && level_ok && task_ok
        };
        if !open_now {
            continue;
        }
        let aid = u64::from(a.activity_id);
        if !read(19002, aid) {
            open_ids.push(aid);
        }
        let mut claimable = false;
        if a.activity_type == 3 {
            claimable = match st.activity.signed_in.get(&a.activity_id.to_string()) {
                Some(e) => e.last_sign_day != today,
                None => true,
            };
        }
        let task_state = st.activity.tasks.get(&a.activity_id.to_string());
        for (tid, row) in activity_tasks(a.activity_id) {
            let need = u32v(&row, "NeedCount").max(1);
            let prog = task_state
                .and_then(|e| e.progress.get(&tid.to_string()))
                .copied()
                .unwrap_or(0) as u32;
            if prog >= need && !task_state.map(|e| e.claimed.contains(&tid)).unwrap_or(false) {
                claimable = true;
                break;
            }
        }
        if claimable && !read(19001, aid) {
            claimable_ids.push(aid);
        }
    }
    if !claimable_ids.is_empty() {
        dynamic.push((19001, claimable_ids));
    }
    if !open_ids.is_empty() {
        dynamic.push((19002, open_ids));
    }
    // 5001 Mail_Item: one business id per unclaimed mail.
    let mails: Vec<u64> = crate::gateway::mail_unclaimed_ids(data_dir, account)
        .into_iter()
        .filter(|id| !read(5001, *id))
        .collect();
    if !mails.is_empty() {
        dynamic.push((5001, mails));
    }
    // 3004 Bag_Tab_Item_New: newly acquired bag items (cleared on read).
    let mut items: Vec<u64> = st
        .red_points
        .new_items
        .iter()
        .map(|id| u64::from(*id))
        .filter(|id| !read(3004, *id))
        .collect();
    items.sort_unstable();
    items.dedup();
    if !items.is_empty() {
        dynamic.push((3004, items));
    }
    // 11001 Character_Head_New: newly unlocked character instance ids.
    let mut chars: Vec<u64> = st
        .red_points
        .new_chars
        .iter()
        .copied()
        .filter(|id| !read(11001, *id))
        .collect();
    chars.sort_unstable();
    chars.dedup();
    if !chars.is_empty() {
        dynamic.push((11001, chars));
    }
    // 11401..11404 Character_Constellation_Activatable_1..4: server-driven
    // dynamic red points carrying the character inst id. They appear when an
    // owned character's authored Awaken_Item_Id is in the bag, move to the
    // next point when 22802 consumes one item, and disappear when the bag
    // count reaches zero or all four points are activated.
    dynamic.extend(constellation_redpoints(st, data_dir, account));
    (static_ids, dynamic)
}

/// Constellation / Psyche activatable dynamic red points (RedDotClientConfig
/// 11401..11404). Official 1797997335 shows 11401 for character 1008 once
/// 11801008 is owned (t=1135144), moves 11401 -> 11402 -> 11403 across 22802
/// activations (t=1328065, 1328215, 1331458, 1331498), removes 11403 when the
/// last 11801008 is consumed (t=1334770), and adds 11401 again when another
/// character's Awaken_Item_Id is acquired by gacha (t=1228115, 1644411).
const CONSTELLATION_REDPOINT_IDS: [u32; 6] = [11401, 11402, 11403, 11404, 11405, 11406];

fn load_owned_roster(st: &State, data_dir: &std::path::Path, account: &str) -> Vec<u32> {
    let from_file: Vec<u32> = if crate::g3::db_mode_active() {
        crate::g3::get_roster_u32().unwrap_or_default()
    } else {
        std::fs::read(pg::roster_file(data_dir, account))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    };
    if !from_file.is_empty() {
        return from_file;
    }
    let mut fallback: Vec<u32> = st
        .chars
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .filter_map(proto::owned_character_id)
        .collect();
    fallback.sort_unstable();
    fallback.dedup();
    fallback
}

fn constellation_redpoints(
    st: &State,
    data_dir: &std::path::Path,
    account: &str,
) -> Vec<(u32, Vec<u64>)> {
    let Some(tb) = pg::tables() else {
        return Vec::new();
    };
    let bag: Vec<(u32, u32)> = crate::progress::Progress::load_for(data_dir, account)
        .map(|p| p.items)
        .unwrap_or_default();
    if bag.is_empty() {
        return Vec::new();
    }
    let mut roster = load_owned_roster(st, data_dir, account);
    roster.sort_unstable();
    roster.dedup();
    let max_point = CONSTELLATION_REDPOINT_IDS.len() as u32;
    let mut out: Vec<(u32, Vec<u64>)> = Vec::new();
    for cid in roster {
        let Some(cfg) = tb.character(cid) else {
            continue;
        };
        let awaken = cfg.get("awaken_item").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if awaken == 0 || pg::bag_count(&bag, awaken) == 0 {
            continue;
        }
        let activated = st
            .constellation
            .activated
            .get(&cid.to_string())
            .map(|pts| {
                let mut v = pts.clone();
                v.sort_unstable();
                v.dedup();
                v.into_iter()
                    .filter(|p| *p >= 1 && *p <= max_point)
                    .count() as u32
            })
            .unwrap_or(0);
        let next = activated.saturating_add(1);
        if next == 0 || next > max_point {
            continue;
        }
        let pid = CONSTELLATION_REDPOINT_IDS[(next - 1) as usize];
        let inst = proto::owned_inst_id(cid);
        // A cleared dynamic point (10742) stays cleared until the authored
        // state changes to a different point business id (for example after
        // 22802 moves the next activatable point to 11402). Activation itself
        // recomputes `next`, so a later point is not suppressed by the old id.
        if st.red_points.dynamic_read.contains(&(pid, inst)) {
            continue;
        }
        if let Some((_, ids)) = out.iter_mut().find(|(id, _)| *id == pid) {
            ids.push(inst);
        } else {
            out.push((pid, vec![inst]));
        }
    }
    for (_, ids) in out.iter_mut() {
        ids.sort_unstable();
        ids.dedup();
    }
    out.sort_by_key(|(pid, _)| *pid);
    out.retain(|(_, ids)| !ids.is_empty());
    out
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
    let (static_ids, dynamic) = active_redpoints(
        &ctx.state,
        ctx.data_dir,
        ctx.account,
        ctx.task_state.as_ref(),
    );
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
        if *id == 3004 {
            let marked: Vec<u32> = fresh.iter().map(|b| *b as u32).collect();
            st.red_points.new_items.retain(|x| !marked.contains(x));
        }
        if *id == 11001 {
            st.red_points.new_chars.retain(|x| !fresh.contains(x));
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

/// Diff two active red-point snapshots into 10744 add/remove frames. Static
/// ids are compared as sets; dynamic ids are compared per point so a point
/// that stays active while its business ids change produces add/remove only
/// for the changed business ids.
pub fn redpoint_diff_frames(
    before: &(Vec<u32>, Vec<(u32, Vec<u64>)>),
    after: &(Vec<u32>, Vec<(u32, Vec<u64>)>),
) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let added_static: Vec<u32> = after
        .0
        .iter()
        .copied()
        .filter(|id| !before.0.contains(id))
        .collect();
    let removed_static: Vec<u32> = before
        .0
        .iter()
        .copied()
        .filter(|id| !after.0.contains(id))
        .collect();
    if !added_static.is_empty() {
        out.extend(redpoint_notify_frames(1, &added_static, &[]));
    }
    if !removed_static.is_empty() {
        out.extend(redpoint_notify_frames(2, &removed_static, &[]));
    }
    let mut points: Vec<u32> = before.1.iter().map(|(id, _)| *id).collect();
    for (id, _) in &after.1 {
        if !points.contains(id) {
            points.push(*id);
        }
    }
    for pid in points {
        let old: Vec<u64> = before
            .1
            .iter()
            .find(|(id, _)| *id == pid)
            .map(|(_, ids)| ids.clone())
            .unwrap_or_default();
        let new: Vec<u64> = after
            .1
            .iter()
            .find(|(id, _)| *id == pid)
            .map(|(_, ids)| ids.clone())
            .unwrap_or_default();
        let added: Vec<u64> = new.iter().copied().filter(|id| !old.contains(id)).collect();
        let removed: Vec<u64> = old.iter().copied().filter(|id| !new.contains(id)).collect();
        if !added.is_empty() {
            out.extend(redpoint_notify_frames(1, &[], &[(pid, added)]));
        }
        if !removed.is_empty() {
            out.extend(redpoint_notify_frames(2, &[], &[(pid, removed)]));
        }
    }
    out
}

pub fn redpoint_update_frames(
    st: &State,
    data_dir: &std::path::Path,
    account: &str,
) -> Vec<(u32, Vec<u8>)> {
    let (static_ids, dynamic) = active_redpoints(st, data_dir, account, None);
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

/// Test-only deterministic table initialization shared by every test module in
/// this file. `systems::init` populates process-wide `OnceLock`s (`DATA_DIR`
/// and `GAMEPLAY`), and `activity_cfgs` caches its config from `DATA_DIR` on
/// first access. Initializing once through `Once` prevents a test that touches
/// activities indirectly (e.g. `active_redpoints`) from racing ahead of
/// `systems::init` and permanently caching an empty activity list.
#[cfg(test)]
fn init_test_gameplay_tables() {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        assert!(crate::systems::init(&root), "gameplay tables failed to load");
    });
}

#[cfg(test)]
mod phase_plan_event_tests {
    use super::*;

    #[test]
    fn house_any_event_derives_owned_house_count() {
        let mut st = State::default();
        st.house.owned = vec![100100201, 100100202];
        let mut items = Vec::new();
        let mut roster = Vec::new();
        let task_state = None;
        let dir = std::env::temp_dir();
        let mut extra = Vec::new();
        let mut ctx = Ctx {
            data_dir: &dir,
            account: "phase_plan_event",
            state: &mut st,
            items: &mut items,
            roster: &mut roster,
            role_gender: 1,
            role_id: 1,
            role_name: Vec::new(),
            role_named: true,
            task_state: &task_state,
            engine: None,
            extra: &mut extra,
        };

        assert_eq!(event_value(ctx.state, &ctx, 29, &[]), 2);
        ctx.state.house.owned.clear();
        assert_eq!(event_value(ctx.state, &ctx, 29, &[]), 0);
    }
}

#[cfg(test)]
mod redpoint_tests {
    use super::*;

    #[test]
    fn redpoints_are_state_driven_and_read_filters_dynamic_ids() {
        init_test_gameplay_tables();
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
        let find = |snap: &(Vec<u32>, Vec<(u32, Vec<u64>)>), pid: u32| -> Vec<u64> {
            snap.1
                .iter()
                .find(|(id, _)| *id == pid)
                .map(|(_, ids)| ids.clone())
                .unwrap_or_default()
        };
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(snap.0, vec![2004]);
        assert_eq!(find(&snap, 28001), vec![1, 2, 3]);

        st.red_points.dynamic_read.push((28001, 1));
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 28001), vec![2, 3]);

        // Newly acquired bag items and characters are state-driven, and a
        // marked-read business id disappears from the active set.
        st.red_points.new_items = vec![11201003, 12240001];
        st.red_points.new_chars = vec![73624064726743353];
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 3004), vec![11201003, 12240001]);
        assert_eq!(find(&snap, 11001), vec![73624064726743353]);
        st.red_points.dynamic_read.push((3004, 11201003));
        st.red_points.new_items.retain(|x| *x != 11201003);
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 3004), vec![12240001]);

        st.claimed_levels = vec![1, 2, 3];
        let snap = active_redpoints(&st, &dir, account, None);
        assert!(find(&snap, 28001).is_empty());
        assert_eq!(snap.0, vec![2004]);

        ach.claimed.insert(1001);
        ach.save(&dir, account);
        let snap = active_redpoints(&st, &dir, account, None);
        assert!(snap.0.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn up_character_trial_1008_activity_exposes_feature_lock_and_dungeon_count() {
        init_test_gameplay_tables();
        let cfg = activity_cfgs()
            .iter()
            .find(|a| a.activity_id == 1008)
            .cloned()
            .expect("observed official UpCharacterTrial activity 1008");
        assert_eq!(cfg.activity_type, 6);
        assert_eq!(cfg.start_time, 1_790_395_200);
        assert_eq!(cfg.end_time, 1_799_035_199);
        assert_eq!(cfg.sort_id, 85);
        assert_eq!(cfg.feature_lock, 17);
        assert!(activity_cfgs().iter().all(|a| a.activity_id != 1012),
            "1012 schedule is not evidenced and must not be guessed");

        let mut st = State::default();
        st.dungeon.finish_counts.insert("310001".to_string(), 1);
        let mut items = Vec::new();
        let mut roster = Vec::new();
        let mut extra = Vec::new();
        let task_state = None;
        let dir = std::env::temp_dir();
        let enc = {
            let ctx = Ctx {
                data_dir: &dir,
                account: "act_test",
                state: &mut st,
                items: &mut items,
                roster: &mut roster,
                role_gender: 1,
                role_id: 1,
                role_name: Vec::new(),
                role_named: true,
                task_state: &task_state,
                engine: None,
                extra: &mut extra,
            };
            assert_eq!(event_value(ctx.state, &ctx, 10, &["310001".to_string()]), 1);
            assert_eq!(event_value(ctx.state, &ctx, 10, &["310002".to_string()]), 0);
            encode_activity(&cfg, ctx.state, &ctx)
        };
        let f = parse_fields(&enc);
        assert_eq!(field_varint(&f, 1), Some(1008));
        assert_eq!(field_varint(&f, 2), Some(6));
        assert_eq!(field_varint(&f, 17), Some(17), "feature_lock field 17");
        let tdata = activity_task_data(
            &[0x08, 0xf0, 0x07],
            &mut Ctx {
                data_dir: &dir,
                account: "act_test",
                state: &mut st,
                items: &mut items,
                roster: &mut roster,
                role_gender: 1,
                role_id: 1,
                role_name: Vec::new(),
                role_named: true,
                task_state: &task_state,
                engine: None,
                extra: &mut extra,
            },
        );
        let tf = parse_fields(&tdata);
        let tasks: Vec<&[u8]> = tf
            .iter()
            .filter_map(|x| match x {
                Field::Bytes(3, b) => Some(*b),
                _ => None,
            })
            .collect();
        assert_eq!(tasks.len(), 4, "activity 1008 has four trial tasks 10601-10604");
        let has_progress = tasks.iter().any(|t| {
            let f = parse_fields(t);
            field_varint(&f, 1) == Some(10601) && field_varint(&f, 2) == Some(1)
        });
        assert!(has_progress, "finished dungeon 310001 advances task 10601");
    }

    #[test]
    fn daily_event_helpers_record_authored_subtypes_in_shared_progress() {
        let mut st = State::default();
        event_add_stamina_cost(&mut st, 30);
        event_add_stamina_cost(&mut st, 120);
        event_add_stamina_cost(&mut st, 0);
        assert_eq!(st.activity.daily.progress.get("22"), Some(&150));
        event_add_risk_value_cost(&mut st, 4);
        event_add_risk_value_cost(&mut st, 0);
        assert_eq!(st.activity.daily.progress.get("114"), Some(&4));
        // Day key is set to today by the shared event mechanism and survives
        // state serialization for reconnect.
        assert!(!st.activity.daily.day_key.is_empty());
        let json = serde_json::to_string(&st).unwrap();
        let back: State = serde_json::from_str(&json).unwrap();
        assert_eq!(back.activity.daily.progress.get("22"), Some(&150));
        assert_eq!(back.activity.daily.progress.get("114"), Some(&4));
    }

    fn init_progression_tables() {
        use std::sync::Once;
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            if root.join("progression.json").exists() {
                let _ = pg::init(&root);
            }
        });
    }

    fn rp_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_rp_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(
            dir.join("mail_rp_const.json"),
            r#"{"claimed":[1,2,3,4,5,6,7],"deleted":[],"delivered":[1,2,3,4,5,6,7]}"#,
        );
        dir
    }

    fn decode_rp_frame(body: &[u8]) -> (u32, Vec<u32>, Vec<(u32, Vec<u64>)>) {
        let f = parse_fields(body);
        let nt = field_varint(&f, 1).unwrap_or(0) as u32;
        let mut static_ids = Vec::new();
        for fl in &f {
            match fl {
                Field::Varint(2, v) => static_ids.push(*v as u32),
                Field::Bytes(2, bytes) => {
                    let mut i = 0;
                    while let Some(v) = proto::get_varint(bytes, &mut i) {
                        static_ids.push(v as u32);
                    }
                }
                _ => {}
            }
        }
        (nt, static_ids, parse_dynamic_list(&f, 3))
    }

    #[test]
    fn constellation_redpoints_follow_awaken_item_ownership_and_activation() {
        init_test_gameplay_tables();
        init_progression_tables();
        let Some(tb) = pg::tables() else {
            eprintln!("skip: no progression.json");
            return;
        };
        if tb.character(1008).is_none() || tb.character(1011).is_none() {
            eprintln!("skip: characters 1008/1011 not in tables");
            return;
        }
        let dir = rp_temp_dir("const");
        let account = "rp_const";
        pg::save_roster_file(&dir, account, &[1002, 1008, 1011]).unwrap();
        let mut prog = crate::progress::Progress::default();
        // Authored Awaken_Item_Id: 1008 -> 11801008, 1011 -> 11801011.
        prog.items = vec![(11801008, 3), (11801011, 1)];
        prog.save_for(&dir, account);
        let mut st = State::default();
        let find = |snap: &(Vec<u32>, Vec<(u32, Vec<u64>)>), pid: u32| -> Vec<u64> {
            snap.1
                .iter()
                .find(|(id, _)| *id == pid)
                .map(|(_, ids)| ids.clone())
                .unwrap_or_default()
        };
        let inst1008 = proto::owned_inst_id(1008);
        let inst1011 = proto::owned_inst_id(1011);

        // Owned Awaken_Item_Id activates 11401 for both characters, sorted by
        // business id.
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 11401), vec![inst1008, inst1011]);
        assert!(find(&snap, 11402).is_empty());

        // 22802 activation of point 1 moves 1008 from 11401 to 11402.
        st.constellation.activated.insert("1008".to_string(), vec![1]);
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 11401), vec![inst1011]);
        assert_eq!(find(&snap, 11402), vec![inst1008]);

        // Consuming the last 11801008 clears 1008's 11402 dot.
        prog.items = vec![(11801008, 0), (11801011, 1)];
        prog.save_for(&dir, account);
        let snap = active_redpoints(&st, &dir, account, None);
        assert!(find(&snap, 11402).is_empty());
        assert_eq!(find(&snap, 11401), vec![inst1011]);

        // Five activated points with an Awaken_Item_Id still in the bag move
        // the dot to 11406; the authored constellation has six points.
        pg::save_roster_file(&dir, account, &[1008]).unwrap();
        prog.items = vec![(11801008, 1)];
        prog.save_for(&dir, account);
        st.constellation.activated.insert("1008".to_string(), vec![1, 2, 3, 4]);
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 11405), vec![inst1008]);
        assert!(find(&snap, 11406).is_empty());
        st.constellation.activated.insert("1008".to_string(), vec![1, 2, 3, 4, 5]);
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 11406), vec![inst1008]);
        // A cleared dynamic point stays cleared until progression moves on.
        st.red_points.dynamic_read.push((11405, inst1008));
        st.constellation.activated.insert("1008".to_string(), vec![1, 2, 3, 4]);
        let snap = active_redpoints(&st, &dir, account, None);
        assert!(find(&snap, 11405).is_empty());
        st.constellation.activated.insert("1008".to_string(), vec![1, 2, 3, 4, 5]);
        let snap = active_redpoints(&st, &dir, account, None);
        assert_eq!(find(&snap, 11406), vec![inst1008]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn constellation_redpoint_diff_adds_moves_and_clears() {
        init_test_gameplay_tables();
        init_progression_tables();
        let Some(tb) = pg::tables() else {
            eprintln!("skip: no progression.json");
            return;
        };
        if tb.character(1008).is_none() {
            eprintln!("skip: character 1008 not in tables");
            return;
        }
        let dir = rp_temp_dir("constdiff");
        let account = "rp_const";
        pg::save_roster_file(&dir, account, &[1008]).unwrap();
        let mut prog = crate::progress::Progress::default();
        prog.items = Vec::new();
        prog.save_for(&dir, account);
        let mut st = State::default();
        let inst = proto::owned_inst_id(1008);
        let find = |snap: &(Vec<u32>, Vec<(u32, Vec<u64>)>), pid: u32| -> Vec<u64> {
            snap.1
                .iter()
                .find(|(id, _)| *id == pid)
                .map(|(_, ids)| ids.clone())
                .unwrap_or_default()
        };
        let before = active_redpoints(&st, &dir, account, None);
        assert!(find(&before, 11401).is_empty());

        // A non-gacha reward that puts 11801008 into the bag makes the diff
        // emit add 11401 with the character inst id.
        prog.items = vec![(11801008, 1)];
        prog.save_for(&dir, account);
        let after_add = active_redpoints(&st, &dir, account, None);
        let frames = redpoint_diff_frames(&before, &after_add);
        assert_eq!(frames.len(), 1);
        let (nt, _, dyns) = decode_rp_frame(&frames[0].1);
        assert_eq!(nt, 1);
        assert_eq!(dyns, vec![(11401, vec![inst])]);

        // 22802 consumes one item and activates point 1: diff removes 11401
        // and adds 11402.
        prog.items = vec![(11801008, 1)];
        prog.save_for(&dir, account);
        st.constellation.activated.insert("1008".to_string(), vec![1]);
        let after_move = active_redpoints(&st, &dir, account, None);
        let frames = redpoint_diff_frames(&after_add, &after_move);
        assert_eq!(frames.len(), 2);
        let (nt, _, dyns) = decode_rp_frame(&frames[0].1);
        assert_eq!((nt, dyns), (2, vec![(11401, vec![inst])]));
        let (nt, _, dyns) = decode_rp_frame(&frames[1].1);
        assert_eq!((nt, dyns), (1, vec![(11402, vec![inst])]));

        // Consuming the last item clears 11402.
        prog.items = vec![(11801008, 0)];
        prog.save_for(&dir, account);
        let after_clear = active_redpoints(&st, &dir, account, None);
        let frames = redpoint_diff_frames(&after_move, &after_clear);
        assert_eq!(frames.len(), 1);
        let (nt, _, dyns) = decode_rp_frame(&frames[0].1);
        assert_eq!((nt, dyns), (2, vec![(11402, vec![inst])]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod daily_rollover_tests {
    use super::*;

    fn test_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn test_tables() {
        super::init_test_gameplay_tables();
    }

    fn mission_entries(daily: &[u8]) -> Vec<(u32, u32, bool)> {
        let df = parse_fields(daily);
        let ml = df
            .iter()
            .find_map(|f| match f {
                Field::Bytes(2, b) => Some(*b),
                _ => None,
            })
            .unwrap_or(&[]);
        parse_fields(ml)
            .into_iter()
            .filter_map(|f| match f {
                Field::Bytes(1, item) => {
                    let mf = parse_fields(item);
                    Some((
                        field_varint(&mf, 1).unwrap_or(0) as u32,
                        field_varint(&mf, 2).unwrap_or(0) as u32,
                        field_varint(&mf, 3).unwrap_or(0) != 0,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    fn claim_entries(buf: &[u8]) -> Vec<(u32, u32, bool)> {
        parse_fields(buf)
            .into_iter()
            .filter_map(|f| match f {
                Field::Bytes(3, item) => {
                    let mf = parse_fields(item);
                    Some((
                        field_varint(&mf, 1).unwrap_or(0) as u32,
                        field_varint(&mf, 2).unwrap_or(0) as u32,
                        field_varint(&mf, 3).unwrap_or(0) != 0,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn stale_previous_day_counter_150_is_hidden_and_cannot_be_claimed() {
        test_tables();
        let dir = test_dir("daily_stale");
        let mut st = State::default();
        st.team_level = 5;
        st.dungeon.finish_counts.insert("310001".to_string(), 1);
        st.activity.daily = DailyState {
            day_key: "d0".to_string(),
            progress: [("22".to_string(), 150u32)].into_iter().collect(),
            ..Default::default()
        };
        let mut items = Vec::new();
        let mut roster = Vec::new();
        let task_state = None;
        let mut extra = Vec::new();
        let mut ctx = Ctx {
            data_dir: &dir,
            account: "daily_stale",
            state: &mut st,
            items: &mut items,
            roster: &mut roster,
            role_gender: 1,
            role_id: 1,
            role_name: Vec::new(),
            role_named: true,
            task_state: &task_state,
            engine: None,
            extra: &mut extra,
        };

        // Only the daily-counter fallback is gated; state-derived subtypes
        // (21 constant, 3 team level, 10 dungeon finishes) still report.
        assert_eq!(event_value(ctx.state, &ctx, 22, &[]), 0);
        assert_eq!(event_value(ctx.state, &ctx, 21, &[]), 1);
        assert_eq!(event_value(ctx.state, &ctx, 3, &[]), 5);
        assert_eq!(event_value(ctx.state, &ctx, 10, &["310001".to_string()]), 1);

        let q = daily_query(&mut ctx);
        let qf = parse_fields(&q);
        assert_eq!(field_varint(&qf, 1).unwrap_or(0), 0);
        let daily = qf
            .iter()
            .find_map(|f| match f {
                Field::Bytes(2, b) => Some(*b),
                _ => None,
            })
            .expect("daily data");
        let df = parse_fields(daily);
        assert_eq!(
            field_varint(&df, 1).unwrap_or(0),
            0,
            "rollover query exposes no active points"
        );
        let missions = mission_entries(daily);
        let m2 = missions
            .iter()
            .find(|(id, _, _)| *id == 2)
            .expect("mission 2 row");
        assert_eq!(m2.1, 0, "yesterday's subtype 22 progress 150 must not leak");
        assert!(!m2.2, "mission 2 is not claimed");

        let c = daily_active_claim(&mut ctx);
        let cf = parse_fields(&c);
        assert_eq!(
            field_varint(&cf, 1).unwrap_or(0),
            0,
            "claim status ok"
        );
        assert_eq!(
            field_varint(&cf, 2),
            Some(20),
            "only constant state-derived mission 1 gives points"
        );
        let claimed = claim_entries(&c);
        assert!(claimed.iter().any(|(id, prog, flag)| *id == 1 && *prog == 1 && *flag));
        assert!(
            !claimed.iter().any(|(id, _, _)| *id == 2),
            "stale subtype 22 must not be claimed"
        );

        let today = day_key();
        assert_eq!(ctx.state.activity.daily.day_key, today);
        assert_eq!(ctx.state.activity.daily.active_point, 20);
        assert_eq!(ctx.state.activity.daily.claimed_missions, vec![1]);
        assert!(!ctx.state.activity.daily.progress.contains_key("22"));

        let saved = State::load(&dir, "daily_stale").expect("committed state");
        assert_eq!(saved.activity.daily.day_key, today);
        assert_eq!(saved.activity.daily.active_point, 20);
        assert_eq!(saved.activity.daily.claimed_missions, vec![1]);
        assert_eq!(saved.activity.daily.progress.get("22"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn current_day_counter_150_is_queryable_claimable_and_commits_points() {
        test_tables();
        let dir = test_dir("daily_today");
        let today = day_key();
        let mut st = State::default();
        st.activity.daily = DailyState {
            day_key: today.clone(),
            progress: [("22".to_string(), 150u32)].into_iter().collect(),
            ..Default::default()
        };
        let mut items = Vec::new();
        let mut roster = Vec::new();
        let task_state = None;
        let mut extra = Vec::new();
        let mut ctx = Ctx {
            data_dir: &dir,
            account: "daily_today",
            state: &mut st,
            items: &mut items,
            roster: &mut roster,
            role_gender: 1,
            role_id: 1,
            role_name: Vec::new(),
            role_named: true,
            task_state: &task_state,
            engine: None,
            extra: &mut extra,
        };

        assert_eq!(event_value(ctx.state, &ctx, 22, &[]), 150);

        let q = daily_query(&mut ctx);
        let qf = parse_fields(&q);
        let daily = qf
            .iter()
            .find_map(|f| match f {
                Field::Bytes(2, b) => Some(*b),
                _ => None,
            })
            .expect("daily data");
        let missions = mission_entries(daily);
        let m2 = missions
            .iter()
            .find(|(id, _, _)| *id == 2)
            .expect("mission 2 row");
        assert_eq!(m2.1, 150, "today's subtype 22 progress is shown");
        assert!(!m2.2);

        let c = daily_active_claim(&mut ctx);
        let cf = parse_fields(&c);
        assert_eq!(
            field_varint(&cf, 1).unwrap_or(0),
            0,
            "claim status ok"
        );
        assert_eq!(field_varint(&cf, 2), Some(80), "mission 1 (20) + mission 2 (60)");
        let claimed = claim_entries(&c);
        assert!(claimed.iter().any(|(id, prog, flag)| *id == 2 && *prog == 150 && *flag));

        assert_eq!(ctx.state.activity.daily.day_key, today);
        assert_eq!(ctx.state.activity.daily.active_point, 80);
        assert_eq!(ctx.state.activity.daily.claimed_missions, vec![1, 2]);
        assert_eq!(ctx.state.activity.daily.progress.get("22"), Some(&150));
        assert!(ctx.extra.iter().any(|(cmd, _)| *cmd == 21156));

        let saved = State::load(&dir, "daily_today").expect("committed state");
        assert_eq!(saved.activity.daily.day_key, today);
        assert_eq!(saved.activity.daily.active_point, 80);
        assert_eq!(saved.activity.daily.claimed_missions, vec![1, 2]);
        assert_eq!(saved.activity.daily.progress.get("22"), Some(&150));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod activity_claim_all_tests {
    use super::*;

    const ACTIVITY_ID: u32 = 1021;

    fn init_tables() {
        init_test_gameplay_tables();
        use std::sync::Once;
        static PG_INIT: Once = Once::new();
        PG_INIT.call_once(|| {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            assert!(pg::init(&root), "progression tables failed to load");
        });
    }

    fn test_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn complete_activity_1021_state() -> State {
        let mut st = State::default();
        st.team_level = 5;
        let progress = [
            ("11201".to_string(), 1u64),
            ("11202".to_string(), 1),
            ("11203".to_string(), 3),
            ("11204".to_string(), 240),
            ("11205".to_string(), 720),
        ]
        .into_iter()
        .collect();
        st.activity.tasks.insert(
            ACTIVITY_ID.to_string(),
            ActivityTaskState { progress, claimed: Vec::new() },
        );
        st
    }

    fn claim_all_body() -> Vec<u8> {
        let mut body = Vec::new();
        put_varint_field(&mut body, 1, ACTIVITY_ID as u64);
        body
    }

    fn claimed_ids(reply: &[u8]) -> Option<Vec<u32>> {
        let f = parse_fields(reply);
        let packed = f.iter().find_map(|x| match x {
            Field::Bytes(3, b) => Some(*b),
            _ => None,
        })?;
        let mut ids = Vec::new();
        let mut i = 0;
        while let Some(v) = proto::get_varint(packed, &mut i) {
            ids.push(v as u32);
        }
        Some(ids)
    }

    #[test]
    fn claim_all_reports_claimed_ids_once_after_commit() {
        init_tables();
        let dir = test_dir("activity_claim_ok");
        let account = "activity_claim_ok";
        let mut st = complete_activity_1021_state();
        let mut items = Vec::new();
        let mut roster = Vec::new();
        let mut extra = Vec::new();
        let task_state = None;
        let mut ctx = Ctx {
            data_dir: &dir,
            account,
            state: &mut st,
            items: &mut items,
            roster: &mut roster,
            role_gender: 1,
            role_id: 1,
            role_name: Vec::new(),
            role_named: true,
            task_state: &task_state,
            engine: None,
            extra: &mut extra,
        };
        let before_items: u32 = ctx.items.iter().map(|(_, c)| *c).sum();

        let reply = activity_task_claim_all(&claim_all_body(), &mut ctx);
        let f = parse_fields(&reply);
        assert_eq!(field_varint(&f, 1).unwrap_or(0), 0, "claim-all success result");
        assert_eq!(field_varint(&f, 2), Some(ACTIVITY_ID as u64));
        let expected = vec![11201, 11202, 11203, 11204, 11205];
        assert_eq!(claimed_ids(&reply).as_deref(), Some(expected.as_slice()));
        let entry = ctx
            .state
            .activity
            .tasks
            .get(&ACTIVITY_ID.to_string())
            .expect("task state");
        assert_eq!(entry.claimed, expected);
        assert!(!ctx.extra.is_empty(), "successful commit emits reward frames");
        let after_items: u32 = ctx.items.iter().map(|(_, c)| *c).sum();
        assert!(after_items > before_items, "rewards are granted to the bag");
        let saved = State::load(&dir, account).expect("committed state file");
        let saved_entry = saved
            .activity
            .tasks
            .get(&ACTIVITY_ID.to_string())
            .expect("saved task state");
        assert_eq!(saved_entry.claimed, expected);

        // A second claim-all reports no claimed ids, emits no frames and does
        // not duplicate the claim ledger.
        let extra_before = ctx.extra.len();
        let reply2 = activity_task_claim_all(&claim_all_body(), &mut ctx);
        let f2 = parse_fields(&reply2);
        assert_eq!(field_varint(&f2, 1).unwrap_or(0), 0);
        assert_eq!(field_varint(&f2, 2), Some(ACTIVITY_ID as u64));
        assert!(claimed_ids(&reply2).is_none(), "second claim-all reports no claimed ids");
        assert_eq!(ctx.extra.len(), extra_before, "second claim-all emits no frames");
        let entry = ctx
            .state
            .activity
            .tasks
            .get(&ACTIVITY_ID.to_string())
            .unwrap();
        assert_eq!(entry.claimed, expected, "claimed ids are not duplicated");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claim_all_commit_failure_returns_error_without_claimed_ids_or_claims() {
        init_tables();
        let dir = test_dir("activity_claim_fail");
        let account = "activity_claim_fail";
        let mut st = complete_activity_1021_state();
        let mut items = Vec::new();
        let mut roster = Vec::new();
        let mut extra = Vec::new();
        let task_state = None;
        let mut ctx = Ctx {
            data_dir: &dir,
            account,
            state: &mut st,
            items: &mut items,
            roster: &mut roster,
            role_gender: 1,
            role_id: 1,
            role_name: Vec::new(),
            role_named: true,
            task_state: &task_state,
            engine: None,
            extra: &mut extra,
        };
        // Force the final state save to fail: a directory at the state path
        // cannot be replaced by write_atomic's rename.
        let state_path = pg::state_file(&dir, account);
        std::fs::create_dir(&state_path).unwrap();
        let items_before = ctx.items.clone();

        let reply = activity_task_claim_all(&claim_all_body(), &mut ctx);
        let f = parse_fields(&reply);
        assert_eq!(field_varint(&f, 1), Some(1), "failed commit returns error result");
        assert_eq!(field_varint(&f, 2), Some(ACTIVITY_ID as u64));
        assert!(claimed_ids(&reply).is_none(), "failed commit must not report claimed ids");
        assert!(ctx.extra.is_empty(), "failed commit must not emit frames");
        let entry = ctx
            .state
            .activity
            .tasks
            .get(&ACTIVITY_ID.to_string())
            .unwrap();
        assert!(entry.claimed.is_empty(), "in-memory state keeps no claim on failure");
        assert_eq!(*ctx.items, items_before, "failed commit grants no rewards");
        assert!(State::load(&dir, account).is_none(), "nothing persisted");
        assert!(!pg::roster_file(&dir, account).exists(), "roster rolled back");

        // Retrying after the write failure is fixed claims exactly once.
        std::fs::remove_dir(&state_path).unwrap();
        let reply2 = activity_task_claim_all(&claim_all_body(), &mut ctx);
        let f2 = parse_fields(&reply2);
        assert_eq!(field_varint(&f2, 1).unwrap_or(0), 0, "retry succeeds");
        let expected = vec![11201, 11202, 11203, 11204, 11205];
        assert_eq!(claimed_ids(&reply2), Some(expected.clone()));
        let entry = ctx
            .state
            .activity
            .tasks
            .get(&ACTIVITY_ID.to_string())
            .unwrap();
        assert_eq!(entry.claimed, expected, "retry claims each task once");
        let saved = State::load(&dir, account).expect("retry commit persisted");
        assert_eq!(
            saved
                .activity
                .tasks
                .get(&ACTIVITY_ID.to_string())
                .unwrap()
                .claimed,
            expected
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
