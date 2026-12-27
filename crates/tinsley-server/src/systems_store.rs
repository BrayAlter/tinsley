//! In-game store, charge catalog, month card and big month card handlers.
//! No real payment processing is used: real-money catalog entries are granted
//! by the local private-server policy while in-game currency stores spend the
//! currency listed in the table.

use crate::progression::{self as pg, State};
use crate::progression_net::{self as pn, Ctx};
use crate::proto::{self, field_bytes, field_varint, parse_fields, put_bytes_field_always, put_varint, put_varint_field, put_varint_field_always, Field};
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

// Test-only override so store tests can exercise synthetic authored rows
// through the real handler path without mutating the process-wide tables.
#[cfg(test)]
thread_local! {
    static STORE_ROWS_TEST_OVERRIDE: std::cell::RefCell<Option<Vec<(u32, Value)>>> =
        std::cell::RefCell::new(None);
    static STORE_NOW_TEST_OVERRIDE: std::cell::RefCell<Option<u64>> =
        std::cell::RefCell::new(None);
}

fn store_now_secs() -> u64 {
    #[cfg(test)]
    if let Some(t) = STORE_NOW_TEST_OVERRIDE.with(|o| *o.borrow()) {
        return t;
    }
    pg::now_secs()
}

/// `DataEnumTypeConfig.StoreLimitType` values whose reset periods are defined
/// by client `g_GameTimeClockSystem.lua` (`GetDay/Week/MonthRefreshTimestamp`).
const STORE_LIMIT_DAILY: u32 = 2;
const STORE_LIMIT_WEEKLY: u32 = 3;
const STORE_LIMIT_MONTHLY: u32 = 4;
/// SC_Role_Login sends `time_zone_offset_seconds = 28800` (UTC+8) and the
/// client computes daily/weekly/monthly store-limit refreshes at 04:00 in that
/// service timezone (Monday for weeks, calendar day 1 for months).
const STORE_SERVICE_TZ_OFFSET_SECS: u64 = 8 * 3600;
const STORE_RESET_HOUR_SECS: u64 = 4 * 3600;

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn store_period_key(limit_type: u32, now: u64) -> Option<String> {
    let shifted = now + STORE_SERVICE_TZ_OFFSET_SECS - STORE_RESET_HOUR_SECS;
    let day = shifted / 86_400;
    match limit_type {
        STORE_LIMIT_DAILY => Some(format!("d{day}")),
        // Shifted day 0 (1970-01-01) is Thursday, so Monday starts day 4.
        STORE_LIMIT_WEEKLY => Some(format!("w{}", (day + 3) / 7)),
        STORE_LIMIT_MONTHLY => {
            let (year, month, _) = civil_from_days(day as i64);
            Some(format!("m{year:04}-{month:02}"))
        }
        _ => None,
    }
}

fn store_period_key_for_row(limit_type: u32, limit_count: u32, now: u64) -> Option<String> {
    if limit_count == 0 {
        return None;
    }
    store_period_key(limit_type, now)
}

/// Purchased count that counts against the row's current limit. Daily/Weekly/
/// Monthly use the per-id period label so a rollover starts from zero; legacy
/// saves without a label keep their stored count in the current period (never
/// grants a fresh quota) until the next purchase records the period. Absent,
/// Unlimited, Forever and Activity rows keep the lifetime count.
fn store_bought_in_period(
    st: &State,
    id: &str,
    limit_type: u32,
    limit_count: u32,
    now: u64,
) -> u32 {
    let bought = st.store.bought_counts.get(id).copied().unwrap_or(0);
    let Some(period) = store_period_key_for_row(limit_type, limit_count, now) else {
        return bought;
    };
    match st.store.bought_periods.get(id) {
        Some(stored) if stored == &period => bought,
        Some(_) => 0,
        None => bought,
    }
}

fn store_rows(charge_type: u32) -> Vec<(u32, Value)> {
    #[cfg(test)]
    if let Some(rows) = STORE_ROWS_TEST_OVERRIDE.with(|o| o.borrow().clone()) {
        return rows;
    }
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

/// Authored `StoreRequirementType_Enum` values (`DataEnumTypeConfig`).
const STORE_REQUIREMENT_NONE: u32 = 0;
const STORE_REQUIREMENT_CHARACTER_OWNED: u32 = 2;

/// `ENM_TEXT_STORE_NOT_PURCHASABLE` (`comm_macro.proto`). It is the authored
/// generic "store goods not purchasable" fallback (delisted / requirement
/// unmet / purchase limit / undeliverable reward grant, reason not
/// distinguished); there is no dedicated requirement-unmet code, and the other
/// buy results (1 invalid request, 2 unknown goods, 3 limit, 4 insufficient
/// funds, 5 commit failure) mean something different.
const RESULT_STORE_NOT_PURCHASABLE: u64 = 2717;

fn parse_character_param(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok().filter(|&id| id != 0)
}

/// Derived store requirement eligibility shared by the goods list and buy.
/// Rows without a requirement stay purchasable. CharacterOwned requires a
/// non-empty authored param list of well-formed character ids, all present in
/// the owned-character roster. Unsupported requirement types fail closed until
/// their server-side derivation is implemented.
fn store_requirement_met(row: &Value, roster: &[u32]) -> bool {
    let req_type = u32v(row, "Requirement_Type");
    match req_type {
        STORE_REQUIREMENT_NONE => true,
        STORE_REQUIREMENT_CHARACTER_OWNED => {
            let Some(params) = row.get("Requirement_Param").and_then(|v| v.as_array()) else {
                return false;
            };
            if params.is_empty() {
                return false;
            }
            params.iter().all(|p| {
                p.as_str()
                    .and_then(parse_character_param)
                    .map_or(false, |id| roster.contains(&id))
            })
        }
        _ => false,
    }
}

fn requirement_param_bytes(row: &Value) -> Vec<Vec<u8>> {
    row.get("Requirement_Param")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.as_str().map(|s| s.as_bytes().to_vec()))
                .collect()
        })
        .unwrap_or_default()
}

fn encode_store_goods(g: &gp::Gameplay, row: &Value, st: &State, roster: &[u32], now: u64) -> Vec<u8> {
    let id = u32v(row, "ID");
    let item_id = u32v(row, "Item_Id");
    let item_num = u32v(row, "Item_num");
    let currency_type = u32v(row, "Currency_Type");
    let currency_param = u32v(row, "Currency_Param");
    let limit_type = u32v(row, "Limit_Type");
    let limit_count = u32v(row, "Limit_Count");
    let bought = store_bought_in_period(st, &id.to_string(), limit_type, limit_count, now);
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
    let requirement_met = store_requirement_met(row, roster);
    if !requirement_met {
        // Proto: requirement_type/param describe the unmet condition; 0 = none.
        put_varint_field(&mut b, 13, u32v(row, "Requirement_Type") as u64);
        for param in requirement_param_bytes(row) {
            put_bytes_field_always(&mut b, 14, &param);
        }
    }
    // Explicitly encode false too: the client keeps RequirementMet as raw nil
    // when the field is absent and only treats literal false as not purchasable.
    put_varint_field_always(&mut b, 20, if requirement_met { 1 } else { 0 });
    let _ = g;
    b
}

fn store_goods_list(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let charge_type = field_varint(&f, 1).unwrap_or(0) as u32;
    let Some(g) = gp::tables() else { return Vec::new() };
    let now = store_now_secs();
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    put_varint_field(&mut out, 2, charge_type as u64);
    for (_, row) in store_rows(charge_type) {
        put_bytes_field_always(&mut out, 3, &encode_store_goods(g, &row, &ctx.state, &ctx.roster, now));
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

/// Table lookups needed to decide whether `pg::grant_items` can actually
/// deliver a reward entry. Kept as a small trait so tests can cover missing
/// UseType 6/7/13 targets without mutating the process-wide tables.
trait RewardTables {
    fn has_item(&self, id: u32) -> bool;
    fn use_type(&self, id: u32) -> i32;
    fn first_param(&self, id: u32) -> u32;
    fn has_character(&self, id: u32) -> bool;
    fn has_motive(&self, id: u32) -> bool;
    fn has_equipment(&self, id: u32) -> bool;
}

impl RewardTables for pg::Tables {
    fn has_item(&self, id: u32) -> bool {
        self.item(id).is_some()
    }
    fn use_type(&self, id: u32) -> i32 {
        self.item_use_type(id)
    }
    fn first_param(&self, id: u32) -> u32 {
        self.item_param(id).first().copied().unwrap_or(0)
    }
    fn has_character(&self, id: u32) -> bool {
        self.character(id).is_some()
    }
    fn has_motive(&self, id: u32) -> bool {
        self.motive(id).is_some()
    }
    fn has_equipment(&self, id: u32) -> bool {
        self.main_equipment(id).is_some() || self.sub_equipment(id).is_some()
    }
}

/// Whether `grant_items` can actually deliver a reward for this item/count.
/// Mirrors the gacha preflight (same table rules as `pg::grant_items`):
/// zero id/count, unknown item ids, and UseType 6/7/13 entries whose table
/// target is missing would otherwise debit currency/record a purchase and
/// grant nothing.
fn item_grants_something(tb: &impl RewardTables, item_id: u32, count: u32) -> bool {
    if item_id == 0 || count == 0 || !tb.has_item(item_id) {
        return false;
    }
    match tb.use_type(item_id) {
        6 => {
            let cid = tb.first_param(item_id);
            cid != 0 && tb.has_character(cid)
        }
        7 => {
            let mid = tb.first_param(item_id);
            mid != 0 && tb.has_motive(mid)
        }
        13 => {
            let eid = tb.first_param(item_id);
            eid != 0 && tb.has_equipment(eid)
        }
        _ => true,
    }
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
    // Same derived eligibility as the goods list flag: reject a gated row
    // before any currency debit, purchase ledger count or reward grant.
    if !store_requirement_met(&row, ctx.roster) {
        put_varint_field(&mut reply, 1, RESULT_STORE_NOT_PURCHASABLE);
        return reply;
    }
    let Some(pt) = pg::tables() else { return reply };
    let limit_type = u32v(&row, "Limit_Type");
    let limit_count = u32v(&row, "Limit_Count");
    let max_count_once = u32v(&row, "max_count_once");
    let now = store_now_secs();
    let mut st = ctx.state.clone();
    let id_key = id.to_string();
    let bought = store_bought_in_period(&st, &id_key, limit_type, limit_count, now);
    if limit_count > 0 && bought.saturating_add(num) > limit_count {
        put_varint_field(&mut reply, 1, 3);
        return reply;
    }
    // Authored `max_count_once` is the per-purchase quantity cap: the client
    // reads field 9 (`limit_count_once`) as `MaxItemsPerPurchase`/`MaxCountOnce`
    // and clamps a single purchase by it (`cs_store.proto` describes field 9 as
    // the min of single-purchase cap / remaining limit / currency balance).
    // Enforce only when authored (>0); absent/0 carries no per-purchase cap.
    if max_count_once > 0 && num > max_count_once {
        put_varint_field(&mut reply, 1, 3);
        return reply;
    }
    let item_id = u32v(&row, "Item_Id");
    let item_num = u32v(&row, "Item_num").max(1).saturating_mul(num);
    // Fail closed before any currency debit, ledger count, reward grant or
    // notification when the reward preflight says the grant would be a no-op.
    if !item_grants_something(pt, item_id, item_num) {
        put_varint_field(&mut reply, 1, RESULT_STORE_NOT_PURCHASABLE);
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
    let rewards = vec![(item_id, item_num)];
    pg::grant_items(pt, &mut st, &mut items, &mut roster, &rewards, 138, 1, &mut frames);
    if let Some(period) = store_period_key_for_row(limit_type, limit_count, now) {
        st.store
            .bought_counts
            .insert(id_key, bought.saturating_add(num));
        st.store.bought_periods.insert(id.to_string(), period);
    } else {
        *st.store.bought_counts.entry(id.to_string()).or_insert(0) += num;
    }
    event_add(&mut st, 39, num);
    // Refresh the goods list notification matching the live order: push NTF
    // before the buy response.
    let mut ntf = Vec::new();
    put_varint_field(&mut ntf, 1, charge_type as u64);
    for (_, r) in store_rows(charge_type) {
        put_bytes_field_always(&mut ntf, 2, &encode_store_goods(g, &r, &st, &roster, now));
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
    let today = gp::day_key();
    let exp_today = if st.activity.daily.day_key == today {
        st.activity
            .daily
            .progress
            .get("bigmonth")
            .copied()
            .unwrap_or(0)
    } else {
        0
    };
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

    // Authored p_storetable_item CharacterOwned rows: (goods id, character id, item id).
    const CHARACTER_OWNED_ROWS: &[(u32, u32, u32)] = &[
        (30005, 1505, 11801505),
        (30006, 1502, 11801502),
        (30007, 1503, 11801503),
        (30008, 1507, 11801507),
        (30009, 1509, 11801509),
    ];

    fn list_body(charge_type: u32) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, charge_type as u64);
        b
    }

    fn goods_list_entries(env: &mut StoreEnv, charge_type: u32) -> Vec<(u32, Vec<u8>)> {
        let (rcmd, resp) = env.send(24050, &list_body(charge_type));
        assert_eq!(rcmd, 24051);
        let f = parse_fields(&resp);
        assert_eq!(field_varint(&f, 1).unwrap_or(0), 0, "goods list result");
        assert_eq!(
            field_varint(&f, 2).unwrap_or(0) as u32,
            charge_type,
            "goods list charge type"
        );
        let mut out = Vec::new();
        for fl in &f {
            if let Field::Bytes(3, b) = fl {
                let ef = parse_fields(b);
                let id = field_varint(&ef, 1).unwrap_or(0) as u32;
                out.push((id, b.to_vec()));
            }
        }
        out
    }

    fn goods_entry(entries: &[(u32, Vec<u8>)], id: u32) -> Vec<u8> {
        entries
            .iter()
            .find(|(gid, _)| *gid == id)
            .map(|(_, b)| b.clone())
            .unwrap_or_else(|| panic!("missing goods entry {id}"))
    }

    fn entry_varint(entry: &[u8], field: u32) -> Option<u64> {
        let f = parse_fields(entry);
        field_varint(&f, field)
    }

    fn entry_bytes(entry: &[u8], field: u32) -> Vec<Vec<u8>> {
        let f = parse_fields(entry);
        f.iter()
            .filter_map(|fl| match fl {
                Field::Bytes(n, b) if *n == field => Some(b.to_vec()),
                _ => None,
            })
            .collect()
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

    #[test]
    fn authored_character_owned_store_rows_gate_goods_list_flag() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let rows = store_rows(4);
        for &(id, char_id, item_id) in CHARACTER_OWNED_ROWS {
            let row = rows
                .iter()
                .find(|(rid, _)| *rid == id)
                .map(|(_, r)| r)
                .unwrap_or_else(|| panic!("missing store row {id}"));
            assert_eq!(u32v(row, "Charge_Type"), 4);
            assert_eq!(u32v(row, "Currency_Type"), 2);
            assert_eq!(u32v(row, "Currency_Param"), 21100003);
            assert_eq!(row.get("Original_Price").and_then(|v| v.as_u64()), Some(540));
            assert_eq!(u32v(row, "Item_Id"), item_id);
            assert_eq!(u32v(row, "Requirement_Type"), 2);
            assert_eq!(
                row.get("Requirement_Param").and_then(|v| v.as_array()),
                Some(&vec![Value::String(char_id.to_string())]),
                "authored requirement param for {id}"
            );
        }
        let plain = rows
            .iter()
            .find(|(rid, _)| *rid == 30004)
            .map(|(_, r)| r)
            .expect("row 30004");
        assert_eq!(u32v(plain, "Requirement_Type"), 0);

        let mut unowned = StoreEnv::new("list_unowned", State::default(), Vec::new(), Vec::new());
        let entries = goods_list_entries(&mut unowned, 4);
        for &(id, char_id, _) in CHARACTER_OWNED_ROWS {
            let e = goods_entry(&entries, id);
            assert_eq!(
                entry_varint(&e, 20),
                Some(0),
                "row {id} requirement_met must be explicit false"
            );
            assert_eq!(entry_varint(&e, 13), Some(2), "row {id} requirement_type");
            assert_eq!(
                entry_bytes(&e, 14),
                vec![char_id.to_string().into_bytes()],
                "row {id} requirement_param"
            );
        }
        let plain_entry = goods_entry(&entries, 30004);
        assert_eq!(
            entry_varint(&plain_entry, 20),
            Some(1),
            "no-requirement row stays purchasable"
        );
        assert_eq!(entry_varint(&plain_entry, 13), None);
        assert!(entry_bytes(&plain_entry, 14).is_empty());

        let mut partial = StoreEnv::new("list_partial", State::default(), Vec::new(), vec![1505]);
        let entries = goods_list_entries(&mut partial, 4);
        let owned_entry = goods_entry(&entries, 30005);
        assert_eq!(entry_varint(&owned_entry, 20), Some(1));
        assert_eq!(entry_varint(&owned_entry, 13), None);
        assert!(entry_bytes(&owned_entry, 14).is_empty());
        for &(id, _, _) in &CHARACTER_OWNED_ROWS[1..] {
            let e = goods_entry(&entries, id);
            assert_eq!(entry_varint(&e, 20), Some(0), "row {id} still unowned");
            assert_eq!(entry_varint(&e, 13), Some(2));
        }

        let owned: Vec<u32> = CHARACTER_OWNED_ROWS.iter().map(|&(_, c, _)| c).collect();
        let mut all = StoreEnv::new("list_owned", State::default(), Vec::new(), owned);
        let entries = goods_list_entries(&mut all, 4);
        for &(id, _, _) in CHARACTER_OWNED_ROWS {
            let e = goods_entry(&entries, id);
            assert_eq!(
                entry_varint(&e, 20),
                Some(1),
                "row {id} owned is purchasable"
            );
            assert_eq!(entry_varint(&e, 13), None);
            assert!(entry_bytes(&e, 14).is_empty());
        }
    }

    #[test]
    fn character_owned_store_rejects_unowned_purchase_without_mutation() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        for (idx, &(id, _, _)) in CHARACTER_OWNED_ROWS.iter().enumerate() {
            let owned_other = CHARACTER_OWNED_ROWS[(idx + 1) % CHARACTER_OWNED_ROWS.len()].1;
            let mut st = State::default();
            st.set_wallet(7, 1000);
            let mut env = StoreEnv::new(
                &format!("gate_unowned_{id}"),
                st,
                Vec::new(),
                vec![owned_other],
            );
            let state_before = std::fs::read(env.state_path()).unwrap();
            let progress_before = std::fs::read(env.progress_path()).unwrap();
            let roster_before = std::fs::read(env.roster_path()).unwrap();
            let items_before = env.items.clone();
            let (rcmd, resp) = env.send(24053, &buy_body(4, id, 1));
            assert_eq!(rcmd, 24054);
            assert_eq!(
                reply_code(&resp),
                RESULT_STORE_NOT_PURCHASABLE,
                "row {id} with only character {owned_other} must be denied"
            );
            assert_eq!(env.state.wallet(7), 1000, "row {id} no wallet debit");
            assert_eq!(env.items, items_before, "row {id} bag unchanged");
            assert_eq!(env.roster, vec![owned_other], "row {id} roster unchanged");
            assert!(
                env.extra.is_empty(),
                "row {id} denied purchase emits no frames or notification"
            );
            assert!(
                env.state.store.bought_counts.is_empty(),
                "row {id} no purchase count"
            );
            assert!(
                env.state.activity.daily.progress.is_empty(),
                "row {id} no purchase event"
            );
            assert_eq!(
                std::fs::read(env.state_path()).unwrap(),
                state_before,
                "row {id} state file unchanged"
            );
            assert_eq!(
                std::fs::read(env.progress_path()).unwrap(),
                progress_before,
                "row {id} bag file unchanged"
            );
            assert_eq!(
                std::fs::read(env.roster_path()).unwrap(),
                roster_before,
                "row {id} roster file unchanged"
            );

            let (_, resp) = env.send(24053, &buy_body(4, id, 1));
            assert_eq!(
                reply_code(&resp),
                RESULT_STORE_NOT_PURCHASABLE,
                "row {id} repeat still denied"
            );
            assert!(env.extra.is_empty());
            assert_eq!(std::fs::read(env.state_path()).unwrap(), state_before);
            assert_eq!(std::fs::read(env.progress_path()).unwrap(), progress_before);
        }
    }

    #[test]
    fn owned_character_store_purchase_debits_exactly_and_persists_one_count() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        for &(id, char_id, item_id) in CHARACTER_OWNED_ROWS {
            for bag_funded in [false, true] {
                let mode = if bag_funded { "bag" } else { "wallet" };
                let mut st = State::default();
                let items = if bag_funded {
                    vec![(21100003, 1000)]
                } else {
                    st.set_wallet(7, 1000);
                    Vec::new()
                };
                let mut env = StoreEnv::new(
                    &format!("owned_{id}_{mode}"),
                    st,
                    items,
                    vec![char_id],
                );
                let (rcmd, resp) = env.send(24053, &buy_body(4, id, 1));
                assert_eq!(rcmd, 24054);
                assert_eq!(
                    reply_code(&resp),
                    0,
                    "row {id} ({mode}) owned purchase must succeed"
                );
                if bag_funded {
                    assert_eq!(env.state.wallet(7), 0, "row {id} wallet untouched");
                    assert_eq!(
                        pg::bag_count(&env.items, 21100003),
                        460,
                        "row {id} exact 540 bag debit"
                    );
                    assert!(money_updates(&env.extra).is_empty());
                    let changes = bag_changes(&env.extra);
                    assert!(
                        changes.iter().any(|(reason, its)| {
                            *reason == 138 && its.contains(&(21100003, 460))
                        }),
                        "row {id} exact balance frame"
                    );
                    assert!(
                        changes
                            .iter()
                            .any(|(reason, its)| *reason == 138 && its.contains(&(item_id, 1))),
                        "row {id} grant frame"
                    );
                } else {
                    assert_eq!(env.state.wallet(7), 460, "row {id} exact 540 wallet debit");
                    assert_eq!(
                        money_updates(&env.extra),
                        vec![(7, 460)],
                        "row {id} money update"
                    );
                    assert_eq!(pg::bag_count(&env.items, 21100003), 0);
                    assert!(
                        bag_changes(&env.extra)
                            .iter()
                            .any(|(reason, its)| *reason == 138 && its.contains(&(item_id, 1))),
                        "row {id} grant frame"
                    );
                }
                assert_eq!(
                    pg::bag_count(&env.items, item_id),
                    1,
                    "row {id} reward granted once"
                );
                assert_eq!(
                    env.state.store.bought_counts.get(&id.to_string()).copied(),
                    Some(1),
                    "row {id} purchase count is one"
                );
                assert_eq!(
                    env.state.activity.daily.progress.get("39").copied(),
                    Some(1),
                    "row {id} purchase event"
                );

                let ntf = env
                    .extra
                    .iter()
                    .find(|(cmd, _)| *cmd == 24052)
                    .map(|(_, b)| b)
                    .expect("store refresh notification");
                let nf = parse_fields(ntf);
                let row_entry = nf
                    .iter()
                    .filter_map(|fl| match fl {
                        Field::Bytes(2, b) => Some(b.to_vec()),
                        _ => None,
                    })
                    .find(|b| {
                        let ef = parse_fields(b);
                        field_varint(&ef, 1) == Some(id as u64)
                    })
                    .expect("row in store refresh notification");
                assert_eq!(
                    entry_varint(&row_entry, 20),
                    Some(1),
                    "row {id} refresh keeps requirement met"
                );

                let loaded = State::load(&env.dir, &env.account).expect("state persisted");
                assert_eq!(loaded.wallet(7), if bag_funded { 0 } else { 460 });
                assert_eq!(
                    loaded.store.bought_counts.get(&id.to_string()).copied(),
                    Some(1),
                    "row {id} persisted purchase count is one"
                );
                assert_eq!(
                    loaded.activity.daily.progress.get("39").copied(),
                    Some(1)
                );
                let progress =
                    crate::progress::Progress::load_for(&env.dir, &env.account)
                        .expect("bag persisted");
                assert_eq!(pg::bag_count(&progress.items, item_id), 1);
                assert_eq!(
                    pg::bag_count(&progress.items, 21100003),
                    if bag_funded { 460 } else { 0 }
                );
            }
        }
    }

    #[test]
    fn no_requirement_store_and_gift_purchases_stay_unaffected() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        // Same charge type 4 store, authored row 30033 has no Requirement_Type.
        let mut env = StoreEnv::new(
            "plain_store",
            State::default(),
            vec![(21100003, 90)],
            Vec::new(),
        );
        let (_, resp) = env.send(24053, &buy_body(4, 30033, 1));
        assert_eq!(reply_code(&resp), 0, "un-gated store row still buys");
        assert_eq!(pg::bag_count(&env.items, 21100003), 0, "exact 90 debit");
        assert_eq!(pg::bag_count(&env.items, 11300000), 1);
        assert_eq!(env.state.store.bought_counts.get("30033").copied(), Some(1));

        // Sale gift shop row 11003 also has no requirement; empty roster buys.
        let mut gift = StoreEnv::new(
            "plain_gift",
            State::default(),
            vec![(770001, 200)],
            Vec::new(),
        );
        let (_, resp) = gift.send(24053, &buy_body(3, 11003, 1));
        assert_eq!(reply_code(&resp), 0, "shop gift still buys without roster");
        assert_eq!(pg::bag_count(&gift.items, 770001), 80, "exact 120 gift debit");
        assert_eq!(pg::bag_count(&gift.items, 60100003), 1);
        assert_eq!(gift.state.store.bought_counts.get("11003").copied(), Some(1));
    }

    #[test]
    fn character_owned_requirement_fails_closed_on_absent_or_malformed_params() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let rows = store_rows(4);
        let row = rows
            .iter()
            .find(|(rid, _)| *rid == 30005)
            .map(|(_, r)| r.clone())
            .expect("row 30005");
        assert!(store_requirement_met(&row, &[1505]));
        assert!(!store_requirement_met(&row, &[]));
        assert!(!store_requirement_met(&row, &[1502]));

        let mut no_params = row.clone();
        no_params.as_object_mut().unwrap().remove("Requirement_Param");
        assert!(
            !store_requirement_met(&no_params, &[1505]),
            "absent Requirement_Param fails closed"
        );
        let g = gp::tables().expect("gameplay tables");
        let encoded = encode_store_goods(g, &no_params, &State::default(), &[1505], store_now_secs());
        assert_eq!(entry_varint(&encoded, 20), Some(0));
        assert_eq!(entry_varint(&encoded, 13), Some(2));
        assert!(entry_bytes(&encoded, 14).is_empty());

        let cases: Vec<(&str, Value)> = vec![
            ("null", Value::Null),
            ("empty_array", serde_json::json!([])),
            ("empty_string", serde_json::json!([""])),
            ("zero", serde_json::json!(["0"])),
            ("signed", serde_json::json!(["+1505"])),
            ("negative", serde_json::json!(["-1505"])),
            ("non_numeric", serde_json::json!(["15o5"])),
            ("suffix", serde_json::json!(["1505#1"])),
            ("number", serde_json::json!([1505])),
            ("not_array", serde_json::json!("1505")),
            ("mixed", serde_json::json!(["1505", "bogus"])),
        ];
        for (label, params) in cases {
            let mut r = row.clone();
            r.as_object_mut()
                .unwrap()
                .insert("Requirement_Param".to_string(), params);
            assert!(
                !store_requirement_met(&r, &[1505]),
                "malformed param {label} must fail closed"
            );
        }

        let mut unsupported = row.clone();
        unsupported.as_object_mut().unwrap().insert(
            "Requirement_Type".to_string(),
            serde_json::json!(1),
        );
        assert!(
            !store_requirement_met(&unsupported, &[1505]),
            "unimplemented requirement type fails closed"
        );

        let mut no_requirement = row.clone();
        no_requirement.as_object_mut().unwrap().insert(
            "Requirement_Type".to_string(),
            serde_json::json!(0),
        );
        assert!(
            store_requirement_met(&no_requirement, &[]),
            "Requirement_Type 0 means no requirement"
        );

        let mut two_chars = row.clone();
        two_chars.as_object_mut().unwrap().insert(
            "Requirement_Param".to_string(),
            serde_json::json!(["1505", "1502"]),
        );
        assert!(!store_requirement_met(&two_chars, &[1505]));
        assert!(store_requirement_met(&two_chars, &[1505, 1502]));
    }

    struct RowsOverride;

    impl Drop for RowsOverride {
        fn drop(&mut self) {
            STORE_ROWS_TEST_OVERRIDE.with(|o| *o.borrow_mut() = None);
        }
    }

    fn use_store_rows(rows: Vec<(u32, Value)>) -> RowsOverride {
        STORE_ROWS_TEST_OVERRIDE.with(|o| *o.borrow_mut() = Some(rows));
        RowsOverride
    }

    fn synthetic_row(
        charge_type: u32,
        base_id: u32,
        id: u32,
        patch: impl FnOnce(&mut serde_json::Map<String, Value>),
    ) -> Vec<(u32, Value)> {
        let base = store_rows(charge_type)
            .into_iter()
            .find(|(rid, _)| *rid == base_id)
            .map(|(_, r)| r)
            .unwrap_or_else(|| panic!("missing base row {base_id}"));
        let mut map = base.as_object().expect("store row is object").clone();
        map.insert("ID".to_string(), serde_json::json!(id));
        map.insert("Charge_Type".to_string(), serde_json::json!(charge_type));
        patch(&mut map);
        vec![(id, Value::Object(map))]
    }

    #[derive(Clone, Copy)]
    struct FakeRewardTables {
        item: bool,
        use_type: i32,
        param: u32,
        character: bool,
        motive: bool,
        main_equipment: bool,
        sub_equipment: bool,
    }

    impl Default for FakeRewardTables {
        fn default() -> Self {
            FakeRewardTables {
                item: true,
                use_type: 0,
                param: 0,
                character: false,
                motive: false,
                main_equipment: false,
                sub_equipment: false,
            }
        }
    }

    impl RewardTables for FakeRewardTables {
        fn has_item(&self, id: u32) -> bool {
            self.item && id != 0
        }
        fn use_type(&self, _id: u32) -> i32 {
            self.use_type
        }
        fn first_param(&self, _id: u32) -> u32 {
            self.param
        }
        fn has_character(&self, id: u32) -> bool {
            self.character && id != 0
        }
        fn has_motive(&self, id: u32) -> bool {
            self.motive && id != 0
        }
        fn has_equipment(&self, id: u32) -> bool {
            (self.main_equipment || self.sub_equipment) && id != 0
        }
    }

    #[test]
    fn store_reward_preflight_mirrors_grant_table_rules() {
        let plain = FakeRewardTables::default();
        assert!(item_grants_something(&plain, 123, 1));
        assert!(item_grants_something(&plain, 123, 3));
        assert!(!item_grants_something(&plain, 0, 1), "zero item id");
        assert!(!item_grants_something(&plain, 123, 0), "zero count");
        let missing_item = FakeRewardTables {
            item: false,
            ..Default::default()
        };
        assert!(!item_grants_something(&missing_item, 123, 1), "missing item");

        let character = FakeRewardTables {
            use_type: 6,
            param: 1001,
            character: true,
            ..Default::default()
        };
        assert!(item_grants_something(&character, 11041001, 1));
        assert!(!item_grants_something(
            &FakeRewardTables {
                character: false,
                ..character
            },
            11041001,
            1
        ));
        assert!(!item_grants_something(
            &FakeRewardTables {
                param: 0,
                ..character
            },
            11041001,
            1
        ));

        let motive = FakeRewardTables {
            use_type: 7,
            param: 12031001,
            motive: true,
            ..Default::default()
        };
        assert!(item_grants_something(&motive, 12031001, 1));
        assert!(!item_grants_something(
            &FakeRewardTables {
                motive: false,
                ..motive
            },
            12031001,
            1
        ));
        assert!(!item_grants_something(
            &FakeRewardTables { param: 0, ..motive },
            12031001,
            1
        ));

        let equip = FakeRewardTables {
            use_type: 13,
            param: 71201011,
            main_equipment: true,
            ..Default::default()
        };
        assert!(item_grants_something(&equip, 71201011, 1));
        assert!(item_grants_something(
            &FakeRewardTables {
                main_equipment: false,
                sub_equipment: true,
                ..equip
            },
            71201011,
            1
        ));
        assert!(!item_grants_something(
            &FakeRewardTables {
                main_equipment: false,
                sub_equipment: false,
                ..equip
            },
            71201011,
            1
        ));
        assert!(!item_grants_something(
            &FakeRewardTables { param: 0, ..equip },
            71201011,
            1
        ));
        assert!(item_grants_something(
            &FakeRewardTables {
                use_type: 9,
                ..Default::default()
            },
            123,
            2
        ));
    }

    #[test]
    fn noop_reward_store_purchase_is_rejected_before_debit_or_state_change() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let cases: &[(&str, u32)] = &[("missing_item", 999_999_999), ("zero_item", 0)];
        for (idx, &(label, reward_item)) in cases.iter().enumerate() {
            let row_id = 90_010 + idx as u32;
            let rows = synthetic_row(3, 11003, row_id, |r| {
                r.insert("Item_Id".to_string(), serde_json::json!(reward_item));
                r.insert("Item_num".to_string(), serde_json::json!(1));
                r.insert("Currency_Type".to_string(), serde_json::json!(2));
                r.insert("Currency_Param".to_string(), serde_json::json!(770001));
                r.insert("Original_Price".to_string(), serde_json::json!(120));
                r.insert("max_count_once".to_string(), serde_json::json!(1));
                r.insert("Limit_Type".to_string(), serde_json::json!(0));
                r.insert("Limit_Count".to_string(), serde_json::json!(0));
                r.remove("Requirement_Type");
                r.remove("Requirement_Param");
            });
            let guard = use_store_rows(rows);
            let mut st = State::default();
            st.set_wallet(2, 500);
            let items = vec![(770001, 1000)];
            let mut env = StoreEnv::new(&format!("noop_{label}"), st, items.clone(), Vec::new());
            let state_before = std::fs::read(env.state_path()).unwrap();
            let progress_before = std::fs::read(env.progress_path()).unwrap();
            let roster_before = std::fs::read(env.roster_path()).unwrap();

            let (rcmd, resp) = env.send(24053, &buy_body(3, row_id, 1));
            assert_eq!(rcmd, 24054);
            assert_eq!(
                reply_code(&resp),
                RESULT_STORE_NOT_PURCHASABLE,
                "{label} reward preflight must reject"
            );
            assert_eq!(env.items, items, "{label} bag unchanged");
            assert_eq!(env.state.wallet(2), 500, "{label} wallet unchanged");
            assert!(
                env.state.store.bought_counts.is_empty(),
                "{label} no purchase ledger entry"
            );
            assert!(
                env.state.activity.daily.progress.is_empty(),
                "{label} no purchase event progress"
            );
            assert!(
                env.extra.is_empty(),
                "{label} rejected purchase emits no frames or notification"
            );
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
            drop(guard);
        }
    }

    #[test]
    fn max_count_once_caps_single_purchase_quantity_not_total() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let row_id = 90_020;
        let rows = synthetic_row(3, 11003, row_id, |r| {
            r.insert("Item_Id".to_string(), serde_json::json!(60100003));
            r.insert("Item_num".to_string(), serde_json::json!(1));
            r.insert("Currency_Type".to_string(), serde_json::json!(2));
            r.insert("Currency_Param".to_string(), serde_json::json!(770001));
            r.insert("Original_Price".to_string(), serde_json::json!(120));
            r.insert("max_count_once".to_string(), serde_json::json!(2));
            r.insert("Limit_Type".to_string(), serde_json::json!(0));
            r.insert("Limit_Count".to_string(), serde_json::json!(0));
            r.remove("Requirement_Type");
            r.remove("Requirement_Param");
        });
        let guard = use_store_rows(rows);
        let mut st = State::default();
        st.set_wallet(2, 500);
        let mut env = StoreEnv::new(
            "max_once_cap",
            st,
            vec![(770001, 1000)],
            Vec::new(),
        );
        let state_before = std::fs::read(env.state_path()).unwrap();
        let progress_before = std::fs::read(env.progress_path()).unwrap();
        let roster_before = std::fs::read(env.roster_path()).unwrap();

        // max_count_once + 1 on a row with unlimited total is rejected pre-debit.
        let (_, resp) = env.send(24053, &buy_body(3, row_id, 3));
        assert_eq!(reply_code(&resp), 3, "num 3 exceeds per-purchase cap 2");
        assert_eq!(env.items, vec![(770001, 1000)]);
        assert_eq!(env.state.wallet(2), 500);
        assert!(env.state.store.bought_counts.is_empty());
        assert!(env.state.activity.daily.progress.is_empty());
        assert!(env.extra.is_empty());
        assert_eq!(std::fs::read(env.state_path()).unwrap(), state_before);
        assert_eq!(std::fs::read(env.progress_path()).unwrap(), progress_before);
        assert_eq!(std::fs::read(env.roster_path()).unwrap(), roster_before);

        // Exactly max_count_once succeeds.
        let (_, resp) = env.send(24053, &buy_body(3, row_id, 2));
        assert_eq!(reply_code(&resp), 0, "num 2 equals per-purchase cap 2");
        assert_eq!(pg::bag_count(&env.items, 770001), 760, "240 debit for 2");
        assert_eq!(pg::bag_count(&env.items, 60100003), 2);
        assert_eq!(
            env.state.store.bought_counts.get(&row_id.to_string()).copied(),
            Some(2)
        );
        assert_eq!(env.state.activity.daily.progress.get("39").copied(), Some(2));
        assert!(env.extra.iter().any(|(cmd, _)| *cmd == 24052));

        // A later purchase of 1 succeeds: max_count_once is per purchase, not
        // cumulative (total bought becomes 3, above max_count_once 2).
        let (_, resp) = env.send(24053, &buy_body(3, row_id, 1));
        assert_eq!(reply_code(&resp), 0, "later purchase below cap succeeds");
        assert_eq!(pg::bag_count(&env.items, 770001), 640);
        assert_eq!(pg::bag_count(&env.items, 60100003), 3);
        assert_eq!(
            env.state.store.bought_counts.get(&row_id.to_string()).copied(),
            Some(3)
        );
        assert_eq!(env.state.activity.daily.progress.get("39").copied(), Some(3));
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(
            loaded.store.bought_counts.get(&row_id.to_string()).copied(),
            Some(3)
        );

        // Rejection after purchases still mutates nothing.
        let state_after = std::fs::read(env.state_path()).unwrap();
        let progress_after = std::fs::read(env.progress_path()).unwrap();
        let (_, resp) = env.send(24053, &buy_body(3, row_id, 3));
        assert_eq!(reply_code(&resp), 3);
        assert_eq!(pg::bag_count(&env.items, 770001), 640);
        assert_eq!(pg::bag_count(&env.items, 60100003), 3);
        assert_eq!(
            env.state.store.bought_counts.get(&row_id.to_string()).copied(),
            Some(3)
        );
        assert_eq!(env.state.activity.daily.progress.get("39").copied(), Some(3));
        assert!(env.extra.is_empty());
        assert_eq!(std::fs::read(env.state_path()).unwrap(), state_after);
        assert_eq!(std::fs::read(env.progress_path()).unwrap(), progress_after);
        drop(guard);
    }

    #[test]
    fn absent_max_count_once_does_not_invent_a_per_purchase_cap() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        for (idx, mode) in ["absent", "zero"].into_iter().enumerate() {
            let row_id = 90_030 + idx as u32;
            let rows = synthetic_row(3, 11003, row_id, |r| {
                r.insert("Item_Id".to_string(), serde_json::json!(60100003));
                r.insert("Item_num".to_string(), serde_json::json!(1));
                r.insert("Currency_Type".to_string(), serde_json::json!(2));
                r.insert("Currency_Param".to_string(), serde_json::json!(770001));
                r.insert("Original_Price".to_string(), serde_json::json!(120));
                if mode == "zero" {
                    r.insert("max_count_once".to_string(), serde_json::json!(0));
                } else {
                    r.remove("max_count_once");
                }
                r.insert("Limit_Type".to_string(), serde_json::json!(0));
                r.insert("Limit_Count".to_string(), serde_json::json!(0));
                r.remove("Requirement_Type");
                r.remove("Requirement_Param");
            });
            let guard = use_store_rows(rows);
            let mut env =
                StoreEnv::new(&format!("no_cap_{mode}"), State::default(), vec![(770001, 1000)], Vec::new());
            let (_, resp) = env.send(24053, &buy_body(3, row_id, 2));
            assert_eq!(
                reply_code(&resp),
                0,
                "{mode} max_count_once leaves Limit_Count as the only cap"
            );
            assert_eq!(pg::bag_count(&env.items, 770001), 760);
            assert_eq!(pg::bag_count(&env.items, 60100003), 2);
            assert_eq!(
                env.state.store.bought_counts.get(&row_id.to_string()).copied(),
                Some(2)
            );
            drop(guard);
        }
    }

    #[test]
    fn big_card_daily_exp_treats_stale_day_key_as_zero() {
        let dir = temp_dir("big_card_daily_key");
        let account = "store_big_card_daily_key";
        let mut items: Vec<(u32, u32)> = Vec::new();
        let mut roster: Vec<u32> = Vec::new();
        let mut extra = Vec::new();
        let task_state: Option<crate::tasks::TaskState> = None;
        let mut state = State::default();
        state.activity.daily.day_key = "d0".to_string();
        state
            .activity
            .daily
            .progress
            .insert("bigmonth".to_string(), 42);
        let mut ctx = Ctx {
            data_dir: &dir,
            account,
            state: &mut state,
            items: &mut items,
            roster: &mut roster,
            role_gender: 0,
            role_id: 0,
            role_name: Vec::new(),
            role_named: false,
            task_state: &task_state,
            engine: None,
            extra: &mut extra,
        };
        let exp_today = |data: &[u8]| field_varint(&parse_fields(data), 4);

        let stale = encode_big_card_data(&ctx.state, &ctx);
        assert_eq!(
            exp_today(&stale),
            None,
            "stale daily day_key must read big-month exp as zero"
        );

        let today = gp::day_key();
        ctx.state.activity.daily.day_key = today;
        let current = encode_big_card_data(&ctx.state, &ctx);
        assert_eq!(
            exp_today(&current),
            Some(42),
            "today's daily day_key must keep the stored big-month exp"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    struct NowOverride;

    impl Drop for NowOverride {
        fn drop(&mut self) {
            STORE_NOW_TEST_OVERRIDE.with(|o| *o.borrow_mut() = None);
        }
    }

    fn use_now(secs: u64) -> NowOverride {
        STORE_NOW_TEST_OVERRIDE.with(|o| *o.borrow_mut() = Some(secs));
        NowOverride
    }

    fn monthly_row(row_id: u32, limit_count: u32) -> Vec<(u32, Value)> {
        synthetic_row(4, 30033, row_id, |r| {
            r.insert("Limit_Type".to_string(), serde_json::json!(4));
            r.insert("Limit_Count".to_string(), serde_json::json!(limit_count));
            r.remove("max_count_once");
            r.remove("Requirement_Type");
            r.remove("Requirement_Param");
        })
    }

    #[test]
    fn store_period_keys_follow_client_service_timezone_resets() {
        // Client GameTimeClockSystem: daily/weekly/monthly refresh at 04:00
        // UTC+8; weekly on Monday, monthly on calendar day 1.
        assert_eq!(
            store_period_key_for_row(4, 1, 1_798_747_199).as_deref(),
            Some("m2026-12"),
            "2027-01-01 03:59:59 UTC+8 is still December"
        );
        assert_eq!(
            store_period_key_for_row(4, 1, 1_798_747_200).as_deref(),
            Some("m2027-01"),
            "2027-01-01 04:00:00 UTC+8 starts January"
        );
        assert_eq!(store_period_key_for_row(4, 0, 1_798_747_200), None);
        assert_eq!(store_period_key_for_row(5, 1, 1_798_747_200), None);
        assert_eq!(store_period_key_for_row(0, 1, 1_798_747_200), None);

        // 2026-12-28 03:59:59 -> 04:00:00 UTC+8 (Monday): daily and weekly roll.
        let d_before = store_period_key_for_row(2, 1, 1_798_401_599).unwrap();
        let d_after = store_period_key_for_row(2, 1, 1_798_401_600).unwrap();
        assert_ne!(d_before, d_after, "daily rolls at 04:00 service time");
        let w_before = store_period_key_for_row(3, 1, 1_798_401_599).unwrap();
        let w_after = store_period_key_for_row(3, 1, 1_798_401_600).unwrap();
        assert_ne!(w_before, w_after, "weekly rolls Monday 04:00 service time");
        assert_eq!(
            w_after,
            store_period_key_for_row(3, 1, 1_798_401_600 + 6 * 86_400).unwrap(),
            "same week Monday through Sunday"
        );
        assert_ne!(
            w_after,
            store_period_key_for_row(3, 1, 1_798_401_600 + 7 * 86_400).unwrap(),
            "next Monday starts a new week"
        );
    }

    #[test]
    fn monthly_limit_accumulates_in_period_and_never_over_grants() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let row_id = 90_100;
        let _rows = use_store_rows(monthly_row(row_id, 5));
        let _now = use_now(1_796_904_000); // 2026-12-10 12:00 UTC
        let mut env = StoreEnv::new(
            "monthly_same_period",
            State::default(),
            vec![(21100003, 100_000)],
            Vec::new(),
        );
        let key = row_id.to_string();

        let (_, resp) = env.send(24053, &buy_body(4, row_id, 3));
        assert_eq!(reply_code(&resp), 0);
        assert_eq!(env.state.store.bought_counts.get(&key).copied(), Some(3));
        assert_eq!(
            env.state.store.bought_periods.get(&key).map(String::as_str),
            Some("m2026-12")
        );
        let entries = goods_list_entries(&mut env, 4);
        assert_eq!(entry_varint(&goods_entry(&entries, row_id), 19), Some(2));

        // Same period cannot buy past the authored Limit_Count.
        let items_before = env.items.clone();
        let state_before = std::fs::read(env.state_path()).unwrap();
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 3));
        assert_eq!(reply_code(&resp), 3, "same-period over-limit rejected");
        assert_eq!(env.items, items_before, "rejected buy does not debit");
        assert!(env.extra.is_empty(), "rejected buy emits no frames");
        assert_eq!(
            env.state.store.bought_counts.get(&key).copied(),
            Some(3),
            "rejected buy does not advance count"
        );
        assert_eq!(
            std::fs::read(env.state_path()).unwrap(),
            state_before,
            "rejected buy leaves state file unchanged"
        );

        let (_, resp) = env.send(24053, &buy_body(4, row_id, 2));
        assert_eq!(reply_code(&resp), 0, "same period fills remaining 2");
        assert_eq!(env.state.store.bought_counts.get(&key).copied(), Some(5));
        let entries = goods_list_entries(&mut env, 4);
        assert_eq!(
            entry_varint(&goods_entry(&entries, row_id), 19),
            None,
            "remaining 0 is encoded as absent field 19"
        );
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 1));
        assert_eq!(reply_code(&resp), 3, "exhausted period rejects");
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.store.bought_counts.get(&key).copied(), Some(5));
        assert_eq!(
            loaded.store.bought_periods.get(&key).map(String::as_str),
            Some("m2026-12")
        );
    }

    #[test]
    fn monthly_limit_resets_only_at_calendar_month_0400_service_time() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let row_id = 90_101;
        let _rows = use_store_rows(monthly_row(row_id, 5));
        let mut env = StoreEnv::new(
            "monthly_rollover",
            State::default(),
            vec![(21100003, 100_000)],
            Vec::new(),
        );
        let key = row_id.to_string();
        {
            let _now = use_now(1_798_747_199); // 2027-01-01 03:59:59 UTC+8
            let (_, resp) = env.send(24053, &buy_body(4, row_id, 5));
            assert_eq!(reply_code(&resp), 0);
            let entries = goods_list_entries(&mut env, 4);
            assert_eq!(entry_varint(&goods_entry(&entries, row_id), 19), None);
            let (_, resp) = env.send(24053, &buy_body(4, row_id, 1));
            assert_eq!(reply_code(&resp), 3, "still December period");
        }
        let _now = use_now(1_798_747_200); // 2027-01-01 04:00:00 UTC+8
        let entries = goods_list_entries(&mut env, 4);
        assert_eq!(
            entry_varint(&goods_entry(&entries, row_id), 19),
            Some(5),
            "new calendar month restores full remaining count"
        );
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 2));
        assert_eq!(reply_code(&resp), 0);
        assert_eq!(
            env.state.store.bought_counts.get(&key).copied(),
            Some(2),
            "new period count starts from zero, not lifetime"
        );
        assert_eq!(
            env.state.store.bought_periods.get(&key).map(String::as_str),
            Some("m2027-01")
        );
        let entries = goods_list_entries(&mut env, 4);
        assert_eq!(entry_varint(&goods_entry(&entries, row_id), 19), Some(3));
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 4));
        assert_eq!(reply_code(&resp), 3, "new period cap still enforced");
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 3));
        assert_eq!(reply_code(&resp), 0);
        assert_eq!(env.state.store.bought_counts.get(&key).copied(), Some(5));
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(
            loaded.store.bought_periods.get(&key).map(String::as_str),
            Some("m2027-01")
        );
    }

    #[test]
    fn weekly_limit_resets_at_monday_0400_service_time() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        let row_id = 90_110;
        let rows = synthetic_row(3, 11003, row_id, |r| {
            r.insert("Limit_Type".to_string(), serde_json::json!(3));
            r.insert("Limit_Count".to_string(), serde_json::json!(2));
            r.insert("max_count_once".to_string(), serde_json::json!(1));
            r.remove("Requirement_Type");
            r.remove("Requirement_Param");
        });
        let _rows = use_store_rows(rows);
        let mut env =
            StoreEnv::new("weekly_rollover", State::default(), vec![(770001, 1000)], Vec::new());
        let key = row_id.to_string();
        {
            let _now = use_now(1_798_401_599); // Monday 03:59:59 UTC+8
            let (_, resp) = env.send(24053, &buy_body(3, row_id, 1));
            assert_eq!(reply_code(&resp), 0);
            let (_, resp) = env.send(24053, &buy_body(3, row_id, 1));
            assert_eq!(reply_code(&resp), 0);
            let (_, resp) = env.send(24053, &buy_body(3, row_id, 1));
            assert_eq!(reply_code(&resp), 3, "weekly cap enforced before boundary");
        }
        let _now = use_now(1_798_401_600); // Monday 04:00:00 UTC+8
        let entries = goods_list_entries(&mut env, 3);
        assert_eq!(entry_varint(&goods_entry(&entries, row_id), 19), Some(2));
        let (_, resp) = env.send(24053, &buy_body(3, row_id, 1));
        assert_eq!(reply_code(&resp), 0, "new week restores quota");
        assert_eq!(env.state.store.bought_counts.get(&key).copied(), Some(1));
    }

    #[test]
    fn legacy_and_lifetime_store_rows_never_grant_a_fresh_period_quota() {
        if !ensure_tables() {
            eprintln!("skip: data tables missing");
            return;
        }
        // Legacy save: count recorded before per-id period tracking, on the
        // authored monthly row 30033 (Limit_Type 4, Limit_Count 1).
        let mut legacy_state = State::default();
        legacy_state
            .store
            .bought_counts
            .insert("30033".to_string(), 1);
        let mut json = serde_json::to_value(&legacy_state).unwrap();
        json["store"]
            .as_object_mut()
            .unwrap()
            .remove("bought_periods");
        let legacy: State = serde_json::from_value(json).expect("legacy save deserializes");
        assert!(legacy.store.bought_periods.is_empty());
        let _now = use_now(1_798_747_200); // 2027-01-01 04:00 UTC+8, new month
        let mut env = StoreEnv::new("legacy_exhausted", legacy, vec![(21100003, 1000)], Vec::new());
        let entries = goods_list_entries(&mut env, 4);
        assert_eq!(
            entry_varint(&goods_entry(&entries, 30033), 19),
            None,
            "legacy exhausted count is not reset on load"
        );
        let (_, resp) = env.send(24053, &buy_body(4, 30033, 1));
        assert_eq!(reply_code(&resp), 3, "legacy exhausted monthly row stays capped");
        assert!(!env.state.store.bought_periods.contains_key("30033"));

        // Legacy partial count keeps counting against the current period until
        // the next purchase stamps the period label.
        let row_id = 90_120;
        let _rows = use_store_rows(monthly_row(row_id, 5));
        let mut partial = State::default();
        partial
            .store
            .bought_counts
            .insert(row_id.to_string(), 3);
        let mut env = StoreEnv::new(
            "legacy_partial",
            partial,
            vec![(21100003, 100_000)],
            Vec::new(),
        );
        let entries = goods_list_entries(&mut env, 4);
        assert_eq!(
            entry_varint(&goods_entry(&entries, row_id), 19),
            Some(2),
            "legacy count still consumes quota"
        );
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 3));
        assert_eq!(reply_code(&resp), 3, "legacy partial over-limit rejected");
        let (_, resp) = env.send(24053, &buy_body(4, row_id, 2));
        assert_eq!(reply_code(&resp), 0);
        assert_eq!(
            env.state.store.bought_counts.get(&row_id.to_string()).copied(),
            Some(5)
        );
        assert_eq!(
            env.state
                .store
                .bought_periods
                .get(&row_id.to_string())
                .map(String::as_str),
            Some("m2027-01")
        );
        drop(_rows);

        // Forever (5) and absent Limit_Type stay lifetime-capped across periods.
        for (idx, forever) in [false, true].into_iter().enumerate() {
            let row_id = 90_130 + idx as u32;
            let rows = synthetic_row(4, 30033, row_id, |r| {
                if forever {
                    r.insert("Limit_Type".to_string(), serde_json::json!(5));
                } else {
                    r.remove("Limit_Type");
                }
                r.insert("Limit_Count".to_string(), serde_json::json!(5));
                r.remove("max_count_once");
                r.remove("Requirement_Type");
                r.remove("Requirement_Param");
            });
            let rows_guard = use_store_rows(rows);
            let mut env = StoreEnv::new(
                if forever { "forever_cap" } else { "absent_type_cap" },
                State::default(),
                vec![(21100003, 100_000)],
                Vec::new(),
            );
            let now_guard = use_now(1_798_747_199);
            let (_, resp) = env.send(24053, &buy_body(4, row_id, 5));
            assert_eq!(reply_code(&resp), 0);
            drop(now_guard);
            let _later = use_now(1_798_747_200);
            let entries = goods_list_entries(&mut env, 4);
            assert_eq!(
                entry_varint(&goods_entry(&entries, row_id), 19),
                None,
                "lifetime cap unchanged across period boundary"
            );
            let (_, resp) = env.send(24053, &buy_body(4, row_id, 1));
            assert_eq!(reply_code(&resp), 3, "lifetime cap still enforced");
            assert!(env.state.store.bought_periods.is_empty());
            drop(rows_guard);
        }
    }
}
