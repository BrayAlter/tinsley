//! In-game store, charge catalog, month card and big month card handlers.
//! No real payment processing is used: real-money catalog entries are granted
//! by the local private-server policy while in-game currency stores spend the
//! currency listed in the table.

use crate::progression::{self as pg, State};
use crate::progression_net::{self as pn, Ctx};
use crate::proto::{self, field_bytes, field_varint, parse_fields, put_bytes_field_always, put_varint, put_varint_field, Field};
use crate::systems::{self as gp, row_items, strv, u32v};
use crate::systems_extras::{event_add, event_value, put_packed_u32};
use serde_json::Value;

pub fn handle(cmd: u32, body: &[u8], ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    match cmd {
        24050 => Some((24051, store_goods_list(body, ctx))),
        24053 => Some((24054, store_goods_buy(body, ctx))),
        24100 => Some((24101, money_charge_list(ctx))),
        20305 => Some((20306, charge_goods_list())),
        20300 => Some((20301, charge_order(body))),
        24150 => Some((24151, big_card_data(ctx))),
        24155 => Some((24156, big_card_claim_award(body, ctx))),
        24157 => Some((24158, big_card_claim_event_exp(body, ctx))),
        24161 => Some((24162, big_card_period())),
        20550 => Some((20551, month_card_query(ctx))),
        _ => None,
    }
}

fn ascii_num_bytes(n: u32) -> Vec<u8> {
    n.to_string().into_bytes()
}

fn store_rows(charge_type: u32) -> Vec<(u32, Value)> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let table = if charge_type == 3 { "p_storetable_gift" } else { "p_storetable_item" };
    let mut rows: Vec<(u32, Value)> = g
        .rows(table)
        .into_iter()
        .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
        .filter(|(_, r)| r.get("Charge_Type").and_then(|v| v.as_i64()).unwrap_or(0) as u32 == charge_type)
        .collect();
    rows.sort_by_key(|(id, r)| (std::cmp::Reverse(r.get("Sort_Weight").and_then(|v| v.as_u64()).unwrap_or(0)), *id));
    rows
}

fn encode_store_goods(g: &gp::Gameplay, row: &Value, st: &State) -> Vec<u8> {
    let id = u32v(row, "ID");
    let item_id = u32v(row, "Item_Id");
    let item_num = u32v(row, "Item_num");
    let currency_type = u32v(row, "Currency_Type");
    let currency_param = u32v(row, "Currency_Param");
    let limit_type = u32v(row, "Limit_Type");
    let limit_count = u32v(row, "Limit_Count");
    let bought = st.store.bought_counts.get(&id.to_string()).copied().unwrap_or(0);
    let remaining = if limit_count > 0 { limit_count.saturating_sub(bought) } else { 0 };
    let max_once = u32v(row, "max_count_once");
    let limit_once = if max_once > 0 { max_once.min(remaining.max(1)) } else if limit_count > 0 { remaining } else { 1 };
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, id as u64);
    put_varint_field(&mut b, 2, item_id as u64);
    put_varint_field(&mut b, 3, item_num as u64);
    put_varint_field(&mut b, 4, currency_type as u64);
    put_varint_field(&mut b, 5, currency_param as u64);
    let price = row
        .get("Original_Price")
        .and_then(|v| v.as_u64())
        .or_else(|| row.get("Tag_CP_On_Sale").and_then(|v| v.as_str()).and_then(|s| s.parse().ok()))
        .unwrap_or(0) as u32;
    if price > 0 {
        put_bytes_field_always(&mut b, 6, &ascii_num_bytes(price));
    }
    for (k, f) in [("On_Shelf_Time", 7u32), ("Take_Down_Time", 8)] {
        let s = strv(row, k);
        if !s.is_empty() {
            let ts = gp::ts_to_secs(s);
            if ts != 0 {
                put_varint_field(&mut b, f, ts);
            }
        }
    }
    if limit_once != 0 {
        put_varint_field(&mut b, 9, limit_once as u64);
    }
    if limit_type != 0 {
        put_varint_field(&mut b, 10, limit_type as u64);
    }
    if limit_count != 0 {
        put_varint_field(&mut b, 12, limit_count as u64);
    }
    if let Some(fake) = row.get("Fake_Original_Price").and_then(|v| v.as_u64()) {
        if fake != 0 {
            put_bytes_field_always(&mut b, 18, &ascii_num_bytes(fake as u32));
        }
    }
    if remaining != 0 {
        put_varint_field(&mut b, 19, remaining as u64);
    }
    put_varint_field(&mut b, 20, 1);
    let _ = g;
    b
}

fn store_goods_list(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let charge_type = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, charge_type as u64);
    for (_, row) in store_rows(charge_type) {
        put_bytes_field_always(&mut out, 3, &encode_store_goods(g, &row, &ctx.state));
    }
    out
}

fn spend_currency(
    pt: &pg::Tables,
    st: &mut State,
    items: &mut Vec<(u32, u32)>,
    currency_param: u32,
    amount: u64,
    frames: &mut Vec<(u32, Vec<u8>)>,
) -> bool {
    if amount == 0 {
        return true;
    }
    if pg::bag_count(items, currency_param) as u64 >= amount {
        let left = pg::bag_count(items, currency_param) - amount as u32;
        pg::bag_set_count(items, currency_param, left);
        frames.push(pn::bag_change_frame(138, &[(currency_param, left)]));
        return true;
    }
    let ut = pt.item_use_type(currency_param);
    if ut == 9 {
        let mt = pt
            .money_type_for_item(currency_param)
            .or_else(|| pt.item_param(currency_param).first().copied())
            .unwrap_or(0);
        if mt != 0 && st.wallet(mt) >= amount {
            st.spend_money(mt, amount);
            frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(mt), mt)));
            return true;
        }
    }
    false
}

fn store_goods_buy(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let charge_type = field_varint(&f, 1).unwrap_or(0) as u32;
    let id = field_varint(&f, 2).unwrap_or(0) as u32;
    let num = field_varint(&f, 3).unwrap_or(0) as u32;
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    put_varint_field(&mut reply, 2, charge_type as u64);
    put_varint_field(&mut reply, 3, id as u64);
    put_varint_field(&mut reply, 4, num as u64);
    if num == 0 || num > 999 {
        put_varint_field(&mut reply, 1, 1);
        return reply;
    }
    let Some(g) = gp::tables() else { return reply };
    let Some(row) = store_rows(charge_type).into_iter().find(|(rid, _)| *rid == id).map(|(_, r)| r) else {
        put_varint_field(&mut reply, 1, 2);
        return reply;
    };
    let Some(pt) = pg::tables() else { return reply };
    let limit_type = u32v(&row, "Limit_Type");
    let limit_count = u32v(&row, "Limit_Count");
    let mut st = ctx.state.clone();
    let bought = st.store.bought_counts.get(&id.to_string()).copied().unwrap_or(0);
    if limit_count > 0 && bought.saturating_add(num) > limit_count {
        put_varint_field(&mut reply, 1, 3);
        return reply;
    }
    let currency_type = u32v(&row, "Currency_Type");
    let currency_param = u32v(&row, "Currency_Param");
    let unit_price = row.get("Original_Price").and_then(|v| v.as_u64()).unwrap_or(0);
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    // Real-money catalog rows (currency_type 1) are granted by local policy
    // without payment processing. Authored game-currency rows (currency_type
    // 2, both charge type 4 in-game item stores and charge type 3 gift rows
    // 11003..11007) must spend Currency_Param before any item is granted.
    if currency_type == 2 {
        if !spend_currency(pt, &mut st, &mut items, currency_param, unit_price.saturating_mul(u64::from(num)), &mut frames) {
            put_varint_field(&mut reply, 1, 4);
            return reply;
        }
    }
    let item_id = u32v(&row, "Item_Id");
    let item_num = u32v(&row, "Item_num").max(1).saturating_mul(num);
    let rewards = vec![(item_id, item_num)];
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 138, 1, &mut frames);
    *st.store.bought_counts.entry(id.to_string()).or_insert(0) += num;
    if limit_type == 0 {
        // Nothing special; older rows may leave LimitType unset.
    }
    event_add(&mut st, 39, num);
    // Refresh the goods list notification matching the live order: push NTF
    // before the buy response.
    let mut ntf = Vec::new();
    put_varint_field(&mut ntf, 1, charge_type as u64);
    for (_, r) in store_rows(charge_type) {
        put_bytes_field_always(&mut ntf, 2, &encode_store_goods(g, &r, &st));
    }
    frames.push((24052, ntf));
    if !pn::commit(ctx, st, items, roster, frames, true) {
        put_varint_field(&mut reply, 1, 5);
    }
    reply
}

fn money_charge_list(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if let Some(g) = gp::tables() {
        let mut rows: Vec<(u32, Value)> = g
            .rows("p_newchargemoneytable")
            .into_iter()
            .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
            .collect();
        rows.sort_by_key(|(id, _)| *id);
        for (id, r) in rows {
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, id as u64);
            put_varint_field(&mut e, 2, 100_000u64 + u64::from(id));
            put_varint_field(&mut e, 3, u32v(&r, "ItemId") as u64);
            put_varint_field(&mut e, 4, u32v(&r, "BaseNum") as u64);
            put_varint_field(&mut e, 5, u32v(&r, "DoubleBonusNum") as u64);
            if u32v(&r, "BonusNum") != 0 {
                put_varint_field(&mut e, 6, u32v(&r, "BonusNum") as u64);
            }
            let first_done = ctx.state.store.first_charge_done.contains(&id);
            if !first_done {
                put_varint_field(&mut e, 7, 1);
            }
            put_bytes_field_always(&mut out, 2, &e);
        }
    }
    out
}

fn charge_goods_list() -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    if let Some(g) = gp::tables() {
        let mut rows: Vec<(u32, Value)> = g
            .rows("p_chargeawardtable")
            .into_iter()
            .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
            .collect();
        rows.sort_by_key(|(id, _)| *id);
        for (id, r) in rows {
            let ctype = u32v(&r, "ChargeType");
            let sub = u32v(&r, "SubID");
            let goods_id = match ctype {
                3 => 100_000 + sub,
                1 => 300_001,
                4 => 300_001 + sub,
                _ => id,
            };
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, goods_id as u64);
            put_varint_field(&mut e, 2, ctype as u64);
            put_varint_field(&mut e, 3, sub as u64);
            put_bytes_field_always(&mut e, 4, b"IDR");
            let price = strv(&r, "ChinaPrice");
            if !price.is_empty() {
                put_bytes_field_always(&mut e, 5, price.split('.').next().unwrap_or("0").as_bytes());
            }
            put_bytes_field_always(&mut out, 2, &e);
        }
    }
    out
}

fn charge_order(body: &[u8]) -> Vec<u8> {
    let f = parse_fields(body);
    let goods_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let request_id = field_varint(&f, 6).unwrap_or(0);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, goods_id as u64);
    put_bytes_field_always(&mut out, 3, b"IDR");
    let price = field_bytes(&f, 3).unwrap_or(b"0").to_vec();
    put_bytes_field_always(&mut out, 4, &price);
    let order = format!("local-{goods_id}-{}", pg::now_secs());
    put_bytes_field_always(&mut out, 5, order.as_bytes());
    put_bytes_field_always(&mut out, 6, b"local");
    put_bytes_field_always(&mut out, 7, b"local-sign");
    put_varint_field(&mut out, 9, request_id);
    out
}

// ---------------------------------------------------------------------------
// Month card
// ---------------------------------------------------------------------------

fn month_card_query(ctx: &mut Ctx) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut ids: Vec<u32> = gp::tables()
        .map(|g| g.rows("p_monthcardtable").into_iter().filter_map(|(k, _)| k.parse().ok()).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        ids.push(2001);
    }
    for id in ids {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        let exp = ctx.state.store.month_cards.get(&id.to_string()).copied().unwrap_or(0);
        if exp != 0 {
            put_varint_field(&mut e, 2, exp);
        }
        put_bytes_field_always(&mut out, 2, &e);
    }
    out
}

// ---------------------------------------------------------------------------
// Big month card
// ---------------------------------------------------------------------------

fn current_period() -> (u32, Value) {
    let now = pg::now_secs();
    let Some(g) = gp::tables() else { return (2, Value::Null) };
    let mut best: Option<(u32, Value)> = None;
    for (k, r) in g.rows("p_bigmonthcardperiodtable") {
        let id = k.parse::<u32>().unwrap_or(0);
        let start = gp::ts_to_secs(strv(&r, "StartTime"));
        let end = gp::ts_to_secs(strv(&r, "EndTime"));
        if now >= start && (end == 0 || now <= end) {
            best = Some((id, r.clone()));
            break;
        }
    }
    best.or_else(|| {
        g.rows("p_bigmonthcardperiodtable")
            .into_iter()
            .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
            .min_by_key(|(id, _)| *id)
    })
    .unwrap_or((2, Value::Null))
}

fn big_card_period() -> Vec<u8> {
    let (pid, row) = current_period();
    let mut info = Vec::new();
    put_varint_field(&mut info, 1, pid as u64);
    let start = gp::ts_to_secs(strv(&row, "StartTime"));
    let end = gp::ts_to_secs(strv(&row, "EndTime"));
    let buy_end = gp::ts_to_secs(strv(&row, "BuyEndTime"));
    if start != 0 {
        put_varint_field(&mut info, 2, start);
    }
    if end != 0 {
        put_varint_field(&mut info, 3, end);
    }
    if buy_end != 0 {
        put_varint_field(&mut info, 4, buy_end);
    }
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_bytes_field_always(&mut out, 2, &info);
    out
}

fn level_rows(pid: u32) -> Vec<(u32, u32, Value)> {
    let Some(g) = gp::tables() else { return Vec::new() };
    let mut out = Vec::new();
    for p in 1..=3u32 {
        for (_k, r) in g.rows(&format!("p_bigmonthcardleveltable_{p}")) {
            let raw = u32v(&r, "ID");
            if raw / 10000 == pid {
                out.push((raw % 10_000, raw, r.clone()));
            }
        }
    }
    out.sort_by_key(|(lv, _, _)| *lv);
    out
}

fn big_card_level_exp(pid: u32, total_exp: u32) -> (u32, u32) {
    let rows = level_rows(pid);
    let mut exp = total_exp;
    let mut level = 0u32;
    for (lv, _, r) in rows {
        let need = u32v(&r, "NeedExp").max(1);
        if exp >= need {
            exp -= need;
            level = lv;
        } else {
            break;
        }
    }
    (level, exp)
}

fn encode_big_card_data(st: &State, ctx: &Ctx) -> Vec<u8> {
    let (pid, _) = current_period();
    let mut data = Vec::new();
    if st.store.big_month_card != 0 {
        put_varint_field(&mut data, 1, st.store.big_month_card as u64);
    }
    let (level, exp) = big_card_level_exp(pid, st.store.big_month_exp);
    if level != 0 {
        put_varint_field(&mut data, 2, level as u64);
    }
    if exp != 0 {
        put_varint_field(&mut data, 3, exp as u64);
    }
    let exp_today = st.activity.daily.progress.get("bigmonth").copied().unwrap_or(0);
    if exp_today != 0 {
        put_varint_field(&mut data, 4, exp_today as u64);
    }
    for (lv, raw, r) in level_rows(pid) {
        let mut reward = Vec::new();
        put_varint_field(&mut reward, 1, lv as u64);
        // Free slot: grade 0 omitted, unlocked when level reached, claimed bit.
        let mut s0 = Vec::new();
        if level >= lv {
            put_varint_field(&mut s0, 2, 1);
        }
        if st.store.big_month_claimed_free.contains(&raw) {
            put_varint_field(&mut s0, 3, 1);
        }
        put_bytes_field_always(&mut reward, 2, &s0);
        // Paid slot.
        let mut s1 = Vec::new();
        put_varint_field(&mut s1, 1, 1);
        if st.store.big_month_card >= 1 && level >= lv {
            put_varint_field(&mut s1, 2, 1);
        }
        if st.store.big_month_claimed_paid.contains(&raw) {
            put_varint_field(&mut s1, 3, 1);
        }
        put_bytes_field_always(&mut reward, 2, &s1);
        let _ = r;
        put_bytes_field_always(&mut data, 6, &reward);
    }
    if let Some(g) = gp::tables() {
        let mut events: Vec<(u32, Value)> = g
            .rows(&format!("p_bigmonthcardeventtable_{pid}"))
            .into_iter()
            .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
            .collect();
        events.sort_by_key(|(id, _)| *id);
        for (id, r) in events {
            let mut ev = Vec::new();
            let mut cfg = Vec::new();
            put_varint_field(&mut cfg, 1, id as u64);
            put_varint_field(&mut cfg, 2, u32v(&r, "EventPeriod") as u64);
            put_varint_field(&mut cfg, 3, u32v(&r, "SubType") as u64);
            put_varint_field(&mut cfg, 4, u32v(&r, "NeedCount") as u64);
            let args = gp::listv_str(&r, "Args");
            for a in args {
                put_bytes_field_always(&mut cfg, 5, a.as_bytes());
            }
            put_varint_field(&mut cfg, 6, u32v(&r, "AddExp") as u64);
            if u32v(&r, "SortWeight") != 0 {
                put_varint_field(&mut cfg, 10, u32v(&r, "SortWeight") as u64);
            }
            put_bytes_field_always(&mut ev, 1, &cfg);
            let sub = u32v(&r, "SubType");
            let need = u32v(&r, "NeedCount").max(1);
            let prog = event_value(st, ctx, sub, &[]).min(need);
            if prog > 0 {
                put_varint_field(&mut ev, 2, prog as u64);
            }
            if st.store.big_month_claimed_events.contains(&id) {
                put_varint_field(&mut ev, 3, 1);
            }
            put_bytes_field_always(&mut data, 7, &ev);
        }
    }
    data
}

fn big_card_data(ctx: &mut Ctx) -> Vec<u8> {
    let data = encode_big_card_data(&ctx.state, ctx);
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_bytes_field_always(&mut out, 2, &data);
    out
}

fn big_card_claim_award(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let req_level = field_varint(&f, 1).unwrap_or(0) as u32;
    let claim_auto = field_varint(&f, 2).unwrap_or(0) != 0;
    let (pid, _) = current_period();
    let (level, _) = big_card_level_exp(pid, ctx.state.store.big_month_exp);
    let Some(pt) = pg::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let mut claimed_levels: Vec<u32> = Vec::new();
    let mut awarded: Vec<(u32, u32)> = Vec::new();
    let rows = level_rows(pid);
    for (lv, raw, r) in rows {
        if lv == 0 || lv > level {
            continue;
        }
        if !claim_auto && lv != req_level {
            continue;
        }
        if !st.store.big_month_claimed_free.contains(&raw) {
            for (id, cnt) in row_items(&r, &["FreeAwardList"], &["FreeAwardCount"]) {
                if let Some(slot) = awarded.iter_mut().find(|(i, _)| *i == id) {
                    slot.1 = slot.1.saturating_add(cnt);
                } else {
                    awarded.push((id, cnt));
                }
            }
            st.store.big_month_claimed_free.push(raw);
            claimed_levels.push(lv);
        }
        if st.store.big_month_card >= 1 && !st.store.big_month_claimed_paid.contains(&raw) {
            for (id, cnt) in row_items(&r, &["ChargeAwardList"], &["ChargeAwardCount"]) {
                if let Some(slot) = awarded.iter_mut().find(|(i, _)| *i == id) {
                    slot.1 = slot.1.saturating_add(cnt);
                } else {
                    awarded.push((id, cnt));
                }
            }
            st.store.big_month_claimed_paid.push(raw);
            if !claimed_levels.contains(&lv) {
                claimed_levels.push(lv);
            }
        }
    }
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    put_packed_u32(&mut reply, 2, &claimed_levels);
    if claim_auto {
        put_varint_field(&mut reply, 3, 1);
    }
    if claimed_levels.is_empty() {
        put_varint_field(&mut reply, 1, 4);
        return reply;
    }
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames = Vec::new();
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &awarded, 138, 1, &mut frames);
    // The live response carries the awarded items and suppresses the popup
    // when trick_trigger is true (paid recommendation on free-only accounts).
    let trick = st.store.big_month_card == 0;
    for (id, cnt) in &awarded {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, *id as u64);
        put_varint_field(&mut e, 2, *cnt as u64);
        put_bytes_field_always(&mut reply, 4, &e);
    }
    if trick {
        put_varint_field(&mut reply, 5, 1);
    }
    if !pn::commit(ctx, st, items, roster, frames, true) {
        put_varint_field(&mut reply, 1, 1);
    }
    reply
}

fn big_card_claim_event_exp(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let req_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let claim_auto = field_varint(&f, 2).unwrap_or(0) != 0;
    let (pid, _) = current_period();
    let Some(g) = gp::tables() else { return Vec::new() };
    let mut st = ctx.state.clone();
    let mut events: Vec<(u32, Value)> = g
        .rows(&format!("p_bigmonthcardeventtable_{pid}"))
        .into_iter()
        .filter_map(|(k, r)| k.parse::<u32>().ok().map(|id| (id, r.clone())))
        .collect();
    events.sort_by_key(|(id, _)| *id);
    let mut claimed_ids: Vec<u32> = Vec::new();
    let mut total_exp = 0u32;
    for (id, r) in events {
        if !claim_auto && id != req_id {
            continue;
        }
        if st.store.big_month_claimed_events.contains(&id) {
            continue;
        }
        let sub = u32v(&r, "SubType");
        let need = u32v(&r, "NeedCount").max(1);
        if event_value(&st, ctx, sub, &[]).min(need) >= need {
            claimed_ids.push(id);
            total_exp = total_exp.saturating_add(u32v(&r, "AddExp"));
            st.store.big_month_claimed_events.push(id);
        }
    }
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    put_packed_u32(&mut reply, 2, &claimed_ids);
    if claim_auto {
        put_varint_field(&mut reply, 3, 1);
    }
    if claimed_ids.is_empty() {
        put_varint_field(&mut reply, 1, 4);
        return reply;
    }
    st.store.big_month_exp = st.store.big_month_exp.saturating_add(total_exp);
    let (level, exp) = big_card_level_exp(pid, st.store.big_month_exp);
    put_varint_field(&mut reply, 4, total_exp as u64);
    if level != 0 {
        put_varint_field(&mut reply, 5, level as u64);
    }
    if exp != 0 {
        put_varint_field(&mut reply, 6, exp as u64);
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if !pn::commit(ctx, st, items, roster, Vec::new(), false) {
        put_varint_field(&mut reply, 1, 1);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn ensure_tables() -> bool {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("progression.json").exists() || !dir.join("gameplay.json").exists() {
            return false;
        }
        if pg::tables().is_none() {
            assert!(pg::init(&dir), "progression tables failed to load");
        }
        if gp::tables().is_none() {
            gp::init(&dir);
        }
        gp::tables().is_some()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_store_{}_{}_{}",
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

    struct StoreEnv {
        dir: PathBuf,
        account: String,
        state: State,
        items: Vec<(u32, u32)>,
        roster: Vec<u32>,
        extra: Vec<(u32, Vec<u8>)>,
    }

    impl StoreEnv {
        fn new(tag: &str, state: State, items: Vec<(u32, u32)>, roster: Vec<u32>) -> Self {
            let dir = temp_dir(tag);
            let account = format!("store_{tag}");
            state.save(&dir, &account).unwrap();
            pg::save_bag(&dir, &account, &items).unwrap();
            pg::save_roster_file(&dir, &account, &roster).unwrap();
            StoreEnv {
                dir,
                account,
                state,
                items,
                roster,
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

        fn state_path(&self) -> PathBuf {
            pg::state_file(&self.dir, &self.account)
        }

        fn progress_path(&self) -> PathBuf {
            self.dir
                .join(crate::progress::Progress::file_for(&self.account))
        }

        fn roster_path(&self) -> PathBuf {
            pg::roster_file(&self.dir, &self.account)
        }
    }

    impl Drop for StoreEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn buy_body(charge_type: u32, id: u32, num: u32) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, charge_type as u64);
        put_varint_field(&mut b, 2, id as u64);
        put_varint_field(&mut b, 3, num as u64);
        b
    }

    fn reply_code(body: &[u8]) -> u64 {
        let f = parse_fields(body);
        field_varint(&f, 1).unwrap_or(0)
    }

    fn bag_changes(extra: &[(u32, Vec<u8>)]) -> Vec<(u32, Vec<(u32, u32)>)> {
        let mut out = Vec::new();
        for (cmd, body) in extra {
            if *cmd != proto::CMD_SC_ITEM_BAG_CHANGE_NTF {
                continue;
            }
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
            out.push((reason, items));
        }
        out
    }

    fn money_updates(extra: &[(u32, Vec<u8>)]) -> Vec<(u32, u64)> {
        let mut out = Vec::new();
        for (cmd, body) in extra {
            if *cmd != proto::CMD_SC_MONEY_UPDATE {
                continue;
            }
            let f = parse_fields(body);
            out.push((
                field_varint(&f, 2).unwrap_or(0) as u32,
                field_varint(&f, 3).unwrap_or(0),
            ));
        }
        out
    }

    #[test]
    fn authored_gift_game_currency_rows_charge_exact_price_before_grant_and_persist() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        // Authored charge type 3 gift rows priced in game currency item 770001.
        let expected: &[(u32, u32, u32)] = &[
            (11003, 60100003, 120),
            (11004, 60100004, 150),
            (11005, 60100005, 600),
            (11006, 60100006, 750),
            (11007, 60100007, 980),
        ];
        let rows = store_rows(3);
        let start_balance = 2000u32;
        for &(id, item_id, price) in expected {
            let row = rows
                .iter()
                .find(|(rid, _)| *rid == id)
                .map(|(_, r)| r)
                .unwrap_or_else(|| panic!("missing gift row {id}"));
            assert_eq!(u32v(row, "Charge_Type"), 3);
            assert_eq!(u32v(row, "Currency_Type"), 2);
            assert_eq!(u32v(row, "Currency_Param"), 770001);
            assert_eq!(
                row.get("Original_Price").and_then(|v| v.as_u64()),
                Some(u64::from(price)),
                "authored price for {id}"
            );

            let items = vec![(770001, start_balance)];
            let mut env = StoreEnv::new(
                &format!("gift_{id}"),
                State::default(),
                items.clone(),
                Vec::new(),
            );
            let (rcmd, resp) = env.send(24053, &buy_body(3, id, 1));
            assert_eq!(rcmd, 24054);
            assert_eq!(reply_code(&resp), 0, "gift {id} must succeed");
            let after = start_balance - price;
            assert_eq!(
                pg::bag_count(&env.items, 770001),
                after,
                "gift {id} must debit exactly its authored price"
            );
            assert_eq!(pg::bag_count(&env.items, item_id), 1);
            assert_eq!(
                env.state.store.bought_counts.get(&id.to_string()).copied(),
                Some(1),
                "gift {id} purchase ledger"
            );
            assert_eq!(
                env.state.activity.daily.progress.get("39").copied(),
                Some(1),
                "gift {id} purchase event progress"
            );

            let changes = bag_changes(&env.extra);
            let debit = changes
                .iter()
                .position(|(reason, its)| {
                    *reason == 138 && its.iter().any(|&(iid, cnt)| iid == 770001 && cnt == after)
                })
                .unwrap_or_else(|| panic!("gift {id} missing debit bag frame"));
            let grant = changes
                .iter()
                .position(|(reason, its)| {
                    *reason == 138 && its.iter().any(|&(iid, cnt)| iid == item_id && cnt == 1)
                })
                .unwrap_or_else(|| panic!("gift {id} missing grant bag frame"));
            assert!(
                debit < grant,
                "gift {id} must be charged before the item is granted"
            );
            assert!(
                env.extra.iter().any(|(cmd, _)| *cmd == 24052),
                "gift {id} store refresh notification"
            );

            let loaded = State::load(&env.dir, &env.account).expect("state persisted");
            assert_eq!(
                loaded.store.bought_counts.get(&id.to_string()).copied(),
                Some(1),
                "gift {id} purchase ledger persisted"
            );
            assert_eq!(
                loaded.activity.daily.progress.get("39").copied(),
                Some(1),
                "gift {id} purchase progress persisted"
            );
            let progress =
                crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
            assert_eq!(pg::bag_count(&progress.items, 770001), after);
            assert_eq!(pg::bag_count(&progress.items, item_id), 1);
        }
    }

    #[test]
    fn gift_game_currency_falls_back_to_exact_wallet_debit_and_persists() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let mut st = State::default();
        st.set_wallet(2, 1000);
        let mut env = StoreEnv::new("gift_wallet", st, Vec::new(), Vec::new());
        let (_, resp) = env.send(24053, &buy_body(3, 11007, 1));
        assert_eq!(reply_code(&resp), 0, "gift 11007 wallet purchase must succeed");
        assert_eq!(env.state.wallet(2), 20, "exact 980 wallet debit");
        assert_eq!(pg::bag_count(&env.items, 770001), 0);
        assert_eq!(pg::bag_count(&env.items, 60100007), 1);
        assert_eq!(money_updates(&env.extra), vec![(2, 20)]);
        assert!(bag_changes(&env.extra)
            .iter()
            .any(|(reason, its)| *reason == 138 && its.contains(&(60100007, 1))));
        assert_eq!(
            env.state.store.bought_counts.get("11007").copied(),
            Some(1)
        );

        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.wallet(2), 20);
        assert_eq!(loaded.store.bought_counts.get("11007").copied(), Some(1));
        let progress =
            crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&progress.items, 60100007), 1);
    }

    #[test]
    fn gift_insufficient_funds_rejects_without_mutation() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let wallet_short = {
            let mut st = State::default();
            st.set_wallet(2, 979);
            st
        };
        let cases: Vec<(&str, State, Vec<(u32, u32)>, u64)> = vec![
            ("bag_short", State::default(), vec![(770001, 979)], 0),
            ("wallet_short", wallet_short, Vec::new(), 979),
        ];
        for (idx, (label, st, items, wallet_after)) in cases.into_iter().enumerate() {
            let mut env = StoreEnv::new(
                &format!("gift_short_{idx}"),
                st,
                items.clone(),
                Vec::new(),
            );
            let state_before = std::fs::read(env.state_path()).unwrap();
            let progress_before = std::fs::read(env.progress_path()).unwrap();
            let roster_before = std::fs::read(env.roster_path()).unwrap();
            let (_, resp) = env.send(24053, &buy_body(3, 11007, 1));
            assert_eq!(reply_code(&resp), 4, "{label} must reject insufficient funds");
            assert_eq!(env.items, items, "{label} bag must not change");
            assert!(
                env.extra.is_empty(),
                "{label} failed purchase must emit no frames"
            );
            assert!(env.state.store.bought_counts.is_empty(), "{label} no ledger entry");
            assert!(
                env.state.activity.daily.progress.is_empty(),
                "{label} no purchase progress"
            );
            assert_eq!(env.state.wallet(2), wallet_after, "{label} wallet unchanged");
            assert_eq!(
                std::fs::read(env.state_path()).unwrap(),
                state_before,
                "{label} state file unchanged"
            );
            assert_eq!(
                std::fs::read(env.progress_path()).unwrap(),
                progress_before,
                "{label} bag file unchanged"
            );
            assert_eq!(
                std::fs::read(env.roster_path()).unwrap(),
                roster_before,
                "{label} roster file unchanged"
            );
        }
    }

    #[test]
    fn fiat_gift_rows_remain_granted_without_currency_debit() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let rows = store_rows(3);
        let row = rows
            .iter()
            .find(|(rid, _)| *rid == 11001)
            .map(|(_, r)| r)
            .expect("gift row 11001");
        assert_eq!(u32v(row, "Currency_Type"), 1);
        let mut env = StoreEnv::new("gift_fiat", State::default(), Vec::new(), Vec::new());
        let (_, resp) = env.send(24053, &buy_body(3, 11001, 1));
        assert_eq!(reply_code(&resp), 0, "fiat gift keeps local grant policy");
        assert_eq!(env.items, vec![(60100001, 1)]);
        assert_eq!(env.state.wallet(2), 0);
        assert_eq!(env.state.store.bought_counts.get("11001").copied(), Some(1));
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.store.bought_counts.get("11001").copied(), Some(1));
        let progress =
            crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&progress.items, 60100001), 1);
    }

    #[test]
    fn gift_save_failure_emits_no_phantom_frames_and_rolls_back() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let items = vec![(770001, 200)];
        let mut env = StoreEnv::new("gift_savefail", State::default(), items.clone(), Vec::new());
        let state_before = std::fs::read(env.state_path()).unwrap();
        let progress_before = std::fs::read(env.progress_path()).unwrap();
        // Force the roster save to fail after the bag write has succeeded.
        std::fs::remove_file(env.roster_path()).unwrap();
        std::fs::create_dir(env.roster_path()).unwrap();

        let (_, resp) = env.send(24053, &buy_body(3, 11003, 1));
        assert_eq!(reply_code(&resp), 5, "failed commit returns error");
        assert!(
            env.extra.is_empty(),
            "failed save must not emit phantom debit/grant frames"
        );
        assert_eq!(env.items, items, "in-memory bag restored");
        assert!(env.state.store.bought_counts.is_empty());
        assert!(env.state.activity.daily.progress.is_empty());
        assert_eq!(
            std::fs::read(env.state_path()).unwrap(),
            state_before,
            "state file unchanged"
        );
        assert_eq!(
            std::fs::read(env.progress_path()).unwrap(),
            progress_before,
            "bag file restored after failed save"
        );
    }
}
