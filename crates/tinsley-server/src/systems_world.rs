//! World and character-development systems: housing, affinity, constellations,
//! world skill tree, intel center, letters, blind box and item exchange.

use crate::progression::{self as pg, State};
use crate::progression_net::{self as pn, Ctx};
use crate::proto::{self, field_varint, parse_fields, put_bytes_field_always, put_varint, put_varint_field, Field};
use crate::systems::{self as gp, listv_str, row_items, u32v};
use crate::systems_extras::{event_add, put_item_id_count, put_packed_u32};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn handle(cmd: u32, body: &[u8], ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    match cmd {
        20500 => Some((20501, house_info(ctx))),
        20502 => Some((20503, house_buy(body, ctx))),
        20506 => Some((20507, house_upgrade(body, ctx))),
        20509 => Some((20510, house_claim_income(ctx))),
        20511 => Some((20512, house_dispatch(body, ctx))),
        20513 => Some((20514, house_exit(body, ctx))),
        20515 => Some((20516, house_claim_dispatch(ctx))),
        20521 => Some((20522, house_claim_target(ctx))),
        20523 => Some((20524, house_upgrade_sys(ctx))),
        20532 => Some((20533, house_batch_dispatch(body, ctx))),
        20534 => Some((20535, house_batch_claim(ctx))),
        24420 => Some((24421, house_butler_info(ctx))),
        22300 => Some((22301, affinity_info(ctx))),
        22304 => Some((22305, affinity_assistant(body, ctx))),
        22306 => Some((22307, affinity_gift(body, ctx))),
        22308 => Some((22309, affinity_reward(body, ctx))),
        22310 => Some((22311, affinity_event(body, ctx))),
        22312 => Some((22313, affinity_couple(body, ctx))),
        22316 => Some((22317, affinity_read_stage(body, ctx))),
        22318 => Some((22319, affinity_read_intel(body, ctx))),
        22320 => Some((22321, affinity_read_voice(body, ctx))),
        22322 => Some((22323, affinity_read_photo(body, ctx))),
        22324 => Some((22325, affinity_cover(body, ctx))),
        22326 => Some((22327, affinity_read_memoir(body, ctx))),
        22328 => Some((22329, affinity_memoir_list(q_body(body), ctx))),
        22331 => Some((22332, affinity_favorite(body, ctx))),
        22333 => Some((22334, affinity_invite(body, ctx))),
        22335 => Some((22336, affinity_rollback(body, ctx))),
        22800 => Some((22801, constellation_query(ctx))),
        22802 => Some((22803, constellation_active(body, ctx))),
        23970 => Some((23971, world_tree_data(ctx))),
        23972 => Some((23973, world_tree_upgrade(body, ctx))),
        23408 => Some((23408, intel_info_payload(&ctx.state))),
        23410 => Some((23411, intel_claim(ctx))),
        23412 => Some((23413, intel_upgrade(ctx))),
        23000 => Some((23001, letters_list(ctx))),
        23003 => Some((23004, letter_read(body, ctx))),
        23005 => Some((23006, letter_reply(body, ctx))),
        23007 => Some((23008, letter_get_reward(body, ctx))),
        23009 => Some((23010, letter_mark_opened(body, ctx))),
        22500 => Some((22501, mini_exchange(body, ctx))),
        22510 => Some((22511, mini_multi_exchange(body, ctx))),
        24480 => Some((24481, blindbox_data())),
        24482 => Some((24483, blindbox_draw(body, ctx))),
        10500 => Some((10501, talent_query(ctx))),
        10502 => Some((10503, talent_level_up(body, ctx))),
        10700 => Some((10701, case_data(body, ctx))),
        10810 => Some((10811, urban_memory_info(ctx))),
        10812 => Some((10813, urban_memory_observe(body, ctx))),
        21206 => Some((21207, wind_roads_info(ctx))),
        21209 => Some((21210, wind_road_unlock(body, ctx))),
        20019 => Some((20020, expose_line_data(body))),
        20023 => Some((20024, expose_region_count(body, &ctx.state.expose_counts))),
        23500 => Some((23501, coffee_stage_info(ctx))),
        23502 => Some((23503, coffee_start(body, ctx))),
        23504 => Some((23505, coffee_finish(body, ctx))),
        23506 => Some((23507, coffee_claim(body, ctx))),
        23508 => Some((23509, coffee_active(ctx))),
        10702 => Some((10703, case_clue_put(body, ctx))),
        10707 => Some((10708, case_evidence_decrypted(body, ctx))),
        10710 => Some((10711, case_back(body, ctx))),
        10712 => Some((10713, case_publish(body, ctx))),
        10714 => Some((10715, case_claim_reward(body, ctx))),
        10717 => Some((10718, case_mark_video(body, ctx))),
        10770 => Some((10771, case_clue_unput(body, ctx))),
        10772 => Some((10773, case_clue_deduce(body, ctx))),
        _ => None,
    }
}

fn q_body(_b: &[u8]) -> &[u8] {
    &[]
}

// ---------------------------------------------------------------------------
// House / manor
// ---------------------------------------------------------------------------

fn house_level_row(group: u32, level: u32) -> Option<Value> {
    gp::tables().and_then(|g| {
        g.rows("p_houseleveltable")
            .into_iter()
            .find(|(_, r)| u32v(r, "GroupID") == group && u32v(r, "Level") == level)
            .map(|(_, r)| r.clone())
    })
}

fn house_rate(row: &Value, level: u32) -> u32 {
    let group = u32v(row, "LevelGroup");
    if let Some(lv) = house_level_row(group, level) {
        let b = u32v(&lv, "BaseIncome");
        if b != 0 {
            return b;
        }
    }
    u32v(row, "BaseIncome")
}

fn house_ids(ctx: &Ctx) -> Vec<u32> {
    let mut out = Vec::new();
    if let Some(g) = gp::tables() {
        for (_k, r) in g.rows("p_housetable") {
            let id = u32v(&r, "ID");
            let default_unlock = r.get("DefaultUnlock").and_then(|v| v.as_bool()).unwrap_or(false);
            if default_unlock || ctx.state.house.owned.contains(&id) {
                out.push(id);
            }
        }
    }
    out.sort();
    out
}

fn house_completed_targets(st: &State, group: u32) -> Vec<u32> {
    let mut done = Vec::new();
    if let Some(g) = gp::tables() {
        for (_k, r) in g.rows("p_housetargettable") {
            if u32v(&r, "GroupID") != group {
                continue;
            }
            let id = u32v(&r, "ID");
            let ttype = u32v(&r, "TargetType");
            let param = u32v(&r, "TargetParam");
            let cond = u32v(&r, "CondParam");
            let cmp = u32v(&r, "CompareType");
            let ok = match ttype {
                14 => st.house.owned.contains(&param),
                15 => {
                    let lv = st.house.house_levels.get(&cond.to_string()).copied().unwrap_or(1);
                    lv >= param
                }
                _ => false,
            };
            let ok = if cmp == 2 { !ok } else { ok };
            if ok {
                done.push(id);
            }
        }
    }
    done.sort();
    done
}

fn house_target_group(st: &State) -> u32 {
    // The current group is the lowest unclaimed group whose targets are not
    // all complete, matching the live group 1 -> 3 progression.
    let Some(g) = gp::tables() else { return 1 };
    let mut groups: Vec<u32> = g
        .rows("p_housetargettable")
        .into_iter()
        .map(|(_, r)| u32v(&r, "GroupID"))
        .filter(|&x| x != 0)
        .collect();
    groups.sort();
    groups.dedup();
    for grp in groups.iter().copied() {
        if st.house.claimed_targets.contains(&grp) {
            continue;
        }
        let targets: Vec<u32> = g
            .rows("p_housetargettable")
            .into_iter()
            .filter(|(_, r)| u32v(r, "GroupID") == grp)
            .map(|(_, r)| u32v(&r, "ID"))
            .collect();
        let done = house_completed_targets(st, grp);
        if targets.iter().any(|t| !done.contains(t)) {
            return grp;
        }
        // Complete but unclaimed still belongs to this group.
        return grp;
    }
    groups.last().copied().unwrap_or(1)
}

fn encode_house_sys(st: &State) -> Vec<u8> {
    let g = st.house.target_group.max(1);
    let group = if g == 1 { house_target_group(st) } else { g };
    let mut sys = Vec::new();
    put_varint_field(&mut sys, 1, st.house.level.max(1) as u64);
    if st.house.house_exp != 0 {
        put_varint_field(&mut sys, 2, st.house.house_exp);
    }
    put_varint_field(&mut sys, 6, group as u64);
    let done = house_completed_targets(st, group);
    put_packed_u32(&mut sys, 7, &done);
    if st.house.last_settle.get("sys").copied().unwrap_or(0) != 0 {
        put_varint_field(&mut sys, 8, st.house.last_settle.get("sys").copied().unwrap_or(0));
    }
    sys
}

fn encode_house(row: &Value, st: &State, now: u64) -> Vec<u8> {
    let id = u32v(row, "ID");
    let owned = st.house.owned.contains(&id);
    let level = st.house.house_levels.get(&id.to_string()).copied().unwrap_or(1);
    let rate = house_rate(row, level);
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, id as u64);
    put_varint_field(&mut b, 2, if owned { 3 } else { 1 });
    if owned {
        put_varint_field(&mut b, 3, level as u64);
        if let Some(&t) = st.house.last_settle.get(&id.to_string()) {
            let elapsed_min = now.saturating_sub(t) / 60;
            let income = rate.saturating_mul(elapsed_min as u32).min(1_000_000);
            if income > 0 {
                put_varint_field(&mut b, 7, income as u64);
            }
            put_varint_field(&mut b, 10, t);
        }
        if rate != 0 {
            put_varint_field(&mut b, 11, rate as u64);
        }
        for &(hid, uid) in &st.house.dispatched {
            if hid == id && uid != 0 {
                put_varint_field(&mut b, 8, uid);
            }
        }
        if let Some(&d) = st.house.dispatch_at.get(&id.to_string()) {
            if d != 0 {
                put_varint_field(&mut b, 9, d);
            }
        }
        if let Some(&d) = st.house.last_settle.get(&id.to_string()) {
            if d != 0 {
                put_varint_field(&mut b, 14, d);
            }
        }
    }
    b
}

fn house_info(ctx: &mut Ctx) -> Vec<u8> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let now = pg::now_secs();
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for id in house_ids(ctx) {
        if let Some(row) = g.row("p_housetable", id) {
            put_bytes_field_always(&mut out, 2, &encode_house(row, &ctx.state, now));
        }
    }
    put_bytes_field_always(&mut out, 3, &encode_house_sys(&ctx.state));
    out
}

fn house_buy(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let hid = field_varint(&f, 1).unwrap_or(0) as u32;
    let err = |code: u32, ctx: &Ctx| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        if let Some(g) = gp::tables() {
            if let Some(row) = g.row("p_housetable", hid) {
                put_bytes_field_always(&mut b, 2, &encode_house(row, &ctx.state, pg::now_secs()));
            }
        }
        b
    };
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(row) = g.row("p_housetable", hid).cloned() else { return err(1, ctx) };
    if ctx.state.house.owned.contains(&hid) {
        return err(2, ctx);
    }
    let price = u32v(&row, "Price");
    let mt = u32v(&row, "PriceMoneyType");
    let Some(pt) = pg::tables() else { return err(1, ctx) };
    let mut st = ctx.state.clone();
    if mt != 0 && price != 0 && st.wallet(mt) < u64::from(price) {
        return err(3, ctx);
    }
    if mt == 0 {
        let fallback = pt.money_type_for_item(u32v(&row, "PriceMoneyType")).unwrap_or(1);
        if price != 0 && st.wallet(fallback) < u64::from(price) {
            return err(3, ctx);
        }
    }
    let mut frames = Vec::new();
    if price != 0 {
        let mtype = if mt != 0 { mt } else { 1 };
        st.spend_money(mtype, u64::from(price));
        frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(mtype), mtype)));
    }
    st.house.owned.push(hid);
    st.house.house_levels.insert(hid.to_string(), 1);
    st.house.last_settle.insert(hid.to_string(), pg::now_secs());
    st.house.house_exp = st.house.house_exp.saturating_add(100);
    st.house.target_group = house_target_group(&st);
    event_add(&mut st, 9, 1);
    frames.push((20519, encode_house_sys(&st)));
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let sys = encode_house_sys(&st);
    let info = encode_house(&row, &st, pg::now_secs());
    if !pn::commit(ctx, st, items, roster, frames, false) {
        return err(4, ctx);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &info);
    put_bytes_field_always(&mut b, 3, &sys);
    b
}

fn house_upgrade(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let hid = field_varint(&f, 1).unwrap_or(0) as u32;
    let err = |code: u32, ctx: &Ctx| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        if let Some(g) = gp::tables() {
            if let Some(row) = g.row("p_housetable", hid) {
                put_bytes_field_always(&mut b, 2, &encode_house(row, &ctx.state, pg::now_secs()));
            }
        }
        b
    };
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(row) = g.row("p_housetable", hid).cloned() else { return err(1, ctx) };
    if !ctx.state.house.owned.contains(&hid) {
        return err(2, ctx);
    }
    let cur = ctx.state.house.house_levels.get(&hid.to_string()).copied().unwrap_or(1);
    let group = u32v(&row, "LevelGroup");
    let Some(next_lv) = house_level_row(group, cur + 1) else { return err(3, ctx) };
    let cost = u32v(&next_lv, "UpgradeCost");
    let Some(pt) = pg::tables() else { return err(1, ctx) };
    let mut st = ctx.state.clone();
    if cost != 0 && st.wallet(1) < u64::from(cost) {
        return err(4, ctx);
    }
    let mut frames = Vec::new();
    if cost != 0 {
        st.spend_money(1, u64::from(cost));
        frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(1), 1)));
    }
    st.house.house_levels.insert(hid.to_string(), cur + 1);
    st.house.last_settle.insert(hid.to_string(), pg::now_secs());
    st.house.house_exp = st.house.house_exp.saturating_add(100);
    st.house.target_group = house_target_group(&st);
    frames.push((20519, encode_house_sys(&st)));
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let sys = encode_house_sys(&st);
    let info = encode_house(&row, &st, pg::now_secs());
    if !pn::commit(ctx, st, items, roster, frames, false) {
        return err(5, ctx);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &info);
    put_bytes_field_always(&mut b, 3, &sys);
    b
}

fn house_claim_income(ctx: &mut Ctx) -> Vec<u8> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let now = pg::now_secs();
    let mut st = ctx.state.clone();
    let mut frames = Vec::new();
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut total_money: BTreeMap<u32, u64> = BTreeMap::new();
    let mut changed: Vec<Vec<u8>> = Vec::new();
    for &hid in &st.house.owned {
        let Some(row) = g.row("p_housetable", hid) else { continue };
        let level = st.house.house_levels.get(&hid.to_string()).copied().unwrap_or(1);
        let rate = u64::from(house_rate(row, level));
        let last = st.house.last_settle.get(&hid.to_string()).copied().unwrap_or(now);
        let minutes = now.saturating_sub(last) / 60;
        let income = rate.saturating_mul(minutes).min(1_000_000);
        if income > 0 {
            let mt = u32v(row, "PriceMoneyType").max(1);
            *total_money.entry(mt).or_insert(0) += income;
            st.house.last_settle.insert(hid.to_string(), now);
            changed.push(encode_house(row, &st, now));
        }
    }
    for (mt, amt) in &total_money {
        st.add_money(*mt, *amt);
        frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(*mt), *mt)));
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let sys = encode_house_sys(&st);
    if !pn::commit(ctx, st, items, roster, frames, false) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for c in changed {
        put_bytes_field_always(&mut b, 2, &c);
    }
    put_bytes_field_always(&mut b, 3, &sys);
    let _ = (pt, total_money);
    b
}

fn house_dispatch(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let hid = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut uids = Vec::new();
    for fl in &f {
        match fl {
            Field::Varint(2, v) => uids.push(*v),
            Field::Bytes(2, b) => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    uids.push(v);
                }
            }
            _ => {}
        }
    }
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    if hid == 0 || uids.is_empty() || !ctx.state.house.owned.contains(&hid) {
        put_varint_field(&mut reply, 1, 1);
        return reply;
    }
    for u in &uids {
        let cid = proto::owned_character_id(*u).unwrap_or(0);
        if cid == 0 || !ctx.roster.contains(&cid) {
            put_varint_field(&mut reply, 1, 2);
            return reply;
        }
    }
    let mut st = ctx.state.clone();
    st.house.dispatched.retain(|(h, _)| *h != hid);
    for u in &uids {
        st.house.dispatched.push((hid, *u));
    }
    st.house.dispatch_at.insert(hid.to_string(), pg::now_secs());
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let sys = encode_house_sys(&st);
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut infos = Vec::new();
    if let Some(g) = gp::tables() {
        if let Some(row) = g.row("p_housetable", hid) {
            infos.push(encode_house(row, &ctx.state, pg::now_secs()));
        }
    }
    for i in infos {
        put_bytes_field_always(&mut reply, 2, &i);
    }
    put_bytes_field_always(&mut reply, 3, &sys);
    reply
}

fn house_exit(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let hid = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut st = ctx.state.clone();
    st.house.dispatched.retain(|(h, _)| *h != hid);
    st.house.dispatch_at.remove(&hid.to_string());
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &encode_house_sys(&ctx.state));
    b
}

fn house_claim_dispatch(ctx: &mut Ctx) -> Vec<u8> {
    let mut st = ctx.state.clone();
    let Some(pt) = pg::tables() else { return Vec::new() };
    let g = gp::tables();
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    for &(hid, uid) in &st.house.dispatched {
        let cid = proto::owned_character_id(uid).unwrap_or(0);
        if cid == 0 {
            continue;
        }
        let lv = st.char_get(proto::owned_inst_id(cid)).map(|c| c.level).unwrap_or(1);
        if let Some(gt) = g {
            // Use the first matching dispatch effect condition at character level.
            for (_k, r) in gt.rows("p_housedispatcheffecttable") {
                let conds = gp::listv(&r, "Condition");
                if conds.first().copied().unwrap_or(0) <= lv {
                    for (iid, cnt) in row_items(&r, &["Rewards"], &[]) {
                        if let Some(slot) = rewards.iter_mut().find(|(i, _)| *i == iid) {
                            slot.1 = slot.1.saturating_add(cnt);
                        } else {
                            rewards.push((iid, cnt));
                        }
                    }
                    break;
                }
            }
        }
        let _ = hid;
    }
    if rewards.is_empty() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 0);
        return b;
    }
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 1, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &encode_house_sys(&ctx.state));
    b
}

fn house_batch_dispatch(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut results = Vec::new();
    for fl in &f {
        if let Field::Bytes(1, b) = fl {
            let e = parse_fields(b);
            let hid = field_varint(&e, 1).unwrap_or(0) as u32;
            let mut uids = Vec::new();
            for x in &e {
                if let Field::Varint(2, v) = x {
                    uids.push(*v);
                } else if let Field::Bytes(2, bytes) = x {
                    let mut i = 0;
                    while let Some(v) = proto::get_varint(bytes, &mut i) {
                        uids.push(v);
                    }
                }
            }
            let mut st = ctx.state.clone();
            let mut code = 0u32;
            if !st.house.owned.contains(&hid) || uids.is_empty() {
                code = 1;
            } else {
                st.house.dispatched.retain(|(h, _)| *h != hid);
                for u in uids {
                    st.house.dispatched.push((hid, u));
                }
                st.house.dispatch_at.insert(hid.to_string(), pg::now_secs());
                let items = ctx.items.clone();
                let roster = ctx.roster.clone();
                if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
                    code = 2;
                }
            }
            let mut r = Vec::new();
            put_varint_field(&mut r, 1, hid as u64);
            put_varint_field(&mut r, 2, code as u64);
            results.push(r);
        }
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for r in results {
        put_bytes_field_always(&mut out, 2, &r);
    }
    out
}

fn house_batch_claim(ctx: &mut Ctx) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    b
}

fn house_claim_target(ctx: &mut Ctx) -> Vec<u8> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let group = house_target_group(&ctx.state);
    let targets: Vec<u32> = g
        .rows("p_housetargettable")
        .into_iter()
        .filter(|(_, r)| u32v(r, "GroupID") == group)
        .map(|(_, r)| u32v(&r, "ID"))
        .collect();
    let done = house_completed_targets(&ctx.state, group);
    if targets.is_empty() || targets.iter().any(|t| !done.contains(t)) || ctx.state.house.claimed_targets.contains(&group) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        put_varint_field(&mut b, 2, group as u64);
        return b;
    }
    let rewards = g
        .row("p_housegrouptable", group)
        .map(|r| row_items(r, &[], &[]))
        .unwrap_or_default();
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    st.house.claimed_targets.push(group);
    st.house.house_exp = st.house.house_exp.saturating_add(100);
    st.house.last_settle.insert("sys".to_string(), pg::now_secs());
    st.house.target_group = house_target_group(&st);
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    if !rewards.is_empty() {
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 1, 1, &mut frames);
    }
    frames.push((20519, encode_house_sys(&st)));
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, group as u64);
    put_item_id_count(&mut b, 3, &rewards);
    b
}

fn house_upgrade_sys(ctx: &mut Ctx) -> Vec<u8> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let cur = ctx.state.house.level.max(1);
    let max_level = g
        .rows("p_housegradetable")
        .into_iter()
        .filter_map(|(k, _)| k.parse::<u32>().ok())
        .max()
        .unwrap_or(1);
    if cur >= max_level {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        put_bytes_field_always(&mut b, 2, &encode_house_sys(&ctx.state));
        return b;
    }
    // Require at least one claimed target group, matching the live flow.
    if ctx.state.house.claimed_targets.is_empty() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 5);
        put_bytes_field_always(&mut b, 2, &encode_house_sys(&ctx.state));
        return b;
    }
    let mut st = ctx.state.clone();
    st.house.level = cur + 1;
    st.house.target_group = house_target_group(&st);
    let sys = encode_house_sys(&st);
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, vec![(20519, sys.clone())], false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &sys);
    b
}

fn house_butler_info(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if let Some(g) = gp::tables() {
        for (_k, r) in g.rows("p_houseinteriorbutlerskilltable") {
            let group = u32v(&r, "SkillGroup");
            let lv = u32v(&r, "SkillLevel");
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, u32v(&r, "ID") as u64);
            put_varint_field(&mut e, 2, group as u64);
            put_varint_field(&mut e, 3, lv as u64);
            let unlocked = r.get("DefaultUnlock").and_then(|v| v.as_bool()).unwrap_or(false)
                || ctx.state.house.butler_skills.contains(&(group, lv));
            if unlocked {
                put_varint_field(&mut e, 4, 1);
            }
            put_bytes_field_always(&mut out, 2, &e);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Affinity
// ---------------------------------------------------------------------------

fn affinity_level_for(cid: u32, exp: u32) -> u32 {
    // Legacy helper used by older callers/tests: treats `exp` as total EXP
    // accumulated since level 1 and applies per-level P_AffinityLevel.Exp
    // requirements sequentially. Runtime state uses affinity_state_lv_exp.
    affinity_advance(cid, 1, exp).0
}

fn affinity_requirement(cid: u32, level: u32) -> u32 {
    let Some(g) = gp::tables() else { return 0 };
    for (_, r) in g.rows("p_affinitylevel") {
        if u32v(&r, "CharacterID") == cid && u32v(&r, "Level") == level {
            return u32v(&r, "Exp");
        }
    }
    0
}

fn affinity_max_level(cid: u32) -> u32 {
    let Some(g) = gp::tables() else { return 1 };
    g.rows("p_affinitylevel")
        .into_iter()
        .filter(|(_, r)| u32v(r, "CharacterID") == cid)
        .map(|(_, r)| u32v(&r, "Level"))
        .max()
        .unwrap_or(1)
        .max(1)
}

/// Advance through per-level EXP requirements: P_AffinityLevel.Exp on row L
/// is the EXP needed to advance from level L to L+1, and EXP resets to the
/// remainder on level up (official 1004: L2 exp 410 + gift 400 = 810 -> L3
/// exp 310 because L2 Exp = 500).
fn affinity_advance(cid: u32, mut level: u32, mut exp: u32) -> (u32, u32) {
    let max = affinity_max_level(cid);
    let mut level = level.max(1).min(max);
    let mut guard = 0;
    while level < max && guard < 64 {
        guard += 1;
        let need = affinity_requirement(cid, level);
        if need == 0 || exp < need {
            break;
        }
        exp -= need;
        level += 1;
    }
    (level, exp)
}

/// Current (level, per-level exp) from persisted state, migrating legacy
/// cumulative EXP deterministically without mutating on reads.
fn affinity_state_lv_exp(st: &State, cid: u32) -> (u32, u32) {
    let key = cid.to_string();
    let raw = st.affinity.exps.get(&key).copied().unwrap_or(0);
    if st.affinity.per_level.get(&key).copied().unwrap_or(0) == 1 {
        let lv = st.affinity.levels.get(&key).copied().unwrap_or(1).max(1);
        affinity_advance(cid, lv, raw)
    } else {
        affinity_advance(cid, 1, raw)
    }
}

/// Current affinity level for a character, derived from persisted exp.
/// The stored `levels` map is only a cache and can be stale after formula or
/// table fixes, so every reader (info entry, reward eligibility) uses this.
fn affinity_current_level(st: &State, cid: u32) -> u32 {
    affinity_state_lv_exp(st, cid).0.max(1)
}

fn affinity_invites_remaining(st: &State) -> u32 {
    let used = if st.affinity.invite_day_key == gp::day_key() {
        st.affinity.invite_used_today
    } else {
        0
    };
    2u32.saturating_sub(used)
}

fn affinity_reward_claimed_key(cid: u32) -> String {
    // Kept inside the existing read_stage map for save compatibility with
    // `reward_<cid>` entries already written by earlier builds. The key prefix
    // is disjoint from the per-character red-point stage key (`<cid>`).
    format!("reward_{cid}")
}

fn affinity_claimed_reward_level(st: &State, cid: u32) -> u32 {
    st.affinity
        .read_stage
        .get(&affinity_reward_claimed_key(cid))
        .copied()
        .unwrap_or(0)
}

fn affinity_entry(ctx: &Ctx, cid: u32) -> Vec<u8> {
    affinity_entry_state(&ctx.state, cid)
}

fn affinity_entry_state(st: &State, cid: u32) -> Vec<u8> {
    let inst = proto::owned_inst_id(cid);
    let key = cid.to_string();
    let (level, exp) = affinity_state_lv_exp(st, cid);
    let today = gp::day_key();
    let used = if st.affinity.gift_day_key == today {
        st.affinity.gifts_today.get(&key).copied().unwrap_or(0)
    } else {
        0
    };
    let remaining = 3u32.saturating_sub(used);
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, inst);
    put_varint_field(&mut b, 2, level as u64);
    if exp != 0 {
        put_varint_field(&mut b, 3, exp as u64);
    }
    if let Some(&(_, _, pos)) = st.affinity.assistants.iter().find(|(c, _, _)| *c == cid) {
        if pos != 0 {
            put_varint_field(&mut b, 4, pos as u64);
        }
    }
    put_varint_field(&mut b, 5, remaining as u64);
    // AffinityInfo.claimed_reward_level (field 7): highest reward milestone
    // level already claimed. The client derives IsClaimed/CanClaim and the
    // Affinity_RewardItem red dot from this field, so it must be populated.
    let claimed = affinity_claimed_reward_level(st, cid);
    if claimed != 0 {
        put_varint_field(&mut b, 7, claimed as u64);
    }
    put_varint_field(&mut b, 8, st.affinity.companion_days.get(&key).copied().unwrap_or(1).max(1) as u64);
    if let Some(&n) = st.affinity.total_gifts.get(&key) {
        if n > 0 {
            put_varint_field(&mut b, 9, n as u64);
        }
    }
    let mut rp = Vec::new();
    if let Some(&rs) = st.affinity.read_stage.get(&key) {
        if rs > 0 {
            put_varint_field(&mut rp, 1, rs as u64);
        }
    }
    put_bytes_field_always(&mut b, 12, &rp);
    b
}

fn affinity_total_remaining(ctx: &Ctx) -> u32 {
    affinity_total_remaining_state(&ctx.state, &ctx.roster)
}

fn affinity_total_remaining_state(st: &State, roster: &[u32]) -> u32 {
    let today = gp::day_key();
    roster
        .iter()
        .map(|cid| {
            let used = if st.affinity.gift_day_key == today {
                st.affinity.gifts_today.get(&cid.to_string()).copied().unwrap_or(0)
            } else {
                0
            };
            3u32.saturating_sub(used)
        })
        .sum()
}

fn affinity_info(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut roster: Vec<u32> = ctx.roster.clone();
    roster.sort();
    for cid in roster {
        put_bytes_field_always(&mut out, 2, &affinity_entry(ctx, cid));
    }
    put_varint_field(&mut out, 3, affinity_total_remaining(ctx) as u64);
    put_varint_field(&mut out, 5, affinity_invites_remaining(&ctx.state) as u64);
    out
}

fn affinity_upsert(st: &mut State, cid: u32, exp: u32, gifts: u32, companion: bool) {
    let key = cid.to_string();
    let (lv, cur) = affinity_state_lv_exp(st, cid);
    let (new_lv, new_exp) = affinity_advance(cid, lv, cur.saturating_add(exp));
    st.affinity.exps.insert(key.clone(), new_exp);
    st.affinity.levels.insert(key.clone(), new_lv);
    st.affinity.per_level.insert(key.clone(), 1);
    if gifts > 0 {
        *st.affinity.total_gifts.entry(key).or_insert(0) += gifts;
    }
    if companion {
        *st.affinity.companion_days.entry(cid.to_string()).or_insert(0) += 1;
    }
}

fn affinity_assistant(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let pos = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(cid) = proto::owned_character_id(uid) else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    if !ctx.roster.contains(&cid) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 2);
        return b;
    }
    let mut st = ctx.state.clone();
    st.affinity.assistants.retain(|(c, _, _)| *c != cid);
    if pos != 0 {
        st.affinity.assistants.retain(|(_, _, p)| *p != pos);
        st.affinity.assistants.push((cid, uid, pos));
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    // Live response carries only changed entry; include all for robustness.
    for c in ctx.roster.clone() {
        put_bytes_field_always(&mut b, 2, &affinity_entry(ctx, c));
    }
    b
}

fn affinity_gift(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let is_invite = field_varint(&f, 3).unwrap_or(0) != 0;
    // Aggregate duplicate item ids before any validation or deduction so a
    // repeated id cannot pass per-entry checks and then underflow the bag.
    let mut gift_counts: BTreeMap<u32, u32> = BTreeMap::new();
    for fl in &f {
        if let Field::Bytes(2, b) = fl {
            let e = parse_fields(b);
            let id = field_varint(&e, 1).unwrap_or(0) as u32;
            let cnt = field_varint(&e, 2).unwrap_or(0) as u32;
            if id != 0 && cnt != 0 {
                let entry = gift_counts.entry(id).or_insert(0);
                *entry = entry.saturating_add(cnt);
            }
        }
    }
    let reply_err = |code: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        b
    };
    let Some(cid) = proto::owned_character_id(uid) else { return reply_err(1) };
    if !ctx.roster.contains(&cid) || gift_counts.is_empty() {
        return reply_err(2);
    }
    let Some(pt) = pg::tables() else { return reply_err(3) };
    let Some(g) = gp::tables() else { return reply_err(3) };
    let today = gp::day_key();
    let key = cid.to_string();
    let mut st = ctx.state.clone();
    let used = if st.affinity.gift_day_key == today {
        st.affinity.gifts_today.get(&key).copied().unwrap_or(0)
    } else {
        0
    };
    let count: u32 = gift_counts
        .values()
        .fold(0u32, |acc, c| acc.saturating_add(*c));
    if used.saturating_add(count) > 3 {
        return reply_err(4);
    }
    // Validate every row and the aggregated bag amount up front.
    for (&id, &cnt) in &gift_counts {
        if g.row("p_affinitygift", id).is_none() {
            // Unknown/un-authored gift rows are rejected, never zero-gain.
            return reply_err(2);
        }
        if pg::bag_count(ctx.items, id) < cnt {
            return reply_err(5);
        }
    }
    let mut items = ctx.items.clone();
    let mut frames = Vec::new();
    let mut exp_gain = 0u32;
    for (&id, &cnt) in &gift_counts {
        let Some(r) = g.row("p_affinitygift", id) else { return reply_err(2) };
        let basic = u32v(r, "BasicValue");
        let extra = u32v(r, "ExtraValue");
        let prefer = gp::listv(r, "PreferCharacters").contains(&cid);
        let gain = basic.saturating_add(if prefer { extra } else { 0 });
        exp_gain = exp_gain.saturating_add(gain.saturating_mul(cnt));
        let left = pg::bag_count(&items, id) - cnt;
        pg::bag_set_count(&mut items, id, left);
        frames.push(pn::bag_change_frame(31, &[(id, left)]));
    }
    if st.affinity.gift_day_key != today {
        st.affinity.gift_day_key = today.clone();
        st.affinity.gifts_today.clear();
    }
    *st.affinity.gifts_today.entry(key.clone()).or_insert(0) = used.saturating_add(count);
    affinity_upsert(&mut st, cid, exp_gain, count, false);
    // Daily Mission 4 (gift any character, subtype 124). Official successful
    // 22307 replies advance this mission; previously the event was never
    // recorded so the gift mission stayed at 0 despite completed gifts.
    crate::systems_extras::event_add(&mut st, 124, count);
    // Official 22306 reply carries the updated entry in 22307 and does not
    // invent a 22303 update_type 4 frame. Gift-via-invite additionally pushes
    // the authored letter 31150017 and memoir event type 27, param=letter id.
    if is_invite {
        let now = pg::now_secs();
        let mut letter = Vec::new();
        put_varint_field(&mut letter, 1, 31150017);
        if !ctx.state.letters_read.contains(&31150017) {
            put_varint_field(&mut letter, 2, 1);
        }
        put_varint_field(&mut letter, 3, now);
        let mut lf = Vec::new();
        put_bytes_field_always(&mut lf, 1, &letter);
        frames.push((23002, lf));
        let total_gifts = st.affinity.total_gifts.get(&key).copied().unwrap_or(count).max(1);
        let mut mem = Vec::new();
        put_varint_field(&mut mem, 1, uid);
        put_varint_field(&mut mem, 2, total_gifts as u64);
        put_varint_field(&mut mem, 3, 27);
        put_varint_field(&mut mem, 4, 31150017);
        put_varint_field(&mut mem, 5, now);
        put_varint_field(&mut mem, 6, st.affinity.companion_days.get(&key).copied().unwrap_or(1).max(1) as u64);
        let mut mf = Vec::new();
        put_bytes_field_always(&mut mf, 1, &mem);
        frames.push((22330, mf));
    }
    let total_remaining = affinity_total_remaining_state(&st, &ctx.roster);
    // Consume the authored affinity quest gift allowance, if the exact active
    // task/step prepared one for this recipient. Persist only after the gift
    // commit succeeds; rejected gifts never consume a quota.
    let (active_task, active_step) = ctx
        .task_state
        .as_ref()
        .map(|t| (t.task_id, t.step_idx as u32))
        .unwrap_or((0, 0));
    let mut quota_store = crate::affinity_quest::load(ctx.data_dir, ctx.account);
    let quota_use = crate::affinity_quest::consume_gift_for_step(
        &mut quota_store,
        active_task,
        active_step,
        cid,
    );
    if !pn::commit(ctx, st, items, ctx.roster.clone(), frames, true) {
        return reply_err(6);
    }
    if quota_use.is_some() {
        if let Err(e) = crate::affinity_quest::save(ctx.data_dir, ctx.account, &quota_store) {
            tracing::warn!("affinity quota save failed: {e}");
        }
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &affinity_entry(ctx, cid));
    put_varint_field(&mut b, 3, total_remaining as u64);
    let _ = pt;
    b
}

fn affinity_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let Some(cid) = proto::owned_character_id(uid) else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    if !ctx.roster.contains(&cid) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 2);
        return b;
    }
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(pt) = pg::tables() else { return Vec::new() };
    let level = affinity_current_level(&ctx.state, cid);
    let claimed = affinity_claimed_reward_level(&ctx.state, cid);
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    let mut new_claimed = claimed;
    for (_k, r) in g.rows("p_affinitylevel") {
        if u32v(&r, "CharacterID") != cid {
            continue;
        }
        let lv = u32v(&r, "Level");
        // Client UI marks a reward row claimable when its Level is <= current
        // affinity level and above claimed_reward_level. Claim all unlocked,
        // unclaimed milestones in one request and advance the high-water mark
        // even for rows whose Reward list happens to be empty, so the red dot
        // and claim button cannot get stuck.
        if lv == 0 || lv > level || lv <= claimed {
            continue;
        }
        new_claimed = new_claimed.max(lv);
        for (iid, cnt) in row_items(&r, &["Reward"], &[]) {
            if let Some(slot) = rewards.iter_mut().find(|(i, _)| *i == iid) {
                slot.1 = slot.1.saturating_add(cnt);
            } else {
                rewards.push((iid, cnt));
            }
        }
    }
    if new_claimed == claimed {
        // Nothing newly eligible (already claimed or level too low): idempotent
        // success with current affinity state and no item grant.
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 0);
        put_bytes_field_always(&mut b, 2, &affinity_entry(ctx, cid));
        return b;
    }
    let mut st = ctx.state.clone();
    st.affinity
        .read_stage
        .insert(affinity_reward_claimed_key(cid), new_claimed);
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    let has_rewards = !rewards.is_empty();
    if has_rewards {
        // Official trust rewards use reward reason/source 65.
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 65, 1, &mut frames);
    }
    if !pn::commit(ctx, st, items, roster, frames, has_rewards) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 6);
        return b;
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &affinity_entry(ctx, cid));
    if has_rewards {
        put_item_id_count(&mut b, 3, &rewards);
    }
    b
}

fn affinity_event(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let etype = field_varint(&f, 1).unwrap_or(0) as u32;
    let uid = field_varint(&f, 2).unwrap_or(0);
    let count = field_varint(&f, 3).unwrap_or(1).max(1) as u32;
    let mut st = ctx.state.clone();
    let Some(g) = gp::tables() else { return Vec::new() };
    let value = g
        .rows("p_affinityevent")
        .into_iter()
        .find(|(_, r)| u32v(r, "Event") == etype)
        .map(|(_, r)| u32v(&r, "AffinityValue"))
        .unwrap_or(0);
    let cid = proto::owned_character_id(uid)
        .filter(|c| st_cid_present(&st, ctx, *c))
        .unwrap_or_else(|| ctx.roster.first().copied().unwrap_or(1001));
    if value > 0 {
        affinity_upsert(&mut st, cid, value.saturating_mul(count), 0, false);
    }
    if uid != 0 && value == 0 {
        // Triggering an interaction counts the companion day once.
        let key = cid.to_string();
        let day_marker = format!("companion_{}", gp::day_key());
        if !st.guide_reads.contains(&st_string_hash(&day_marker, cid)) {
            st.guide_reads.push(st_string_hash(&day_marker, cid));
            *st.affinity.companion_days.entry(key).or_insert(0) += 1;
        }
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    b
}

fn st_cid_present(st: &State, ctx: &Ctx, cid: u32) -> bool {
    let _ = st;
    ctx.roster.contains(&cid)
}

fn st_string_hash(s: &str, cid: u32) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in s.bytes().chain(cid.to_le_bytes()) {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    (h & 0x7fff_ffff).max(1)
}

fn affinity_couple(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let action = field_varint(&f, 2).unwrap_or(0) as u32;
    let mut st = ctx.state.clone();
    let mut key = uid;
    if let Some(cid) = proto::owned_character_id(uid) {
        key = cid as u64;
        if action != 0 {
            let p = format!("couple_{}_{}", gp::day_key(), action);
            let h = st_string_hash(&p, 1);
            if !st.guide_reads.contains(&h) {
                st.guide_reads.push(h);
                if let Some(v) = st.affinity.memos.entry(cid.to_string()).or_insert_with(Vec::new).iter().max().copied() {
                    let _ = v;
                }
            }
        }
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, key);
    if action != 0 {
        put_varint_field(&mut b, 3, action as u64);
    }
    b
}

fn affinity_read_stage(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let stage = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(cid) = proto::owned_character_id(uid) else { return Vec::new() };
    let mut st = ctx.state.clone();
    let key = cid.to_string();
    let cur = st.affinity.read_stage.get(&key).copied().unwrap_or(0);
    st.affinity.read_stage.insert(key, cur.max(stage));
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uid);
    put_varint_field(&mut b, 3, ctx.state.affinity.read_stage.get(&cid.to_string()).copied().unwrap_or(0) as u64);
    b
}

fn parse_u64_list(f: &[Field], num: u32) -> Vec<u64> {
    let mut out = Vec::new();
    for fl in f {
        match fl {
            Field::Varint(n, v) if *n == num => out.push(*v),
            Field::Bytes(n, b) if *n == num => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    out.push(v);
                }
            }
            _ => {}
        }
    }
    out
}

fn affinity_read_list(body: &[u8], ctx: &mut Ctx, kind: u8) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let vals: Vec<u32> = parse_u64_list(&f, 2).into_iter().map(|v| v as u32).collect();
    let Some(cid) = proto::owned_character_id(uid) else { return Vec::new() };
    let key = cid.to_string();
    let mut st = ctx.state.clone();
    let target: &mut Vec<u32> = match kind {
        1 => st.affinity.read_intel.entry(key).or_insert_with(Vec::new),
        2 => st.affinity.read_voices.entry(key).or_insert_with(Vec::new),
        _ => st.affinity.read_photos.entry(key).or_insert_with(Vec::new),
    };
    for v in &vals {
        if !target.contains(v) {
            target.push(*v);
        }
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uid);
    put_packed_u32(&mut b, 3, &vals);
    b
}

fn affinity_read_intel(body: &[u8], ctx: &mut Ctx) -> Vec<u8> { affinity_read_list(body, ctx, 1) }
fn affinity_read_voice(body: &[u8], ctx: &mut Ctx) -> Vec<u8> { affinity_read_list(body, ctx, 2) }
fn affinity_read_photo(body: &[u8], ctx: &mut Ctx) -> Vec<u8> { affinity_read_list(body, ctx, 3) }

fn affinity_cover(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let photo = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(cid) = proto::owned_character_id(uid) else { return Vec::new() };
    let mut st = ctx.state.clone();
    st.affinity.cover_photos.insert(cid.to_string(), photo);
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uid);
    put_varint_field(&mut b, 3, photo as u64);
    b
}

fn affinity_read_memoir(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let ids = parse_u64_list(&f, 2);
    let Some(cid) = proto::owned_character_id(uid) else { return Vec::new() };
    let mut st = ctx.state.clone();
    for id in &ids {
        let v = *id as u32;
        if !st.affinity.read_memoirs.contains(&v) {
            st.affinity.read_memoirs.push(v);
        }
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uid);
    put_packed_u32(&mut b, 3, &ids.into_iter().map(|v| v as u32).collect::<Vec<_>>());
    let _ = cid;
    b
}

fn affinity_memoir_list(_body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    for &cid in ctx.roster.iter().take(4) {
        let inst = proto::owned_inst_id(cid);
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, inst);
        put_varint_field(&mut e, 2, 1);
        put_varint_field(&mut e, 3, 20);
        put_varint_field(&mut e, 5, ctx.state.affinity.companion_days.get(&cid.to_string()).copied().unwrap_or(1) as u64);
        put_varint_field(&mut e, 6, 1);
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn affinity_favorite(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let ev = field_varint(&f, 2).unwrap_or(0) as u32;
    let fav = field_varint(&f, 3).unwrap_or(0) != 0;
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uid);
    put_varint_field(&mut b, 3, ev as u64);
    if fav {
        put_varint_field(&mut b, 4, 1);
    }
    let _ = ctx;
    b
}

fn affinity_invite(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let loc = field_varint(&f, 2).unwrap_or(0) as u32;
    let scenario = field_varint(&f, 3).unwrap_or(0) as u32;
    let Some(cid) = proto::owned_character_id(uid) else { return Vec::new() };
    if !ctx.roster.contains(&cid) {
        return Vec::new();
    }
    let today = gp::day_key();
    let mut st = ctx.state.clone();
    if st.affinity.invite_day_key != today {
        st.affinity.invite_day_key = today;
        st.affinity.invite_used_today = 0;
    }
    if st.affinity.invite_used_today >= 2 {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    st.affinity.invite_used_today += 1;
    let key = cid.to_string();
    let counts = st.affinity.invite_counts.entry(key.clone()).or_default();
    let cnt = match counts.iter_mut().find(|(l, _)| *l == loc) {
        Some((_, c)) => {
            *c += 1;
            *c
        }
        None => {
            counts.push((loc, 1));
            1
        }
    };
    let locs = st.affinity.invite_locations.entry(key.clone()).or_default();
    match locs.iter_mut().find(|(l, _)| *l == loc) {
        Some((_, sc)) => {
            if scenario != 0 && !sc.contains(&scenario) {
                sc.push(scenario);
            }
        }
        None => locs.push((loc, if scenario != 0 { vec![scenario] } else { Vec::new() })),
    }
    // Official 22333 invite grants the authored affinity event EXP (Key 12
    // Value 30, observed 380 -> 410 at level 2).
    let invite_exp = gp::tables()
        .and_then(|g| {
            g.rows("p_affinitycommon")
                .into_iter()
                .find(|(_, r)| u32v(r, "Key") == 12 || u32v(r, "ID") == 12)
                .map(|(_, r)| u32v(&r, "Value"))
        })
        .filter(|&v| v > 0)
        .unwrap_or(30);
    affinity_upsert(&mut st, cid, invite_exp, 0, false);
    let mut ntf = Vec::new();
    put_bytes_field_always(&mut ntf, 1, &affinity_entry_state(&st, cid));
    put_varint_field(&mut ntf, 2, 1);
    put_varint_field(&mut ntf, 3, invite_exp as u64);
    let roster = ctx.roster.clone();
    let mut info = Vec::new();
    put_varint_field(&mut info, 1, 0);
    let mut sorted = roster.clone();
    sorted.sort();
    for c in sorted {
        put_bytes_field_always(&mut info, 2, &affinity_entry_state(&st, c));
    }
    put_varint_field(&mut info, 3, affinity_total_remaining_state(&st, &roster) as u64);
    put_varint_field(&mut info, 5, affinity_invites_remaining(&st) as u64);
    let frames = vec![(22303u32, ntf), (22302u32, info)];
    let items = ctx.items.clone();
    if !pn::commit(ctx, st, items, roster, frames, false) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uid);
    put_varint_field(&mut b, 3, loc as u64);
    put_varint_field(&mut b, 4, cnt as u64);
    put_varint_field(&mut b, 5, affinity_invites_remaining(&ctx.state) as u64);
    b
}

fn affinity_rollback(_body: &[u8], _ctx: &mut Ctx) -> Vec<u8> {
    // Official 22336 acknowledgement for 22335 is an empty body.
    Vec::new()
}

fn affinity_memoir_list_dummy() {}
fn coffee_packed_u32s(fields: &[Field<'_>], num: u32) -> Vec<u32> {
    let Some(b) = proto::field_bytes(fields, num) else { return Vec::new() };
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let mut v: u64 = 0;
        let mut sh = 0u32;
        while i < b.len() {
            let x = b[i];
            i += 1;
            v |= u64::from(x & 0x7f) << sh;
            if x < 0x80 { break; }
            sh += 7;
            if sh >= 64 { break; }
        }
        out.push(v as u32);
    }
    out
}

fn unpack_u64s(fields: &[Field<'_>], num: u32) -> Vec<u64> {
    // `repeated uint64` accepts both the packed (bytes, wire type 2) encoding
    // emitted by the official client and unpacked repeated varint fields.
    // Multiple packed chunks are valid protobuf too, so consume every field
    // with this number in wire order.
    let mut out = Vec::new();
    for f in fields {
        match f {
            Field::Varint(n, v) if *n == num => out.push(*v),
            Field::Bytes(n, b) if *n == num => {
                let mut i = 0usize;
                while i < b.len() {
                    let mut v: u64 = 0;
                    let mut sh = 0u32;
                    while i < b.len() {
                        let x = b[i];
                        i += 1;
                        v |= u64::from(x & 0x7f) << sh;
                        if x < 0x80 { break; }
                        sh += 7;
                        if sh >= 64 { break; }
                    }
                    out.push(v);
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(serde::Deserialize, Default)]
struct WindRoadFile {
    #[serde(default)]
    groups: Vec<WindRoadGroup>,
    #[serde(default)]
    unlockable: Vec<WindRoadUnlock>,
}
#[derive(serde::Deserialize, Default, Clone)]
struct WindRoadGroup {
    sub_region_id: u64,
    #[serde(default)]
    wind_road_id: Vec<u64>,
}
#[derive(serde::Deserialize, Default, Clone)]
struct WindRoadUnlock {
    wind_road_id: u64,
    sub_region_id: u64,
}

fn wind_road_catalog(ctx: &Ctx) -> WindRoadFile {
    std::fs::read(ctx.data_dir.join("wind_roads.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<WindRoadFile>(&b).ok())
        .unwrap_or_default()
}

fn wind_roads_info(ctx: &Ctx) -> Vec<u8> {
    let cat = wind_road_catalog(ctx);
    let mut out = Vec::new();
    for g in cat.groups.iter() {
        let mut ids = g.wind_road_id.clone();
        for extra in ctx.state.wind_roads.iter() {
            if let Some(u) = cat.unlockable.iter().find(|u| u.wind_road_id == u64::from(*extra)) {
                if u.sub_region_id == g.sub_region_id && !ids.contains(&u.wind_road_id) {
                    ids.push(u.wind_road_id);
                }
            }
        }
        if ids.is_empty() { continue; }
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, g.sub_region_id);
        proto::put_packed_varints(&mut e, 2, &ids);
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn wind_road_unlock(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let road_id = field_varint(&f, 1).unwrap_or(0);
    let cat = wind_road_catalog(ctx);
    let mut sub = cat
        .unlockable
        .iter()
        .find(|u| u.wind_road_id == road_id)
        .map(|u| u.sub_region_id)
        .unwrap_or(0);
    if sub == 0 {
        for g in cat.groups.iter() {
            if g.wind_road_id.contains(&road_id) {
                sub = g.sub_region_id;
                break;
            }
        }
    }
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    put_varint_field(&mut reply, 2, road_id);
    if sub == 0 {
        return reply;
    }
    let baseline = cat
        .groups
        .iter()
        .find(|g| g.sub_region_id == sub)
        .map(|g| g.wind_road_id.contains(&road_id))
        .unwrap_or(false);
    let mut st = ctx.state.clone();
    let already = baseline || st.wind_roads.contains(&(road_id as u32));
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if !already {
        st.wind_roads.push(road_id as u32);
        let mut data = Vec::new();
        put_varint_field(&mut data, 1, sub);
        proto::put_packed_varints(&mut data, 2, &[road_id]);
        let mut ntf = Vec::new();
        put_bytes_field_always(&mut ntf, 2, &data);
        frames.push((proto::CMD_SC_21208, ntf));
        if !pn::commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
            return reply;
        }
    }
    reply
}

/// 20019/20020 (`cs_map.proto`): CS_Expose_Get_Line_Data { repeated uint64
/// line_ids = 1 } -> SC_Expose_Get_Line_Data { int32 ret = 1;
/// repeated ExposeLineData lines = 2 }, where ExposeLineData { uint64
/// line_id = 1; uint32 expose_count = 2 }. The official capture
/// (mitm-1797807599-1 online 145000/166000) returns one entry per requested
/// line id with expose_count 0 omitted. The client only requests ids from its
/// P_LineMonsterLimitData rows for the current world, so config-present /
/// no-player-data is the normal fresh-account case. Per-line daily expose
/// counts are not tracked locally (no P_LineMonsterLimitData export and no
/// 20021 line-update capture), so real counts cannot be derived yet.
pub(crate) fn expose_line_data(body: &[u8]) -> Vec<u8> {
    let f = parse_fields(body);
    let ids = unpack_u64s(&f, 1);
    let mut out = Vec::new();
    for id in ids {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id);
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

/// 20023/20024 (`cs_map.proto`): ExposeRegionData carries region_id (1) and
/// expose_count (2, omitted when 0). Counts come from persisted sub-region
/// expose victories (`State::expose_counts`, block_id == region_id per the
/// official 20025 push). Unknown ids are still echoed with 0 because the
/// P_RegionMonsterLimitData config table is not present in local data; the
/// client only requests ids from that table, matching the proto rule
/// "config present, no player data -> 0".
pub(crate) fn expose_region_count(body: &[u8], counts: &BTreeMap<u64, u32>) -> Vec<u8> {
    let f = parse_fields(body);
    let ids = unpack_u64s(&f, 1);
    let mut out = Vec::new();
    for id in ids {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id);
        if let Some(c) = counts.get(&id).copied() {
            if c > 0 {
                put_varint_field(&mut e, 2, c as u64);
            }
        }
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn coffee_item_pairs(vals: &[String]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for s in vals {
        let mut parts = s.split('=');
        let id = parts.next().and_then(|x| x.trim().parse::<u32>().ok()).unwrap_or(0);
        let cnt = parts.next().and_then(|x| x.trim().parse::<u32>().ok()).unwrap_or(0);
        if id != 0 && cnt != 0 {
            out.push((id, cnt));
        }
    }
    out
}

fn coffee_stage_unlocked(g: &gp::Gameplay, completed: &std::collections::BTreeMap<u32, u32>, row: &serde_json::Value) -> bool {
    let args = listv_str(row, "Args");
    if args.is_empty() {
        return true;
    }
    let need = u32v(row, "NeedCount").max(1);
    let got = args
        .iter()
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .filter(|id| completed.contains_key(id))
        .count() as u32;
    let _ = g;
    got >= need
}

fn coffee_stage_info(ctx: &Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(g) = gp::tables() else { return out };
    let mut rows: Vec<(u32, &serde_json::Value)> = g
        .rows("p_coffeestage")
        .into_iter()
        .map(|(_, r)| (u32v(r, "ID"), r))
        .collect();
    rows.sort_by_key(|(id, _)| *id);
    for (id, row) in rows {
        let best = ctx.state.coffee.best.get(&id).copied();
        let unlocked = coffee_stage_unlocked(g, &ctx.state.coffee.best, row);
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        if let Some(b) = best {
            put_varint_field(&mut e, 2, 2);
            put_varint_field(&mut e, 3, b as u64);
            if let Some(st) = ctx.state.coffee.stars.get(&id) {
                if !st.is_empty() {
                    let vals: Vec<u64> = st.iter().map(|v| *v as u64).collect();
                    proto::put_packed_varints(&mut e, 4, &vals);
                }
            }
        } else if unlocked {
            put_varint_field(&mut e, 2, 1);
        } else {
            put_varint_field(&mut e, 6, u32v(row, "NeedCount").max(1) as u64);
        }
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn coffee_start(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let stage_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let err = |code: u32, sid: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        put_varint_field(&mut b, 2, sid as u64);
        b
    };
    let Some(g) = gp::tables() else { return err(1, stage_id) };
    let Some(row) = g.row("p_coffeestage", stage_id).cloned() else { return err(2, stage_id) };
    if ctx.state.coffee.best.get(&stage_id).is_none()
        && !coffee_stage_unlocked(g, &ctx.state.coffee.best, &row)
    {
        return err(3, stage_id);
    }
    let mut st = ctx.state.clone();
    st.coffee.active_stage = stage_id;
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if !pn::commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), std::mem::take(&mut frames), false) {
        return err(1, stage_id);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, stage_id as u64);
    b
}

fn coffee_finish(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let stage_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let total_score = field_varint(&f, 2).unwrap_or(0) as u32;
    let stars: Vec<u32> = coffee_packed_u32s(&f, 3);
    let Some(g) = gp::tables() else { return {
        let mut b = Vec::new(); put_varint_field(&mut b, 1, 1); b } };
    let Some(row) = g.row("p_coffeestage", stage_id).cloned() else {
        let mut b = Vec::new(); put_varint_field(&mut b, 1, 2); return b; };
    if ctx.state.coffee.best.get(&stage_id).is_none()
        && !coffee_stage_unlocked(g, &ctx.state.coffee.best, &row)
    {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 3);
        b
    } else {
        let mut st = ctx.state.clone();
        let mut items = ctx.items.clone();
        let mut roster = ctx.roster.clone();
        let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
        let first_clear = st.coffee.best.get(&stage_id).is_none();
        let prev = st.coffee.best.get(&stage_id).copied().unwrap_or(0);
        let is_new_best = total_score > prev;
        if is_new_best {
            st.coffee.best.insert(stage_id, total_score);
            st.coffee.stars.insert(stage_id, stars.clone());
        }
        // Rank reward order observed officially: star 1 -> B, star 2 -> A,
        // star 3 -> S (33671001 index_star [1,2,3] -> 20,20,10).
        let mut reward_pairs: Vec<(u32, u32)> = Vec::new();
        for &sidx in stars.iter() {
            let key = match sidx {
                1 => "RankRewardB",
                2 => "RankRewardA",
                3 => "RankRewardS",
                _ => continue,
            };
            for pair in coffee_item_pairs(&listv_str(&row, key)) {
                reward_pairs.push(pair);
            }
        }
        if !reward_pairs.is_empty() {
            if let Some(pt) = pg::tables() {
                pg::grant_items(pt, &mut st, &mut items, &mut roster, &reward_pairs, 97, 1, &mut frames);
            }
        }
        st.coffee.active_stage = 0;
        // Daily/global event 106 (GES_CoffeeFinishLevel): authored
        // p_coffeestage/p_coffeeaddins unlock conditions need 1 per stage id.
        // Count each distinct stage only once so replays cannot farm it.
        if first_clear {
            event_add(&mut st, 106, 1);
        }
        if !pn::commit(ctx, st, items, roster, frames, true) {
            let mut b = Vec::new(); put_varint_field(&mut b, 1, 1); return b;
        }
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 0);
        put_varint_field(&mut b, 2, stage_id as u64);
        put_varint_field(&mut b, 3, total_score as u64);
        if !stars.is_empty() {
            let vals: Vec<u64> = stars.iter().map(|v| *v as u64).collect();
            proto::put_packed_varints(&mut b, 4, &vals);
        }
        for (iid, cnt) in reward_pairs {
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, iid as u64);
            put_varint_field(&mut e, 2, cnt as u64);
            put_bytes_field_always(&mut b, 5, &e);
        }
        if is_new_best { put_varint_field(&mut b, 6, 1); }
        b
    }
}

fn coffee_claim(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let stage_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let times = field_varint(&f, 2).unwrap_or(1).clamp(1, 99) as u32;
    let err = |code: u32| -> Vec<u8> {
        let mut b = Vec::new(); put_varint_field(&mut b, 1, code as u64); b
    };
    if ctx.state.coffee.best.get(&stage_id).is_none() { return err(2); }
    let Some(g) = gp::tables() else { return err(1) };
    let Some(row) = g.row("p_coffeestage", stage_id).cloned() else { return err(2) };
    let mut rewards = coffee_item_pairs(&listv_str(&row, "ReplayReward"));
    for (_, c) in rewards.iter_mut() { *c = c.saturating_mul(times); }
    if rewards.is_empty() { return err(3); }
    // p_coffeestage.ReplayRiskCost is the authored Free Time risk cost, but
    // the Free Time resource id/balance/debit is still unverified, so this
    // claim consumes no resource. Do not advance daily subtype 114
    // (GES_RiskValueCost) until an actual evidence-backed debit occurs;
    // crediting a "cost" mission for an undebited claim is phantom progress.
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if let Some(pt) = pg::tables() {
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 98, 1, &mut frames);
    }
    st.coffee.claims = st.coffee.claims.saturating_add(times);
    if !pn::commit(ctx, st, items, roster, frames, true) { return err(1); }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for (iid, cnt) in rewards {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, iid as u64);
        put_varint_field(&mut e, 2, cnt as u64);
        put_bytes_field_always(&mut b, 2, &e);
    }
    b
}

fn coffee_active(ctx: &Ctx) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    if ctx.state.coffee.active_stage != 0 {
        put_varint_field(&mut b, 2, ctx.state.coffee.active_stage as u64);
    }
    if let Some(g) = gp::tables() {
        let mut ingre: Vec<u64> = Vec::new();
        let mut rows: Vec<(u32, &serde_json::Value)> = g.rows("p_coffeeingre").into_iter().map(|(_, r)| (u32v(r, "ID"), r)).collect();
        rows.sort_by_key(|(id, _)| *id);
        for (id, row) in rows {
            if coffee_stage_unlocked(g, &ctx.state.coffee.best, row) { ingre.push(id as u64); }
        }
        if !ingre.is_empty() { proto::put_packed_varints(&mut b, 3, &ingre); }
        let mut addins: Vec<u64> = Vec::new();
        let mut rows: Vec<(u32, &serde_json::Value)> = g.rows("p_coffeeaddins").into_iter().map(|(_, r)| (u32v(r, "ID"), r)).collect();
        rows.sort_by_key(|(id, _)| *id);
        for (id, row) in rows {
            if coffee_stage_unlocked(g, &ctx.state.coffee.best, row) { addins.push(id as u64); }
        }
        if !addins.is_empty() { proto::put_packed_varints(&mut b, 4, &addins); }
    }
    b
}

fn talent_node_info(node_id: u32, level: u32) -> Vec<u8> {
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, node_id as u64);
    put_varint_field(&mut e, 2, level as u64);
    e
}

fn talent_query(ctx: &Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    for &cid in ctx.roster.iter() {
        let inst = proto::owned_inst_id(cid);
        let mut ti = Vec::new();
        put_varint_field(&mut ti, 1, inst);
        if let Some(nodes) = ctx.state.talents.get(&inst.to_string()) {
            let mut list: Vec<(u32, u32)> = nodes
                .iter()
                .filter(|(_, lv)| **lv > 0)
                .map(|(&n, &l)| (n, l))
                .collect();
            list.sort_unstable();
            for (nid, lv) in list {
                put_bytes_field_always(&mut ti, 2, &talent_node_info(nid, lv));
            }
        }
        put_bytes_field_always(&mut out, 2, &ti);
    }
    out
}

fn talent_level_up(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let inst = field_varint(&f, 1).unwrap_or(0);
    let node_id = field_varint(&f, 2).unwrap_or(0) as u32;
    let err = |code: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        b
    };
    let Some(cid) = proto::owned_character_id(inst) else { return err(2) };
    if !ctx.roster.contains(&cid) || node_id == 0 {
        return err(2);
    }
    let Some(g) = gp::tables() else { return err(1) };
    let Some(pt) = pg::tables() else { return err(1) };
    let tpl = g
        .rows_where("p_talenttemplatetable", "CharacterID", cid)
        .first()
        .map(|r| u32v(r, "TemplateID"))
        .unwrap_or(0);
    let node = g
        .rows_where("p_talentnodetable", "TemplateID", tpl)
        .into_iter()
        .find(|r| u32v(r, "NodeID") == node_id)
        .cloned();
    let Some(node) = node else { return err(2) };
    let unlock = u32v(&node, "UnlockLevel");
    let cs = ctx.state.char_get(inst).cloned().unwrap_or_default();
    if unlock > 0 && cs.level < unlock {
        return err(3);
    }
    let cur_map = ctx.state.talents.get(&inst.to_string()).cloned().unwrap_or_default();
    for pid in gp::listv(&node, "ParentIDList") {
        if cur_map.get(&pid).copied().unwrap_or(0) == 0 {
            return err(4);
        }
    }
    let cur_lv = cur_map.get(&node_id).copied().unwrap_or(0);
    let skill_row = g
        .rows_where("p_talentskillcontenttable", "CharacterID", cid)
        .into_iter()
        .find(|r| u32v(r, "NodeID") == node_id && u32v(r, "Level") == cur_lv + 1)
        .cloned();
    let (cost_row, next_lv, is_skill) = if let Some(row) = skill_row {
        let need_break = u32v(&row, "BreakLevel");
        if need_break > 0 && cs.break_level < need_break {
            return err(4);
        }
        (row, cur_lv + 1, true)
    } else {
        let attr_row = g
            .rows_where("p_talentattributecontenttable", "CharacterID", cid)
            .into_iter()
            .find(|r| u32v(r, "NodeID") == node_id)
            .cloned();
        match attr_row {
            Some(row) => {
                if cur_lv >= 1 {
                    return err(5);
                }
                (row, 1, false)
            }
            None => return err(2),
        }
    };
    let _ = is_skill;
    let costs = row_items(&cost_row, &["ItemIDList"], &["ItemCountList"]);
    let money = u32v(&cost_row, "MoneyCount");
    for &(iid, cnt) in costs.iter() {
        if pg::bag_count(ctx.items, iid) < cnt {
            return err(6);
        }
    }
    if money > 0 && ctx.state.wallet(1) < u64::from(money) {
        return err(6);
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if money > 0 {
        st.spend_money(1, u64::from(money));
        frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(1), 1)));
    }
    let mut changed: Vec<(u32, u32)> = Vec::new();
    for &(iid, cnt) in costs.iter() {
        let left = pg::bag_count(&items, iid).saturating_sub(cnt);
        pg::bag_set_count(&mut items, iid, left);
        changed.push((iid, left));
    }
    if !changed.is_empty() {
        frames.push(pn::bag_change_frame(14, &changed));
    }
    st.talents
        .entry(inst.to_string())
        .or_default()
        .insert(node_id, next_lv);
    // Official 10502 success also refreshes the character's 20802 overview
    // attributes and pushes 10504 before the 10503 response.
    frames.extend(pn::attrib_ntf_for_state(&st, &[inst]));
    let mut ntf = Vec::new();
    put_varint_field(&mut ntf, 1, inst);
    put_bytes_field_always(&mut ntf, 2, &talent_node_info(node_id, next_lv));
    frames.push((proto::CMD_SC_10504, ntf));
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return err(1);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, inst);
    put_bytes_field_always(&mut b, 3, &talent_node_info(node_id, next_lv));
    b
}


// c_urbanmemorytable currently carries the single authored memory 1001.
const URBAN_MEMORY_ID: u32 = 1001;

/// Authored level thresholds for the urban memory from
/// p_urbanmemorylevelgrouptable (client P_UrbanMemoryLevelGroupTable).
/// Rows are keyed by UrbanMemoryLevel, and LevelExp is the EXP needed to
/// advance from the previous level into that level (the client's submit UI
/// shows `CurExp / LevelConfig[CurLevel + 1].LevelExp` and the wire field is
/// "current level experience"). The unrelated p_urbanmemorylevelegrouptable
/// only carries rows for UrbanMemoryID 100001, not this memory.
fn urban_memory_level_table(g: &gp::Gameplay) -> BTreeMap<u32, u32> {
    let mut levels = BTreeMap::new();
    for row in g.rows_where("p_urbanmemorylevelgrouptable", "UrbanMemoryID", URBAN_MEMORY_ID) {
        let level = u32v(row, "UrbanMemoryLevel");
        let need = u32v(row, "LevelExp");
        if level > 0 && need > 0 {
            levels.insert(level, need);
        }
    }
    levels
}

/// Consume current-level EXP against the authored per-level thresholds.
/// Never advances past the highest authored level; at that level EXP is
/// capped to the authored final bar so it cannot grow past the table.
fn urban_memory_apply_exp(level: u32, exp: u32, levels: &BTreeMap<u32, u32>) -> (u32, u32) {
    let Some((&max_level, &max_need)) = levels.iter().next_back() else {
        return (level.max(1), exp);
    };
    let mut lv = level.max(1).min(max_level);
    let mut xp = exp;
    while lv < max_level {
        let need = levels.get(&(lv + 1)).copied().unwrap_or(0);
        if need == 0 || xp < need {
            break;
        }
        xp -= need;
        lv += 1;
    }
    if lv == max_level {
        xp = xp.min(max_need.max(1));
    }
    (lv, xp)
}

/// Persisted Urban Recollections progress shared by the 10810 query reply and
/// the 10812 observation push so re-entry renders the same frozen snapshot.
struct UrbanMemoryProgress {
    level: u32,
    experience: u32,
    /// Fresh accounts keep the captured first-login shape (id-only entry);
    /// once anything is persisted the stored level/EXP must be sent.
    has_progress: bool,
    observe: Vec<(u32, u32)>,
}

fn urban_memory_progress(st: &State) -> UrbanMemoryProgress {
    let mut observe: Vec<(u32, u32)> = st
        .observe_collection
        .iter()
        .filter(|(_, &state)| state != 0)
        .map(|(&id, &state)| (id, state))
        .collect();
    observe.sort_unstable();
    let has_progress =
        !observe.is_empty() || st.urban_memory_level > 1 || st.urban_memory_exp > 0;
    UrbanMemoryProgress {
        level: st.urban_memory_level.max(1),
        experience: st.urban_memory_exp,
        has_progress,
        observe,
    }
}

fn urban_memory_info_payload(st: &State) -> Vec<u8> {
    let snapshot = urban_memory_progress(st);
    let mut out = Vec::new();
    let mut um = Vec::new();
    put_varint_field(&mut um, 1, URBAN_MEMORY_ID as u64);
    if snapshot.has_progress {
        // Wire spec: UrbanMemoryInfo.id#1, level#2, experience#3, rewards#4.
        // level_rewards is left absent until reward-claim state is evidenced;
        // emitting rows here would invent unearned/claimed reward flags.
        put_varint_field(&mut um, 2, snapshot.level as u64);
        put_varint_field(&mut um, 3, snapshot.experience as u64);
    }
    put_bytes_field_always(&mut out, 2, &um);
    for (id, state) in snapshot.observe {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        put_varint_field(&mut e, 2, state as u64);
        put_bytes_field_always(&mut out, 3, &e);
    }
    out
}

fn urban_memory_info(ctx: &Ctx) -> Vec<u8> {
    urban_memory_info_payload(&ctx.state)
}

fn urban_memory_observe(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let cfg_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut build = |code: u32, state: u32, level: u32, exp: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        put_varint_field(&mut b, 2, cfg_id as u64);
        put_varint_field(&mut b, 3, state as u64);
        put_varint_field(&mut b, 4, level as u64);
        put_varint_field(&mut b, 5, exp as u64);
        b
    };
    let Some(g) = gp::tables() else { return build(1, 0, 0, 0) };
    let Some(row) = g.row("p_observecollectiontable", cfg_id).cloned() else {
        return build(1, 0, 0, 0);
    };
    let levels = urban_memory_level_table(g);
    if ctx.state.observe_collection.get(&cfg_id).copied().unwrap_or(0) == 2 {
        let (level, exp) = urban_memory_apply_exp(
            ctx.state.urban_memory_level,
            ctx.state.urban_memory_exp,
            &levels,
        );
        return build(0, 2, level, exp);
    }
    let mut st = ctx.state.clone();
    st.observe_collection.insert(cfg_id, 2);
    let observe_exp: u32 = {
        // Client reads ObserveExp as [urban_memory_id, exp]. The authored
        // p_observecollectiontable rows leave it unset, so fall back to the
        // memory's p_urbanmemorytable.ItemExp (authored 1) instead of an
        // invented 100 that would overshoot the 10-level table in one observe.
        let vals = gp::listv(&row, "ObserveExp");
        vals.get(1).copied().filter(|v| *v > 0).unwrap_or_else(|| {
            g.row("p_urbanmemorytable", URBAN_MEMORY_ID)
                .map(|r| u32v(r, "ItemExp"))
                .filter(|v| *v > 0)
                .unwrap_or(1)
        })
    };
    st.urban_memory_exp = st.urban_memory_exp.saturating_add(observe_exp);
    let (level, exp) = urban_memory_apply_exp(st.urban_memory_level, st.urban_memory_exp, &levels);
    st.urban_memory_level = level;
    st.urban_memory_exp = exp;
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    for s in listv_str(&row, "RewardItem") {
        let mut parts = s.split('=');
        let id = parts.next().and_then(|x| x.trim().parse::<u32>().ok()).unwrap_or(0);
        let cnt = parts.next().and_then(|x| x.trim().parse::<u32>().ok()).unwrap_or(0);
        if id != 0 && cnt != 0 {
            rewards.push((id, cnt));
        }
    }
    if !rewards.is_empty() {
        if let Some(pt) = pg::tables() {
            pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 67, 1, &mut frames);
        }
    }
    let info = urban_memory_info_payload(&st);
    frames.push((proto::CMD_SC_10811, info));
    let final_level = st.urban_memory_level;
    let final_exp = st.urban_memory_exp;
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return build(1, 0, 0, 0);
    }
    build(0, 2, final_level, final_exp)
}

// ---------------------------------------------------------------------------
// Constellation
// ---------------------------------------------------------------------------

fn constellation_points(st: &State, cid: u32) -> Vec<u32> {
    let mut p = st.constellation.activated.get(&cid.to_string()).cloned().unwrap_or_default();
    p.sort();
    p.dedup();
    p
}

fn constellation_elem(st: &State, cid: u32) -> Vec<u8> {
    let inst = proto::owned_inst_id(cid);
    let pts = constellation_points(st, cid);
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, inst);
    put_packed_u32(&mut e, 2, &pts);
    e
}

fn constellation_query(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut roster = ctx.roster.clone();
    roster.sort();
    for cid in roster {
        let pts = constellation_points(&ctx.state, cid);
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, proto::owned_inst_id(cid));
        put_packed_u32(&mut e, 2, &pts);
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

fn constellation_active(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let point = field_varint(&f, 2).unwrap_or(0) as u32;
    let err = |code: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        b
    };
    let Some(cid) = proto::owned_character_id(uid) else { return err(1) };
    let Some(tb) = pg::tables() else { return err(5) };
    // p_characterconstconfig.MaxConstellationLevel (authored 6).
    let max_points = tb.config_u64("character_const", "MaxConstellationLevel", 6) as u32;
    if !ctx.roster.contains(&cid) || point == 0 || point > max_points {
        return err(2);
    }
    let pts = constellation_points(&ctx.state, cid);
    if pts.contains(&point) || point > pts.len() as u32 + 1 {
        return err(3);
    }
    // P_CharacterTable.Awaken_Item_Id (exported per character as
    // progression.json characters.<cid>.awaken_item); client
    // s_CSM_PDD_ConstellationData:GetActiveConstellationCostInfo charges 1.
    let item = tb
        .character(cid)
        .and_then(|c| c.get("awaken_item"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    if item == 0 {
        return err(2);
    }
    if pg::bag_count(ctx.items, item) < 1 {
        return err(4);
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut frames = Vec::new();
    let left = pg::bag_count(&items, item) - 1;
    pg::bag_set_count(&mut items, item, left);
    frames.push(pn::bag_change_frame(76, &[(item, left)]));
    let entry = st.constellation.activated.entry(cid.to_string()).or_default();
    if !entry.contains(&point) {
        entry.push(point);
    }
    entry.sort();
    frames.extend(pn::attrib_ntf_for_state(&st, &[uid]));
    let elem = constellation_elem(&st, cid);
    if !pn::commit(ctx, st, items, ctx.roster.clone(), frames, true) {
        return err(6);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &elem);
    b
}

// ---------------------------------------------------------------------------
// World skill tree
// ---------------------------------------------------------------------------

fn world_tree_nodes_for(tree: u32, st: &State) -> Vec<Vec<u8>> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let mut ids: Vec<u32> = g
        .rows("p_worldskilltreenodetable")
        .into_iter()
        .filter(|(_, r)| u32v(r, "TreeType") == tree)
        .map(|(_, r)| u32v(&r, "ID"))
        .collect();
    ids.sort();
    let mut out = Vec::new();
    for id in ids {
        let lv = st.world_skill.node_levels.get(&id.to_string()).copied().unwrap_or(0);
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        if lv > 0 {
            put_varint_field(&mut e, 2, lv as u64);
        }
        out.push(e);
    }
    out
}

fn world_tree_info(tree: u32, st: &State) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, tree as u64);
    for n in world_tree_nodes_for(tree, st) {
        put_bytes_field_always(&mut b, 3, &n);
    }
    b
}

fn world_tree_data(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut trees: Vec<u32> = gp::tables()
        .map(|g| g.rows("p_worldskilltreenodetable").into_iter().map(|(_, r)| u32v(&r, "TreeType")).filter(|&t| t != 0).collect())
        .unwrap_or_default();
    trees.sort();
    trees.dedup();
    for t in trees {
        put_bytes_field_always(&mut out, 2, &world_tree_info(t, &ctx.state));
    }
    out
}

fn world_tree_upgrade(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let node_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let tree = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(node) = g.row("p_worldskilltreenodetable", node_id).cloned() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let tree = if tree != 0 { tree } else { u32v(&node, "TreeType") };
    let cur = ctx.state.world_skill.node_levels.get(&node_id.to_string()).copied().unwrap_or(0);
    let next = cur + 1;
    let Some(lvrow) = g
        .rows("p_worldskilltreenodeleveltable")
        .into_iter()
        .find(|(_, r)| u32v(r, "NodeID") == node_id && u32v(r, "Level") == next)
        .map(|(_, r)| r.clone())
    else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 2);
        return b;
    };
    // Check prerequisites configured on the node.
    let pre_ids = gp::listv(&node, "PrerequisiteIDs");
    let pre_lvs = gp::listv(&node, "PrerequisiteLevels");
    for (i, pid) in pre_ids.iter().enumerate() {
        let need = pre_lvs.get(i).copied().unwrap_or(1);
        let got = ctx.state.world_skill.node_levels.get(&pid.to_string()).copied().unwrap_or(0);
        if got < need {
            let mut b = Vec::new();
            put_varint_field(&mut b, 1, 3);
            return b;
        }
    }
    // CostItems use "id:count" syntax.
    let mut costs: Vec<(u32, u32)> = Vec::new();
    for s in gp::listv_str(&lvrow, "CostItems") {
        if let Some((a, b)) = s.split_once('=').or_else(|| s.split_once(':')) {
            if let (Ok(id), Ok(cnt)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                costs.push((id, cnt));
            }
        }
    }
    for &(id, cnt) in &costs {
        if pg::bag_count(ctx.items, id) < cnt {
            let mut b = Vec::new();
            put_varint_field(&mut b, 1, 4);
            return b;
        }
    }
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut frames = Vec::new();
    let changes: Vec<(u32, u32)> = costs
        .iter()
        .map(|&(id, cnt)| {
            let left = pg::bag_count(&items, id) - cnt;
            pg::bag_set_count(&mut items, id, left);
            (id, left)
        })
        .collect();
    if !changes.is_empty() {
        frames.push(pn::bag_change_frame(1, &changes));
    }
    st.world_skill.node_levels.insert(node_id.to_string(), next);
    // World-skill node level-up is GES_WorldSkillNodeLevel (129), not
    // GES_RoleLvUp (1). Achievements/newbie filter its row ID arg against
    // p_worldskilltreenodeleveltable.ID; event_add records the subtype count.
    event_add(&mut st, 129, 1);
    let info = world_tree_info(tree, &st);
    if !pn::commit(ctx, st, items, ctx.roster.clone(), frames, true) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 5);
        return b;
    }
    let _ = pt;
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &info);
    b
}

// ---------------------------------------------------------------------------
// Intel center
// ---------------------------------------------------------------------------

fn intel_total(st: &State) -> u64 {
    if st.intel.total_coin_earned == 0 {
        10_000
    } else {
        st.intel.total_coin_earned
    }
}

fn intel_info_payload(st: &State) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, st.intel.level.max(1) as u64);
    put_varint_field(&mut b, 4, intel_total(st));
    b
}

fn intel_claim(ctx: &mut Ctx) -> Vec<u8> {
    let mut st = ctx.state.clone();
    // Accrue a conservative building income (one intel level's base rate per
    // claim) so upgrades can be reached naturally.
    let gain = 5_000u64 * u64::from(st.intel.level.max(1));
    st.intel.total_coin_earned = intel_total(&st).saturating_add(gain);
    let total = st.intel.total_coin_earned;
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let frames = vec![(23409, {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, total);
        b
    })];
    if !pn::commit(ctx, st, items, roster, frames, false) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, gain);
    b
}

fn intel_upgrade(ctx: &mut Ctx) -> Vec<u8> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let cur = ctx.state.intel.level.max(1);
    let max_level = g.rows("p_intellevel").into_iter().map(|(_, r)| u32v(&r, "IntelLevel")).max().unwrap_or(1);
    let Some(next) = g
        .rows("p_intellevel")
        .into_iter()
        .find(|(_, r)| u32v(r, "IntelLevel") == cur + 1)
        .map(|(_, r)| r.clone())
    else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    };
    let _ = max_level;
    let cost = u32v(&next, "UpgradeCost");
    let cur_total = intel_total(&ctx.state);
    if cur < 1 || (cur_total < u64::from(cost) && cur != 1) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 5);
        return b;
    }
    let rewards = row_items(&next, &["Reward"], &[]);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    // The live upgrade moves the cumulative metric up by the upgrade cost
    // (10k -> 30k at level 2). This keeps progression monotonic locally.
    st.intel.total_coin_earned = cur_total.saturating_add(u64::from(cost)).max(cur_total);
    st.intel.level = cur + 1;
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    if !rewards.is_empty() {
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 1, 1, &mut frames);
    }
    frames.push((23409, {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, st.intel.total_coin_earned);
        b
    }));
    if !pn::commit(ctx, st, items, roster, frames, true) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, (cur + 1) as u64);
    put_item_id_count(&mut b, 3, &rewards);
    put_varint_field(&mut b, 4, ctx.state.intel.total_coin_earned);
    b
}

// ---------------------------------------------------------------------------
// Letters
// ---------------------------------------------------------------------------

fn letters_list(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    // Only expose letters that are actually delivered, read or replied for
    // this account. Never invent a list from the first few authored rows.
    let mut ids: Vec<u32> = ctx.state.letters_read.iter().copied().collect();
    for &id in &crate::story_letters::load(ctx.data_dir, ctx.account).delivered {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for &(id, _) in &ctx.state.letters_replied {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort();
    for id in ids {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        let replied = ctx.state.letters_replied.iter().find(|(x, _)| *x == id).map(|(_, o)| *o);
        let state = if replied.is_some() { 3 } else if ctx.state.letters_read.contains(&id) { 2 } else { 1 };
        put_varint_field(&mut e, 2, state as u64);
        let now = pg::now_secs();
        put_varint_field(&mut e, 3, now);
        if state >= 2 {
            put_varint_field(&mut e, 4, now);
        }
        if let Some(opt) = replied {
            put_varint_field(&mut e, 5, now);
            put_varint_field(&mut e, 6, opt as u64);
        }
        put_bytes_field_always(&mut out, 2, &e);
    }
    put_varint_field(&mut out, 3, 1);
    out
}

fn letter_read(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let id = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut st = ctx.state.clone();
    if id != 0 && !st.letters_read.contains(&id) {
        st.letters_read.push(id);
        let items = ctx.items.clone();
        let roster = ctx.roster.clone();
        let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, id as u64);
    b
}

fn letter_reply(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let id = field_varint(&f, 1).unwrap_or(0) as u32;
    let option = field_varint(&f, 2).unwrap_or(0) as u32;
    let err = |code: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        b
    };
    let ok_reply = |id: u32, option: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 0);
        put_varint_field(&mut b, 2, id as u64);
        let mut ld = Vec::new();
        put_varint_field(&mut ld, 1, id as u64);
        put_varint_field(&mut ld, 2, 3);
        put_varint_field(&mut ld, 6, option as u64);
        put_bytes_field_always(&mut b, 3, &ld);
        b
    };
    if id == 0 || option == 0 {
        return err(1);
    }
    // Official only allows replying to a delivered letter. The persisted
    // story-letter store is authoritative; already-read/replied legacy state
    // also proves delivery for accounts created before the store existed.
    let letters = crate::story_letters::load(ctx.data_dir, ctx.account);
    let delivered = letters.delivered.contains(&id)
        || ctx.state.letters_read.contains(&id)
        || ctx.state.letters_replied.iter().any(|(x, _)| *x == id);
    if !delivered {
        return err(4);
    }
    // Validate that the letter is authored and the option belongs to its
    // ReplyTemp. Unknown letter rows/options are rejected.
    if let Some(g) = gp::tables() {
        let Some(letter) = g.row("p_letters", id) else {
            return err(2);
        };
        let temp = u32v(letter, "ReplyTemp");
        if temp != 0 {
            let ok = g
                .rows("p_letter_replycontent")
                .into_iter()
                .any(|(_, r)| u32v(r, "TempId") == temp && u32v(r, "OptionId") == option);
            if !ok {
                return err(2);
            }
        }
    }
    // Replies are immutable. Repeating the same option is an idempotent
    // success (no state change); a different option is rejected.
    if let Some(&(_, prev)) = ctx.state.letters_replied.iter().find(|(x, _)| *x == id) {
        if prev == option {
            return ok_reply(id, option);
        }
        return err(3);
    }
    let mut st = ctx.state.clone();
    if !st.letters_read.contains(&id) {
        st.letters_read.push(id);
    }
    st.letters_replied.push((id, option));
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        return Vec::new();
    }
    ok_reply(id, option)
}

fn letter_get_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let id = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(row) = g.row("p_letters", id).cloned() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    if ctx.state.letters_rewarded.contains(&id) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    }
    let rewards = row_items(&row, &["Reward"], &[]);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    st.letters_rewarded.push(id);
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    if !rewards.is_empty() {
        pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 1, 1, &mut frames);
    }
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, id as u64);
    put_item_id_count(&mut b, 3, &rewards);
    b
}

fn letter_mark_opened(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let page = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    if page != 0 {
        put_varint_field(&mut b, 2, page as u64);
    }
    let _ = ctx;
    b
}

// ---------------------------------------------------------------------------
// Item exchange and blind box
// ---------------------------------------------------------------------------

fn mini_exchange(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let src = field_varint(&f, 1).unwrap_or(0) as u32;
    let count = field_varint(&f, 2).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let row = g
        .rows("p_exchangechargetable")
        .into_iter()
        .find(|(_, r)| u32v(r, "NeedItemID") == src)
        .map(|(_, r)| r.clone());
    let Some(row) = row else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    };
    let need_unit = u32v(&row, "NeedItemCount").max(1);
    let dest = u32v(&row, "DestItemID");
    let dest_unit = u32v(&row, "DestItemCount").max(1);
    if count == 0 || count % need_unit != 0 {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    }
    let units = count / need_unit;
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    let use_type = pt.item_use_type(src);
    let ok = if use_type == 9 {
        let mt = pt
            .money_type_for_item(src)
            .or_else(|| pt.item_param(src).first().copied())
            .unwrap_or(0);
        if mt != 0 && st.wallet(mt) >= u64::from(count) {
            st.spend_money(mt, u64::from(count));
            frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(mt), mt)));
            true
        } else {
            false
        }
    } else if pg::bag_count(&items, src) >= count {
        let left = pg::bag_count(&items, src) - count;
        pg::bag_set_count(&mut items, src, left);
        frames.push(pn::bag_change_frame(1, &[(src, left)]));
        true
    } else {
        false
    };
    if !ok {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 5);
        return b;
    }
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &[(dest, dest_unit.saturating_mul(units))], 1, 1, &mut frames);
    let _ = st;
    if !pn::commit(ctx, st, items, roster, frames, true) {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 6);
        return b;
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, src as u64);
    put_varint_field(&mut b, 3, count as u64);
    put_varint_field(&mut b, 4, dest as u64);
    put_varint_field(&mut b, 5, dest_unit.saturating_mul(units) as u64);
    b
}

fn mini_multi_exchange(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let id = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(row) = g
        .rows("p_exchangetable")
        .into_iter()
        .find(|(_, r)| {
            let rid = u32v(r, "ID")
                .max(r.get("ID").and_then(|v| v.as_u64()).unwrap_or(0) as u32);
            rid == id || u32v(r, "DestItemID") == id
        })
        .map(|(_, r)| r.clone())
    else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    };
    let need = u32v(&row, "NeedItemID");
    let need_cnt = u32v(&row, "NeedItemCount").max(1);
    let dest = u32v(&row, "DestItemID");
    let dest_cnt = u32v(&row, "DestItemCount").max(1);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    let ok = if pt.item_use_type(need) == 9 {
        let mt = pt.money_type_for_item(need).or_else(|| pt.item_param(need).first().copied()).unwrap_or(0);
        if mt != 0 && st.wallet(mt) >= u64::from(need_cnt) {
            st.spend_money(mt, u64::from(need_cnt));
            frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(mt), mt)));
            true
        } else {
            false
        }
    } else if pg::bag_count(&items, need) >= need_cnt {
        let left = pg::bag_count(&items, need) - need_cnt;
        pg::bag_set_count(&mut items, need, left);
        frames.push(pn::bag_change_frame(1, &[(need, left)]));
        true
    } else {
        false
    };
    if !ok {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 5);
        return b;
    }
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &[(dest, dest_cnt)], 1, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, id as u64);
    b
}

fn blindbox_data() -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if let Some(g) = gp::tables() {
        if let Some(r) = g.row("p_blindboxtable", 1) {
            let aid = u32v(r, "Activity_ID");
            let mut info = Vec::new();
            put_varint_field(&mut info, 1, aid as u64);
            put_bytes_field_always(&mut out, 4, &info);
        }
    }
    out
}

fn blindbox_draw(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let activity = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let Some(table) = g.row("p_blindboxtable", 1).cloned() else { return Vec::new() };
    let aid = u32v(&table, "Activity_ID");
    let aid = if activity != 0 { activity } else { aid };
    let pull_count = u32v(&table, "Pull_Count").max(1);
    let mut draws = ctx.state.blind_draws.iter().filter(|(a, _)| *a == aid).count() as u32;
    if draws >= pull_count {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 4);
        return b;
    }
    let cost_list = gp::listv(&table, "Coin_Costs");
    let cost = cost_list.get(draws as usize).copied().unwrap_or(0);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    if cost != 0 {
        // Blindbox coins use the same ticket currency observed in the table.
        let coin = 21_100_001u32;
        if pg::bag_count(&items, coin) < cost {
            let mut b = Vec::new();
            put_varint_field(&mut b, 1, 5);
            return b;
        }
        let left = pg::bag_count(&items, coin) - cost;
        pg::bag_set_count(&mut items, coin, left);
        frames.push(pn::bag_change_frame(1, &[(coin, left)]));
    }
    // Weighted drop selection from p_blindboxdroptable for slot `draws`.
    let mut choices: Vec<(u32, u32)> = Vec::new();
    for (_k, r) in g.rows("p_blindboxdroptable") {
        if u32v(&r, "Blind_Box_ID") != u32v(&table, "Blind_Box_ID") {
            continue;
        }
        let weights = gp::listv(&r, "Pull_Weights");
        let w = weights.get(draws as usize).copied().unwrap_or(0);
        if w > 0 {
            choices.push((u32v(&r, "ID"), w));
        }
    }
    if choices.is_empty() {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 6);
        return b;
    }
    let total: u32 = choices.iter().map(|(_, w)| *w).sum();
    let mut seed = pg::now_millis() ^ u64::from(draws) ^ (u64::from(ctx.role_id) << 7);
    seed ^= seed >> 30;
    seed = seed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mut n = (seed % u64::from(total)) as u32;
    let mut chosen_id = choices[0].0;
    for (id, w) in choices {
        if n < w {
            chosen_id = id;
            break;
        }
        n -= w;
    }
    let Some(drop) = g.row("p_blindboxdroptable", chosen_id).cloned() else { return Vec::new() };
    let item_id = u32v(&drop, "Item_ID");
    let item_count = u32v(&drop, "Item_Count").max(1);
    let mut st = ctx.state.clone();
    st.blind_draws.push((aid, chosen_id));
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &[(item_id, item_count)], 1, 1, &mut frames);
    if !pn::commit(ctx, st, items, roster, frames, true) {
        return Vec::new();
    }
    let _ = draws;
    draws = ctx.state.blind_draws.iter().filter(|(a, _)| *a == aid).count() as u32;
    let mut recs = Vec::new();
    for (a, id) in ctx.state.blind_draws.iter().filter(|(a, _)| *a == aid) {
        let mut r = Vec::new();
        put_varint_field(&mut r, 1, *id as u64);
        put_varint_field(&mut r, 2, pg::now_secs());
        recs.push(r);
        let _ = a;
    }
    let last = recs.last().cloned().unwrap_or_default();
    let mut info = Vec::new();
    put_varint_field(&mut info, 1, aid as u64);
    for r in recs {
        put_bytes_field_always(&mut info, 2, &r);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_bytes_field_always(&mut b, 2, &last);
    put_bytes_field_always(&mut b, 4, &info);
    let _ = draws;
    b
}

// ---------------------------------------------------------------------------
// Case basic tracking
// ---------------------------------------------------------------------------

fn case_data(_body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(cat) = crate::cases::catalog() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 0);
        return b;
    };
    crate::cases::case_data_response(&ctx.state.case, cat)
}

fn case_clue_put(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(cat) = crate::cases::catalog() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let mut st = ctx.state.clone();
    let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
    let resp = crate::cases::clue_put_req_with_frames(&mut st.case, cat, body, &mut extra);
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    ctx.extra.extend(extra);
    resp.0
}

fn case_clue_unput(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(cat) = crate::cases::catalog() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let mut st = ctx.state.clone();
    let resp = crate::cases::clue_unput_req(&mut st.case, cat, body);
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    resp
}

fn case_clue_deduce(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(cat) = crate::cases::catalog() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let mut st = ctx.state.clone();
    let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
    let resp = crate::cases::clue_deduce_req_with_frames(&mut st.case, cat, body, &mut extra);
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    ctx.extra.extend(extra);
    resp.0
}

fn case_publish(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(cat) = crate::cases::catalog() else {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        return b;
    };
    let mut st = ctx.state.clone();
    let mut extra: Vec<(u32, Vec<u8>)> = Vec::new();
    let resp = crate::cases::publish_req(&mut st.case, cat, body, &mut extra);
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    ctx.extra.extend(extra);
    resp
}

fn case_evidence_decrypted(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let eid = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut b = Vec::new();
    let result = if let Some(cat) = crate::cases::catalog() {
        if cat.clues.is_empty() {
            1
        } else if eid == 1003 {
            0
        } else {
            1
        }
    } else {
        1
    };
    if result != 0 {
        put_varint_field(&mut b, 1, result as u64);
    }
    put_varint_field(&mut b, 2, eid as u64);
    let _ = ctx;
    b
}

fn case_back(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let case_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let back_type = field_varint(&f, 2).unwrap_or(0) as u32;
    let mut b = Vec::new();
    // Checkpoint rollback requires authored checkpoint state; report honest
    // failure rather than inventing a successful rewind.
    put_varint_field(&mut b, 1, 1);
    put_varint_field(&mut b, 2, back_type as u64);
    let pc = if let Some(cat) = crate::cases::catalog() {
        crate::cases::encode_processing_case(&ctx.state.case, cat, case_id)
    } else {
        Vec::new()
    };
    if !pc.is_empty() {
        put_bytes_field_always(&mut b, 3, &pc);
    }
    b
}

fn case_claim_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let case_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut b = Vec::new();
    let claimed = ctx.state.case.reward_claimed.contains(&case_id);
    put_varint_field(&mut b, 1, if claimed { 1 } else { 1 }); // honest failure until reward table lifecycle is verified
    put_varint_field(&mut b, 2, case_id as u64);
    b
}

fn case_mark_video(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let video = field_varint(&f, 1).unwrap_or(0) as u32;
    let mut st = ctx.state.clone();
    if video != 0 && !st.case.played_videos.contains(&video) {
        st.case.played_videos.push(video);
        let items = ctx.items.clone();
        let roster = ctx.roster.clone();
        let _ = pn::commit(ctx, st, items, roster, Vec::new(), false);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, video as u64);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::TaskState;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn init_tables() -> bool {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("gameplay.json").exists() || !dir.join("progression.json").exists() {
            return false;
        }
        if gp::tables().is_none() {
            crate::systems::init(&dir);
        }
        if pg::tables().is_none() {
            pg::init(&dir);
        }
        gp::tables().is_some() && pg::tables().is_some()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_sysworld_{tag}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn gift_item(id: u32, cnt: u32) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, id as u64);
        proto::put_varint_field(&mut b, 2, cnt as u64);
        b
    }

    fn gift_body(cid: u32, items: &[(u32, u32)]) -> Vec<u8> {
        let mut body = Vec::new();
        proto::put_varint_field(&mut body, 1, proto::owned_inst_id(cid));
        for &(id, cnt) in items {
            proto::put_bytes_field_always(&mut body, 2, &gift_item(id, cnt));
        }
        body
    }

    fn result_code(resp: &[u8]) -> u64 {
        let f = parse_fields(resp);
        // Proto3 omits explicit zero: a success response has no field 1.
        field_varint(&f, 1).unwrap_or(0)
    }

    fn task_at(task_id: u32, step_idx: usize) -> TaskState {
        TaskState {
            task_id,
            task_type: 1,
            step_idx,
            progress: HashMap::new(),
            finished: Vec::new(),
            steps_passed: Vec::new(),
        }
    }

    fn run_gift(
        dir: &std::path::Path,
        account: &str,
        cid: u32,
        items: &mut Vec<(u32, u32)>,
        roster: &mut Vec<u32>,
        state: &mut State,
        task: &Option<TaskState>,
        body: &[u8],
    ) -> (Vec<u8>, Vec<(u32, Vec<u8>)>) {
        let mut extra = Vec::new();
        let resp = {
            let mut ctx = Ctx {
                data_dir: dir,
                account,
                state,
                items,
                roster,
                role_gender: 0,
                role_id: 0,
                role_name: Vec::new(),
                role_named: false,
                task_state: task,
                engine: None,
                extra: &mut extra,
            };
            affinity_gift(body, &mut ctx)
        };
        let _ = cid;
        (resp, extra)
    }

    #[test]
    fn affinity_gift_aggregates_duplicates_and_rejects_unknown_rows() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("gift_dup");
        let mut state = State::default();
        let mut roster = vec![1004];
        // Two duplicate components of 1 each, but the bag holds only 1.
        let mut items = vec![(21900003u32, 1u32)];
        let body = gift_body(1004, &[(21900003, 1), (21900003, 1)]);
        let (resp, _extra) = run_gift(
            &dir,
            "u_dup",
            1004,
            &mut items,
            &mut roster,
            &mut state,
            &None,
            &body,
        );
        assert_ne!(result_code(&resp), 0, "duplicate overdraw must be rejected");
        assert_eq!(items, vec![(21900003, 1)], "bag must not underflow/mutate");
        assert!(state.affinity.exps.is_empty());

        // Unknown gift row is rejected instead of zero-gain acceptance.
        let mut items = vec![(29999999u32, 1u32)];
        let body = gift_body(1004, &[(29999999, 1)]);
        let (resp, _extra) = run_gift(
            &dir,
            "u_unknown",
            1004,
            &mut items,
            &mut roster,
            &mut state,
            &None,
            &body,
        );
        assert_ne!(result_code(&resp), 0, "unknown gift row must be rejected");
        assert_eq!(items, vec![(29999999, 1)]);
        assert!(state.affinity.exps.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn affinity_gift_consumes_quota_for_active_step_only() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("gift_step");
        let mut store = crate::affinity_quest::Store::default();
        crate::affinity_quest::prepare_step_at(
            &mut store,
            41012,
            3,
            0,
            &[(4101200300, 53, 1004, 1, 0)],
        );
        crate::affinity_quest::save(&dir, "u_step", &store).unwrap();

        let mut state = State::default();
        let mut roster = vec![1004];
        // Wrong step: gift succeeds but must not consume the step-3 quota.
        let mut items = vec![(21900003u32, 1u32)];
        let task = Some(task_at(41012, 2));
        let body = gift_body(1004, &[(21900003, 1)]);
        let (resp, _extra) = run_gift(
            &dir,
            "u_step",
            1004,
            &mut items,
            &mut roster,
            &mut state,
            &task,
            &body,
        );
        assert_eq!(result_code(&resp), 0);
        let q = crate::affinity_quest::load(&dir, "u_step");
        assert_eq!(q.quotas["4101200300"].remaining, 1);

        // Matching step consumes once and persists.
        let mut state = State::default();
        let mut items = vec![(21900003u32, 1u32)];
        let task = Some(task_at(41012, 3));
        let (resp, _extra) = run_gift(
            &dir,
            "u_step",
            1004,
            &mut items,
            &mut roster,
            &mut state,
            &task,
            &body,
        );
        assert_eq!(result_code(&resp), 0);
        let q = crate::affinity_quest::load(&dir, "u_step");
        assert_eq!(q.quotas["4101200300"].remaining, 0);
        assert_eq!(q.quotas["4101200300"].consumed, 1);
        assert!(items.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn reply_body(letter_id: u32, option: u32) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, letter_id as u64);
        proto::put_varint_field(&mut b, 2, option as u64);
        b
    }

    fn run_world(
        dir: &std::path::Path,
        account: &str,
        cmd: u32,
        body: &[u8],
        state: &mut State,
    ) -> (u32, Vec<u8>) {
        let mut items = Vec::new();
        let mut roster = vec![1001u32, 1002];
        let task = None;
        let mut extra = Vec::new();
        let mut ctx = Ctx {
            data_dir: dir,
            account,
            state,
            items: &mut items,
            roster: &mut roster,
            role_gender: 0,
            role_id: 0,
            role_name: Vec::new(),
            role_named: false,
            task_state: &task,
            engine: None,
            extra: &mut extra,
        };
        handle(cmd, body, &mut ctx).expect("handled cmd")
    }

    fn world_cmd_frames(
        dir: &std::path::Path,
        account: &str,
        cmd: u32,
        body: &[u8],
        state: &mut State,
        items: &mut Vec<(u32, u32)>,
        roster: &mut Vec<u32>,
    ) -> (u32, Vec<u8>, Vec<(u32, Vec<u8>)>) {
        let task = None;
        let mut extra = Vec::new();
        let mut ctx = Ctx {
            data_dir: dir,
            account,
            state,
            items,
            roster,
            role_gender: 0,
            role_id: 0,
            role_name: Vec::new(),
            role_named: false,
            task_state: &task,
            engine: None,
            extra: &mut extra,
        };
        let (cmd, resp) = handle(cmd, body, &mut ctx).expect("handled cmd");
        (cmd, resp, extra)
    }

    fn world_cmd(
        dir: &std::path::Path,
        account: &str,
        cmd: u32,
        body: &[u8],
        state: &mut State,
        items: &mut Vec<(u32, u32)>,
        roster: &mut Vec<u32>,
    ) -> (u32, Vec<u8>) {
        let (cmd, resp, _frames) = world_cmd_frames(dir, account, cmd, body, state, items, roster);
        (cmd, resp)
    }

    fn field_u32(n: u32) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, u64::from(n));
        b
    }

    fn coffee_finish_body(stage: u32, score: u32, stars: &[u8]) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, u64::from(stage));
        proto::put_varint_field(&mut b, 2, u64::from(score));
        proto::put_bytes_field_always(&mut b, 3, stars);
        b
    }

    fn coffee_claim_body(stage: u32, times: u32) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, u64::from(stage));
        proto::put_varint_field(&mut b, 2, u64::from(times));
        b
    }

    fn claim_item_pairs(resp: &[u8]) -> Vec<(u32, u32)> {
        let f = parse_fields(resp);
        let mut out = Vec::new();
        for fl in &f {
            if let Field::Bytes(2, b) = fl {
                let ef = parse_fields(b);
                out.push((
                    field_varint(&ef, 1).unwrap_or(0) as u32,
                    field_varint(&ef, 2).unwrap_or(0) as u32,
                ));
            }
        }
        out
    }

    #[test]
    fn coffee_lifecycle_records_daily_events_and_persists_reconnect() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("coffee_lifecycle");
        let acct = "u_coffee";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1001u32];

        // Start stage 1: active stage persists for reconnect 23508.
        let (cmd, resp) = world_cmd(
            &dir, acct, 23502, &field_u32(33671001), &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 23503);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(state.coffee.active_stage, 33671001);
        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.coffee.active_stage, 33671001);

        let (cmd, act) = world_cmd(&dir, acct, 23508, &[], &mut state, &mut items, &mut roster);
        assert_eq!(cmd, 23509);
        let af = parse_fields(&act);
        assert_eq!(field_varint(&af, 1).unwrap_or(0), 0);
        assert_eq!(field_varint(&af, 2), Some(33671001));

        // Locked stage 2 is rejected before stage 1 is cleared.
        let (_, resp) = world_cmd(
            &dir, acct, 23502, &field_u32(33671002), &mut state, &mut items, &mut roster,
        );
        assert_eq!(result_code(&resp), 3);
        assert_eq!(state.coffee.active_stage, 33671001);

        // First clear: best/stars/active persist and event 106 advances once.
        let fin = coffee_finish_body(33671001, 864, &[1, 2, 3]);
        let (cmd, resp) = world_cmd(&dir, acct, 23504, &fin, &mut state, &mut items, &mut roster);
        assert_eq!(cmd, 23505);
        assert_eq!(result_code(&resp), 0);
        let rf = parse_fields(&resp);
        assert_eq!(field_varint(&rf, 3), Some(864));
        assert_eq!(field_varint(&rf, 6), Some(1));
        assert_eq!(state.coffee.best.get(&33671001), Some(&864));
        assert_eq!(state.coffee.stars.get(&33671001), Some(&vec![1, 2, 3]));
        assert_eq!(state.coffee.active_stage, 0);
        assert_eq!(state.activity.daily.progress.get("106"), Some(&1));
        {
            let task = None;
            let mut extra = Vec::new();
            let ctx = Ctx {
                data_dir: &dir,
                account: acct,
                state: &mut state,
                items: &mut items,
                roster: &mut roster,
                role_gender: 0,
                role_id: 0,
                role_name: Vec::new(),
                role_named: false,
                task_state: &task,
                engine: None,
                extra: &mut extra,
            };
            assert_eq!(
                crate::systems_extras::event_value(ctx.state, &ctx, 106, &["33671001".to_string()]),
                1
            );
            assert_eq!(
                crate::systems_extras::event_value(ctx.state, &ctx, 106, &["33671002".to_string()]),
                0
            );
            assert_eq!(crate::systems_extras::event_value(ctx.state, &ctx, 106, &[]), 1);
        }
        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.coffee.best.get(&33671001), Some(&864));
        assert_eq!(loaded.coffee.stars.get(&33671001), Some(&vec![1, 2, 3]));
        assert_eq!(loaded.activity.daily.progress.get("106"), Some(&1));

        // Replaying a cleared stage updates best but does not farm event 106.
        let fin2 = coffee_finish_body(33671001, 900, &[1, 2, 3]);
        let (_, resp) = world_cmd(&dir, acct, 23504, &fin2, &mut state, &mut items, &mut roster);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(state.coffee.best.get(&33671001), Some(&900));
        assert_eq!(state.activity.daily.progress.get("106"), Some(&1));

        // Replay claim grants rewards and increments claims without any
        // evidence-backed Free Time debit. It must not credit daily subtype
        // 114 (GES_RiskValueCost): spending progress with no spend is phantom.
        let (cmd, resp) = world_cmd(
            &dir, acct, 23506, &coffee_claim_body(33671001, 2), &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 23507);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(claim_item_pairs(&resp), vec![(21100008, 8000)]);
        assert_eq!(state.coffee.claims, 2);
        assert!(
            state.activity.daily.progress.get("114").is_none(),
            "no Free Time debit must not advance subtype 114"
        );
        assert_eq!(state.wallet(1), 0, "Free Time is not represented as money wallet");
        assert_eq!(state.stamina, None, "coffee claim must not touch Vitality");
        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.coffee.claims, 2);
        assert!(
            loaded.activity.daily.progress.get("114").is_none(),
            "phantom subtype 114 must not persist"
        );
        assert_eq!(loaded.coffee.best.get(&33671001), Some(&900));

        // Claims still accumulate and persist, but still no 114 without debit.
        let (_, resp) = world_cmd(
            &dir, acct, 23506, &coffee_claim_body(33671001, 3), &mut state, &mut items, &mut roster,
        );
        assert_eq!(result_code(&resp), 0);
        assert_eq!(claim_item_pairs(&resp), vec![(21100008, 12000)]);
        assert_eq!(state.coffee.claims, 5);
        assert!(state.activity.daily.progress.get("114").is_none());
        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.coffee.claims, 5);
        assert!(loaded.activity.daily.progress.get("114").is_none());

        // Claim before any clear is rejected and leaves events unchanged.
        let mut fresh = State::default();
        let (_, resp) = world_cmd(
            &dir, "u_coffee_empty", 23506, &coffee_claim_body(33671001, 1),
            &mut fresh, &mut items, &mut roster,
        );
        assert_eq!(result_code(&resp), 2);
        assert!(fresh.activity.daily.progress.get("114").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn coffee_finish_daily_progress_persists_only_on_commit_success() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("coffee_finish_rollback");
        let acct = "u_coffee_finish_rollback";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1001u32];

        let (cmd, resp) = world_cmd(
            &dir, acct, 23502, &field_u32(33671001), &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 23503);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(state.coffee.active_stage, 33671001);

        // Force roster save failure after the bag write: finish's commit must
        // roll back and keep both the clear and daily event 106 unpersisted.
        let roster_path = pg::roster_file(&dir, acct);
        std::fs::remove_file(&roster_path).unwrap();
        std::fs::create_dir(&roster_path).unwrap();
        let state_path = pg::state_file(&dir, acct);
        let state_before = std::fs::read(&state_path).unwrap();
        let fin = coffee_finish_body(33671001, 864, &[1, 2, 3]);
        let (cmd, resp) = world_cmd(&dir, acct, 23504, &fin, &mut state, &mut items, &mut roster);
        assert_eq!(cmd, 23505);
        assert_eq!(result_code(&resp), 1, "failed commit returns generic failure");
        assert!(state.coffee.best.get(&33671001).is_none());
        assert_eq!(state.coffee.active_stage, 33671001, "active stage remains");
        assert!(
            state.activity.daily.progress.get("106").is_none(),
            "failed first clear must not leave daily event 106"
        );
        assert!(items.is_empty(), "failed commit must not keep rank rewards");
        assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        let loaded = State::load(&dir, acct).expect("state still loads");
        assert!(loaded.coffee.best.get(&33671001).is_none());
        assert!(loaded.activity.daily.progress.get("106").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn coffee_claim_commit_failure_rolls_back_rewards_claims_and_daily_progress() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("coffee_claim_rollback");
        let acct = "u_coffee_claim_rollback";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1001u32];

        let (_, resp) = world_cmd(
            &dir, acct, 23502, &field_u32(33671001), &mut state, &mut items, &mut roster,
        );
        assert_eq!(result_code(&resp), 0);
        let fin = coffee_finish_body(33671001, 864, &[1, 2, 3]);
        let (_, resp) = world_cmd(&dir, acct, 23504, &fin, &mut state, &mut items, &mut roster);
        assert_eq!(result_code(&resp), 0);
        let items_before = items.clone();
        let gold_before = state.wallet(1);
        let state_path = pg::state_file(&dir, acct);
        let state_before = std::fs::read(&state_path).unwrap();

        let roster_path = pg::roster_file(&dir, acct);
        std::fs::remove_file(&roster_path).unwrap();
        std::fs::create_dir(&roster_path).unwrap();
        let (cmd, resp) = world_cmd(
            &dir, acct, 23506, &coffee_claim_body(33671001, 2), &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 23507);
        assert_eq!(result_code(&resp), 1, "failed commit returns generic failure");
        assert_eq!(state.coffee.claims, 0, "claim count must roll back");
        assert!(state.activity.daily.progress.get("114").is_none());
        assert_eq!(items, items_before, "rewards must roll back");
        assert_eq!(state.wallet(1), gold_before);
        assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        let loaded = State::load(&dir, acct).expect("state still loads");
        assert_eq!(loaded.coffee.claims, 0);
        assert!(loaded.activity.daily.progress.get("114").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn affinity_gift_daily_event_persists_reconnect() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("gift_daily");
        let acct = "u_gift_daily";
        let mut state = State::default();
        let mut items = vec![(21900003u32, 1u32)];
        let mut roster = vec![1004u32];
        let body = gift_body(1004, &[(21900003, 1)]);
        let (resp, _extra) = run_gift(
            &dir, acct, 1004, &mut items, &mut roster, &mut state, &None, &body,
        );
        assert_eq!(result_code(&resp), 0);
        assert!(items.is_empty());
        assert_eq!(state.activity.daily.progress.get("124"), Some(&1));
        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.activity.daily.progress.get("124"), Some(&1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn letters_list_has_no_authored_fallback_and_includes_delivered() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("letters_list");
        let mut state = State::default();
        let (cmd, resp) = run_world(&dir, "u_empty", 23000, &[], &mut state);
        assert_eq!(cmd, 23001);
        let f = parse_fields(&resp);
        assert_eq!(field_varint(&f, 1).unwrap_or(0), 0);
        assert!(
            !f.iter().any(|x| matches!(x, Field::Bytes(2, _))),
            "empty account must not get first-3 authored letters"
        );

        let mut ls = crate::story_letters::LetterStore::default();
        ls.delivered.push(31150007);
        crate::story_letters::save(&dir, "u_deliv", &ls).unwrap();
        let mut state = State::default();
        let (_, resp) = run_world(&dir, "u_deliv", 23000, &[], &mut state);
        let f = parse_fields(&resp);
        let mut ids = Vec::new();
        for fl in &f {
            if let Field::Bytes(2, b) = fl {
                let ef = parse_fields(b);
                ids.push(field_varint(&ef, 1).unwrap_or(0) as u32);
            }
        }
        assert_eq!(ids, vec![31150007]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn letter_reply_requires_delivery_validates_option_and_is_immutable() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("letter_reply");
        let mut ls = crate::story_letters::LetterStore::default();
        ls.delivered.push(31150006); // ReplyTemp 2 -> options 2001/2002/2003
        crate::story_letters::save(&dir, "u_reply", &ls).unwrap();

        let mut state = State::default();
        // Undelivered letter 31150008 (option 6001 is authored) is rejected.
        let (_, resp) = run_world(&dir, "u_reply", 23005, &reply_body(31150008, 6001), &mut state);
        assert_eq!(result_code(&resp), 4, "undelivered reply must be rejected");
        assert!(state.letters_replied.is_empty());

        // Delivered letter with an option not belonging to ReplyTemp is rejected.
        let (_, resp) = run_world(&dir, "u_reply", 23005, &reply_body(31150006, 5001), &mut state);
        assert_eq!(result_code(&resp), 2);
        assert!(state.letters_replied.is_empty());

        // Valid reply succeeds, marks read and persists via commit.
        let (_, resp) = run_world(&dir, "u_reply", 23005, &reply_body(31150006, 2001), &mut state);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(state.letters_replied, vec![(31150006, 2001)]);
        assert!(state.letters_read.contains(&31150006));
        let loaded = State::load(&dir, "u_reply").expect("state persisted");
        assert_eq!(loaded.letters_replied, vec![(31150006, 2001)]);

        // Same option is idempotent success; a different authored option is rejected.
        let (_, resp) = run_world(&dir, "u_reply", 23005, &reply_body(31150006, 2001), &mut state);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(state.letters_replied, vec![(31150006, 2001)]);
        let (_, resp) = run_world(&dir, "u_reply", 23005, &reply_body(31150006, 2002), &mut state);
        assert_eq!(result_code(&resp), 3, "replies are immutable");
        assert_eq!(state.letters_replied, vec![(31150006, 2001)]);
        let loaded = State::load(&dir, "u_reply").expect("state persisted");
        assert_eq!(loaded.letters_replied, vec![(31150006, 2001)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn reward_body(cid: u32) -> Vec<u8> {
        let mut b = Vec::new();
        proto::put_varint_field(&mut b, 1, proto::owned_inst_id(cid));
        b
    }

    fn run_reward(
        dir: &std::path::Path,
        account: &str,
        cid: u32,
        state: &mut State,
        items: &mut Vec<(u32, u32)>,
        roster: &mut Vec<u32>,
    ) -> (Vec<u8>, Vec<(u32, Vec<u8>)>) {
        let mut extra = Vec::new();
        let body = reward_body(cid);
        let resp = {
            let task = None;
            let mut ctx = Ctx {
                data_dir: dir,
                account,
                state,
                items,
                roster,
                role_gender: 0,
                role_id: 0,
                role_name: Vec::new(),
                role_named: false,
                task_state: &task,
                engine: None,
                extra: &mut extra,
            };
            affinity_reward(&body, &mut ctx)
        };
        (resp, extra)
    }

    #[derive(Debug)]
    struct RewardView {
        result: u32,
        level: u32,
        exp: u32,
        claimed: u32,
        red_stage: u32,
        items: Vec<(u32, u32)>,
    }

    fn decode_reward(resp: &[u8]) -> RewardView {
        let f = parse_fields(resp);
        let result = field_varint(&f, 1).unwrap_or(0) as u32;
        let mut level = 0;
        let mut exp = 0;
        let mut claimed = 0;
        let mut red_stage = 0;
        for fl in &f {
            if let Field::Bytes(2, b) = fl {
                let ef = parse_fields(b);
                level = field_varint(&ef, 2).unwrap_or(0) as u32;
                exp = field_varint(&ef, 3).unwrap_or(0) as u32;
                claimed = field_varint(&ef, 7).unwrap_or(0) as u32;
                for x in &ef {
                    if let Field::Bytes(12, rp) = x {
                        let rf = parse_fields(rp);
                        red_stage = field_varint(&rf, 1).unwrap_or(0) as u32;
                    }
                }
            }
        }
        let mut items = Vec::new();
        for fl in &f {
            if let Field::Bytes(3, b) = fl {
                let ef = parse_fields(b);
                items.push((
                    field_varint(&ef, 1).unwrap_or(0) as u32,
                    field_varint(&ef, 2).unwrap_or(0) as u32,
                ));
            }
        }
        RewardView {
            result,
            level,
            exp,
            claimed,
            red_stage,
            items,
        }
    }

    fn sorted_items(mut v: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
        v.sort_unstable();
        v
    }

    #[test]
    fn affinity_level_thresholds_match_official_captures() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        // P_AffinityLevel.Exp on row L is the per-level requirement to advance
        // from L to L+1 (official 1004: level 2 exp 410 + gift 400 = 810 ->
        // level 3 exp 310 with level 2 Exp = 500).
        assert_eq!(affinity_requirement(1004, 1), 300);
        assert_eq!(affinity_requirement(1004, 2), 500);
        assert_eq!(affinity_advance(1004, 1, 299), (1, 299));
        assert_eq!(affinity_advance(1004, 1, 300), (2, 0));
        assert_eq!(affinity_advance(1004, 2, 410), (2, 410));
        assert_eq!(affinity_advance(1004, 2, 810), (3, 310));
        assert_eq!(affinity_advance(1004, 3, 800), (4, 0));
        assert_eq!(affinity_level_for(1004, 0), 1);
        assert_eq!(affinity_level_for(1004, 300), 2);
        assert_eq!(affinity_level_for(1004, 800), 3);
        assert_eq!(affinity_level_for(1004, 1200), 3);
    }

    #[test]
    fn affinity_reward_claims_unlocked_row_and_reports_claimed_level() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("reward_eligible");
        let acct = "u_reward_eligible";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1004u32];
        // Red-point story stage shares the read_stage map but must stay separate
        // from the reward high-water key.
        state.affinity.read_stage.insert("1004".to_string(), 1);

        let (resp, extra) = run_reward(&dir, acct, 1004, &mut state, &mut items, &mut roster);
        let v = decode_reward(&resp);
        assert_eq!(v.result, 0);
        assert_eq!(v.level, 1, "exp 0 is affinity level 1");
        assert_eq!(v.claimed, 1, "claimed_reward_level must be reported");
        assert_eq!(v.red_stage, 1, "red point read_stage must be preserved");
        assert_eq!(
            sorted_items(v.items.clone()),
            sorted_items(vec![(11201003, 3), (1, 5000), (21900019, 1)]),
            "row 100401 reward"
        );
        assert_eq!(state.affinity.read_stage.get("reward_1004"), Some(&1));
        assert_eq!(state.affinity.read_stage.get("1004"), Some(&1));
        assert!(
            extra.iter().any(|(c, _)| *c == proto::CMD_SC_AWARD_SHOW_NTF),
            "reward grant must emit award show frame"
        );
        assert_eq!(pg::bag_count(&items, 11201003), 3);
        assert_eq!(pg::bag_count(&items, 21900019), 1);

        // Reconnect: persisted state keeps the claim and reports it in the entry.
        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.affinity.read_stage.get("reward_1004"), Some(&1));
        let prog = crate::progress::Progress::load_for(&dir, acct).expect("bag persisted");
        let saved_items: Vec<(u32, u32)> = prog.items;
        assert_eq!(pg::bag_count(&saved_items, 11201003), 3);

        // Repeated request after reload is an idempotent no-op.
        let mut loaded = loaded;
        let mut reloaded_items = saved_items;
        let (resp2, extra2) =
            run_reward(&dir, acct, 1004, &mut loaded, &mut reloaded_items, &mut roster);
        let v2 = decode_reward(&resp2);
        assert_eq!(v2.result, 0);
        assert_eq!(v2.claimed, 1);
        assert!(v2.items.is_empty(), "repeat claim must not grant items");
        assert!(extra2.is_empty(), "repeat claim must not emit frames");
        assert_eq!(pg::bag_count(&reloaded_items, 11201003), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn affinity_reward_rejects_invalid_unowned_and_handles_no_rows() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("reward_invalid");
        let acct = "u_reward_invalid";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1001u32];

        // Malformed char_uid.
        let mut extra = Vec::new();
        let body = {
            let mut b = Vec::new();
            proto::put_varint_field(&mut b, 1, 12345);
            b
        };
        let resp = {
            let mut ctx = Ctx {
                data_dir: &dir,
                account: acct,
                state: &mut state,
                items: &mut items,
                roster: &mut roster,
                role_gender: 0,
                role_id: 0,
                role_name: Vec::new(),
                role_named: false,
                task_state: &None,
                engine: None,
                extra: &mut extra,
            };
            affinity_reward(&body, &mut ctx)
        };
        assert_eq!(decode_reward(&resp).result, 1);

        // Well-formed uid for an unowned character.
        let (resp, _) = run_reward(&dir, acct, 1004, &mut state, &mut items, &mut roster);
        assert_eq!(decode_reward(&resp).result, 2);
        assert!(state.affinity.read_stage.is_empty());
        assert!(items.is_empty());

        // Owned character absent from p_affinitylevel has no rewards.
        roster.push(1002);
        let (resp, _) = run_reward(&dir, acct, 1002, &mut state, &mut items, &mut roster);
        let v = decode_reward(&resp);
        assert_eq!(v.result, 0);
        assert_eq!(v.claimed, 0);
        assert!(v.items.is_empty());
        assert!(!state.affinity.read_stage.contains_key("reward_1002"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn affinity_reward_claims_multiple_unlocked_milestones_once() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("reward_multi");
        let acct = "u_reward_multi";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1004u32];
        // Per-level model: stale cached level 1 with level exp 800 advances
        // through the per-level requirements to level 3 (exp 0).
        state.affinity.levels.insert("1004".to_string(), 1);
        state.affinity.exps.insert("1004".to_string(), 800);
        state.affinity.per_level.insert("1004".to_string(), 1);
        state.affinity.levels.insert("1004".to_string(), 4);
        state.affinity.exps.insert("1004".to_string(), 0);

        let (resp, _) = run_reward(&dir, acct, 1004, &mut state, &mut items, &mut roster);
        let v = decode_reward(&resp);
        assert_eq!(v.result, 0);
        assert_eq!(v.level, 4);
        assert_eq!(v.claimed, 4);
        let expected_rows_1_4 = vec![
            (11201003, 3),
            (1, 25000),
            (21900019, 1),
            (770002, 20),
            (21900104, 1),
            (12240001, 3),
            (21900022, 1),
            (14300002, 15),
            (21900098, 1),
        ];
        assert_eq!(sorted_items(v.items.clone()), sorted_items(expected_rows_1_4));

        // Same state at level 4 cannot claim again.
        let (resp_dup, _) = run_reward(&dir, acct, 1004, &mut state, &mut items, &mut roster);
        let v_dup = decode_reward(&resp_dup);
        assert_eq!(v_dup.result, 0);
        assert_eq!(v_dup.claimed, 4);
        assert!(v_dup.items.is_empty());

        // Level up to 5: only row 5 is newly granted.
        state.affinity.levels.insert("1004".to_string(), 5);
        state.affinity.exps.insert("1004".to_string(), 0);
        let (resp5, _) = run_reward(&dir, acct, 1004, &mut state, &mut items, &mut roster);
        let v5 = decode_reward(&resp5);
        assert_eq!(v5.result, 0);
        assert_eq!(v5.level, 5);
        assert_eq!(v5.claimed, 5);
        assert_eq!(
            sorted_items(v5.items.clone()),
            sorted_items(vec![(770002, 20), (1, 10000), (21900104, 1)]),
            "only milestone 5 rewards may be granted"
        );

        let loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.affinity.read_stage.get("reward_1004"), Some(&5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn affinity_reward_tester4_legacy_state_claims_nothing_extra() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("reward_legacy");
        let acct = "u_reward_legacy";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1003u32];
        // Mirrors data/prog_tester4.json: stale cached level 3, exp 420 (really
        // level 2), rows 1-2 already claimed, red-point read_stage 1.
        state.affinity.levels.insert("1003".to_string(), 3);
        state.affinity.exps.insert("1003".to_string(), 420);
        state.affinity.read_stage.insert("1003".to_string(), 1);
        state.affinity.read_stage.insert("reward_1003".to_string(), 2);

        let (resp, extra) = run_reward(&dir, acct, 1003, &mut state, &mut items, &mut roster);
        let v = decode_reward(&resp);
        assert_eq!(v.result, 0);
        assert_eq!(v.level, 2, "legacy exp 420 migrates to level 2, not the stale cached 3");
        assert_eq!(v.exp, 120, "legacy total 420 - level 1 requirement 300 = 120");
        assert_eq!(v.claimed, 2);
        assert_eq!(v.red_stage, 1);
        assert!(v.items.is_empty(), "row 3 is not unlocked at level 2");
        assert!(extra.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Decode 10811 body into (result, [(memory_id, level, exp, reward_rows)],
    /// [(observe_cfg_id, observe_state)]). Missing optional fields stay None so
    /// the fresh id-only response shape is distinguishable from persisted rows.
    fn decode_urban_memory_body(
        body: &[u8],
    ) -> (
        u64,
        Vec<(u32, Option<u32>, Option<u32>, usize)>,
        Vec<(u32, u32)>,
    ) {
        let f = parse_fields(body);
        let result = field_varint(&f, 1).unwrap_or(0);
        let mut memories = Vec::new();
        let mut observes = Vec::new();
        for fl in &f {
            match fl {
                Field::Bytes(2, b) => {
                    let ef = parse_fields(b);
                    let id = field_varint(&ef, 1).unwrap_or(0) as u32;
                    let level = field_varint(&ef, 2).map(|v| v as u32);
                    let exp = field_varint(&ef, 3).map(|v| v as u32);
                    let rewards =
                        ef.iter().filter(|x| matches!(x, Field::Bytes(4, _))).count();
                    memories.push((id, level, exp, rewards));
                }
                Field::Bytes(3, b) => {
                    let ef = parse_fields(b);
                    observes.push((
                        field_varint(&ef, 1).unwrap_or(0) as u32,
                        field_varint(&ef, 2).unwrap_or(0) as u32,
                    ));
                }
                _ => {}
            }
        }
        (result, memories, observes)
    }

    #[test]
    fn urban_memory_thresholds_come_from_authored_level_group_table() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let g = gp::tables().expect("gameplay tables");
        let levels = urban_memory_level_table(g);
        assert_eq!(
            levels,
            BTreeMap::from([
                (1, 1),
                (2, 5),
                (3, 7),
                (4, 9),
                (5, 12),
                (6, 16),
                (7, 19),
                (8, 23),
                (9, 26),
                (10, 29),
            ]),
            "must use p_urbanmemorylevelgrouptable rows for UrbanMemoryID 1001, not p_urbanmemorylevelegrouptable"
        );
        // LevelExp is the EXP needed to enter that level (client shows
        // CurExp / LevelConfig[CurLevel + 1].LevelExp).
        assert_eq!(urban_memory_apply_exp(1, 0, &levels), (1, 0));
        assert_eq!(urban_memory_apply_exp(1, 4, &levels), (1, 4));
        assert_eq!(urban_memory_apply_exp(1, 5, &levels), (2, 0));
        assert_eq!(urban_memory_apply_exp(1, 117, &levels), (9, 0));
        assert_eq!(urban_memory_apply_exp(1, 146, &levels), (10, 0));
        assert_eq!(urban_memory_apply_exp(1, 150, &levels), (10, 4));
        // Legacy/corrupt progress cannot exceed the authored max level.
        assert_eq!(urban_memory_apply_exp(12, 500, &levels), (10, 29));
        assert_eq!(urban_memory_apply_exp(99, 999, &levels), (10, 29));
    }

    #[test]
    fn urban_memory_observe_advances_one_level_at_a_time_and_caps_at_max() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let g = gp::tables().expect("gameplay tables");
        let mut ids: Vec<u32> = g
            .rows("p_observecollectiontable")
            .into_iter()
            .map(|(_, r)| u32v(r, "ID"))
            .filter(|id| *id != 0)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert!(ids.len() >= 150, "expected 150 authored observe rows");

        let dir = temp_dir("urban_thresholds");
        let acct = "u_urban_thresholds";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1001u32];

        // Authored ItemExp is 1 per observation; level 2 needs 5 EXP total.
        let mut last = (0u64, 0u32);
        for (i, &id) in ids.iter().take(5).enumerate() {
            let (_, resp, _) = world_cmd_frames(
                &dir,
                acct,
                10812,
                &field_u32(id),
                &mut state,
                &mut items,
                &mut roster,
            );
            let rf = parse_fields(&resp);
            assert_eq!(field_varint(&rf, 1).unwrap_or(0), 0);
            last = (field_varint(&rf, 4).unwrap_or(0), field_varint(&rf, 5).unwrap_or(0) as u32);
            if i < 4 {
                assert_eq!(last, (1, (i + 1) as u32));
            }
        }
        assert_eq!(last, (2, 0), "fifth observation reaches level 2 with 0 current EXP");
        assert_eq!((state.urban_memory_level, state.urban_memory_exp), (2, 0));

        // All 150 authored observations: 146 EXP unlocks level 10, leaving 4.
        for &id in ids.iter().skip(5) {
            let (_, resp, _) = world_cmd_frames(
                &dir,
                acct,
                10812,
                &field_u32(id),
                &mut state,
                &mut items,
                &mut roster,
            );
            assert_eq!(result_code(&resp), 0);
        }
        assert_eq!((state.urban_memory_level, state.urban_memory_exp), (10, 4));
        let info = urban_memory_info_payload(&state);
        let (_, memories, _) = decode_urban_memory_body(&info);
        assert_eq!(memories, vec![(1001u32, Some(10), Some(4), 0)]);

        // A forged legacy state above the authored max is clamped on observe.
        let dir2 = temp_dir("urban_cap");
        let mut forged = State::default();
        forged.urban_memory_level = 99;
        forged.urban_memory_exp = 999;
        let (_, resp, _) = world_cmd_frames(
            &dir2,
            "u_urban_cap",
            10812,
            &field_u32(1010077),
            &mut forged,
            &mut items,
            &mut roster,
        );
        let rf = parse_fields(&resp);
        assert_eq!(field_varint(&rf, 4), Some(10));
        assert_eq!(field_varint(&rf, 5), Some(29));
        assert_eq!((forged.urban_memory_level, forged.urban_memory_exp), (10, 29));

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn urban_memory_reentry_reports_persisted_progress_without_duplicate_award() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("urban_reentry");
        let acct = "u_urban_reentry";
        let mut state = State::default();
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster = vec![1001u32];

        // Fresh account query matches the captured first-login response: only
        // the authored memory id is emitted (no invented level/EXP/rewards).
        let (cmd, fresh) =
            world_cmd(&dir, acct, 10810, &[], &mut state, &mut items, &mut roster);
        assert_eq!(cmd, 10811);
        let (result, memories, observes) = decode_urban_memory_body(&fresh);
        assert_eq!(result, 0);
        assert_eq!(memories, vec![(1001u32, None, None, 0)]);
        assert!(observes.is_empty());

        // First observation commits progress, reward, and a refreshed 10811.
        let observe_body = field_u32(1010077);
        let (cmd, resp, frames) = world_cmd_frames(
            &dir,
            acct,
            10812,
            &observe_body,
            &mut state,
            &mut items,
            &mut roster,
        );
        assert_eq!(cmd, 10813);
        let rf = parse_fields(&resp);
        assert_eq!(field_varint(&rf, 1).unwrap_or(0), 0);
        assert_eq!(field_varint(&rf, 2), Some(1010077));
        assert_eq!(field_varint(&rf, 3), Some(2));
        let new_level = field_varint(&rf, 4).expect("10813 carries new_level");
        let new_exp = field_varint(&rf, 5).unwrap_or(0);
        assert_eq!(new_level, 1);
        assert_eq!(new_exp, 1);
        assert_eq!(state.observe_collection.get(&1010077), Some(&2));
        assert_eq!(state.urban_memory_level, 1);
        assert_eq!(state.urban_memory_exp, 1);
        // RewardItem 21100008=1000 routes to wallet/money type 17.
        assert_eq!(state.wallet(17), 1000);

        let push = frames
            .iter()
            .find(|(c, _)| *c == proto::CMD_SC_10811)
            .expect("observe pushes refreshed 10811");
        let (presult, pmemories, pobserves) = decode_urban_memory_body(&push.1);
        assert_eq!(presult, 0);
        assert_eq!(
            pmemories,
            vec![(1001u32, Some(new_level as u32), Some(new_exp as u32), 0)]
        );
        assert_eq!(pobserves, vec![(1010077u32, 2)]);

        // Reconnect from persisted state: query must equal the committed push.
        let mut loaded = State::load(&dir, acct).expect("state persisted");
        assert_eq!(loaded.urban_memory_level, new_level as u32);
        assert_eq!(loaded.urban_memory_exp, new_exp as u32);
        assert_eq!(loaded.observe_collection.get(&1010077), Some(&2));
        assert_eq!(loaded.wallet(17), 1000);
        let prog = crate::progress::Progress::load_for(&dir, acct).expect("bag persisted");
        let mut reloaded_items: Vec<(u32, u32)> = prog.items;
        let mut reloaded_roster = roster.clone();
        let (cmd, query) = world_cmd(
            &dir,
            acct,
            10810,
            &[],
            &mut loaded,
            &mut reloaded_items,
            &mut reloaded_roster,
        );
        assert_eq!(cmd, 10811);
        assert_eq!(query, push.1, "reconnect query must match observe push");
        let (qresult, qmemories, qobserves) = decode_urban_memory_body(&query);
        assert_eq!(qresult, 0);
        assert_eq!(qmemories, pmemories);
        assert_eq!(qobserves, pobserves);

        // Re-observing an already-observed row returns the same persisted
        // progress and awards nothing a second time.
        let state_before = std::fs::read(pg::state_file(&dir, acct)).expect("state file");
        let (cmd, dup_resp, dup_frames) = world_cmd_frames(
            &dir,
            acct,
            10812,
            &observe_body,
            &mut loaded,
            &mut reloaded_items,
            &mut reloaded_roster,
        );
        assert_eq!(cmd, 10813);
        let df = parse_fields(&dup_resp);
        assert_eq!(field_varint(&df, 1).unwrap_or(0), 0);
        assert_eq!(field_varint(&df, 2), Some(1010077));
        assert_eq!(field_varint(&df, 3), Some(2));
        assert_eq!(field_varint(&df, 4), Some(new_level));
        assert_eq!(field_varint(&df, 5).unwrap_or(0), new_exp);
        assert!(dup_frames.is_empty(), "duplicate observe must not push frames");
        assert_eq!(loaded.wallet(17), 1000, "reward must not be granted twice");
        assert_eq!(
            std::fs::read(pg::state_file(&dir, acct)).expect("state file"),
            state_before,
            "duplicate observe must not rewrite persisted state"
        );
        let (_, requery) = world_cmd(
            &dir,
            acct,
            10810,
            &[],
            &mut loaded,
            &mut reloaded_items,
            &mut reloaded_roster,
        );
        assert_eq!(requery, query, "duplicate observe must not distort the snapshot");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn decode_redpoint_notify(body: &[u8]) -> (u32, Vec<u32>, Vec<(u32, Vec<u64>)>) {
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
        let mut dynamic = Vec::new();
        for fl in &f {
            if let Field::Bytes(3, b) = fl {
                let ef = parse_fields(b);
                let pid = field_varint(&ef, 1).unwrap_or(0) as u32;
                let mut ids = Vec::new();
                for x in &ef {
                    if let Field::Bytes(2, bytes) = x {
                        let mut i = 0;
                        while let Some(v) = proto::get_varint(bytes, &mut i) {
                            ids.push(v);
                        }
                    } else if let Field::Varint(2, v) = x {
                        ids.push(*v);
                    }
                }
                dynamic.push((pid, ids));
            }
        }
        (nt, static_ids, dynamic)
    }

    #[test]
    fn constellation_activation_moves_and_clears_redpoint_diff() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("const_redpoint_diff");
        let acct = "u_const_diff";
        let mut state = State::default();
        let mut roster = vec![1002u32, 1008u32];
        let inst_1008 = proto::owned_inst_id(1008);
        // Character 1008's authored Awaken_Item_Id is 11801008. Two owned
        // copies let the first activation move 11401 -> 11402 and the second
        // consume the last copy, clearing the dot.
        let mut items = vec![(11801008u32, 2u32)];
        state.save(&dir, acct);
        pg::save_bag(&dir, acct, &items).unwrap();
        pg::save_roster_file(&dir, acct, &roster).unwrap();
        let find = |snap: &(Vec<u32>, Vec<(u32, Vec<u64>)>), pid: u32| -> Vec<u64> {
            snap.1
                .iter()
                .find(|(id, _)| *id == pid)
                .map(|(_, ids)| ids.clone())
                .unwrap_or_default()
        };
        let before = crate::systems_extras::active_redpoints(&state, &dir, acct, None);
        assert_eq!(find(&before, 11401), vec![inst_1008]);

        let mut body = Vec::new();
        proto::put_varint_field(&mut body, 1, inst_1008);
        proto::put_varint_field(&mut body, 2, 1);
        let (cmd, resp, frames) =
            world_cmd_frames(&dir, acct, 22802, &body, &mut state, &mut items, &mut roster);
        assert_eq!(cmd, 22803);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(pg::bag_count(&items, 11801008), 1);
        assert_eq!(state.constellation.activated.get("1008"), Some(&vec![1]));
        assert!(
            !frames
                .iter()
                .any(|(c, _)| *c == crate::systems_extras::CMD_SC_REDPOINT_NTF),
            "22802 relies on the per-command active_redpoints diff for 10744"
        );

        let after_one = crate::systems_extras::active_redpoints(&state, &dir, acct, None);
        assert!(find(&after_one, 11401).is_empty());
        assert_eq!(find(&after_one, 11402), vec![inst_1008]);
        let diff = crate::systems_extras::redpoint_diff_frames(&before, &after_one);
        assert_eq!(diff.len(), 2, "remove 11401 and add 11402");
        let (nt, _, dyns) = decode_redpoint_notify(&diff[0].1);
        assert_eq!((nt, dyns), (2, vec![(11401, vec![inst_1008])]));
        let (nt, _, dyns) = decode_redpoint_notify(&diff[1].1);
        assert_eq!((nt, dyns), (1, vec![(11402, vec![inst_1008])]));

        let mut body2 = Vec::new();
        proto::put_varint_field(&mut body2, 1, inst_1008);
        proto::put_varint_field(&mut body2, 2, 2);
        let (cmd, resp, _) =
            world_cmd_frames(&dir, acct, 22802, &body2, &mut state, &mut items, &mut roster);
        assert_eq!(cmd, 22803);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(pg::bag_count(&items, 11801008), 0);
        assert_eq!(state.constellation.activated.get("1008"), Some(&vec![1, 2]));
        let after_two = crate::systems_extras::active_redpoints(&state, &dir, acct, None);
        assert!(find(&after_two, 11401).is_empty());
        assert!(find(&after_two, 11402).is_empty());
        let diff2 = crate::systems_extras::redpoint_diff_frames(&after_one, &after_two);
        assert_eq!(diff2.len(), 1, "clear 11402 when the last item is consumed");
        let (nt, _, dyns) = decode_redpoint_notify(&diff2[0].1);
        assert_eq!((nt, dyns), (2, vec![(11402, vec![inst_1008])]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn constellation_uses_authored_awaken_item_and_world_tree_emits_129() {
        if !init_tables() {
            eprintln!("skip: no gameplay/progression data");
            return;
        }
        let dir = temp_dir("const_world_tree");
        let acct = "u_const_wt";
        let mut state = State::default();
        let mut roster = vec![1002u32];
        let mut body = Vec::new();
        proto::put_varint_field(&mut body, 1, proto::owned_inst_id(1002));
        proto::put_varint_field(&mut body, 2, 1);

        // Char 1002's authored Awaken_Item_Id is 11801001, not the old
        // formula's 11801000 + (1002 - 1000) = 11801002.
        let mut items = vec![(11801002u32, 1u32)];
        let (cmd, resp) = world_cmd(
            &dir, acct, 22802, &body, &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 22803);
        assert_ne!(result_code(&resp), 0);
        assert_eq!(items, vec![(11801002, 1)]);

        items = vec![(11801001, 1)];
        let (cmd, resp) = world_cmd(
            &dir, acct, 22802, &body, &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 22803);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(pg::bag_count(&items, 11801001), 0);
        assert_eq!(state.constellation.activated.get("1002"), Some(&vec![1]));

        // World-skill node 1001 level 1 (row 10011) raises
        // GES_WorldSkillNodeLevel (129), not GES_RoleLvUp (1).
        let mut wt = Vec::new();
        proto::put_varint_field(&mut wt, 1, 1001);
        proto::put_varint_field(&mut wt, 2, 2);
        items = vec![(22100001, 1)];
        let (cmd, resp) = world_cmd(
            &dir, acct, 23972, &wt, &mut state, &mut items, &mut roster,
        );
        assert_eq!(cmd, 23973);
        assert_eq!(result_code(&resp), 0);
        assert_eq!(state.world_skill.node_levels.get("1001"), Some(&1));
        assert_eq!(state.activity.daily.progress.get("129"), Some(&1));
        assert_eq!(state.activity.daily.progress.get("1"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expose_line_and_region_replies_follow_proto_shape() {
        let dir = temp_dir("expose_replies");

        // Official 20019 requests packed repeated uint64 line_ids (field 1).
        let mut packed = Vec::new();
        let mut ids = Vec::new();
        for id in [1962891082u64, 397, 238] {
            proto::put_varint(&mut ids, id);
        }
        proto::put_bytes_field_always(&mut packed, 1, &ids);
        let mut state = State::default();
        let (cmd, resp) = run_world(&dir, "u_expose", 20019, &packed, &mut state);
        assert_eq!(cmd, 20020);
        let rf = parse_fields(&resp);
        assert_eq!(field_varint(&rf, 1).unwrap_or(0), 0, "ret defaults to 0");
        let mut got = Vec::new();
        for fl in &rf {
            if let Field::Bytes(2, b) = fl {
                let ef = parse_fields(b);
                got.push(field_varint(&ef, 1).unwrap_or(0));
                assert!(
                    !ef.iter().any(|x| matches!(x, Field::Varint(2, _))),
                    "zero expose_count is omitted"
                );
            }
        }
        assert_eq!(got, vec![1962891082, 397, 238]);

        // Unpacked repeated varint encoding is valid protobuf too.
        let mut unpacked = Vec::new();
        proto::put_varint_field(&mut unpacked, 1, 397);
        proto::put_varint_field(&mut unpacked, 1, 399);
        let (cmd, resp) = run_world(&dir, "u_expose", 20019, &unpacked, &mut state);
        assert_eq!(cmd, 20020);
        let mut got = Vec::new();
        for fl in parse_fields(&resp) {
            if let Field::Bytes(2, b) = fl {
                got.push(field_varint(&parse_fields(b), 1).unwrap_or(0));
            }
        }
        assert_eq!(got, vec![397, 399]);

        // Empty request yields an empty lines list (official empty pair).
        let (cmd, resp) = run_world(&dir, "u_expose", 20019, &[], &mut state);
        assert_eq!(cmd, 20020);
        assert!(resp.is_empty());

        // 20023/20024 returns persisted sub-region counts and omits zero.
        state.expose_counts.insert(100001001001, 1);
        let mut reg_req = Vec::new();
        let mut reg_ids = Vec::new();
        for id in [100001001001u64, 100001002001] {
            proto::put_varint(&mut reg_ids, id);
        }
        proto::put_bytes_field_always(&mut reg_req, 1, &reg_ids);
        let (cmd, resp) = run_world(&dir, "u_expose", 20023, &reg_req, &mut state);
        assert_eq!(cmd, 20024);
        let mut regions = Vec::new();
        for fl in parse_fields(&resp) {
            if let Field::Bytes(2, b) = fl {
                let ef = parse_fields(b);
                regions.push((
                    field_varint(&ef, 1).unwrap_or(0),
                    field_varint(&ef, 2),
                ));
            }
        }
        assert_eq!(regions, vec![(100001001001, Some(1)), (100001002001, None)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
