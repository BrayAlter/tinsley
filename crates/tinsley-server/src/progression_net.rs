//! Command handlers for the Progression and Economy slice.
//!
//! Parsing and proto encoding live here; state, tables, rewards and attribute
//! math live in `progression.rs`. Every mutating handler works on a cloned
//! account state, validates and applies the whole transaction, saves the new
//! state atomically, and only then commits it and emits notifications.

use std::collections::BTreeMap;

use crate::progression::{self as pg, json_list, json_str, json_u32, json_u64, json_i64, Equip, Motive, State};
use crate::proto::{self, field_bytes, field_varint, parse_fields, put_bytes_field, put_bytes_field_always, put_varint, put_varint_field, Field};
use crate::tasks::TaskState;

pub const CMD_REQ_GM: u32 = 104;
pub const CMD_NTF_GM_TEXT: u32 = 105;
pub const CMD_CS_CHARACTER_LEVEL_BREAK: u32 = 10105;
pub const CMD_SC_CHARACTER_LEVEL_BREAK: u32 = 10106;
pub const CMD_CS_CHARACTER_BREAK_REWARD: u32 = 10143;
pub const CMD_SC_CHARACTER_BREAK_REWARD: u32 = 10144;
pub const CMD_CS_ITEM_USE_COUNT: u32 = 10213;
pub const CMD_SC_ITEM_USE_COUNT: u32 = 10214;
pub const CMD_CS_SHOP_BUY: u32 = 10402;
pub const CMD_SC_SHOP_BUY: u32 = 10403;
pub const CMD_CS_MULTI_SHOP_GOODS: u32 = 10405;
pub const CMD_SC_MULTI_SHOP_GOODS: u32 = 10406;
pub const CMD_CS_BUFF_SYNC: u32 = 10600;
pub const CMD_SC_BUFF_SYNC: u32 = 10601;
pub const CMD_SC_BUFF_ADD: u32 = 10602;
pub const CMD_SC_BUFF_DEL: u32 = 10603;
pub const CMD_CS_MOTIVE_EQUIP: u32 = 20150;
pub const CMD_SC_MOTIVE_EQUIP: u32 = 20151;
pub const CMD_CS_MOTIVE_LEVELUP: u32 = 20152;
pub const CMD_SC_MOTIVE_LEVELUP: u32 = 20153;
pub const CMD_CS_MOTIVE_REFINE: u32 = 20154;
pub const CMD_SC_MOTIVE_REFINE: u32 = 20155;
pub const CMD_CS_MOTIVE_DECOMPOSE: u32 = 20156;
pub const CMD_SC_MOTIVE_DECOMPOSE: u32 = 20157;
pub const CMD_CS_MOTIVE_LOCK: u32 = 20158;
pub const CMD_SC_MOTIVE_LOCK: u32 = 20159;
pub const CMD_CS_MOTIVE_UNEQUIP: u32 = 20160;
pub const CMD_SC_MOTIVE_UNEQUIP: u32 = 20161;
pub const CMD_CS_MOTIVE_QUERY: u32 = 20162;
pub const CMD_SC_MOTIVE_QUERY: u32 = 20163;
pub const CMD_CS_MOTIVE_BREAK: u32 = 20164;
pub const CMD_SC_MOTIVE_BREAK: u32 = 20165;
pub const CMD_SC_MOTIVE_REMOVE_NTF: u32 = 20167;
pub const CMD_CS_EQUIPMENT_DATA: u32 = 22000;
pub const CMD_SC_EQUIPMENT_DATA: u32 = 22001;
pub const CMD_CS_EQUIPMENT_WEAR: u32 = 22002;
pub const CMD_SC_EQUIPMENT_WEAR: u32 = 22003;
pub const CMD_CS_EQUIPMENT_UNWEAR: u32 = 22004;
pub const CMD_SC_EQUIPMENT_UNWEAR: u32 = 22005;
pub const CMD_CS_EQUIPMENT_LOCK: u32 = 22006;
pub const CMD_SC_EQUIPMENT_LOCK: u32 = 22007;
pub const CMD_SC_EQUIPMENT_ADD_NTF: u32 = 22008;
pub const CMD_SC_EQUIPMENT_REMOVE_NTF: u32 = 22009;
pub const CMD_CS_EQUIPMENT_REFINE: u32 = 22012;
pub const CMD_SC_EQUIPMENT_REFINE: u32 = 22013;

pub struct Ctx<'a> {
    pub data_dir: &'a std::path::Path,
    pub account: &'a str,
    pub state: &'a mut State,
    pub items: &'a mut Vec<(u32, u32)>,
    pub roster: &'a mut Vec<u32>,
    pub role_gender: u64,
    pub role_id: u64,
    pub role_name: Vec<u8>,
    pub role_named: bool,
    pub task_state: &'a Option<crate::tasks::TaskState>,
    pub engine: Option<&'a crate::tasks::TaskEngine>,
    pub extra: &'a mut Vec<(u32, Vec<u8>)>,
}

pub fn handle(cmd: u32, body: &[u8], ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    if let Some(r) = crate::systems_net::handle(cmd, body, ctx) {
        return Some(r);
    }
    match cmd {
        10101 => Some((10102, sc_character_list(ctx))),
        10103 => Some((proto::CMD_SC_CHARACTER_LEVEL_UP, character_level_up(body, ctx))),
        10105 => Some((CMD_SC_CHARACTER_LEVEL_BREAK, character_break(body, ctx))),
        10143 => Some((CMD_SC_CHARACTER_BREAK_REWARD, character_break_reward(body, ctx))),
        10210 => Some((proto::CMD_SC_ITEM_BAG_GET_LIST, proto::sc_item_bag_get_list(ctx.items))),
        10213 => Some((CMD_SC_ITEM_USE_COUNT, item_use(body, ctx))),
        10400 => Some((proto::CMD_SC_10401, shop_goods_single(body, ctx))),
        10402 => Some((CMD_SC_SHOP_BUY, shop_buy(body, ctx))),
        10405 => Some((CMD_SC_MULTI_SHOP_GOODS, shop_goods_multi(body, ctx))),
        10118 => Some((10119, change_world_level(body, ctx))),
        10311 => Some((10312, task_accept_req(body, ctx))),
        10313 => Some((10314, task_accept_info(ctx))),
        10316 => Some((10317, task_accept_cond_update(body, ctx))),
        20202 => Some((20203, dungeon_enter(body, ctx))),
        20204 => Some((20205, dungeon_finish(body, ctx))),
        20207 => Some((20210, dungeon_enter_already(ctx))),
        20208 => Some((20209, dungeon_current_data(body, ctx))),
        20212 => Some((20213, dungeon_group_unlock(body, ctx))),
        22600 => Some((22601, business_reward(body, ctx))),
        20703 => Some((20704, dungeon_full_data(ctx))),
        10600 => Some((CMD_SC_BUFF_SYNC, buff_sync(ctx))),
        104 => Some((CMD_NTF_GM_TEXT, gm_command(body, ctx))),
        20150 => Some((CMD_SC_MOTIVE_EQUIP, motive_equip(body, ctx))),
        20152 => Some((CMD_SC_MOTIVE_LEVELUP, motive_level_up(body, ctx))),
        20154 => Some((CMD_SC_MOTIVE_REFINE, motive_refine(body, ctx))),
        20156 => Some((CMD_SC_MOTIVE_DECOMPOSE, motive_decompose(body, ctx))),
        20158 => Some((CMD_SC_MOTIVE_LOCK, motive_lock(body, ctx))),
        20160 => Some((CMD_SC_MOTIVE_UNEQUIP, motive_unequip(body, ctx))),
        20162 => Some((CMD_SC_MOTIVE_QUERY, motive_query(body, ctx))),
        20164 => Some((CMD_SC_MOTIVE_BREAK, motive_break(body, ctx))),
        20801 => Some((proto::CMD_SC_OUTSIDE_ATTRIB_QUERY, attrib_query(body, ctx))),
        22000 => Some((CMD_SC_EQUIPMENT_DATA, equipment_data(body, ctx))),
        22002 => Some((CMD_SC_EQUIPMENT_WEAR, equipment_wear(body, ctx))),
        22004 => Some((CMD_SC_EQUIPMENT_UNWEAR, equipment_unwear(body, ctx))),
        22006 => Some((CMD_SC_EQUIPMENT_LOCK, equipment_lock(body, ctx))),
        22012 => Some((CMD_SC_EQUIPMENT_REFINE, equipment_refine(body, ctx))),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Parsing / encoding helpers
// ---------------------------------------------------------------------------

fn parse_item_list(f: &[Field], num: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for fl in f {
        if let Field::Bytes(n, b) = fl {
            if *n == num {
                let e = parse_fields(b);
                let id = field_varint(&e, 1).unwrap_or(0) as u32;
                let cnt = field_varint(&e, 2).unwrap_or(0) as u32;
                if id != 0 && cnt != 0 {
                    out.push((id, cnt));
                }
            }
        }
    }
    out
}

fn parse_repeated_u64(f: &[Field], num: u32) -> Vec<u64> {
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

fn parse_repeated_i32(f: &[Field], num: u32) -> Vec<i32> {
    parse_repeated_u64(f, num).into_iter().map(|v| v as i32).collect()
}

fn put_item_id_count(out: &mut Vec<u8>, field: u32, list: &[(u32, u32)]) {
    for &(id, cnt) in list {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, id as u64);
        put_varint_field(&mut e, 2, cnt as u64);
        put_bytes_field_always(out, field, &e);
    }
}

fn encode_i32(v: i32) -> u64 {
    v as i64 as u64
}

fn pb_buff(b: &pg::Buff) -> Vec<u8> {
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, b.id as u64);
    if b.attach_time != 0 {
        put_varint_field(&mut e, 2, encode_i32(b.attach_time));
    }
    if b.left_time != 0 {
        put_varint_field(&mut e, 3, encode_i32(b.left_time));
    }
    if b.left_battle != 0 {
        put_varint_field(&mut e, 4, encode_i32(b.left_battle));
    }
    e
}

fn char_data(inst: u64, cid: u32, cs: &pg::CharState) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, inst);
    put_varint_field(&mut b, 2, cid as u64);
    put_varint_field(&mut b, 3, cs.level.max(1) as u64);
    put_varint_field(&mut b, 4, cs.exp as u64);
    if cs.break_level != 0 {
        put_varint_field(&mut b, 5, cs.break_level as u64);
    }
    if cs.motive_uniq_id != 0 {
        put_varint_field(&mut b, 6, cs.motive_uniq_id);
    }
    for &lv in &cs.claimed_break_lvs {
        put_varint_field(&mut b, 7, lv as u64);
    }
    if cs.skin_id != 0 {
        put_varint_field(&mut b, 8, cs.skin_id as u64);
    }
    b
}

fn current_char_data(ctx: &Ctx, inst: u64, cid: u32) -> Vec<u8> {
    let cs = ctx.state.char_get(inst).cloned().unwrap_or_default();
    char_data(inst, cid, &cs)
}

fn sc_character_level_up_reply(result: i32, data: &[u8], recycle: &[(u32, u32)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, result.max(0) as u64);
    if !data.is_empty() {
        put_bytes_field_always(&mut b, 2, data);
    }
    put_item_id_count(&mut b, 3, recycle);
    b
}

fn sc_character_list(ctx: &Ctx) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for &cid in ctx.roster.iter() {
        let inst = proto::owned_inst_id(cid);
        let mut cs = ctx.state.char_get(inst).cloned().unwrap_or_default();
        if cs.level == 0 {
            cs.level = 1;
        }
        put_bytes_field_always(&mut b, 2, &char_data(inst, cid, &cs));
    }
    b
}

fn attrib_rows_bytes(rows: &[(u32, u64, u64, u64)]) -> Vec<u8> {
    let mut d = Vec::new();
    for &(ty, base, multi, add) in rows {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, ty as u64);
        if base != 0 {
            put_varint_field(&mut e, 2, base);
        }
        if multi != 0 {
            put_varint_field(&mut e, 3, multi);
        }
        if add != 0 {
            put_varint_field(&mut e, 4, add);
        }
        put_bytes_field_always(&mut d, 2, &e);
    }
    d
}

fn attrib_query(body: &[u8], ctx: &Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut ids: Vec<u64> = Vec::new();
    for fl in &f {
        match fl {
            Field::Bytes(1, bytes) => {
                let mut i = 0;
                while let Some(v) = proto::get_varint(bytes, &mut i) {
                    ids.push(v);
                }
            }
            Field::Varint(1, v) => ids.push(*v),
            _ => {}
        }
    }
    if ids.is_empty() {
        let cid = proto::main_character_id(ctx.role_gender);
        ids.push(proto::owned_inst_id(cid));
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    if let Some(tb) = pg::tables() {
        for id in ids {
            let rows = pg::attrs_for_inst(tb, ctx.state, id);
            let mut d = Vec::new();
            put_varint_field(&mut d, 1, id);
            let inner = attrib_rows_bytes(&rows);
            // append inner field 2 entries inside d
            for fl in parse_fields(&inner) {
                if let Field::Bytes(2, bytes) = fl {
                    put_bytes_field_always(&mut d, 2, bytes);
                }
            }
            put_bytes_field_always(&mut b, 2, &d);
        }
    } else {
        for id in ids {
            let mut d = Vec::new();
            put_varint_field(&mut d, 1, id);
            for &(ty, base) in proto::base_attribute_rows().iter().map(|_| (0u32, 0u64)).collect::<Vec<_>>().iter().take(0) {
                let _ = (ty, base);
            }
            put_bytes_field_always(&mut b, 2, &d);
        }
    }
    b
}

pub fn attrib_ntf_for_state(st: &State, insts: &[u64]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if let Some(tb) = pg::tables() {
        for &inst in insts {
            let mut d = Vec::new();
            put_varint_field(&mut d, 1, inst);
            for &(ty, base, multi, add) in pg::attrs_for_inst(tb, st, inst).iter() {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, ty as u64);
                if base != 0 { put_varint_field(&mut e, 2, base); }
                if multi != 0 { put_varint_field(&mut e, 3, multi); }
                if add != 0 { put_varint_field(&mut e, 4, add); }
                put_bytes_field_always(&mut d, 2, &e);
            }
            let mut b = Vec::new();
            put_bytes_field_always(&mut b, 1, &d);
            out.push((proto::CMD_SC_OUTSIDE_ATTRIB_NTF, b));
        }
    }
    out
}

pub fn attrib_ntf_for(ctx: &Ctx, insts: &[u64]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if let Some(tb) = pg::tables() {
        for &inst in insts {
            let mut d = Vec::new();
            put_varint_field(&mut d, 1, inst);
            for &(ty, base, multi, add) in pg::attrs_for_inst(tb, ctx.state, inst).iter() {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, ty as u64);
                if base != 0 {
                    put_varint_field(&mut e, 2, base);
                }
                if multi != 0 {
                    put_varint_field(&mut e, 3, multi);
                }
                if add != 0 {
                    put_varint_field(&mut e, 4, add);
                }
                put_bytes_field_always(&mut d, 2, &e);
            }
            let mut b = Vec::new();
            put_bytes_field_always(&mut b, 1, &d);
            out.push((proto::CMD_SC_OUTSIDE_ATTRIB_NTF, b));
        }
    }
    out
}

fn push_char_update(ctx: &mut Vec<(u32, Vec<u8>)>, inst: u64, cid: u32, cs: &pg::CharState) {
    ctx.push((proto::CMD_SC_CHARACTER_UPDATE_NTF, proto::sc_character_update_ntf(cid, inst, cs.level, cs.exp, cs.motive_uniq_id)));
}

fn push_money(frames: &mut Vec<(u32, Vec<u8>)>, st: &State, mt: u32) {
    frames.push((proto::CMD_SC_MONEY_UPDATE, proto::sc_money_update(st.wallet(mt), mt)));
}

pub(crate) fn bag_change_frame(reason: u32, changes: &[(u32, u32)]) -> (u32, Vec<u8>) {
    (proto::CMD_SC_ITEM_BAG_CHANGE_NTF, proto::sc_item_bag_change_ntf(reason, changes))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Owner of the three-file transaction. On an ordinary I/O error this rolls
/// back only files whose own atomic save succeeded earlier in this call and
/// whose bytes are still exactly what this commit wrote. `write_atomic` returns
/// `Err` only from temp-file creation/write/sync or a failed rename, i.e. before
/// replacing the target, so a failed save's path is never rewritten here. This
/// narrows ordinary-error collateral damage only; it is not cross-file
/// atomicity, crash consistency, or an overlapping-session fix.
pub(crate) fn commit(
    ctx: &mut Ctx,
    new_state: State,
    new_items: Vec<(u32, u32)>,
    new_roster: Vec<u32>,
    mut frames: Vec<(u32, Vec<u8>)>,
    bag_changed: bool,
) -> bool {
    if crate::g3::db_mode_active() {
        // Database mode: no account save files are read, written or rolled
        // back here. The command-boundary G3 commit transaction is the atomic
        // persistence boundary; helper saves only update the task-local cache.
        if bag_changed && pg::save_bag(ctx.data_dir, ctx.account, &new_items).is_err() {
            tracing::warn!("bag save failed in database mode");
            return false;
        }
        if pg::save_roster_file(ctx.data_dir, ctx.account, &new_roster).is_err() {
            tracing::warn!("roster save failed in database mode");
            return false;
        }
        if new_state.save(ctx.data_dir, ctx.account).is_err() {
            tracing::warn!("progression save failed in database mode");
            return false;
        }
        *ctx.state = new_state;
        *ctx.items = new_items;
        *ctx.roster = new_roster;
        ctx.extra.append(&mut frames);
        return true;
    }
    let progress_path = ctx
        .data_dir
        .join(crate::progress::Progress::file_for(ctx.account));
    let roster_path = pg::roster_file(ctx.data_dir, ctx.account);
    let snapshot = |p: &std::path::Path| -> (bool, Option<Vec<u8>>) {
        (p.exists(), std::fs::read(p).ok())
    };
    // Undo `path` only if this commit successfully wrote `written` bytes there
    // and the file still contains exactly them. Anything else (failed save,
    // foreign write, unreadable file) is left alone and logged.
    let restore_if_unchanged = |path: &std::path::Path,
                                written: Option<&[u8]>,
                                existed: bool,
                                old: &Option<Vec<u8>>| {
        let Some(written) = written else {
            return;
        };
        let current = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::warn!(
                    "rollback skipped for {}: current bytes unavailable: {e}",
                    path.display()
                );
                return;
            }
        };
        if current != written {
            tracing::warn!(
                "rollback skipped for {}: file changed since this commit",
                path.display()
            );
            return;
        }
        match old {
            Some(bytes) => {
                if let Err(e) = pg::write_atomic(path, bytes) {
                    tracing::warn!("rollback write failed for {}: {e}", path.display());
                }
            }
            None if !existed => {
                if let Err(e) = std::fs::remove_file(path) {
                    tracing::warn!("rollback remove failed for {}: {e}", path.display());
                }
            }
            _ => {}
        }
    };
    let (progress_existed, old_progress) = snapshot(&progress_path);
    let (roster_existed, old_roster) = snapshot(&roster_path);
    // Write bag/roster first and account state last: state carries the claim
    // ledger (rewards_claimed/stamina), so it is the commit record. If bag or
    // roster fails, restore only earlier writes that succeeded and are still
    // byte-identical to this commit's output; leave the failed save's path and
    // any foreign bytes untouched.
    let mut bag_written: Option<Vec<u8>> = None;
    if bag_changed {
        // Match `save_bag`'s serialization (it reloads non-items progress
        // fields, then pretty-prints) so rollback can prove the path still
        // holds this commit's bytes.
        let expected_bag = {
            let mut p = crate::progress::Progress::load_for(ctx.data_dir, ctx.account)
                .unwrap_or_default();
            p.items = new_items.clone();
            serde_json::to_vec_pretty(&p).ok()
        };
        #[cfg(test)]
        let forced_bag_fail = commit_test_point("save_bag");
        #[cfg(not(test))]
        let forced_bag_fail = false;
        if forced_bag_fail {
            tracing::warn!("bag save failed: test failpoint");
            return false;
        }
        if let Err(e) = pg::save_bag(ctx.data_dir, ctx.account, &new_items) {
            tracing::warn!("bag save failed: {e}");
            // The failed atomic save did not replace progress_path, and no
            // earlier write succeeded, so there is nothing safe to undo.
            return false;
        }
        bag_written = expected_bag;
        #[cfg(test)]
        {
            let _ = commit_test_point("after_bag");
        }
    }
    let expected_roster = serde_json::to_vec(&new_roster).ok();
    #[cfg(test)]
    let forced_roster_fail = commit_test_point("save_roster");
    #[cfg(not(test))]
    let forced_roster_fail = false;
    if forced_roster_fail {
        tracing::warn!("roster save failed: test failpoint");
        if bag_changed {
            restore_if_unchanged(
                &progress_path,
                bag_written.as_deref(),
                progress_existed,
                &old_progress,
            );
        }
        return false;
    }
    if let Err(e) = pg::save_roster_file(ctx.data_dir, ctx.account, &new_roster) {
        tracing::warn!("roster save failed: {e}");
        if bag_changed {
            restore_if_unchanged(
                &progress_path,
                bag_written.as_deref(),
                progress_existed,
                &old_progress,
            );
        }
        // The failed roster save did not replace roster_path; do not rewrite it.
        return false;
    }
    let roster_written = expected_roster;
    #[cfg(test)]
    {
        let _ = commit_test_point("after_roster");
    }
    #[cfg(test)]
    let forced_state_fail = commit_test_point("save_state");
    #[cfg(not(test))]
    let forced_state_fail = false;
    if forced_state_fail {
        tracing::warn!("progression save failed: test failpoint");
        if bag_changed {
            restore_if_unchanged(
                &progress_path,
                bag_written.as_deref(),
                progress_existed,
                &old_progress,
            );
        }
        restore_if_unchanged(
            &roster_path,
            roster_written.as_deref(),
            roster_existed,
            &old_roster,
        );
        // The failed state save did not replace state_path; do not rewrite it.
        return false;
    }
    if let Err(e) = new_state.save(ctx.data_dir, ctx.account) {
        tracing::warn!("progression save failed: {e}");
        if bag_changed {
            restore_if_unchanged(
                &progress_path,
                bag_written.as_deref(),
                progress_existed,
                &old_progress,
            );
        }
        restore_if_unchanged(
            &roster_path,
            roster_written.as_deref(),
            roster_existed,
            &old_roster,
        );
        // State is written last; a failed state save leaves state_path at its
        // prior bytes, and rollback must not rewrite a path this commit's
        // failed save never replaced.
        return false;
    }
    *ctx.state = new_state;
    *ctx.items = new_items;
    *ctx.roster = new_roster;
    ctx.extra.append(&mut frames);
    true
}

#[cfg(test)]
thread_local! {
    static COMMIT_TEST_HOOK: std::cell::RefCell<Option<Box<dyn FnMut(&str) -> bool>>> =
        const { std::cell::RefCell::new(None) };
}

/// Thread-local test hook used only inside `commit`. Returning `true` at a
/// `save_*` point simulates a failure before that atomic save replaces its
/// target; `after_bag`/`after_roster` let tests inject a foreign write between
/// transaction steps. Production builds compile this out.
#[cfg(test)]
fn commit_test_point(point: &str) -> bool {
    COMMIT_TEST_HOOK.with(|cell| match cell.borrow_mut().as_mut() {
        Some(hook) => hook(point),
        None => false,
    })
}

fn parse_inst_cid(inst: u64, ctx: &Ctx) -> Option<u32> {
    let cid = proto::owned_character_id(inst)?;
    if ctx.roster.contains(&cid) {
        Some(cid)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Character progression
// ---------------------------------------------------------------------------

fn character_level_up(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(tb) = pg::tables() else {
        return sc_character_level_up_reply(1, &[], &[]);
    };
    let f = parse_fields(body);
    let inst = field_varint(&f, 1).unwrap_or(0);
    let spend = parse_item_list(&f, 2);
    let Some(cid) = parse_inst_cid(inst, ctx) else {
        return sc_character_level_up_reply(1, &[], &[]);
    };
    if spend.is_empty() {
        return sc_character_level_up_reply(1, &[], &[]);
    }
    let allowed: Vec<u32> = (1..=4)
        .filter_map(|i| tb.config_str("character_const", &format!("LevelUpItemID{i}")).parse::<u32>().ok())
        .collect();
    let mut gained: u64 = 0;
    for &(iid, cnt) in &spend {
        if !allowed.contains(&iid) || pg::bag_count(ctx.items, iid) < cnt {
            return sc_character_level_up_reply(1, &[], &[]);
        }
        let per = tb.item_param(iid).first().copied().unwrap_or(0) as u64;
        gained += per * u64::from(cnt);
    }
    let cfg = tb.character(cid).unwrap();
    let rare = json_u64(cfg.get("rare_type"), 4) as i32;
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let old = st.char_get(inst).cloned().unwrap_or_default();
    let old_level = old.level.max(1);
    let mut level = old_level;
    let mut exp = old.exp.saturating_add(gained.min(u64::from(u32::MAX)) as u32);
    let br = old.break_level;
    let max_level = tb
        .get("level_template", br)
        .and_then(|m| m.as_object())
        .and_then(|o| o.keys().filter_map(|k| k.parse::<u32>().ok()).max())
        .unwrap_or(80);
    let mut gold_cost: u64 = 0;
    let mut passed_levels: Vec<(u32, u64)> = Vec::new();
    loop {
        if level >= max_level {
            break;
        }
        let Some(cost) = tb.level_cost(rare, level) else { break };
        let need = json_u64(cost.get("max_exp"), 0);
        if need == 0 || u64::from(exp) < need {
            break;
        }
        let money = json_u64(cost.get("money"), 0);
        gold_cost += money;
        exp -= need as u32;
        passed_levels.push((level, money));
        level += 1;
    }
    if passed_levels.is_empty() && level < old_level {
        return sc_character_level_up_reply(1, &[], &[]);
    }
    // If nothing changed, still return success with current data (matches the
    // live server echo shape when books are below the next threshold).
    let currency_id = tb.config_str("character_const", "CurrencyID").parse::<u32>().unwrap_or(1);
    if gold_cost > 0 && st.wallet(currency_id) < gold_cost {
        return sc_character_level_up_reply(1, &[], &[]);
    }
    if gold_cost > 0 {
        st.spend_money(currency_id, gold_cost);
    }
    let mut changes: Vec<(u32, u32)> = Vec::new();
    for &(iid, cnt) in &spend {
        let before = pg::bag_count(&items, iid);
        if before < cnt {
            return sc_character_level_up_reply(1, &[], &[]);
        }
        let left = before - cnt;
        pg::bag_set_count(&mut items, iid, left);
        changes.push((iid, left));
    }
    // Overflow exp at the break-level cap is converted back into exp books
    // with a greedy reverse conversion when possible.
    let mut recycle: Vec<(u32, u32)> = Vec::new();
    if level >= max_level {
        let mut over = u64::from(exp);
        let mut sorted = allowed.clone();
        sorted.sort_by_key(|id| std::cmp::Reverse(tb.item_param(*id).first().copied().unwrap_or(0)));
        for id in sorted {
            let per = tb.item_param(id).first().copied().unwrap_or(0) as u64;
            if per == 0 {
                continue;
            }
            let n = (over / per).min(u64::from(u32::MAX)) as u32;
            if n > 0 {
                over -= u64::from(n) * per;
                recycle.push((id, n));
            }
        }
        exp = 0;
    }
    {
        let cs = st.char_mut(inst);
        cs.level = level;
        cs.exp = exp;
    }
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if gold_cost > 0 {
        push_money(&mut frames, &st, currency_id);
    }
    if !changes.is_empty() {
        frames.push(bag_change_frame(4, &changes));
    }
    if !recycle.is_empty() {
        pg::grant_items(tb, &mut st, &mut items, ctx.roster, &recycle, 4, 2, &mut frames);
    }
    let data = char_data(inst, cid, st.char_get(inst).unwrap());
    frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[inst]));
    if !commit(ctx, st, items, ctx.roster.clone(), frames, true) {
        return sc_character_level_up_reply(1, &[], &[]);
    }
    sc_character_level_up_reply(0, &data, &recycle)
}

fn attrib_ntf_for_ctx_state(ctx: &Ctx, st: &State, insts: &[u64]) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if let Some(tb) = pg::tables() {
        for &inst in insts {
            let mut d = Vec::new();
            put_varint_field(&mut d, 1, inst);
            for &(ty, base, multi, add) in pg::attrs_for_inst(tb, st, inst).iter() {
                let mut e = Vec::new();
                put_varint_field(&mut e, 1, ty as u64);
                if base != 0 {
                    put_varint_field(&mut e, 2, base);
                }
                if multi != 0 {
                    put_varint_field(&mut e, 3, multi);
                }
                if add != 0 {
                    put_varint_field(&mut e, 4, add);
                }
                put_bytes_field_always(&mut d, 2, &e);
            }
            let mut b = Vec::new();
            put_bytes_field_always(&mut b, 1, &d);
            out.push((proto::CMD_SC_OUTSIDE_ATTRIB_NTF, b));
        }
    }
    out
}

fn character_break(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(tb) = pg::tables() else { return sc_break_reply(1, &[]) };
    let f = parse_fields(body);
    let inst = field_varint(&f, 1).unwrap_or(0);
    let Some(cid) = parse_inst_cid(inst, ctx) else { return sc_break_reply(1, &[]) };
    let cfg = tb.character(cid).unwrap();
    let tmpl = json_u32(cfg.get("break_template"), 0);
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let cs = st.char_get(inst).cloned().unwrap_or_default();
    let cur_break = cs.break_level;
    if cur_break >= tb.max_break_level() {
        return sc_break_reply(1, &[]);
    }
    let max_level = tb
        .get("level_template", cur_break)
        .and_then(|m| m.as_object())
        .and_then(|o| o.keys().filter_map(|k| k.parse::<u32>().ok()).max())
        .unwrap_or(80);
    if cs.level < max_level {
        return sc_break_reply(1, &[]);
    }
    let target_break = cur_break + 1;
    // P_BreakLimitTable rows are BreakLevel -> NeedWorldLevel for leaving that
    // break level (row 0 -> world 1, row 1 -> world 2, ...), so the gate is
    // the current break level's row, not the target's.
    let need_world = tb.break_limit(cur_break);
    if st.world_level_max < need_world {
        return sc_break_reply(1, &[]);
    }
    let Some(row) = tb.break_template(tmpl, cur_break) else { return sc_break_reply(1, &[]) };
    let currency_id = tb.config_str("character_const", "CurrencyID").parse::<u32>().unwrap_or(1);
    let gold = json_u64(row.get("cost_currency"), 0);
    if st.wallet(currency_id) < gold {
        return sc_break_reply(1, &[]);
    }
    let mut cost_items: Vec<(u32, u32)> = Vec::new();
    if let Some(arr) = row.get("cost_items").and_then(|x| x.as_array()) {
        for pair in arr {
            let id = json_u32(pair.get(0), 0);
            let cnt = json_u32(pair.get(1), 0);
            if id != 0 && cnt != 0 {
                if pg::bag_count(&items, id) < cnt {
                    return sc_break_reply(1, &[]);
                }
                cost_items.push((id, cnt));
            }
        }
    }
    if gold > 0 {
        st.spend_money(currency_id, gold);
    }
    let mut changes = Vec::new();
    for &(id, cnt) in &cost_items {
        let have = pg::bag_count(&items, id);
        if have < cnt {
            return sc_break_reply(1, &[]);
        }
        let left = have - cnt;
        pg::bag_set_count(&mut items, id, left);
        changes.push((id, left));
    }
    st.char_mut(inst).break_level = target_break;
    let mut frames = Vec::new();
    if gold > 0 { push_money(&mut frames, &st, currency_id); }
    if !changes.is_empty() { frames.push(bag_change_frame(37, &changes)); }
    frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[inst]));
    let data = char_data(inst, cid, st.char_get(inst).unwrap());
    if !commit(ctx, st, items, ctx.roster.clone(), frames, true) {
        return sc_break_reply(1, &[]);
    }
    sc_break_reply(0, &data)
}

fn sc_break_reply(result: i32, data: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, result.max(0) as u64);
    if !data.is_empty() {
        put_bytes_field_always(&mut b, 2, data);
    }
    b
}

fn character_break_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(tb) = pg::tables() else { return sc_break_reply(1, &[]) };
    let f = parse_fields(body);
    let inst = field_varint(&f, 1).unwrap_or(0);
    let break_lv = field_varint(&f, 2).unwrap_or(999) as u32;
    let Some(cid) = parse_inst_cid(inst, ctx) else { return sc_break_reply(1, &[]) };
    let cfg = tb.character(cid).unwrap();
    let tmpl = json_u32(cfg.get("break_template"), 0);
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let cs = st.char_get(inst).cloned().unwrap_or_default();
    if break_lv > cs.break_level || cs.claimed_break_lvs.contains(&break_lv) {
        return sc_break_reply(1, &[]);
    }
    let Some(row) = tb.break_template(tmpl, break_lv) else { return sc_break_reply(1, &[]) };
    let mut awards: Vec<(u32, u32)> = Vec::new();
    if let Some(arr) = row.get("award_items").and_then(|x| x.as_array()) {
        for pair in arr {
            let id = json_u32(pair.get(0), 0);
            let cnt = json_u32(pair.get(1), 0);
            if id != 0 && cnt != 0 {
                awards.push((id, cnt));
            }
        }
    }
    st.char_mut(inst).claimed_break_lvs.push(break_lv);
    let mut frames = Vec::new();
    if !awards.is_empty() {
        pg::grant_items(tb, &mut st, &mut items, &mut roster, &awards, 121, 1, &mut frames);
    }
    let data = char_data(inst, cid, st.char_get(inst).unwrap());
    if !commit(ctx, st, items, roster, frames, !awards.is_empty()) {
        return sc_break_reply(1, &[]);
    }
    sc_break_reply(0, &data)
}

// ---------------------------------------------------------------------------
// Item use / buffs
// ---------------------------------------------------------------------------

fn item_use(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let iid_raw = field_varint(&f, 1).unwrap_or(0);
    let num_raw = field_varint(&f, 2).unwrap_or(0);
    let params = parse_repeated_u64(&f, 3);
    let _expire = field_varint(&f, 4).unwrap_or(0);
    let reply_err = |iid: u32, total: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        put_varint_field(&mut b, 2, iid as u64);
        put_varint_field(&mut b, 3, 0);
        put_varint_field(&mut b, 4, total as u64);
        b
    };
    // Reject out-of-range wire values instead of truncating `as u32` (a
    // wrapped 2^32+1 would otherwise look like a valid single-item use).
    let (Ok(iid), Ok(num)) = (u32::try_from(iid_raw), u32::try_from(num_raw)) else {
        let iid_echo = u32::try_from(iid_raw).unwrap_or(0);
        let num_echo = u32::try_from(num_raw).unwrap_or(u32::MAX);
        return reply_err(iid_echo, num_echo);
    };
    let Some(tb) = pg::tables() else { return reply_err(iid, num) };
    if iid == 0 || num == 0 || pg::bag_count(ctx.items, iid) < num {
        return reply_err(iid, num);
    }
    let Some(item) = tb.item(iid) else { return reply_err(iid, num) };
    let use_type = json_i64(item.get("use_type"), 0) as i32;
    let param = json_list(item.get("param"));
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut success = 0u32;
    match use_type {
        1 => {
            // AddBuffEffect: Param[0] = P_ItemEffectTable.ID
            let effect_id = param.first().copied().unwrap_or(0);
            let Some(eff) = tb.buff_effect(effect_id) else { return reply_err(iid, num) };
            let buffs = json_list(eff.get("buff_list"));
            if buffs.is_empty() {
                return reply_err(iid, num);
            }
            let left = pg::bag_count(&items, iid) - num;
            pg::bag_set_count(&mut items, iid, left);
            frames.push(bag_change_frame(3, &[(iid, left)]));
            for _ in 0..num {
                for &bid in &buffs {
                    st.add_buff(bid);
                    if let Some(b) = st.buffs.iter().find(|b| b.id == bid) {
                        let mut bb = Vec::new();
                        put_varint_field(&mut bb, 1, 0);
                        put_bytes_field_always(&mut bb, 2, &pb_buff(b));
                        frames.push((CMD_SC_BUFF_ADD, bb));
                    }
                }
            }
            success = num;
        }
        28 => {
            // SelectAward: Param = [select_count, item_1, count_1? ...]; the
            // client sends the selected item ids in params (one per choice for
            // each used gift). Validate every requested id against the allowed
            // candidate list in Param and grant one chosen item per use.
            let select_count = param.first().copied().unwrap_or(0) as usize;
            let candidates: Vec<u32> = param.iter().skip(1).copied().collect();
            let selected: Vec<u32> = params.iter().map(|&v| v as u32).collect();
            if select_count == 0 || selected.len() != select_count || candidates.is_empty() {
                return reply_err(iid, num);
            }
            if selected.iter().any(|s| !candidates.contains(s)) {
                return reply_err(iid, num);
            }
            let left = pg::bag_count(&items, iid) - num;
            pg::bag_set_count(&mut items, iid, left);
            frames.push(bag_change_frame(3, &[(iid, left)]));
            let mut grants: Vec<(u32, u32)> = Vec::new();
            for s in &selected {
                grants.push((*s, num));
            }
            pg::grant_items(tb, &mut st, &mut items, &mut roster, &grants, 3, 2, &mut frames);
            success = num;
        }
        3 => {
            // AddStamina (UseEffectType.AddStamina = 3): manual use through
            // 10213 (client StaminaExchangeItemEntry:ExecuteExchange ->
            // UseItem -> _toUseItemReqBody sends item_num=count). Param[1] is
            // the authored Vitality per item. The client redeem UI caps a
            // single exchange at UseLimit (0 = unlimited) and at
            // current + Param[1]*count <= max_stamina; the server enforces
            // both authored constraints here (the UseLimit rejection has no
            // official capture and is authored-table validation, not claimed
            // capture conformance). Grants never auto-convert this type; only
            // this manual path consumes the bag stack and adds Vitality
            // atomically.
            if let Some(limit) = tb.item_use_limit(iid) {
                if limit > 0 && num > limit {
                    return reply_err(iid, num);
                }
            }
            let Some(total) = tb.stamina_restore_total(iid, num) else {
                return reply_err(iid, num);
            };
            let Some(cfg) = pg::stamina_config() else {
                return reply_err(iid, num);
            };
            let Some(left) = pg::bag_count(&items, iid).checked_sub(num) else {
                return reply_err(iid, num);
            };
            let Some((after, fulltime)) = st.restore_stamina(now_ms(), total, &cfg) else {
                return reply_err(iid, num);
            };
            pg::bag_set_count(&mut items, iid, left);
            frames.push(bag_change_frame(3, &[(iid, left)]));
            frames.push((
                proto::CMD_SC_PLAYER_ATTR_UPDATE_NTF,
                proto::sc_player_attr_update_ntf(&[
                    (3, u64::from(after), false),
                    (4, fulltime, true),
                ]),
            ));
            success = num;
        }
        _ => {
            return reply_err(iid, num);
        }
    }
    if success > 0 {
        // Daily Mission 9 (use consumables, subtype 26): only successful
        // consumable uses advance the mission.
        crate::systems_extras::event_add(&mut st, 26, success);
    }
    let mut reply = Vec::new();
    put_varint_field(&mut reply, 1, 0);
    put_varint_field(&mut reply, 2, iid as u64);
    put_varint_field(&mut reply, 3, success as u64);
    put_varint_field(&mut reply, 4, num as u64);
    if !commit(ctx, st, items, roster, frames, true) {
        return reply_err(iid, num);
    }
    reply
}

fn buff_sync(ctx: &mut Ctx) -> Vec<u8> {
    let mut st = ctx.state.clone();
    let removed = st.remove_expired_buffs();
    if removed {
        let _ = st.save(ctx.data_dir, ctx.account);
        *ctx.state = st.clone();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for buff in &ctx.state.buffs {
        put_bytes_field_always(&mut b, 2, &pb_buff(buff));
    }
    b
}

// ---------------------------------------------------------------------------
// World level and task accept
// ---------------------------------------------------------------------------

fn main_finished_ids(ctx: &Ctx) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    if let Some(ts) = ctx.task_state {
        for (tid, _) in &ts.finished {
            if !out.contains(tid) {
                out.push(*tid);
            }
        }
    }
    for tid in &ctx.state.completed_tasks {
        if !out.contains(tid) {
            out.push(*tid);
        }
    }
    out
}

fn change_world_level(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let wl = field_varint(&f, 1).unwrap_or(0) as u32;
    let reply = |result: u32, wl: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, wl as u64);
        b
    };
    let mut st = ctx.state.clone();
    if wl == 0 || wl > st.world_level_max.max(1) {
        return reply(1, st.world_level);
    }
    let before = (st.world_level_max, st.world_level, st.team_level, st.team_exp);
    st.world_level = wl;
    let after = (st.world_level_max, st.world_level, st.team_level, st.team_exp);
    let mut frames = Vec::new();
    if before != after {
        frames.push((proto::CMD_SC_PLAYER_LEVEL_DATA, proto::sc_player_level_data(before, after)));
    }
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
        return reply(1, ctx.state.world_level);
    }
    reply(0, wl)
}

fn accept_info_bytes(tid: u32, ttype: u32, done: &[u32]) -> Vec<u8> {
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, tid as u64);
    put_varint_field(&mut e, 2, ttype as u64);
    for c in done {
        put_varint_field(&mut e, 3, *c as u64);
    }
    e
}

fn task_accept_info_reply(infos: &[(u32, u32, Vec<u32>)]) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for (tid, ttype, done) in infos {
        put_bytes_field_always(&mut b, 2, &accept_info_bytes(*tid, *ttype, done));
    }
    b
}

/// 10315 SC_Task_Accept_Info_Ntf: msg_type 1 unlock, 2 cond update, 3 remove,
/// 4 accept success.
pub fn sc_task_accept_ntf_raw(
    msg_type: u32,
    infos: &[(u32, u32, Vec<u32>)],
    removed: &[(u32, u32)],
) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, msg_type as u64);
    for (tid, ttype, done) in infos {
        put_bytes_field_always(&mut b, 2, &accept_info_bytes(*tid, *ttype, done));
    }
    for (tid, ttype) in removed {
        let mut r = Vec::new();
        put_varint_field(&mut r, 1, *tid as u64);
        put_varint_field(&mut r, 2, *ttype as u64);
        put_bytes_field_always(&mut b, 3, &r);
    }
    b
}

pub fn task_accept_unlock_frames(ctx: &Ctx) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let Some(tb) = pg::tables() else { return out };
    let finished = main_finished_ids(ctx);
    let avail = pg::available_accept_tasks(tb, ctx.state, &finished);
    let mut fresh = Vec::new();
    for (tid, ttype, _unlock, done) in avail {
        if !ctx.state.unlock_notified.contains(&tid) {
            fresh.push((tid, ttype, done));
        }
    }
    if !fresh.is_empty() {
        out.push((10315, sc_task_accept_ntf_raw(1, &fresh, &[])));
    }
    out
}

fn task_accept_info(ctx: &mut Ctx) -> Vec<u8> {
    let Some(tb) = pg::tables() else { return Vec::new() };
    let finished = main_finished_ids(ctx);
    let avail = pg::available_accept_tasks(tb, ctx.state, &finished);
    let infos: Vec<(u32, u32, Vec<u32>)> = avail
        .into_iter()
        .map(|(tid, ttype, _u, done)| (tid, ttype, done))
        .collect();
    task_accept_info_reply(&infos)
}

fn task_accept_cond_update(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let cond_id = field_varint(&f, 1).unwrap_or(0) as u32;
    let reply = |result: u32, cid: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, cid as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, cond_id) };
    let Some(cond) = tb.accept_cond(cond_id) else { return reply(1, cond_id) };
    if !(1..=3).contains(&cond.cond_type) {
        return reply(1, cond_id);
    }
    let mut st = ctx.state.clone();
    if !st.client_accept_conds.contains(&cond_id) {
        st.client_accept_conds.push(cond_id);
    }
    // Official sequence (10316 cond 3103331): 10315 type 2 CondUpdate,
    // 10302 NEW task data, 10315 type 4 AcceptSuccess, then 10317 reply.
    // Evaluate all authored offers that use this client condition and whose
    // unlock + accept conditions are now satisfied; never start other roots.
    if let Some(engine) = ctx.engine {
        let finished = main_finished_ids(ctx);
        let mut auto_start: Vec<(u32, u32, Vec<u32>)> = Vec::new();
        for def in tb.accept_defs() {
            if def.task_id == 0
                || !def.accept_conds.contains(&cond_id)
                || st.accepted_tasks.contains(&def.task_id)
                || st.completed_tasks.contains(&def.task_id)
                || st.side_tasks.contains_key(&def.task_id.to_string())
                || finished.contains(&def.task_id)
            {
                continue;
            }
            if !pg::accept_unlocked(tb, &st, &def, &finished)
                || !pg::accept_ready(tb, &st, &def, &finished)
            {
                continue;
            }
            let done: Vec<u32> = def
                .accept_conds
                .iter()
                .copied()
                .filter(|c| pg::accept_cond_met(tb, &st, *c, &finished))
                .collect();
            auto_start.push((def.task_id, def.task_type, done));
        }
        let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
        for (tid, ttype, done) in auto_start {
            st.accepted_tasks.push(tid);
            if !st.unlock_notified.contains(&tid) {
                st.unlock_notified.push(tid);
            }
            st.side_tasks.insert(
                tid.to_string(),
                pg::SideTask {
                    task_id: tid,
                    task_type: ttype,
                    step_idx: 0,
                    progress: Vec::new(),
                    finished: Vec::new(),
                    subquest: false,
                },
            );
            frames.push((
                10315,
                sc_task_accept_ntf_raw(2, &[(tid, ttype, done)], &[]),
            ));
            if let Some(ts) = TaskState::start(&engine.tables, tid) {
                let data = ts.encode_task_data(&engine.tables);
                frames.push((
                    crate::tasks::CMD_SC_TASK_PROGRESS_NTF,
                    crate::tasks::sc_task_progress_ntf(&data, crate::tasks::UPDATE_NEW),
                ));
            }
            frames.push((10315, sc_task_accept_ntf_raw(4, &[], &[(tid, ttype)])));
        }
        if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
            return reply(1, cond_id);
        }
        return reply(0, cond_id);
    }
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), Vec::new(), false) {
        return reply(1, cond_id);
    }
    reply(0, cond_id)
}

fn task_accept_req(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let tid = field_varint(&f, 1).unwrap_or(0) as u32;
    let ttype = field_varint(&f, 2).unwrap_or(0) as u32;
    let reply = |result: u32, tid: u32, ttype: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, tid as u64);
        put_varint_field(&mut b, 3, ttype as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, tid, ttype) };
    let finished = main_finished_ids(ctx);
    let Some(def) = tb.accept_defs().into_iter().find(|d| d.task_id == tid && (ttype == 0 || d.task_type == ttype)) else {
        return reply(1, tid, ttype);
    };
    if ctx.state.accepted_tasks.contains(&tid)
        || ctx.state.completed_tasks.contains(&tid)
        || ctx.state.side_tasks.contains_key(&tid.to_string())
        || finished.contains(&tid)
    {
        return reply(1, tid, ttype);
    }
    if !pg::accept_unlocked(tb, ctx.state, &def, &finished) || !pg::accept_ready(tb, ctx.state, &def, &finished) {
        return reply(1, tid, ttype);
    }
    let mut st = ctx.state.clone();
    st.accepted_tasks.push(tid);
    if !st.unlock_notified.contains(&tid) {
        st.unlock_notified.push(tid);
    }
    st.side_tasks.insert(
        tid.to_string(),
        pg::SideTask {
            task_id: tid,
            task_type: def.task_type,
            step_idx: 0,
            progress: Vec::new(),
            finished: Vec::new(),
            subquest: false,
        },
    );
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    frames.push((10315, sc_task_accept_ntf_raw(4, &[], &[(tid, def.task_type)])));
    // Push the new task's TaskData so the client starts tracking it.
    if let Some(engine) = ctx.engine {
        if let Some(ts) = TaskState::start(&engine.tables, tid) {
            let data = ts.encode_task_data(&engine.tables);
            frames.push((crate::tasks::CMD_SC_TASK_PROGRESS_NTF, crate::tasks::sc_task_progress_ntf(&data, crate::tasks::UPDATE_NEW)));
        }
    }
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
        return reply(1, tid, ttype);
    }
    reply(0, tid, def.task_type)
}

// ---------------------------------------------------------------------------
// Repeatable dungeons (world level breakthrough)
// ---------------------------------------------------------------------------

/// Player-side unlock facts for authored dungeon/group conditions, mirroring
/// gateway::build_unlock_facts. Owned characters come from both the persisted
/// character map and the live roster.
fn unlock_facts_for_ctx(ctx: &Ctx) -> crate::unlock::UnlockFacts {
    let team_level = ctx.state.team_level.max(1);
    let world_level = ctx.state.world_level_max.max(1);
    let mut facts = if let Some(engine) = ctx.engine {
        let mut f = crate::unlock::UnlockFacts::from_task_state(
            &engine.tables,
            ctx.task_state.as_ref(),
            team_level,
            world_level,
        );
        f.extend_parallel(&engine.tables, ctx.state);
        f
    } else {
        let mut f = crate::unlock::UnlockFacts {
            team_level,
            world_level,
            ..Default::default()
        };
        f.extend_owned_from_state(ctx.state);
        for &tid in &ctx.state.completed_tasks {
            f.accepted_tasks.insert(tid);
            f.finished_tasks.insert(tid);
        }
        for &tid in &ctx.state.accepted_tasks {
            f.accepted_tasks.insert(tid);
        }
        for key in ctx.state.side_tasks.keys() {
            if let Ok(tid) = key.parse::<u32>() {
                f.accepted_tasks.insert(tid);
            }
        }
        f
    };
    facts.extend_owned_characters(ctx.roster);
    if let Some(gp) = crate::systems::tables() {
        for (_, row) in gp.rows("p_worldskilltreenodeleveltable") {
            let nid = row.get("NodeID").and_then(|x| x.as_u64()).unwrap_or(0);
            let lv = row.get("Level").and_then(|x| x.as_u64()).unwrap_or(0);
            let id = row.get("ID").and_then(|x| x.as_u64()).unwrap_or(0);
            let cur = ctx
                .state
                .world_skill
                .node_levels
                .get(&nid.to_string())
                .copied()
                .unwrap_or(0) as u64;
            if nid != 0 && id != 0 && cur >= lv && lv > 0 {
                facts.attained_rows.insert(id as u32);
            }
        }
    }
    facts
}

/// All satisfied authored unlock-condition ids for this player, or None when
/// the unlock tables are unavailable (callers fail closed on nonzero ids).
fn unlock_conditions_for_ctx(ctx: &Ctx) -> Option<Vec<u32>> {
    let tables = crate::unlock::UnlockTables::load(ctx.data_dir)?;
    let facts = unlock_facts_for_ctx(ctx);
    Some(crate::unlock::evaluate(&tables, &facts).0)
}

fn unlock_condition_met(ctx: &Ctx, condition_id: u32) -> bool {
    if condition_id == 0 {
        return true;
    }
    match unlock_conditions_for_ctx(ctx) {
        Some(conds) => conds.binary_search(&condition_id).is_ok(),
        None => false,
    }
}

fn load_drop_fixed(data_dir: &std::path::Path, drop_id: u32) -> Vec<(u32, u32)> {
    let Ok(raw) = std::fs::read(data_dir.join("drops.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else { return Vec::new() };
    let Some(fx) = v.get(drop_id.to_string()).and_then(|d| d.get("fixed")).and_then(|a| a.as_array()) else {
        return Vec::new();
    };
    fx.iter()
        .filter_map(|e| {
            let id = e.get(0).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let cnt = e.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            if id != 0 && cnt != 0 { Some((id, cnt)) } else { None }
        })
        .collect()
}

fn dungeon_enter(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let did = field_varint(&f, 1).unwrap_or(0);
    let cont = field_varint(&f, 3).unwrap_or(1).max(1) as u32;
    let reply = |result: u32, did: u64, cont: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, did);
        put_varint_field(&mut b, 3, cont as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, did, cont) };
    let Some(dungeon_cfg) = tb.dungeon(did) else {
        return reply(1, did, cont);
    };
    // Authored dungeon entry gate: P_RepeatableDungeonsTable UnlockCondition
    // (0 means no authored condition). Custom Training 301xxx requires the
    // owned-character condition 111xxx101; Basic Training 320xxx requires
    // 415004101 (feature 3 / finished step 11003222). Fail closed when the
    // condition is unmet or the unlock table is unavailable.
    let unlock_cond = json_u32(dungeon_cfg.get("unlock_condition"), 0);
    if unlock_cond != 0 && !unlock_condition_met(ctx, unlock_cond) {
        return reply(1, did, cont);
    }
    let mut st = ctx.state.clone();
    let now = pg::now_secs();
    let mut play_id = st.dungeon.next_play_id;
    if play_id == 0 {
        play_id = (ctx.role_id.max(1) << 20) | (now & 0xfffff);
    }
    st.dungeon.next_play_id = play_id + 1;
    st.dungeon.dungeons_id = did;
    st.dungeon.play_id = play_id;
    st.dungeon.continuous = cont;
    st.dungeon.battle_id = 0;
    if let Some(dcfg) = tb.dungeon(did) {
        if let Some(tid) = dcfg.get("tmp_team_id").and_then(|x| x.as_u64()) {
            if tid != 0 {
                if let Some(gpt) = crate::systems::tables() {
                    if let Some(team) = gpt.row("p_tmpteamtable", tid) {
                        let mut resolved: Vec<(u32, u32)> = Vec::new();
                        let ids = crate::systems::listv(team, "TmpCharacters");
                        for tc in ids {
                            if let Some(tr) = gpt.row("p_tmpcharactertable", tc) {
                                let cid = match crate::systems::u32v(tr, "GenderAdaptiveType") {
                                    1 => proto::main_character_id(ctx.role_gender),
                                    2 => proto::sibling_character_id(ctx.role_gender),
                                    _ => crate::systems::u32v(tr, "CharacterID"),
                                };
                                if cid != 0 {
                                    resolved.push((tc as u32, cid));
                                }
                            }
                        }
                        if !resolved.is_empty() {
                            let map_id = dcfg.get("map_id").and_then(|x| x.as_u64()).unwrap_or(0);
                            let role_id = ctx.role_id.max(1);
                            let (frames, _) = crate::temp_team_state::preload_dungeon_map_team(
                                &mut st,
                                role_id,
                                map_id,
                                tid as u32,
                                1,
                                &resolved,
                            );
                            ctx.extra.extend(frames);
                        }
                    }
                }
            }
        }
    }
    st.dungeon.groups.entry("20700".to_string()).or_insert(2);
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), Vec::new(), false) {
        return reply(1, did, cont);
    }
    reply(0, did, cont)
}

fn dungeon_enter_already(ctx: &mut Ctx) -> Vec<u8> {
    let mut b = Vec::new();
    put_varint_field(&mut b, 2, 1);
    let d = &ctx.state.dungeon;
    if d.dungeons_id != 0 {
        let mut info = Vec::new();
        put_varint_field(&mut info, 1, d.dungeons_id);
        put_varint_field(&mut info, 3, d.play_id);
        put_varint_field(&mut info, 4, d.continuous.max(1) as u64);
        put_bytes_field_always(&mut b, 3, &info);
    }
    b
}

fn dungeon_current_data(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let mut did = ctx.state.dungeon.dungeons_id;
    let mut battle_id = ctx.state.dungeon.battle_id;
    if let Some(info) = field_bytes(&f, 1) {
        let inf = parse_fields(info);
        if let Some(v) = field_varint(&inf, 1) { did = v; }
        if let Some(v) = field_varint(&inf, 2) { battle_id = v as u32; }
    }
    if did == 0 {
        did = 310001;
    }
    let mut st = ctx.state.clone();
    st.dungeon.dungeons_id = did;
    st.dungeon.battle_id = battle_id;
    if let Err(_) = st.save(ctx.data_dir, ctx.account) {
        return Vec::new();
    }
    *ctx.state = st;
    let mut out = Vec::new();
    put_varint_field(&mut out, 1, 0);
    let mut info = Vec::new();
    put_varint_field(&mut info, 1, did);
    if battle_id != 0 {
        put_varint_field(&mut info, 2, battle_id as u64);
    }
    put_varint_field(&mut info, 3, ctx.state.dungeon.play_id);
    put_varint_field(&mut info, 4, ctx.state.dungeon.continuous.max(1) as u64);
    put_bytes_field_always(&mut out, 2, &info);
    out
}

fn json_show_items(data_dir: &std::path::Path, drop_id: u32) -> Vec<(u32, u32)> {
    let Ok(raw) = std::fs::read(data_dir.join("drops.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else { return Vec::new() };
    let Some(d) = v.get(drop_id.to_string()) else { return Vec::new() };
    let mut out = Vec::new();
    for key in ["fixed", "show"] {
        if let Some(arr) = d.get(key).and_then(|x| x.as_array()) {
            for e in arr {
                let id = e.get(0).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let cnt = e.get(1).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if id != 0 && cnt != 0 {
                    let pair = (id, cnt);
                    if !out.contains(&pair) {
                        out.push(pair);
                    }
                }
            }
        }
    }
    out
}

fn business_supplemental(
    data_dir: &std::path::Path,
    param: u32,
    authored: &[(u32, u32)],
) -> Vec<(u32, u32)> {
    let Ok(raw) = std::fs::read(data_dir.join("business_rewards.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else { return Vec::new() };
    let Some(arr) = v
        .get("supplemental")
        .and_then(|x| x.get(param.to_string()))
        .and_then(|x| x.get("supplemental_items"))
        .and_then(|x| x.as_array())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in arr {
        let id = e.get("item_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let num = e.get("item_num").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        if id != 0 && num != 0 && !authored.contains(&(id, num)) {
            out.push((id, num));
        }
    }
    out
}

fn business_reward(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let method = field_varint(&f, 1).unwrap_or(0) as u32;
    let rid = field_bytes(&f, 2).map(parse_fields).unwrap_or_default();
    let btype = field_varint(&rid, 1).unwrap_or(0) as u32;
    let param = field_varint(&rid, 2).unwrap_or(0) as u32;
    let echo_id = |b: &mut Vec<u8>| {
        let mut id = Vec::new();
        put_varint_field(&mut id, 1, btype as u64);
        put_varint_field(&mut id, 2, param as u64);
        put_bytes_field_always(b, 3, &id);
    };
    let err = |code: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, code as u64);
        if method != 0 { put_varint_field(&mut b, 2, method as u64); }
        echo_id(&mut b);
        b
    };
    if btype != 1 || method > 1 || param == 0 { return err(1); }
    let Some(tb) = pg::tables() else { return err(1) };
    let Some(dcfg) = tb.dungeon(param as u64) else { return err(2) };
    let key = param.to_string();
    let cleared = ctx.state.dungeon.finish_counts.get(&key).copied().unwrap_or(0);
    let claimed = ctx.state.dungeon.rewards_claimed.get(&key).copied().unwrap_or(0);
    if cleared == 0 || claimed >= cleared {
        return err(3);
    }
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    if let Some(arr) = dcfg.get("reward_drop").and_then(|x| x.as_array()) {
        for dv in arr {
            let did = dv.as_u64().unwrap_or(0) as u32;
            if did == 0 { continue; }
            for pair in json_show_items(ctx.data_dir, did) {
                if !rewards.contains(&pair) { rewards.push(pair); }
            }
        }
    }
    for pair in business_supplemental(ctx.data_dir, param, &rewards) {
        rewards.push(pair);
    }
    if rewards.is_empty() { return err(4); }
    let Some(cost) = tb.dungeon_vitality_cost(param as u64, method == 1) else { return err(4) };
    let mut st = ctx.state.clone();
    let now = now_ms();
    let stamina_cfg = pg::stamina_config();
    let (stamina_after, stamina_fulltime) = match stamina_cfg.as_ref() {
        Some(cfg) => match st.spend_stamina(now, cost, cfg) {
            Some(v) => v,
            None => return err(5),
        },
        None => {
            // Fail closed: without P_ServerGlobalConfig constants do not invent
            // a regen cap/interval; validate and deduct the persisted balance.
            let before = st.stamina_persisted_or_default();
            if before < cost { return err(5); }
            let after = before - cost;
            st.stamina = Some(after);
            st.stamina_fulltime_ms = 0;
            (after, 0)
        }
    };
    crate::systems_extras::event_add_stamina_cost(&mut st, cost);
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    let attr_updates: Vec<(u32, u64, bool)> = if stamina_cfg.is_some() {
        vec![(3, u64::from(stamina_after), false), (4, stamina_fulltime, true)]
    } else {
        vec![(3, u64::from(stamina_after), false)]
    };
    frames.push((crate::proto::CMD_SC_PLAYER_ATTR_UPDATE_NTF, crate::proto::sc_player_attr_update_ntf(&attr_updates)));
    pg::grant_items(tb, &mut st, &mut items, &mut roster, &rewards, 13, 1, &mut frames);
    let extra = if method == 1 { rewards.clone() } else { Vec::new() };
    if !extra.is_empty() {
        pg::grant_items(tb, &mut st, &mut items, &mut roster, &extra, 13, 1, &mut frames);
    }
    st.dungeon.rewards_claimed.insert(key, claimed + 1);
    // Daily Mission 6 (claim stocks, subtype 113): successful authored business
    // reward claim advances the mission once per claim.
    crate::systems_extras::event_add(&mut st, 113, 1);
    if !commit(ctx, st, items, roster, frames, true) {
        return err(1);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    if method != 0 { put_varint_field(&mut b, 2, method as u64); }
    echo_id(&mut b);
    for (iid, cnt) in rewards {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, iid as u64);
        put_varint_field(&mut e, 2, cnt as u64);
        put_bytes_field_always(&mut b, 4, &e);
    }
    for (iid, cnt) in extra {
        let mut e = Vec::new();
        put_varint_field(&mut e, 1, iid as u64);
        put_varint_field(&mut e, 2, cnt as u64);
        put_bytes_field_always(&mut b, 5, &e);
    }
    b
}

fn dungeon_group_unlock(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let group = field_varint(&f, 1).unwrap_or(0) as u32;
    let error = |group: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        if group != 0 {
            put_varint_field(&mut b, 2, group as u64);
        }
        b
    };
    if group != 0 {
        let Some(gpt) = crate::systems::tables() else {
            return error(group);
        };
        let Some(row) = gpt.row("p_repeatabledungeonsgrouptable", group) else {
            return error(group);
        };
        let cond = crate::systems::u32v(row, "UnlockCondition");
        let auto = row.get("bAutoUnlock").and_then(|v| v.as_bool()).unwrap_or(false);
        // Authored group UnlockCondition gate. Groups without an authored
        // condition (and bAutoUnlock groups) keep existing unconditional
        // unlock behavior; conditioned groups additionally require the
        // unlock condition to be satisfied.
        if cond != 0 && !auto && !unlock_condition_met(ctx, cond) {
            return error(group);
        }
    }
    let mut st = ctx.state.clone();
    if group != 0 {
        st.dungeon.groups.insert(group.to_string(), 2);
    }
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if group != 0 {
        let mut n = Vec::new();
        put_varint_field(&mut n, 1, group as u64);
        frames.push((20211, n));
    }
    let ok = commit(ctx, st, items, roster, frames, false);
    let mut b = Vec::new();
    if !ok {
        put_varint_field(&mut b, 1, 1);
    }
    if group != 0 {
        put_varint_field(&mut b, 2, group as u64);
    }
    b
}

fn dungeon_full_data(ctx: &mut Ctx) -> Vec<u8> {
    let mut data = Vec::new();
    put_bytes_field_always(&mut data, 1, &[]);
    put_bytes_field_always(&mut data, 2, &[]);
    put_bytes_field_always(&mut data, 3, &[]);
    let mut gs = Vec::new();
    let mut groups: BTreeMap<String, i32> = BTreeMap::new();
    let unlocked: BTreeMap<String, i32> = ctx.state.dungeon.groups.clone();
    // Authored group UnlockCondition: groups whose condition is not satisfied
    // are omitted from 20704, matching official progressed captures
    // (20401-20408 omitted until feature 32, 20201 omitted until task 11031).
    // bAutoUnlock groups stay visible/unlocked regardless (baseline sweep
    // 20101 semantics); groups without an authored condition always appear.
    let satisfied = unlock_conditions_for_ctx(ctx).unwrap_or_default();
    if let Some(gpt) = crate::systems::tables() {
        for (_, row) in gpt.rows("p_repeatabledungeonsgrouptable") {
            let gid = crate::systems::u32v(&row, "ID");
            if gid == 0 {
                continue;
            }
            let auto = row.get("bAutoUnlock").and_then(|v| v.as_bool()).unwrap_or(false);
            let cond = crate::systems::u32v(&row, "UnlockCondition");
            if cond != 0 && !auto && satisfied.binary_search(&cond).is_err() {
                continue;
            }
            let state = if unlocked.contains_key(&gid.to_string()) || auto { 2 } else { 1 };
            groups.insert(gid.to_string(), state);
        }
    }
    for (k, v) in unlocked {
        groups.insert(k, v);
    }
    // Official 20704 reports these baseline/dungeon-hub groups active and both
    // training groups active even before any 20212 request; their dungeons
    // remain authored-condition gated.
    groups.insert("20700".to_string(), 2);
    groups.insert("20100".to_string(), 2);
    groups.insert("30001".to_string(), 2);
    groups.insert("30002".to_string(), 2);
    for (gid, state) in groups {
        if let Ok(id) = gid.parse::<u32>() {
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, id as u64);
            put_varint_field(&mut e, 2, state as u64);
            put_bytes_field_always(&mut gs, 1, &e);
        }
    }
    put_bytes_field_always(&mut data, 4, &gs);
    put_bytes_field_always(&mut data, 5, &[]);
    let mut b = Vec::new();
    put_bytes_field_always(&mut b, 2, &data);
    b
}

fn dungeon_finish(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let did = field_varint(&f, 1).unwrap_or(0);
    let victory = field_varint(&f, 2).unwrap_or(0) != 0;
    let cont_now = ctx.state.dungeon.continuous.max(1);
    let reply = move |result: u32, _rewards: &[(u32, u32)], before_lv: u32, after_lv: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 4, before_lv as u64);
        put_varint_field(&mut b, 5, after_lv as u64);
        put_varint_field(&mut b, 6, cont_now as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, &[], ctx.state.team_level, ctx.state.team_level) };
    if tb.dungeon(did).is_none() {
        return reply(1, &[], ctx.state.team_level, ctx.state.team_level);
    }
    if !victory {
        return reply(0, &[], ctx.state.team_level, ctx.state.team_level);
    }
    let tmp_dungeon = tb.dungeon(did).and_then(|d| d.get("tmp_team_id")).and_then(|x| x.as_u64()).unwrap_or(0) != 0;
    let before_lv = if tmp_dungeon { 1 } else { ctx.state.team_level };
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    // 1. Complete server-tracked task actions for this dungeon (world
    // breakthrough steps use server_target_type 28 with dungeon id).
    let mut side_ids: Vec<u32> = st.side_tasks.keys().filter_map(|k| k.parse::<u32>().ok()).collect();
    side_ids.sort();
    let mut completed_tasks: Vec<u32> = Vec::new();
    if let Some(engine) = ctx.engine {
        let did_s = did.to_string();
        for tid in side_ids {
            let Some(side) = st.side_tasks.get(&tid.to_string()).cloned() else { continue };
            let mut ts = side.to_state();
            let prev_finished = ts.finished.len();
            let mut changed = false;
            let mut step_actions: Vec<u64> = Vec::new();
            if let Some(task_def) = engine.tables.task(ts.task_id) {
                if let Some(sid_s) = task_def.steps.get(ts.step_idx) {
                    if let Ok(sid) = sid_s.parse::<u64>() {
                        if let Some(step_def) = engine.tables.step(sid) {
                            step_actions = step_def.actions.iter().filter_map(|a| a.parse::<u64>().ok()).collect();
                        }
                    }
                }
            }
            for aid in step_actions {
                let Some(ad) = engine.tables.action(aid) else { continue };
                if ad.server_target_type != 28 || ad.server_param1.trim() != did_s {
                    continue;
                }
                let need = ad.server_param2.trim().parse::<u32>().unwrap_or(1).max(1);
                let cur = *ts.progress.get(&aid).unwrap_or(&0);
                if cur < need {
                    let tt = ts.task_type;
                    let out = engine.on_action_update(&mut ts, aid, tt, need);
                    frames.extend(out);
                    changed = true;
                    break;
                }
            }
            if !changed {
                continue;
            }
            if ts.finished.len() > prev_finished {
                completed_tasks.push(tid);
                st.side_tasks.remove(&tid.to_string());
                if !st.completed_tasks.contains(&tid) {
                    st.completed_tasks.push(tid);
                }
                st.accepted_tasks.retain(|x| *x != tid);
            } else {
                st.side_tasks.insert(tid.to_string(), pg::SideTask::from_state(&ts));
            }
        }
    }
    // 2. World level breakthrough when the breakthrough task is complete.
    if !completed_tasks.is_empty() {
        let before_w = (st.world_level_max, st.world_level, st.team_level, st.team_exp);
        if pg::recompute_world_level(tb, &mut st, &[]) {
            let after_w = (st.world_level_max, st.world_level, st.team_level, st.team_exp);
            frames.push((proto::CMD_SC_PLAYER_LEVEL_DATA, proto::sc_player_level_data(before_w, after_w)));
        }
        // Newly unlocked breakthrough tasks (next world tier).
        let unlock = pg::newly_unlocked_accept_tasks(tb, &mut st, &[]);
        if !unlock.is_empty() {
            let infos: Vec<(u32, u32, Vec<u32>)> = unlock.into_iter().map(|(tid, tt, done)| (tid, tt, done)).collect();
            frames.push((10315, sc_task_accept_ntf_raw(1, &infos, &[])));
        }
    }
    // 3. Dungeon clear reward via the normal reward service.
    let mut rewards: Vec<(u32, u32)> = Vec::new();
    if let Some(dcfg) = tb.dungeon(did) {
        if let Some(arr) = dcfg.get("reward_drop").and_then(|x| x.as_array()) {
            for drop_v in arr {
                let drop_id = drop_v.as_u64().unwrap_or(0) as u32;
                if drop_id != 0 {
                    let list = load_drop_fixed(ctx.data_dir, drop_id);
                    for &(iid, cnt) in &list {
                        rewards.push((iid, cnt));
                    }
                    if !list.is_empty() {
                        pg::grant_items(tb, &mut st, &mut items, &mut roster, &list, 13, 1, &mut frames);
                    }
                }
            }
        }
    }
    let after_lv = if tmp_dungeon { 1 } else { st.team_level };
    st.dungeon.finish_counts.insert(did.to_string(), st.dungeon.finish_counts.get(&did.to_string()).copied().unwrap_or(0) + 1);
    st.dungeon.battle_id = 0;
    frames.push((20206, Vec::new()));
    if !commit(ctx, st, items, roster, frames, !rewards.is_empty()) {
        return reply(1, &[], before_lv, before_lv);
    }
    reply(0, &rewards, before_lv, after_lv)
}

// ---------------------------------------------------------------------------
// Shop
// ---------------------------------------------------------------------------

fn precond_for(tb: &pg::Tables, st: &State, task_state: &Option<crate::tasks::TaskState>, goods_id: u32, ctx: &Ctx) -> (bool, u32, u32, u32) {
    let Some(p) = tb.shop_precond(goods_id) else { return (true, 0, 0, 0) };
    let mut check = |ptype: u32, params: Vec<u32>| -> Option<(bool, u32, u32, u32)> {
        if ptype == 0 {
            return None;
        }
        let target = params.first().copied().unwrap_or(1);
        let current = match ptype {
            2 => 0, // IntelCenterLevel is not implemented in this slice
            6 => st.team_level,
            7 => {
                let want = params.first().copied().unwrap_or(0);
                let done = task_state.as_ref().map(|ts| {
                    ts.finished.iter().any(|(id, _)| *id == want) || (ts.task_id > want && ts.task_id != 0)
                }).unwrap_or(false) || (want == 0);
                u32::from(done)
            }
            8 => 0,
            9 => {
                let _ = ctx;
                0
            }
            _ => 0,
        };
        let met = match ptype {
            7 => current >= 1,
            _ => current >= target,
        };
        Some((met, ptype, target, current))
    };
    if let Some(r) = check(json_u32(p.get("type1"), 0), json_list(p.get("params1"))) {
        if !r.0 || p.get("type2").is_some() {
            if p.get("type2").and_then(|x| x.as_u64()).unwrap_or(0) != 0 {
                if let Some(r2) = check(json_u32(p.get("type2"), 0), json_list(p.get("params2"))) {
                    return (r.0 && r2.0, r.1, r.2, r.3);
                }
            }
            return r;
        }
    }
    if let Some(r) = check(json_u32(p.get("type2"), 0), json_list(p.get("params2"))) {
        return r;
    }
    (true, 0, 0, 0)
}

fn goods_info(tb: &pg::Tables, st: &State, task_state: &Option<crate::tasks::TaskState>, ctx: &Ctx, gid: u32, g: &serde_json::Value) -> Vec<u8> {
    let mut e = Vec::new();
    put_varint_field(&mut e, 1, gid as u64);
    put_varint_field(&mut e, 2, json_u32(g.get("cost_id"), 0) as u64);
    put_varint_field(&mut e, 3, json_u32(g.get("cost_num"), 0) as u64);
    let lt = json_u32(g.get("limit_type"), 0);
    put_varint_field(&mut e, 4, lt as u64);
    let ln = json_u32(g.get("limit_num"), 0);
    if ln != 0 {
        put_varint_field(&mut e, 5, ln as u64);
    }
    let (met, ptype, target, current) = precond_for(tb, st, task_state, gid, ctx);
    if ptype != 0 {
        put_varint_field(&mut e, 8, u64::from(met));
        put_varint_field(&mut e, 9, ptype as u64);
        put_varint_field(&mut e, 10, target as u64);
        put_varint_field(&mut e, 11, current as u64);
    }
    e
}

fn shop_goods_reply(tb: &pg::Tables, st: &State, task_state: &Option<crate::tasks::TaskState>, ctx: &Ctx, shop_id: i32) -> Vec<u8> {
    let mut b = Vec::new();
    if tb.shop(shop_id).is_none() {
        put_varint_field(&mut b, 1, 1);
        put_varint_field(&mut b, 2, shop_id as i64 as u64);
        return b;
    }
    put_varint_field(&mut b, 2, shop_id as i64 as u64);
    for (gid, g) in tb.goods_sorted(shop_id) {
        let info = goods_info(tb, st, task_state, ctx, gid, &g);
        put_bytes_field_always(&mut b, 3, &info);
    }
    b
}

fn shop_goods_single(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(tb) = pg::tables() else { return Vec::new() };
    let f = parse_fields(body);
    let shop_id = field_varint(&f, 1).unwrap_or(0) as i32;
    shop_goods_reply(tb, ctx.state, ctx.task_state, ctx, shop_id)
}

fn shop_goods_multi(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let Some(tb) = pg::tables() else { return Vec::new() };
    let f = parse_fields(body);
    let mut ids = parse_repeated_i32(&f, 1);
    if ids.is_empty() {
        for fl in &f {
            if let Field::Varint(1, v) = fl {
                ids.push(*v as i32);
            }
        }
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    for sid in ids {
        let mut info = Vec::new();
        put_varint_field(&mut info, 1, sid as i64 as u64);
        if let Some(shop) = tb.shop(sid) {
            let _ = shop;
            for (gid, g) in tb.goods_sorted(sid) {
                let gi = goods_info(tb, ctx.state, ctx.task_state, ctx, gid, &g);
                put_bytes_field_always(&mut info, 2, &gi);
            }
        }
        put_bytes_field_always(&mut b, 2, &info);
    }
    b
}

fn period_key(limit_type: u32) -> String {
    let secs = pg::now_secs();
    let day = secs / 86_400;
    match limit_type {
        1 => format!("d{day}"),
        2 => format!("w{}", day / 7),
        3 => format!("m{}", day / 30),
        4 => "forever".to_string(),
        _ => "none".to_string(),
    }
}

fn shop_buy(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let shop_id = field_varint(&f, 1).unwrap_or(0) as i32;
    let mut req: Vec<(u32, u32)> = Vec::new();
    for fl in &f {
        if let Field::Bytes(2, bytes) = fl {
            let e = parse_fields(bytes);
            let id = field_varint(&e, 1).unwrap_or(0) as u32;
            let num = field_varint(&e, 2).unwrap_or(0) as u32;
            if id != 0 && num != 0 {
                req.push((id, num));
            }
        }
    }
    let reply_err = |shop_id: i32, req: &[(u32, u32)]| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        put_varint_field(&mut b, 2, shop_id as i64 as u64);
        for &(id, num) in req {
            let mut d = Vec::new();
            put_varint_field(&mut d, 1, id as u64);
            put_varint_field(&mut d, 2, num as u64);
            put_bytes_field_always(&mut b, 3, &d);
        }
        b
    };
    let Some(tb) = pg::tables() else { return reply_err(shop_id, &req) };
    if req.is_empty() || tb.shop(shop_id).is_none() {
        return reply_err(shop_id, &req);
    }
    let groups = json_list(tb.shop(shop_id).and_then(|s| s.get("groups")));
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut totals: BTreeMap<u32, u64> = BTreeMap::new();
    let mut grants: Vec<(u32, u32)> = Vec::new();
    let mut updates: Vec<(String, String, u32)> = Vec::new();
    for &(gid, num) in &req {
        let Some(g) = tb.goods_for_shop(shop_id, gid) else { return reply_err(shop_id, &req) };
        if !groups.contains(&json_u32(g.get("group"), 0)) {
            return reply_err(shop_id, &req);
        }
        let (met, _, _, _) = precond_for(tb, &st, ctx.task_state, gid, ctx);
        if !met {
            return reply_err(shop_id, &req);
        }
        let lt = json_u32(g.get("limit_type"), 0);
        let limit = json_u32(g.get("limit_num"), 0);
        let period = period_key(lt);
        // Scope quotas by shop + goods: item and buff catalogs reuse ids such
        // as 20100001 for different products.
        let key = format!("{shop_id}:{gid}");
        if lt != 0 && limit > 0 {
            let rec = st.shop_counts.get(&key).or_else(|| st.shop_counts.get(&gid.to_string()));
            let cur = match rec {
                Some(r) if r.period == period => r.count,
                _ => 0,
            };
            if cur.saturating_add(num) > limit {
                return reply_err(shop_id, &req);
            }
            updates.push((key, period, cur.saturating_add(num)));
        }
        let cost_id = json_u32(g.get("cost_id"), 0);
        let Some(mt) = tb.money_type_for_item(cost_id) else { return reply_err(shop_id, &req) };
        let unit = u64::from(json_u32(g.get("cost_num"), 0));
        let add = unit.saturating_mul(u64::from(num));
        *totals.entry(mt).or_insert(0) += add;
        let item_id = json_u32(g.get("item_id"), 0);
        let item_num = json_u32(g.get("item_num"), 1).saturating_mul(num);
        if item_id != 0 && item_num != 0 {
            grants.push((item_id, item_num));
        }
    }
    for (&mt, &cost) in totals.iter() {
        if st.wallet(mt) < cost {
            return reply_err(shop_id, &req);
        }
    }
    for (&mt, &cost) in totals.iter() {
        st.spend_money(mt, cost);
    }
    for (key, period, count) in updates {
        st.shop_counts.insert(key, pg::ShopCount { period, count });
    }
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    for (&mt, _) in totals.iter() {
        push_money(&mut frames, &st, mt);
    }
    pg::grant_items(tb, &mut st, &mut items, &mut roster, &grants, 1, 2, &mut frames);
    if !commit(ctx, st, items, roster, frames, true) {
        return reply_err(shop_id, &req);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, shop_id as i64 as u64);
    for &(id, num) in &req {
        let mut d = Vec::new();
        put_varint_field(&mut d, 1, id as u64);
        put_varint_field(&mut d, 2, num as u64);
        put_bytes_field_always(&mut b, 3, &d);
    }
    b
}

// ---------------------------------------------------------------------------
// Motives
// ---------------------------------------------------------------------------

fn motive_query(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let page = field_varint(&f, 1).unwrap_or(1).max(1) as usize;
    let mut all: Vec<&Motive> = ctx.state.motives.values().collect();
    all.sort_by_key(|m| m.uniq_id);
    let per_page = 20usize;
    let page_max = ((all.len() + per_page - 1) / per_page).max(1);
    let page = page.min(page_max);
    let start = (page - 1) * per_page;
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, page as u64);
    put_varint_field(&mut b, 3, page_max as u64);
    for m in all.iter().skip(start).take(per_page) {
        put_bytes_field_always(&mut b, 4, &proto::prog_motive_data(m));
    }
    b
}

fn motive_equip(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uniq = field_varint(&f, 1).unwrap_or(0);
    let inst = field_varint(&f, 2).unwrap_or(0);
    let reply = |result: u32, uniq: u64, inst: u64| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uniq);
        put_varint_field(&mut b, 3, inst);
        b
    };
    let Some(cid) = parse_inst_cid(inst, ctx) else { return reply(1, uniq, inst) };
    let Some(tb) = pg::tables() else { return reply(1, uniq, inst) };
    let Some(m) = ctx.state.motive_by_id(uniq).cloned() else { return reply(1, uniq, inst) };
    if m.owner != 0 && m.owner != inst {
        return reply(1, uniq, inst);
    }
    // identity check when the character table exposes it
    if let Some(cfg) = tb.character(cid) {
        if let Some(mcfg) = tb.motive(m.motive_id) {
            let cident = json_u32(cfg.get("identity"), 0);
            let mident = json_u32(mcfg.get("identity"), 0);
            if cident != 0 && mident != 0 && cident != mident {
                return reply(1, uniq, inst);
            }
        }
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    // clear previous owner of this motive and previous motive of this character
    for cs in st.chars.values_mut() {
        if cs.motive_uniq_id == uniq {
            cs.motive_uniq_id = 0;
        }
    }
    let old_uniq = st.char_get(inst).map(|c| c.motive_uniq_id).unwrap_or(0);
    if old_uniq != 0 {
        if let Some(old) = st.motive_by_id_mut(old_uniq) {
            old.owner = 0;
            let old_bytes = proto::prog_motive_data(old);
            frames.push((20166, proto::sc_motive_add_ntf(19, &[old_bytes])));
        }
    }
    {
        let cs = st.char_mut(inst);
        cs.motive_uniq_id = uniq;
    }
    if let Some(mm) = st.motive_by_id_mut(uniq) {
        mm.owner = inst;
        let bytes = proto::prog_motive_data(mm);
        frames.push((20166, proto::sc_motive_add_ntf(19, &[bytes])));
    }
    let cs = st.char_get(inst).cloned().unwrap();
    push_char_update(&mut frames, inst, cid, &cs);
    frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[inst]));
    if !commit(ctx, st, items, roster, frames, false) {
        return reply(1, uniq, inst);
    }
    reply(0, uniq, inst)
}

fn motive_unequip(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uniq = field_varint(&f, 1).unwrap_or(0);
    let inst = field_varint(&f, 2).unwrap_or(0);
    let reply = |result: u32, uniq: u64, inst: u64| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uniq);
        put_varint_field(&mut b, 3, inst);
        b
    };
    let Some(cid) = parse_inst_cid(inst, ctx) else { return reply(1, uniq, inst) };
    let Some(m) = ctx.state.motive_by_id(uniq).cloned() else { return reply(1, uniq, inst) };
    if m.owner != inst || ctx.state.char_get(inst).map(|c| c.motive_uniq_id) != Some(uniq) {
        return reply(1, uniq, inst);
    }
    let mut st = ctx.state.clone();
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let mut frames = Vec::new();
    st.char_mut(inst).motive_uniq_id = 0;
    if let Some(mm) = st.motive_by_id_mut(uniq) {
        mm.owner = 0;
        let bytes = proto::prog_motive_data(mm);
        frames.push((20166, proto::sc_motive_add_ntf(19, &[bytes])));
    }
    let cs = st.char_get(inst).cloned().unwrap();
    push_char_update(&mut frames, inst, cid, &cs);
    frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[inst]));
    if !commit(ctx, st, items, roster, frames, false) {
        return reply(1, uniq, inst);
    }
    reply(0, uniq, inst)
}

fn motive_lock(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uniq = field_varint(&f, 1).unwrap_or(0);
    let lock = field_varint(&f, 2).unwrap_or(0) != 0;
    let reply = |result: u32, uniq: u64, lock: bool| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uniq);
        put_varint_field(&mut b, 3, u64::from(lock));
        b
    };
    if ctx.state.motive_by_id(uniq).is_none() {
        return reply(1, uniq, lock);
    }
    let mut st = ctx.state.clone();
    let mut frames = Vec::new();
    if let Some(m) = st.motive_by_id_mut(uniq) {
        m.lock_state = lock;
        let bytes = proto::prog_motive_data(m);
        frames.push((20166, proto::sc_motive_add_ntf(19, &[bytes])));
    }
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
        return reply(1, uniq, lock);
    }
    reply(0, uniq, lock)
}

fn motive_level_rare(tb: &pg::Tables, motive_id: u32) -> i32 {
    tb.motive(motive_id).map(|m| json_u32(m.get("rare"), 4) as i32).unwrap_or(4)
}

fn motive_dup_exp(tb: &pg::Tables, rare: i32) -> u64 {
    let key = match rare {
        5 => "SSRExp",
        4 => "SRExp",
        _ => "RExp",
    };
    tb.config_str("motive_const", key).parse::<u64>().unwrap_or(0)
}

fn motive_save_fields(st: &State, frames: &mut Vec<(u32, Vec<u8>)>, uniq: u64, reason: u32) {
    if let Some(m) = st.motive_by_id(uniq) {
        frames.push((20166, proto::sc_motive_add_ntf(reason, &[proto::prog_motive_data(m)])));
    }
}

fn motive_level_up(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uniq = field_varint(&f, 1).unwrap_or(0);
    let spend = parse_item_list(&f, 2);
    let cost_ids = parse_repeated_u64(&f, 3);
    let reply_err = |uniq: u64, old: u32, exp: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, 1);
        put_varint_field(&mut b, 2, uniq);
        put_varint_field(&mut b, 3, old as u64);
        put_varint_field(&mut b, 4, old as u64);
        put_varint_field(&mut b, 6, exp as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply_err(uniq, 1, 0) };
    let Some(target) = ctx.state.motive_by_id(uniq).cloned() else { return reply_err(uniq, 1, 0) };
    if spend.is_empty() && cost_ids.is_empty() {
        return reply_err(uniq, target.level, target.exp);
    }
    let allowed: Vec<u32> = (1..=4)
        .filter_map(|i| tb.config_str("motive_const", &format!("LevelUpItemID{i}")).parse::<u32>().ok())
        .collect();
    let mut gained: u64 = 0;
    let mut cost_motives: Vec<u64> = Vec::new();
    let mut seen_ids: Vec<u64> = Vec::new();
    for &(iid, cnt) in &spend {
        if !allowed.contains(&iid) || pg::bag_count(ctx.items, iid) < cnt {
            return reply_err(uniq, target.level, target.exp);
        }
        gained += u64::from(tb.item_param(iid).first().copied().unwrap_or(0)) * u64::from(cnt);
    }
    for cid in cost_ids {
        if cid == uniq || seen_ids.contains(&cid) {
            return reply_err(uniq, target.level, target.exp);
        }
        let Some(cm) = ctx.state.motive_by_id(cid).cloned() else {
            return reply_err(uniq, target.level, target.exp);
        };
        if cm.lock_state || cm.owner != 0 {
            return reply_err(uniq, target.level, target.exp);
        }
        // Level-up material motives: any unlocked unowned motive of the same
        // rare tier or lower is accepted, matching the client UI filters.
        if motive_level_rare(tb, cm.motive_id) > motive_level_rare(tb, target.motive_id) {
            return reply_err(uniq, target.level, target.exp);
        }
        seen_ids.push(cid);
        cost_motives.push(cid);
        gained += motive_dup_exp(tb, motive_level_rare(tb, cm.motive_id));
    }
    let rare = motive_level_rare(tb, target.motive_id);
    let max_level = tb
        .get("motive_level_template", target.break_level)
        .and_then(|m| m.as_object())
        .and_then(|o| o.keys().filter_map(|k| k.parse::<u32>().ok()).max())
        .unwrap_or(1);
    let mut level = target.level.max(1);
    let mut exp = target.exp.saturating_add(gained.min(u64::from(u32::MAX)) as u32);
    let mut gold: u64 = 0;
    let mut levels_passed = 0u32;
    loop {
        if level >= max_level {
            break;
        }
        let Some(cost) = tb.motive_level_cost(rare, level) else { break };
        let need = json_u64(cost.get("max_exp"), 0);
        if need == 0 || u64::from(exp) < need {
            break;
        }
        exp -= need as u32;
        gold += json_u64(cost.get("money"), 0);
        level += 1;
        levels_passed += 1;
    }
    let currency_id = tb.config_str("motive_const", "LevelUpCurrencyID").parse::<u32>().unwrap_or(1);
    if gold > 0 && ctx.state.wallet(currency_id) < gold {
        return reply_err(uniq, target.level, target.exp);
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if gold > 0 {
        st.spend_money(currency_id, gold);
        push_money(&mut frames, &st, currency_id);
    }
    let mut changes: Vec<(u32, u32)> = Vec::new();
    for &(iid, cnt) in &spend {
        let left = pg::bag_count(&items, iid) - cnt;
        pg::bag_set_count(&mut items, iid, left);
        changes.push((iid, left));
    }
    if !changes.is_empty() {
        frames.push(bag_change_frame(19, &changes));
    }
    let mut removed: Vec<u64> = Vec::new();
    for cid in cost_motives {
        st.motives.remove(&cid.to_string());
        removed.push(cid);
    }
    if !removed.is_empty() {
        frames.push((CMD_SC_MOTIVE_REMOVE_NTF, proto::sc_motive_remove_ntf(19, &removed)));
    }
    let mut recycle: Vec<(u32, u32)> = Vec::new();
    if level >= max_level && exp > 0 {
        // ExpRecycleRate (basis points) is returned as exp books when capped.
        let rate = tb.config_str("motive_const", "ExpRecycleRate").parse::<u64>().unwrap_or(0);
        let mut over = (u64::from(exp) * rate / 10000).max(0);
        let mut sorted = allowed.clone();
        sorted.sort_by_key(|id| std::cmp::Reverse(tb.item_param(*id).first().copied().unwrap_or(0)));
        for id in sorted {
            let per = u64::from(tb.item_param(id).first().copied().unwrap_or(0));
            if per == 0 { continue; }
            let n = (over / per).min(u64::from(u32::MAX)) as u32;
            if n > 0 {
                over -= u64::from(n) * per;
                recycle.push((id, n));
            }
        }
        exp = 0;
    }
    {
        let tm = st.motive_by_id_mut(uniq).unwrap();
        tm.level = level;
        tm.exp = exp;
    }
    if !recycle.is_empty() {
        pg::grant_items(tb, &mut st, &mut items, &mut roster, &recycle, 19, 2, &mut frames);
    }
    motive_save_fields(&st, &mut frames, uniq, 19);
    let owner = st.motive_by_id(uniq).map(|m| m.owner).unwrap_or(0);
    if owner != 0 {
        frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[owner]));
    }
    let _ = levels_passed;
    if !commit(ctx, st, items, roster, frames, true) {
        return reply_err(uniq, target.level, target.exp);
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, uniq);
    put_varint_field(&mut b, 3, target.level as u64);
    put_varint_field(&mut b, 4, level as u64);
    put_item_id_count(&mut b, 5, &recycle);
    put_varint_field(&mut b, 6, exp as u64);
    b
}

fn motive_break(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uniq = field_varint(&f, 1).unwrap_or(0);
    let reply = |result: u32, uniq: u64, old: u32, new: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uniq);
        put_varint_field(&mut b, 3, old as u64);
        put_varint_field(&mut b, 4, new as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, uniq, 0, 0) };
    let Some(target) = ctx.state.motive_by_id(uniq).cloned() else { return reply(1, uniq, 0, 0) };
    let Some(mcfg) = tb.motive(target.motive_id) else { return reply(1, uniq, target.break_level, target.break_level) };
    let cur_break = target.break_level;
    let tmpl = json_u32(mcfg.get("break_template"), 0);
    if cur_break >= tb.motive_max_break_level(tmpl) {
        return reply(1, uniq, cur_break, cur_break);
    }
    let max_level = tb
        .get("motive_level_template", cur_break)
        .and_then(|m| m.as_object())
        .and_then(|o| o.keys().filter_map(|k| k.parse::<u32>().ok()).max())
        .unwrap_or(1);
    if target.level < max_level {
        return reply(1, uniq, cur_break, cur_break);
    }
    let next_break = cur_break + 1;
    // P_MotiveBreakLimitTable rows are BreakLevel -> NeedWorldLevel for leaving
    // that break level, so check the current break level's requirement.
    if ctx.state.world_level_max < tb.motive_break_limit(cur_break) {
        return reply(1, uniq, cur_break, cur_break);
    }
    let Some(row) = tb.motive_break_template(tmpl, cur_break) else {
        return reply(1, uniq, cur_break, cur_break);
    };
    let currency_id = tb.config_str("motive_const", "BreakUpCurrencyID").parse::<u32>().unwrap_or(1);
    let gold = json_u64(row.get("cost_currency"), 0);
    if ctx.state.wallet(currency_id) < gold {
        return reply(1, uniq, cur_break, cur_break);
    }
    let mut cost_items: Vec<(u32, u32)> = Vec::new();
    if let Some(arr) = row.get("cost_items").and_then(|x| x.as_array()) {
        for pair in arr {
            let id = json_u32(pair.get(0), 0);
            let cnt = json_u32(pair.get(1), 0);
            if id != 0 && cnt != 0 {
                if pg::bag_count(ctx.items, id) < cnt {
                    return reply(1, uniq, cur_break, cur_break);
                }
                cost_items.push((id, cnt));
            }
        }
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let mut frames = Vec::new();
    if gold > 0 {
        st.spend_money(currency_id, gold);
        push_money(&mut frames, &st, currency_id);
    }
    let mut changes = Vec::new();
    for &(id, cnt) in &cost_items {
        let have = pg::bag_count(&items, id);
        if have < cnt {
            return reply(1, uniq, cur_break, cur_break);
        }
        let left = have - cnt;
        pg::bag_set_count(&mut items, id, left);
        changes.push((id, left));
    }
    if !changes.is_empty() {
        frames.push(bag_change_frame(38, &changes));
    }
    {
        let tm = st.motive_by_id_mut(uniq).unwrap();
        tm.break_level = next_break;
        let skin_break = tb.config_str("motive_const", "SkinRewardBreakLevel").parse::<u32>().ok();
        if skin_break == Some(next_break) {
            tm.skin_id = json_u32(mcfg.get("break_skin"), 0);
        }
    }
    motive_save_fields(&st, &mut frames, uniq, 38);
    let owner = st.motive_by_id(uniq).map(|m| m.owner).unwrap_or(0);
    if owner != 0 {
        frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[owner]));
    }
    if !commit(ctx, st, items, roster, frames, true) {
        return reply(1, uniq, cur_break, cur_break);
    }
    reply(0, uniq, cur_break, next_break)
}

fn motive_refine(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uniq = field_varint(&f, 1).unwrap_or(0);
    let cost_ids = parse_repeated_u64(&f, 2);
    let reply = |result: u32, uniq: u64, old: u32, new: u32| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uniq);
        put_varint_field(&mut b, 3, old as u64);
        put_varint_field(&mut b, 4, new as u64);
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, uniq, 1, 1) };
    let Some(target) = ctx.state.motive_by_id(uniq).cloned() else { return reply(1, uniq, 1, 1) };
    let Some(mcfg) = tb.motive(target.motive_id) else { return reply(1, uniq, target.refine, target.refine) };
    let rt = json_u32(mcfg.get("refine_template"), 0);
    let max_refine = tb.get("motive_refine_template", rt)
        .and_then(|m| m.as_object())
        .and_then(|o| o.keys().filter_map(|k| k.parse::<u32>().ok()).max())
        .unwrap_or(5);
    if target.refine >= max_refine || cost_ids.is_empty() {
        return reply(1, uniq, target.refine, target.refine);
    }
    let mut seen: Vec<u64> = Vec::new();
    for cid in cost_ids.iter().copied() {
        if cid == uniq || seen.contains(&cid) {
            return reply(1, uniq, target.refine, target.refine);
        }
        let Some(cm) = ctx.state.motive_by_id(cid) else { return reply(1, uniq, target.refine, target.refine) };
        if cm.lock_state || cm.owner != 0 || cm.motive_id != target.motive_id || cm.refine != 1 {
            return reply(1, uniq, target.refine, target.refine);
        }
        seen.push(cid);
    }
    let mut st = ctx.state.clone();
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let mut frames = Vec::new();
    let new_refine = (target.refine + seen.len() as u32).min(max_refine);
    st.motive_by_id_mut(uniq).unwrap().refine = new_refine;
    // Official order: one 20166 update for the refined motive, then a single
    // 20167 removal carrying every consumed duplicate.
    motive_save_fields(&st, &mut frames, uniq, 20);
    for cid in seen {
        st.motives.remove(&cid.to_string());
    }
    frames.push((CMD_SC_MOTIVE_REMOVE_NTF, proto::sc_motive_remove_ntf(20, &cost_ids)));
    if target.owner != 0 {
        frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[target.owner]));
    }
    if !commit(ctx, st, items, roster, frames, false) {
        return reply(1, uniq, target.refine, target.refine);
    }
    reply(0, uniq, target.refine, new_refine)
}

fn motive_decompose(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let ids = parse_repeated_u64(&f, 1);
    let Some(tb) = pg::tables() else { return Vec::new() };
    let reply_err = || -> Vec<u8> { let mut b = Vec::new(); put_varint_field(&mut b, 1, 1); b };
    if ids.is_empty() {
        return reply_err();
    }
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut recycle: Vec<(u32, u32)> = Vec::new();
    let rate = tb.config_str("motive_const", "ExpRecycleRate").parse::<u64>().unwrap_or(0);
    let allowed: Vec<u32> = (1..=4)
        .filter_map(|i| tb.config_str("motive_const", &format!("LevelUpItemID{i}")).parse::<u32>().ok())
        .collect();
    let mut over: u64 = 0;
    for &cid in &ids {
        let Some(m) = ctx.state.motive_by_id(cid) else { return reply_err() };
        if m.owner != 0 || m.lock_state {
            return reply_err();
        }
        let rare = motive_level_rare(tb, m.motive_id);
        over += motive_dup_exp(tb, rare) * rate / 10000;
        st.motives.remove(&cid.to_string());
    }
    let mut sorted = allowed.clone();
    sorted.sort_by_key(|id| std::cmp::Reverse(tb.item_param(*id).first().copied().unwrap_or(0)));
    for id in sorted {
        let per = u64::from(tb.item_param(id).first().copied().unwrap_or(0));
        if per == 0 { continue; }
        let n = (over / per).min(u64::from(u32::MAX)) as u32;
        if n > 0 {
            over -= u64::from(n) * per;
            recycle.push((id, n));
        }
    }
    let mut frames = Vec::new();
    frames.push((CMD_SC_MOTIVE_REMOVE_NTF, proto::sc_motive_remove_ntf(39, &ids)));
    if !recycle.is_empty() {
        pg::grant_items(tb, &mut st, &mut items, &mut roster, &recycle, 39, 2, &mut frames);
    }
    if !commit(ctx, st, items, roster, frames, true) {
        return reply_err();
    }
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_item_id_count(&mut b, 2, &recycle);
    b
}

// ---------------------------------------------------------------------------
// Equipment
// ---------------------------------------------------------------------------

fn equipment_data(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let page = field_varint(&f, 1).unwrap_or(1).max(1) as usize;
    let mut all: Vec<&Equip> = ctx.state.equipment.values().collect();
    all.sort_by_key(|e| e.uid);
    let per = 20usize;
    let page_max = ((all.len() + per - 1) / per).max(1);
    let page = page.min(page_max);
    let mut b = Vec::new();
    put_varint_field(&mut b, 1, 0);
    put_varint_field(&mut b, 2, page as u64);
    put_varint_field(&mut b, 3, page_max as u64);
    for e in all.iter().skip((page - 1) * per).take(per) {
        put_bytes_field_always(&mut b, 4, &proto::prog_equipment_data(e));
    }
    b
}

fn equip_slot(tb: &pg::Tables, tid: u32) -> u32 {
    if let Some(m) = tb.get("equipment_const", "MainEquipmentSlot") {
        let main_slot = json_u32(Some(m), 5);
        if tb.main_equipment(tid).is_some() {
            return main_slot;
        }
    }
    tb.sub_equipment(tid).map(|s| json_u32(s.get("slot"), 0)).unwrap_or(0)
}

fn equipment_wear(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let owner = field_varint(&f, 2).unwrap_or(0);
    let reply = |result: u32, uid: u64, owner: u64, other: u64, other_owner: u64| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uid);
        put_varint_field(&mut b, 3, owner);
        if other != 0 {
            put_varint_field(&mut b, 4, other);
            put_varint_field(&mut b, 5, other_owner);
        }
        b
    };
    let Some(cid) = parse_inst_cid(owner, ctx) else { return reply(1, uid, owner, 0, 0) };
    let Some(tb) = pg::tables() else { return reply(1, uid, owner, 0, 0) };
    let Some(eq) = ctx.state.equip_by_uid(uid).cloned() else { return reply(1, uid, owner, 0, 0) };
    let slot = equip_slot(tb, eq.tid);
    if slot == 0 {
        return reply(1, uid, owner, 0, 0);
    }
    let mut st = ctx.state.clone();
    let items = ctx.items.clone();
    let roster = ctx.roster.clone();
    let mut other_uid = 0u64;
    let mut other_owner = 0u64;
    for e in st.equipment.values_mut() {
        if e.uid != uid && e.owner_uid == owner && equip_slot(tb, e.tid) == slot {
            other_uid = e.uid;
            other_owner = e.owner_uid;
            e.owner_uid = 0;
        }
    }
    let _ = cid;
    st.equip_by_uid_mut(uid).unwrap().owner_uid = owner;
    let mut frames = Vec::new();
    if other_uid != 0 {
        if let Some(o) = st.equip_by_uid(other_uid) {
            frames.push((CMD_SC_EQUIPMENT_ADD_NTF, proto::sc_equipment_add_ntf(&[proto::prog_equipment_data(o)])));
        }
    }
    if let Some(ne) = st.equip_by_uid(uid) {
        frames.push((CMD_SC_EQUIPMENT_ADD_NTF, proto::sc_equipment_add_ntf(&[proto::prog_equipment_data(ne)])));
    }
    frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[owner]));
    if !commit(ctx, st, items, roster, frames, false) {
        return reply(1, uid, owner, 0, 0);
    }
    reply(0, uid, owner, other_uid, other_owner)
}

fn equipment_unwear(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let owner = field_varint(&f, 2).unwrap_or(0);
    let reply = |result: u32, uid: u64, owner: u64| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uid);
        put_varint_field(&mut b, 3, owner);
        b
    };
    let Some(eq) = ctx.state.equip_by_uid(uid).cloned() else { return reply(1, uid, owner) };
    if eq.owner_uid != owner {
        return reply(1, uid, owner);
    }
    let mut st = ctx.state.clone();
    st.equip_by_uid_mut(uid).unwrap().owner_uid = 0;
    let mut frames = Vec::new();
    if let Some(e) = st.equip_by_uid(uid) {
        frames.push((CMD_SC_EQUIPMENT_ADD_NTF, proto::sc_equipment_add_ntf(&[proto::prog_equipment_data(e)])));
    }
    frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[owner]));
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
        return reply(1, uid, owner);
    }
    reply(0, uid, owner)
}

fn equipment_lock(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let lock = field_varint(&f, 2).unwrap_or(0) != 0;
    let reply = |result: u32, uid: u64, lock: bool| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uid);
        put_varint_field(&mut b, 3, u64::from(lock));
        b
    };
    if ctx.state.equip_by_uid(uid).is_none() {
        return reply(1, uid, lock);
    }
    let mut st = ctx.state.clone();
    let mut frames = Vec::new();
    if let Some(e) = st.equip_by_uid_mut(uid) {
        e.is_lock = lock;
        let bytes = proto::prog_equipment_data(e);
        frames.push((CMD_SC_EQUIPMENT_ADD_NTF, proto::sc_equipment_add_ntf(&[bytes])));
    }
    if !commit(ctx, st, ctx.items.clone(), ctx.roster.clone(), frames, false) {
        return reply(1, uid, lock);
    }
    reply(0, uid, lock)
}

fn equipment_refine(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let uid = field_varint(&f, 1).unwrap_or(0);
    let cost_uids = parse_repeated_u64(&f, 2);
    let common_count = field_varint(&f, 3).unwrap_or(0) as u32;
    let reply = |result: u32, uid: u64, refine: &[u32]| -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, result as u64);
        put_varint_field(&mut b, 2, uid);
        for &lv in refine {
            put_varint_field(&mut b, 6, lv as u64);
        }
        b
    };
    let Some(tb) = pg::tables() else { return reply(1, uid, &[0, 0, 0]) };
    let Some(target) = ctx.state.equip_by_uid(uid).cloned() else { return reply(1, uid, &[0, 0, 0]) };
    let is_main = tb.main_equipment(target.tid).is_some();
    let is_sub = tb.sub_equipment(target.tid).is_some();
    if !is_main && !is_sub {
        return reply(1, uid, &target.refine);
    }
    let max_lv = if is_main {
        tb.config_u64("equipment_const", "MainEquipmentRefineLevelMax", 5) as u32
    } else {
        tb.config_u64("equipment_const", "SubEquipmentRefineLevelMax", 5) as u32
    };
    let max_lv = if max_lv == 0 { 5 } else { max_lv };
    let mut cur: Vec<u32> = (0..3).map(|i| target.refine.get(i).copied().unwrap_or(0)).collect();
    if cur.iter().all(|&v| v >= max_lv) {
        return reply(1, uid, &cur);
    }
    let money_type = if is_main {
        tb.config_u64("equipment_const", "MainEquipmentRefineCostMoneyType", 1) as u32
    } else {
        tb.config_u64("equipment_const", "SubEquipmentRefineCostMoneyType", 1) as u32
    };
    let money_cost = if is_main {
        tb.config_u64("equipment_const", "MainEquipmentRefineCostMoneyCount", 50000)
    } else {
        tb.config_u64("equipment_const", "SubEquipmentRefineCostMoneyCount", 10000)
    };
    let item_id = if is_main {
        tb.config_u64("equipment_const", "MainEquipmentRefineCostItemID", 13000001) as u32
    } else {
        tb.config_u64("equipment_const", "SubEquipmentRefineCostItemID", 13000001) as u32
    };
    let count_max = if is_main {
        tb.config_u64("equipment_const", "MainEquipmentRefineCostCountMax", 20) as u32
    } else {
        tb.config_u64("equipment_const", "SubEquipmentRefineCostCountMax", 20) as u32
    };
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let roster = ctx.roster.clone();
    if st.wallet(money_type) < money_cost {
        return reply(1, uid, &cur);
    }
    if cost_uids.is_empty() && common_count == 0 {
        return reply(1, uid, &cur);
    }
    if common_count > count_max || pg::bag_count(&items, item_id) < common_count {
        return reply(1, uid, &cur);
    }
    let mut consumed_equips: Vec<u64> = Vec::new();
    for c in cost_uids.iter().copied() {
        if c == uid || consumed_equips.contains(&c) {
            return reply(1, uid, &cur);
        }
        let Some(ce) = st.equip_by_uid(c).cloned() else { return reply(1, uid, &cur) };
        if ce.tid != target.tid || ce.owner_uid != 0 || ce.is_lock {
            return reply(1, uid, &cur);
        }
        consumed_equips.push(c);
    }
    // Cost model: one duplicate or generic refine item fills the next refine
    // level; both may be combined up to the table's cost ceiling.
    let total_units = consumed_equips.len().saturating_add(common_count as usize);
    if total_units == 0 {
        return reply(1, uid, &cur);
    }
    st.spend_money(money_type, money_cost);
    let mut frames = Vec::new();
    push_money(&mut frames, &st, money_type);
    let mut changes = Vec::new();
    if common_count > 0 {
        let left = pg::bag_count(&items, item_id) - common_count;
        pg::bag_set_count(&mut items, item_id, left);
        changes.push((item_id, left));
    }
    if !changes.is_empty() {
        frames.push(bag_change_frame(59, &changes));
    }
    for c in &consumed_equips {
        st.equipment.remove(&c.to_string());
    }
    if !consumed_equips.is_empty() {
        frames.push((CMD_SC_EQUIPMENT_REMOVE_NTF, proto::sc_equipment_remove_ntf(&consumed_equips)));
    }
    // advance each not-yet-max refine level by up to `total_units` steps
    for lv in cur.iter_mut() {
        let inc = (total_units as u32).min(max_lv.saturating_sub(*lv));
        *lv += inc;
    }
    st.equip_by_uid_mut(uid).unwrap().refine = cur.clone();
    if target.owner_uid != 0 {
        frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[target.owner_uid]));
    }
    if let Some(e) = st.equip_by_uid(uid) {
        frames.push((CMD_SC_EQUIPMENT_ADD_NTF, proto::sc_equipment_add_ntf(&[proto::prog_equipment_data(e)])));
    }
    if !commit(ctx, st, items, roster, frames, true) {
        return reply(1, uid, &target.refine);
    }
    reply(0, uid, &cur)
}

// ---------------------------------------------------------------------------
// GM command (private-server testing / custom items)
// ---------------------------------------------------------------------------

fn gm_command(body: &[u8], ctx: &mut Ctx) -> Vec<u8> {
    let f = parse_fields(body);
    let cmd = field_bytes(&f, 1).map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default();
    let mut params: Vec<String> = Vec::new();
    for fl in &f {
        if let Field::Bytes(2, b) = fl {
            params.push(String::from_utf8_lossy(b).to_string());
        }
    }
    // also accept space-separated tokens in cmd
    let mut toks: Vec<String> = cmd.split_whitespace().map(|s| s.to_string()).collect();
    let name = if toks.is_empty() { cmd.trim().to_string() } else { toks.remove(0) };
    toks.extend(params);
    let p = toks;
    let arg_u32 = |i: usize| -> u32 { p.get(i).and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0) };
    let arg_u64 = |i: usize| -> u64 { p.get(i).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0) };
    let text = |msg: String| -> Vec<u8> {
        let mut b = Vec::new();
        put_bytes_field_always(&mut b, 1, msg.as_bytes());
        b
    };
    let Some(tb) = pg::tables() else { return text("gm: progression tables missing".to_string()) };
    let cmd_name = name.trim_start_matches('/').to_lowercase();
    let mut st = ctx.state.clone();
    let mut items = ctx.items.clone();
    let mut roster = ctx.roster.clone();
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut bag_changed = true;
    let msg: String;
    match cmd_name.as_str() {
        "grant" | "additem" | "giveitem" => {
            let id = arg_u32(0);
            let cnt = arg_u32(1).max(1);
            if id == 0 {
                return text("usage: grant <item_id> <count>".to_string());
            }
            pg::grant_items(tb, &mut st, &mut items, &mut roster, &[(id, cnt)], 1, 2, &mut frames);
            msg = format!("granted item {id} x{cnt}");
        }
        "addmoney" | "givegold" => {
            let mt = arg_u32(0).max(1);
            let cnt = arg_u64(1);
            st.add_money(mt, cnt);
            push_money(&mut frames, &st, mt);
            bag_changed = false;
            msg = format!("added {cnt} to money type {mt}");
        }
        "addequip" | "giveequip" => {
            let tid = arg_u32(0);
            let n = arg_u32(1).max(1);
            let mut elems = Vec::new();
            for _ in 0..n {
                if let Some(uid) = pg::create_equipment(&mut st, tb, tid) {
                    if let Some(e) = st.equip_by_uid(uid) {
                        elems.push(proto::prog_equipment_data(e));
                    }
                }
            }
            if elems.is_empty() {
                return text(format!("unknown equipment tid {tid}"));
            }
            frames.push((CMD_SC_EQUIPMENT_ADD_NTF, proto::sc_equipment_add_ntf(&elems)));
            msg = format!("granted equipment {tid} x{}", elems.len());
        }
        "addmotive" | "givemotive" => {
            let mid = arg_u32(0);
            let n = arg_u32(1).max(1);
            let mut elems = Vec::new();
            for _ in 0..n {
                if let Some(uniq) = pg::create_motive(&mut st, tb, mid) {
                    if let Some(m) = st.motive_by_id(uniq) {
                        elems.push(proto::prog_motive_data(m));
                    }
                }
            }
            if elems.is_empty() {
                return text(format!("unknown motive id {mid}"));
            }
            frames.push((20166, proto::sc_motive_add_ntf(19, &elems)));
            msg = format!("granted motive {mid} x{}", elems.len());
        }
        "setlevel" => {
            let cid = arg_u32(0);
            let lvl = arg_u32(1).max(1);
            let inst = proto::owned_inst_id(cid);
            st.ensure_char(inst);
            st.char_mut(inst).level = lvl;
            if roster.contains(&cid) {
                frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[inst]));
            }
            msg = format!("set character {cid} level {lvl}");
        }
        "setbreak" => {
            let cid = arg_u32(0);
            let br = arg_u32(1);
            let inst = proto::owned_inst_id(cid);
            st.ensure_char(inst);
            st.char_mut(inst).break_level = br;
            frames.extend(attrib_ntf_for_ctx_state(ctx, &st, &[inst]));
            msg = format!("set character {cid} break level {br}");
        }
        "setworld" => {
            let lvl = arg_u32(0).clamp(1, tb.max_world_level());
            if lvl > st.world_level_max {
                st.world_level_max = lvl;
            }
            st.world_level = lvl.min(st.world_level_max);
            msg = format!("set world level {lvl} (max {})", st.world_level_max);
        }
        "setteam" => {
            let lvl = arg_u32(0).max(1);
            st.team_level = lvl;
            msg = format!("set team level {lvl}");
        }
        _ => {
            return text(format!("unknown gm command: {}", name));
        }
    }
    if !commit(ctx, st, items, roster, frames, bag_changed) {
        return text("gm command failed to persist".to_string());
    }
    text(format!("ok: {msg}"))
}

// ---------------------------------------------------------------------------
// Ascension / break regression tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    const TEST_ACCOUNT_SAFE: &str = "w4";

    fn ensure_tables() -> &'static pg::Tables {
        if pg::tables().is_none() {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            assert!(dir.join("progression.json").exists(), "data/progression.json missing");
            assert!(pg::init(&dir), "progression tables failed to load");
        }
        if crate::systems::tables().is_none() {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            assert!(dir.join("gameplay.json").exists(), "data/gameplay.json missing");
            assert!(crate::systems::init(&dir), "gameplay tables failed to load");
        }
        pg::tables().expect("progression tables")
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tinsley_{TEST_ACCOUNT_SAFE}_{tag}_{}_{}",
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
        task_state: Option<crate::tasks::TaskState>,
        engine: Option<crate::tasks::TaskEngine>,
    }

    impl TestEnv {
        fn new(tag: &str, state: State, items: Vec<(u32, u32)>, roster: Vec<u32>) -> Self {
            let dir = temp_dir(tag);
            let account = format!("{TEST_ACCOUNT_SAFE}_{tag}");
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
                task_state: None,
                engine: None,
            }
        }

        fn install_unlock_tables(&self) {
            let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/unlock.json");
            std::fs::copy(src, self.dir.join("unlock.json")).expect("copy unlock.json");
        }

        fn load_task_engine(&mut self) {
            let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
            self.engine = Some(
                crate::tasks::TaskEngine::load(&data).expect("data/tasks.json must load"),
            );
        }

        /// Position the main task cursor on task 11003 so that step 11003222
        /// is either finished (index < step_idx) or merely accepted.
        fn set_step_11003222(&mut self, finished: bool) {
            let engine = self.engine.as_ref().expect("engine loaded");
            let mut ts = crate::tasks::TaskState::start(&engine.tables, 11003)
                .expect("task 11003 exists");
            let pos = engine
                .tables
                .task(11003)
                .unwrap()
                .steps
                .iter()
                .position(|s| s == "11003222")
                .expect("step 11003222 in task 11003");
            ts.step_idx = if finished { pos + 1 } else { pos };
            self.task_state = Some(ts);
        }

        fn send(&mut self, cmd: u32, body: &[u8]) -> (u32, Vec<u8>) {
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
                    task_state: &self.task_state,
                    engine: self.engine.as_ref(),
                    extra: &mut extra,
                };
                handle(cmd, body, &mut ctx).expect("handler returned None")
            };
            self.extra = extra;
            (rcmd, resp)
        }

        fn snapshot(&self) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
            (
                std::fs::read(pg::state_file(&self.dir, &self.account)).ok(),
                std::fs::read(
                    self.dir
                        .join(crate::progress::Progress::file_for(&self.account)),
                )
                .ok(),
            )
        }
    }

    fn motive_state(
        motive_id: u32,
        break_level: u32,
        level: u32,
        world_level_max: u32,
        money: u64,
    ) -> (State, u64, u64) {
        let inst = proto::owned_inst_id(1002);
        let uniq = 8_000_000_000_000_000_022u64;
        let mut st = State::default();
        st.world_level = 1;
        st.world_level_max = world_level_max;
        st.team_level = 1;
        {
            let cs = st.char_mut(inst);
            cs.level = 20;
            cs.break_level = 0;
            cs.motive_uniq_id = uniq;
        }
        st.motives.insert(
            uniq.to_string(),
            Motive {
                uniq_id: uniq,
                motive_id,
                level,
                exp: 0,
                refine: 3,
                break_level,
                lock_state: false,
                claim_time: 0,
                skin_id: 0,
                owner: inst,
            },
        );
        st.set_wallet(1, money);
        (st, inst, uniq)
    }

    fn char_state(break_level: u32, level: u32, world_level_max: u32, money: u64) -> (State, u64) {
        let inst = proto::owned_inst_id(1002);
        let mut st = State::default();
        st.world_level = 1;
        st.world_level_max = world_level_max;
        st.team_level = 1;
        {
            let cs = st.char_mut(inst);
            cs.level = level;
            cs.break_level = break_level;
        }
        st.set_wallet(1, money);
        (st, inst)
    }

    fn id_body(id: u64) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, id);
        b
    }

    fn reply_fields(resp: &[u8]) -> (u64, u64, u64, u64) {
        let f = parse_fields(resp);
        (
            field_varint(&f, 1).unwrap_or(0),
            field_varint(&f, 2).unwrap_or(0),
            field_varint(&f, 3).unwrap_or(0),
            field_varint(&f, 4).unwrap_or(0),
        )
    }

    fn attr_row(rows: &[(u32, u64, u64, u64)], id: u32) -> (u64, u64, u64) {
        rows.iter()
            .find(|r| r.0 == id)
            .map(|r| (r.1, r.2, r.3))
            .unwrap_or_else(|| panic!("missing attr {id}"))
    }

    #[test]
    fn motive_break_at_level_20_with_world_level_1_succeeds_and_persists() {
        let tb = ensure_tables();
        let (st, inst, uniq) = motive_state(12031003, 0, 20, 1, 134_740);
        let mut env = TestEnv::new("motive_ok", st, vec![(11401001, 6)], vec![1002]);
        let before_attrs = pg::attrs_for_inst(tb, &env.state, inst);
        let before_hp = attr_row(&before_attrs, 101);
        let before_atk = attr_row(&before_attrs, 102);

        let (rcmd, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_eq!(rcmd, CMD_SC_MOTIVE_BREAK);
        let (result, ruid, old, new) = reply_fields(&resp);
        assert_eq!(result, 0, "motive break must succeed at world level 1");
        assert_eq!(ruid, uniq);
        assert_eq!(old, 0);
        assert_eq!(new, 1);

        let tm = env.state.motive_by_id(uniq).expect("motive exists");
        assert_eq!(tm.break_level, 1);
        assert_eq!(pg::bag_count(&env.items, 11401001), 2);
        assert_eq!(env.state.wallet(1), 132_740);

        // Persisted account state and bag.
        let loaded = State::load(&env.dir, &env.account).expect("saved state");
        assert_eq!(loaded.motive_by_id(uniq).unwrap().break_level, 1);
        assert_eq!(loaded.wallet(1), 132_740);
        let prog = crate::progress::Progress::load_for(&env.dir, &env.account).expect("saved bag");
        assert_eq!(pg::bag_count(&prog.items, 11401001), 2);

        // Notifications: money, bag, motive update, attribute refresh.
        assert!(env.extra.iter().any(|(c, _)| *c == 20166));
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_ITEM_BAG_CHANGE_NTF));
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_MONEY_UPDATE));
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_OUTSIDE_ATTRIB_NTF));

        // Attributes switch to motive break tier 1 scales at level 20.
        let after_attrs = pg::attrs_for_inst(tb, &env.state, inst);
        let after_hp = attr_row(&after_attrs, 101);
        let after_atk = attr_row(&after_attrs, 102);
        let mcfg = tb.motive(12031003).unwrap();
        let b0 = tb.motive_level_template(0, 20).unwrap();
        let b1 = tb.motive_level_template(1, 20).unwrap();
        let exp_hp = json_u64(mcfg.get("maxhp"), 0)
            * (json_u64(b1.get("MAXHP"), 0) - json_u64(b0.get("MAXHP"), 0));
        let exp_atk = json_u64(mcfg.get("atk"), 0)
            * (json_u64(b1.get("ATK"), 0) - json_u64(b0.get("ATK"), 0));
        assert_eq!(after_hp.0 - before_hp.0, exp_hp);
        assert_eq!(after_atk.0 - before_atk.0, exp_atk);
        assert_eq!(after_atk.1, before_atk.1, "refine multi must be unchanged by break");

        // Duplicate request right after the break (level 20 < break-1 cap 30) is rejected.
        let snap = env.snapshot();
        let (_rcmd, resp2) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp2).0, 0);
        assert!(env.extra.is_empty(), "rejected break must not emit frames");
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 1);
        assert_eq!(pg::bag_count(&env.items, 11401001), 2);
        assert_eq!(env.state.wallet(1), 132_740);
        assert_eq!(env.snapshot(), snap, "rejected duplicate must not mutate saved files");
    }

    #[test]
    fn motive_break_rejections_do_not_mutate_state() {
        ensure_tables();

        // Not at the current break tier's level cap.
        let (st, _, uniq) = motive_state(12031003, 0, 19, 1, 10_000);
        let mut env = TestEnv::new("motive_lowlevel", st, vec![(11401001, 6)], vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 0);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Insufficient material.
        let (st, _, uniq) = motive_state(12031003, 0, 20, 1, 10_000);
        let mut env = TestEnv::new("motive_nomat", st, vec![(11401001, 3)], vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 0);
        assert_eq!(pg::bag_count(&env.items, 11401001), 3);
        assert_eq!(env.state.wallet(1), 10_000);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Insufficient currency.
        let (st, _, uniq) = motive_state(12031003, 0, 20, 1, 1_999);
        let mut env = TestEnv::new("motive_nomoney", st, vec![(11401001, 6)], vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 0);
        assert_eq!(pg::bag_count(&env.items, 11401001), 6);
        assert_eq!(env.state.wallet(1), 1_999);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Leaving break 1 requires world level 2 (table row 1 -> 2); world 1 rejects.
        let (st, _, uniq) = motive_state(12031003, 1, 30, 1, 100_000);
        let mut env = TestEnv::new("motive_world2", st, vec![(11401002, 4)], vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 1);
        assert_eq!(pg::bag_count(&env.items, 11401002), 4);
        assert_eq!(env.state.wallet(1), 100_000);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Max break for template 301 (rows 0..7): break level 7 must reject even
        // though row 7 exists with no cost and no world-level requirement.
        let (st, _, uniq) = motive_state(12031003, 7, 80, 7, 100_000);
        let mut env = TestEnv::new("motive_maxbreak", st, vec![(11401001, 100)], vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 7);
        assert_eq!(pg::bag_count(&env.items, 11401001), 100);
        assert_eq!(env.state.wallet(1), 100_000);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Per-template cap: template 212 has rows 0..6, so break level 6 is max.
        let (st, _, uniq) = motive_state(12042004, 6, 80, 7, 100_000);
        let mut env = TestEnv::new("motive_maxbreak6", st, vec![(11401001, 100)], vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_BREAK, &id_body(uniq));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().break_level, 6);
        assert_eq!(pg::bag_count(&env.items, 11401001), 100);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);
    }

    #[test]
    fn character_break_at_level_20_with_world_level_1_succeeds_and_persists() {
        let tb = ensure_tables();
        let (st, inst) = char_state(0, 20, 1, 10_000);
        let items = vec![
            (11740004, 1),
            (41030001, 3),
            (14020001, 3),
            (11201003, 2),
        ];
        let mut env = TestEnv::new("char_ok", st, items, vec![1002]);
        let before_attrs = pg::attrs_for_inst(tb, &env.state, inst);
        let before_hp = attr_row(&before_attrs, 101);
        let before_atk = attr_row(&before_attrs, 102);
        let before_def = attr_row(&before_attrs, 103);

        let (rcmd, resp) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_eq!(rcmd, CMD_SC_CHARACTER_LEVEL_BREAK);
        let (result, _, _, _) = reply_fields(&resp);
        assert_eq!(result, 0, "character break must succeed at world level 1");
        assert!(field_bytes(&parse_fields(&resp), 2).is_some(), "break reply carries character data");

        let cs = env.state.char_get(inst).expect("character state");
        assert_eq!(cs.break_level, 1);
        for id in [11740004u32, 41030001, 14020001] {
            assert_eq!(pg::bag_count(&env.items, id), 0, "cost item {id} deducted once");
        }
        assert_eq!(pg::bag_count(&env.items, 11201003), 2, "unrelated item untouched");
        assert_eq!(env.state.wallet(1), 4_000);

        // Persisted account state and bag.
        let loaded = State::load(&env.dir, &env.account).expect("saved state");
        assert_eq!(loaded.char_get(inst).unwrap().break_level, 1);
        assert_eq!(loaded.wallet(1), 4_000);
        let prog = crate::progress::Progress::load_for(&env.dir, &env.account).expect("saved bag");
        for id in [11740004u32, 41030001, 14020001] {
            assert_eq!(pg::bag_count(&prog.items, id), 0);
        }
        assert_eq!(pg::bag_count(&prog.items, 11201003), 2);

        // Notifications: money, bag, attribute refresh.
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_ITEM_BAG_CHANGE_NTF));
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_MONEY_UPDATE));
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_OUTSIDE_ATTRIB_NTF));

        // Attributes switch to level_template tier 1 scales at level 20.
        let after_attrs = pg::attrs_for_inst(tb, &env.state, inst);
        let after_hp = attr_row(&after_attrs, 101);
        let after_atk = attr_row(&after_attrs, 102);
        let after_def = attr_row(&after_attrs, 103);
        let dev = tb.develop(1002).unwrap();
        let b0 = tb.level_template(0, 20).unwrap();
        let b1 = tb.level_template(1, 20).unwrap();
        for (id, field, before, after) in [
            (101u32, "MAXHP", before_hp, after_hp),
            (102, "ATK", before_atk, after_atk),
            (103, "DEF", before_def, after_def),
        ] {
            let raw = json_u64(dev.get(field), 0);
            let exp = raw * (json_u64(b1.get(field), 0) - json_u64(b0.get(field), 0));
            assert_eq!(after.0 - before.0, exp, "attr {id} must use break tier 1 scale");
        }

        // Duplicate request at break 1 while level 20 < cap 30 is rejected.
        let snap = env.snapshot();
        let (_rcmd, resp2) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_ne!(reply_fields(&resp2).0, 0);
        assert!(env.extra.is_empty(), "rejected break must not emit frames");
        assert_eq!(env.state.char_get(inst).unwrap().break_level, 1);
        assert_eq!(env.state.wallet(1), 4_000);
        assert_eq!(env.snapshot(), snap);
    }

    #[test]
    fn character_break_rejections_do_not_mutate_state() {
        ensure_tables();

        let full_items = vec![
            (11740004, 10),
            (41030001, 10),
            (14020001, 10),
            (14030001, 10),
        ];

        // Not at current tier level cap.
        let (st, inst) = char_state(0, 19, 1, 100_000);
        let mut env = TestEnv::new("char_lowlevel", st, full_items.clone(), vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().break_level, 0);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Insufficient material.
        let (st, inst) = char_state(0, 20, 1, 100_000);
        let mut env = TestEnv::new(
            "char_nomat",
            st,
            vec![(11740004, 1), (41030001, 2), (14020001, 3)],
            vec![1002],
        );
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().break_level, 0);
        assert_eq!(pg::bag_count(&env.items, 41030001), 2);
        assert_eq!(env.state.wallet(1), 100_000);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Insufficient currency.
        let (st, inst) = char_state(0, 20, 1, 5_999);
        let mut env = TestEnv::new("char_nomoney", st, full_items.clone(), vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().break_level, 0);
        assert_eq!(pg::bag_count(&env.items, 11740004), 10);
        assert_eq!(env.state.wallet(1), 5_999);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Leaving break 1 requires world level 2; world level 1 rejects.
        let (st, inst) = char_state(1, 30, 1, 100_000);
        let mut env = TestEnv::new("char_world2", st, full_items.clone(), vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().break_level, 1);
        assert_eq!(pg::bag_count(&env.items, 11740004), 10);
        assert_eq!(env.state.wallet(1), 100_000);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);

        // Max break is 6 (P_BreakLimitTable max BreakLevel). Break level 6 must
        // reject even though template row 6 exists with empty cost.
        let (st, inst) = char_state(6, 80, 7, 0);
        let mut env = TestEnv::new("char_maxbreak", st, Vec::new(), vec![1002]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_CHARACTER_LEVEL_BREAK, &id_body(inst));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().break_level, 6);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);
    }

    fn shop_buy_body(shop_id: u32, goods: &[(u32, u32)]) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, shop_id as u64);
        for &(gid, num) in goods {
            let mut e = Vec::new();
            put_varint_field(&mut e, 1, gid as u64);
            put_varint_field(&mut e, 2, num as u64);
            put_bytes_field_always(&mut b, 2, &e);
        }
        b
    }

    #[test]
    fn shop_purchase_grants_displayed_item_and_charges_authored_price() {
        let tb = ensure_tables();
        // The client resolves shop 201 (Type=2 Item) through P_ShopGoodsTable
        // and shop 202 (Type=1 Buff) through P_ShopBuffTable. Their goods ids
        // overlap; each purchase must grant the product from its own catalog
        // at that catalog's authored price.
        assert_eq!(tb.shop_kind(201), 2);
        assert_eq!(tb.shop_kind(202), 1);
        assert_eq!(
            json_u32(tb.goods_for_shop(201, 20100001).and_then(|g| g.get("item_id")), 0),
            21207007
        );
        assert_eq!(
            json_u32(tb.goods_for_shop(202, 20100001).and_then(|g| g.get("item_id")), 0),
            21207001
        );
        assert_eq!(
            json_u32(tb.goods_for_shop(202, 20200003).and_then(|g| g.get("item_id")), 0),
            21207012
        );

        let mut st = State::default();
        st.set_wallet(1, 100_000);
        let mut env = TestEnv::new("shop_identity", st, Vec::new(), Vec::new());
        let cases: &[(u32, u32, u32, u64)] = &[
            (201, 20100001, 21207007, 800),
            (201, 20100002, 21207008, 1_600),
            (202, 20100001, 21207001, 1_000),
            (202, 20200003, 21207012, 3_500),
        ];
        let mut wallet = 100_000u64;
        for &(shop, gid, item_id, cost) in cases {
            let (_, resp) = env.send(CMD_CS_SHOP_BUY, &shop_buy_body(shop, &[(gid, 1)]));
            assert_eq!(reply_fields(&resp).0, 0, "shop {shop} goods {gid} must succeed");
            wallet -= cost;
            assert_eq!(env.state.wallet(1), wallet, "shop {shop} goods {gid} price");
            assert_eq!(
                pg::bag_count(&env.items, item_id),
                1,
                "shop {shop} goods {gid} must grant item {item_id}"
            );
        }
        // 10212/10217/award frames should still accompany the committed grants.
        assert!(env.extra.iter().any(|(c, _)| *c == proto::CMD_SC_ITEM_BAG_CHANGE_NTF));
    }

    #[test]
    fn shop_purchase_rejects_goods_from_the_wrong_catalog() {
        let tb = ensure_tables();
        // 20200003 exists only in P_ShopBuffTable (shop 202), never in the
        // Item shop 201 catalog.
        assert!(tb.goods_for_shop(201, 20200003).is_none());
        let mut st = State::default();
        st.set_wallet(1, 10_000);
        let mut env = TestEnv::new("shop_wrongcat", st, Vec::new(), Vec::new());
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_SHOP_BUY, &shop_buy_body(201, &[(20200003, 1)]));
        assert_ne!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.wallet(1), 10_000);
        assert!(env.items.is_empty());
        assert_eq!(env.snapshot(), snap);
    }

    fn motive_equip_body(uniq: u64, inst: u64) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, uniq);
        put_varint_field(&mut b, 2, inst);
        b
    }

    fn empty_char_with_motive(
        cid: u32,
        motive_id: u32,
        uniq: u64,
    ) -> (State, u64, u64) {
        let inst = proto::owned_inst_id(cid);
        let mut st = State::default();
        st.motives.insert(
            uniq.to_string(),
            Motive {
                uniq_id: uniq,
                motive_id,
                level: 1,
                exp: 0,
                refine: 0,
                break_level: 0,
                lock_state: false,
                claim_time: 0,
                skin_id: 0,
                owner: 0,
            },
        );
        (st, inst, uniq)
    }

    #[test]
    fn newly_obtained_character_first_time_motive_equip_succeeds() {
        ensure_tables();
        // tester4 char 1008 (identity 3, no prior motive record/slot) with
        // 12033003 (Identity 3, MotiveType Normal=1): previously rejected
        // because the server compared identity 3 against MotiveType 1.
        let uniq = 8_000_000_000_000_000_013u64;
        let (st, inst, uniq) = empty_char_with_motive(1008, 12033003, uniq);
        assert!(st.char_get(inst).is_none(), "new character starts with no state");
        let mut env = TestEnv::new("motive_new1008", st, Vec::new(), vec![1008]);
        let (_, resp) = env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq, inst));
        assert_eq!(reply_fields(&resp).0, 0, "first-time motive equip must succeed");
        assert_eq!(reply_fields(&resp).1, uniq);
        assert_eq!(reply_fields(&resp).2, inst);
        assert_eq!(env.state.char_get(inst).unwrap().motive_uniq_id, uniq);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().owner, inst);
        assert!(env.extra.iter().any(|(c, _)| *c == 20166), "motive update frame");
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.char_get(inst).unwrap().motive_uniq_id, uniq);
        assert_eq!(loaded.motive_by_id(uniq).unwrap().owner, inst);
    }

    #[test]
    fn existing_character_with_empty_motive_slot_first_time_equip_succeeds() {
        ensure_tables();
        // tester4 char 1006 (identity 2) had char state but motive_uniq_id=0;
        // 12032003 has Identity 2. Previously rejected like 1008.
        let uniq = 8_000_000_000_000_000_003u64;
        let (mut st, inst, uniq) = empty_char_with_motive(1006, 12032003, uniq);
        st.ensure_char(inst);
        assert_eq!(st.char_get(inst).unwrap().motive_uniq_id, 0);
        let mut env = TestEnv::new("motive_exist1006", st, Vec::new(), vec![1006]);
        let (_, resp) = env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq, inst));
        assert_eq!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().motive_uniq_id, uniq);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().owner, inst);
    }

    #[test]
    fn motive_equip_rejects_identity_mismatch_without_mutation() {
        ensure_tables();
        let uniq = 8_000_000_000_000_000_013u64;
        // 12031001 has Identity 1; char 1008 is identity 3.
        let (st, inst, uniq) = empty_char_with_motive(1008, 12031001, uniq);
        let mut env = TestEnv::new("motive_mismatch", st, Vec::new(), vec![1008]);
        let snap = env.snapshot();
        let (_, resp) = env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq, inst));
        assert_ne!(reply_fields(&resp).0, 0);
        assert!(env.state.char_get(inst).map(|c| c.motive_uniq_id).unwrap_or(0) == 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().owner, 0);
        assert!(env.extra.is_empty());
        assert_eq!(env.snapshot(), snap);
    }

    #[test]
    fn motive_equip_unequip_replace_and_transfer_persist() {
        ensure_tables();
        let uniq = 8_000_000_000_000_000_013u64;
        let uniq2 = 8_000_000_000_000_000_023u64;
        let (mut st, inst, uniq) = empty_char_with_motive(1008, 12033003, uniq);
        let inst2 = proto::owned_inst_id(1010);
        st.motives.insert(
            uniq2.to_string(),
            Motive { uniq_id: uniq2, motive_id: 12033002, level: 1, exp: 0, refine: 0, break_level: 0, lock_state: false, claim_time: 0, skin_id: 0, owner: 0 },
        );
        // Two compatible identity-3 characters.
        let mut env = TestEnv::new("motive_cycle", st, Vec::new(), vec![1008, 1010]);
        let (_, resp) = env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq, inst));
        assert_eq!(reply_fields(&resp).0, 0);
        // Unequip clears both sides.
        let (_, resp) = env.send(CMD_CS_MOTIVE_UNEQUIP, &motive_equip_body(uniq, inst));
        assert_eq!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().owner, 0);
        assert_eq!(env.state.char_get(inst).unwrap().motive_uniq_id, 0);
        // Equip, then replace with another compatible motive on the same char.
        assert_eq!(reply_fields(&env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq, inst)).1).0, 0);
        assert_eq!(reply_fields(&env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq2, inst)).1).0, 0);
        assert_eq!(env.state.char_get(inst).unwrap().motive_uniq_id, uniq2);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().owner, 0);
        assert_eq!(env.state.motive_by_id(uniq2).unwrap().owner, inst);
        // Transfer to the other compatible character.
        assert_eq!(reply_fields(&env.send(CMD_CS_MOTIVE_EQUIP, &motive_equip_body(uniq, inst2)).1).0, 0);
        assert_eq!(env.state.char_get(inst2).unwrap().motive_uniq_id, uniq);
        assert_eq!(env.state.motive_by_id(uniq).unwrap().owner, inst2);
        assert_eq!(env.state.motive_by_id(uniq2).unwrap().owner, inst);
        let loaded = State::load(&env.dir, &env.account).expect("persisted");
        assert_eq!(loaded.motive_by_id(uniq).unwrap().owner, inst2);
        assert_eq!(loaded.motive_by_id(uniq2).unwrap().owner, inst);
    }

    #[test]
    fn newly_obtained_character_first_time_equipment_wear_and_unwear_succeeds() {
        ensure_tables();
        // Audit of first-time equipment initialization for newly obtained
        // characters with no prior equipment state: main equipment 72205045
        // and sub equipment 71201011 can be worn directly by char 1008.
        let inst = proto::owned_inst_id(1008);
        let main_uid = 9_000_000_000_000_000_001u64;
        let sub_uid = 9_000_000_000_000_000_002u64;
        let mut st = State::default();
        st.equipment.insert(
            main_uid.to_string(),
            Equip { uid: main_uid, tid: 72205045, owner_uid: 0, is_lock: false, refine: vec![0, 0, 0], ..Default::default() },
        );
        st.equipment.insert(
            sub_uid.to_string(),
            Equip { uid: sub_uid, tid: 71201011, owner_uid: 0, is_lock: false, refine: vec![0], ..Default::default() },
        );
        assert!(st.char_get(inst).is_none());
        let mut env = TestEnv::new("equip_new1008", st, Vec::new(), vec![1008]);
        for uid in [main_uid, sub_uid] {
            let mut body = Vec::new();
            put_varint_field(&mut body, 1, uid);
            put_varint_field(&mut body, 2, inst);
            let (_, resp) = env.send(22002, &body);
            assert_eq!(reply_fields(&resp).0, 0, "first-time wear {uid} must succeed");
            assert_eq!(env.state.equip_by_uid(uid).unwrap().owner_uid, inst);
        }
        // Unwear and re-wear remain symmetric.
        for uid in [main_uid, sub_uid] {
            let mut body = Vec::new();
            put_varint_field(&mut body, 1, uid);
            put_varint_field(&mut body, 2, inst);
            let (_, resp) = env.send(22004, &body);
            assert_eq!(reply_fields(&resp).0, 0, "unwear {uid} must succeed");
            assert_eq!(env.state.equip_by_uid(uid).unwrap().owner_uid, 0);
        }
        let loaded = State::load(&env.dir, &env.account).expect("persisted");
        assert_eq!(loaded.equip_by_uid(main_uid).unwrap().owner_uid, 0);
        assert_eq!(loaded.equip_by_uid(sub_uid).unwrap().owner_uid, 0);
    }

    // -----------------------------------------------------------------------
    // Vitality / resource transaction regression tests
    // -----------------------------------------------------------------------

    const REWARD_PARAM: u32 = 203061;

    fn stamina_cfg() -> pg::StaminaConfig {
        pg::stamina_config().expect("p_serverglobalconfig stamina constants")
    }

    fn business_reward_body(param: u32, method: Option<u32>) -> Vec<u8> {
        let mut b = Vec::new();
        if let Some(m) = method {
            put_varint_field(&mut b, 1, m as u64);
        }
        let mut id = Vec::new();
        put_varint_field(&mut id, 1, 1); // business_type 1
        put_varint_field(&mut id, 2, param as u64);
        put_bytes_field_always(&mut b, 2, &id);
        b
    }

    fn reward_state(stamina: Option<u32>, cleared: u32) -> State {
        let mut st = State::default();
        st.stamina = stamina;
        st.dungeon.finish_counts.insert(REWARD_PARAM.to_string(), cleared);
        st
    }

    fn reward_reply(resp: &[u8]) -> (u32, Vec<(u32, u32)>, Vec<(u32, u32)>) {
        let f = parse_fields(resp);
        let result = field_varint(&f, 1).unwrap_or(0) as u32;
        let items = |field: u32| -> Vec<(u32, u32)> {
            f.iter()
                .filter_map(|fl| match fl {
                    Field::Bytes(n, b) if *n == field => {
                        let e = parse_fields(b);
                        Some((
                            field_varint(&e, 1).unwrap_or(0) as u32,
                            field_varint(&e, 2).unwrap_or(0) as u32,
                        ))
                    }
                    _ => None,
                })
                .collect()
        };
        (result, items(4), items(5))
    }

    fn attr_updates(env: &TestEnv) -> Vec<(u32, u64, bool)> {
        let mut out = Vec::new();
        for (cmd, body) in &env.extra {
            if *cmd != proto::CMD_SC_PLAYER_ATTR_UPDATE_NTF {
                continue;
            }
            for fl in parse_fields(body) {
                if let Field::Bytes(1, b) = fl {
                    let af = parse_fields(b);
                    let ty = field_varint(&af, 1).unwrap_or(0) as u32;
                    if let Some(v) = field_varint(&af, 3) {
                        out.push((ty, v, false));
                    } else if let Some(v) = field_varint(&af, 4) {
                        out.push((ty, v, true));
                    }
                }
            }
        }
        out
    }

    fn copy_reward_data(env: &TestEnv) {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        for name in ["drops.json", "business_rewards.json"] {
            std::fs::copy(src.join(name), env.dir.join(name)).unwrap();
        }
    }

    fn sorted(mut items: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
        items.sort();
        items
    }

    fn expected_rewards() -> Vec<(u32, u32)> {
        sorted(vec![(770004, 150), (1, 1600), (11406001, 17)])
    }

    #[test]
    fn business_reward_base_deducts_cost_grants_rewards_and_persists() {
        ensure_tables();
        let cfg = stamina_cfg();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("reward_base", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let before = now_ms();
        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        let after = now_ms();
        assert_eq!(rcmd, 22601);
        let (result, items, extra) = reward_reply(&resp);
        assert_eq!(result, 0, "base claim must succeed");
        assert_eq!(sorted(items), expected_rewards());
        assert!(extra.is_empty(), "base claim has no extra list");
        assert_eq!(env.state.stamina, Some(210), "base cost 30 deducted once");
        let ft = env.state.stamina_fulltime_ms;
        assert!(ft >= before + 30 * cfg.regen_interval_ms);
        assert!(ft <= after + 30 * cfg.regen_interval_ms);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), Some(&1));
        assert_eq!(
            env.state.activity.daily.progress.get("22"),
            Some(&30),
            "daily StaminaCost advances by the actual 30 Vitality debit"
        );
        assert_eq!(pg::bag_count(&env.items, 11406001), 17);
        assert_eq!(env.state.wallet(1), 1600);

        let updates = attr_updates(&env);
        assert_eq!(updates, vec![(3, 210, false), (4, ft, true)]);
        assert_eq!(
            env.extra
                .iter()
                .filter(|(c, _)| *c == proto::CMD_SC_PLAYER_ATTR_UPDATE_NTF)
                .count(),
            1,
            "one 10205 notification carries attr3 and attr4"
        );

        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.stamina, Some(210));
        assert_eq!(loaded.stamina_fulltime_ms, ft);
        assert_eq!(loaded.dungeon.rewards_claimed.get("203061"), Some(&1));
        assert_eq!(
            loaded.activity.daily.progress.get("22"),
            Some(&30),
            "daily StaminaCost persists with the claim"
        );
        let prog = crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&prog.items, 11406001), 17);
    }

    #[test]
    fn business_reward_multi_method_deducts_60_and_pays_base_plus_extra() {
        ensure_tables();
        let cfg = stamina_cfg();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("reward_multi", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let before = now_ms();
        let (_, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, Some(1)));
        let after = now_ms();
        let (result, items, extra) = reward_reply(&resp);
        assert_eq!(result, 0);
        assert_eq!(sorted(items.clone()), expected_rewards());
        assert_eq!(extra, items, "method 1 replies carry identical items+extra_items");
        assert_eq!(env.state.stamina, Some(180), "multi cost 60 deducted once");
        let ft = env.state.stamina_fulltime_ms;
        assert!(ft >= before + 60 * cfg.regen_interval_ms);
        assert!(ft <= after + 60 * cfg.regen_interval_ms);
        assert_eq!(pg::bag_count(&env.items, 11406001), 34);
        assert_eq!(env.state.wallet(1), 3200);
        assert_eq!(
            env.state.activity.daily.progress.get("22"),
            Some(&60),
            "multi StaminaCost credits the actual 60 Vitality debit"
        );
        assert_eq!(attr_updates(&env), vec![(3, 180, false), (4, ft, true)]);
    }

    #[test]
    fn business_reward_insufficient_stamina_rejects_without_mutation() {
        ensure_tables();
        let cases: &[(&str, Option<u32>, Option<u32>)] = &[
            ("insuf_base_29", Some(29), None),
            ("insuf_multi_59", Some(59), Some(1)),
            ("insuf_zero", Some(0), None),
        ];
        for &(tag, stamina, method) in cases {
            let st = reward_state(stamina, 1);
            let mut env = TestEnv::new(tag, st, vec![(11406001, 5)], vec![1002]);
            copy_reward_data(&env);
            let snap = env.snapshot();
            let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, method));
            assert_eq!(rcmd, 22601);
            assert_eq!(reward_reply(&resp).0, 5, "{tag} must report insufficient Vitality");
            assert!(env.extra.is_empty(), "{tag} rejection emits no frames");
            assert_eq!(env.state.stamina, stamina);
            assert_eq!(env.state.stamina_fulltime_ms, 0);
            assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), None);
            assert_eq!(env.items, vec![(11406001, 5)]);
            assert_eq!(env.state.wallet(1), 0);
            assert_eq!(
                env.state.activity.daily.progress.get("22"),
                None,
                "{tag} must not credit StaminaCost without a debit"
            );
            assert_eq!(env.snapshot(), snap, "{tag} rejection must not write files");
            let loaded = State::load(&env.dir, &env.account).unwrap();
            assert_eq!(loaded.stamina, stamina);
            assert_eq!(loaded.stamina_fulltime_ms, 0);
            assert_eq!(loaded.activity.daily.progress.get("22"), None);
        }
    }

    #[test]
    fn business_reward_claim_once_rejects_duplicate_without_second_deduction() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("reward_once", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let (_, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(reward_reply(&resp).0, 0);
        let stamina = env.state.stamina;
        let ft = env.state.stamina_fulltime_ms;
        let snap = env.snapshot();
        let (_, resp2) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(reward_reply(&resp2).0, 3, "already claimed clear is rejected");
        assert!(env.extra.is_empty());
        assert_eq!(env.state.stamina, stamina);
        assert_eq!(env.state.stamina_fulltime_ms, ft);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), Some(&1));
        assert_eq!(pg::bag_count(&env.items, 11406001), 17);
        assert_eq!(env.state.wallet(1), 1600);
        assert_eq!(
            env.state.activity.daily.progress.get("22"),
            Some(&30),
            "duplicate claim must not credit StaminaCost again"
        );
        assert_eq!(env.snapshot(), snap);
    }

    #[test]
    fn existing_account_without_stamina_uses_240_display_and_deducts_on_claim() {
        ensure_tables();
        let cfg = stamina_cfg();
        let st = reward_state(None, 1);
        let mut env = TestEnv::new("reward_legacy", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let now = now_ms();
        assert_eq!(env.state.stamina_at(now, Some(&cfg)), (240, 0));
        assert!(env.state.stamina.is_none(), "legacy account stays None until a mutation");
        let before = now_ms();
        let (_, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        let after = now_ms();
        assert_eq!(reward_reply(&resp).0, 0);
        assert_eq!(env.state.stamina, Some(210));
        let ft = env.state.stamina_fulltime_ms;
        assert!(ft >= before + 30 * cfg.regen_interval_ms);
        assert!(ft <= after + 30 * cfg.regen_interval_ms);
        assert_eq!(attr_updates(&env), vec![(3, 210, false), (4, ft, true)]);
        assert_eq!(pg::bag_count(&env.items, 11406001), 17);
        assert_eq!(env.state.wallet(1), 1600);
    }

    #[test]
    fn existing_account_save_without_stamina_keys_loads_unmodified() {
        ensure_tables();
        let cfg = stamina_cfg();
        let st = reward_state(None, 1);
        let env = TestEnv::new("legacy_load", st, Vec::new(), vec![1002]);
        let path = pg::state_file(&env.dir, &env.account);
        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        {
            let obj = v.as_object_mut().unwrap();
            obj.remove("stamina");
            obj.remove("stamina_fulltime_ms");
        }
        std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
        let before_bytes = std::fs::read(&path).unwrap();
        let loaded = State::load(&env.dir, &env.account).expect("legacy save loads");
        assert!(loaded.stamina.is_none());
        assert_eq!(loaded.stamina_fulltime_ms, 0);
        assert_eq!(loaded.stamina_at(99_999, Some(&cfg)), (240, 0));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before_bytes,
            "load/display must not rewrite legacy save"
        );
    }

    #[test]
    fn business_reward_persists_across_reconnect_and_allows_next_clear_claim() {
        ensure_tables();
        let cfg = stamina_cfg();
        let st = reward_state(Some(240), 2);
        let mut env = TestEnv::new("reconnect1", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let (_, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(reward_reply(&resp).0, 0);
        assert_eq!(env.state.stamina, Some(210));
        let ft1 = env.state.stamina_fulltime_ms;

        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.stamina, Some(210));
        assert_eq!(loaded.stamina_fulltime_ms, ft1);
        let prog = crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&prog.items, 11406001), 17);

        // Reconnect with reloaded state/bag; the second clear claim continues
        // from the persisted 210 and extends fulltime by 30*interval.
        let mut env2 = TestEnv::new("reconnect2", loaded, prog.items, env.roster.clone());
        copy_reward_data(&env2);
        let (_, resp2) = env2.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(reward_reply(&resp2).0, 0);
        assert_eq!(env2.state.stamina, Some(180));
        assert_eq!(env2.state.stamina_fulltime_ms, ft1 + 30 * cfg.regen_interval_ms);
        assert_eq!(env2.state.dungeon.rewards_claimed.get("203061"), Some(&2));
        assert_eq!(pg::bag_count(&env2.items, 11406001), 34);
        assert_eq!(env2.state.wallet(1), 3200);

        let snap = env2.snapshot();
        let (_, resp3) = env2.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(reward_reply(&resp3).0, 3);
        assert_eq!(env2.state.stamina, Some(180));
        assert_eq!(env2.snapshot(), snap);
    }

    #[test]
    fn commit_failure_rolls_back_bag_and_state_without_emitting_frames() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("reward_rollback", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let roster_path = pg::roster_file(&env.dir, &env.account);
        std::fs::remove_file(&roster_path).unwrap();
        std::fs::create_dir(&roster_path).unwrap();
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let state_snap = std::fs::read(&state_path).unwrap();
        let progress_snap = std::fs::read(&progress_path).ok();

        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(rcmd, 22601);
        assert_eq!(reward_reply(&resp).0, 1, "commit failure returns generic failure");
        assert!(env.extra.is_empty(), "failed commit must not emit 10205/reward frames");
        assert_eq!(env.state.stamina, Some(240));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(pg::bag_count(&env.items, 11406001), 0);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), None);
        assert!(
            env.state.activity.daily.progress.get("22").is_none(),
            "failed commit must not leave daily StaminaCost progress"
        );
        assert!(env.state.activity.daily.progress.get("113").is_none());
        assert_eq!(std::fs::read(&state_path).unwrap(), state_snap);
        assert_eq!(std::fs::read(&progress_path).ok(), progress_snap);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn commit_failure_on_state_save_restores_bag_and_skips_daily_progress() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("reward_state_fail", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let roster_path = pg::roster_file(&env.dir, &env.account);
        let progress_before = std::fs::read(&progress_path).ok();
        let roster_before = std::fs::read(&roster_path).ok();
        // Make the final state write fail after bag and roster succeed.
        std::fs::remove_file(&state_path).unwrap();
        std::fs::create_dir(&state_path).unwrap();

        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(rcmd, 22601);
        assert_eq!(reward_reply(&resp).0, 1, "state save failure returns generic failure");
        assert!(env.extra.is_empty(), "failed commit must not emit frames");
        assert_eq!(env.state.stamina, Some(240));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(pg::bag_count(&env.items, 11406001), 0);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), None);
        assert!(env.state.activity.daily.progress.get("22").is_none());
        assert!(env.state.activity.daily.progress.get("113").is_none());
        assert_eq!(std::fs::read(&progress_path).ok(), progress_before);
        assert_eq!(std::fs::read(&roster_path).ok(), roster_before);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    const ITEM_VITALITY: u32 = 770003;
    const ITEM_VITALITY_60: u32 = 21308001;

    fn item_use_body(iid: u32, num: u64) -> Vec<u8> {
        let mut b = Vec::new();
        put_varint_field(&mut b, 1, iid as u64);
        put_varint_field(&mut b, 2, num);
        b
    }

    fn item_use_reply(resp: &[u8]) -> (u32, u32, u32, u32) {
        let f = parse_fields(resp);
        (
            field_varint(&f, 1).unwrap_or(0) as u32,
            field_varint(&f, 2).unwrap_or(0) as u32,
            field_varint(&f, 3).unwrap_or(0) as u32,
            field_varint(&f, 4).unwrap_or(0) as u32,
        )
    }

    fn bag_change_frames(env: &TestEnv) -> Vec<(u32, Vec<(u32, u32)>)> {
        let mut out = Vec::new();
        for (cmd, body) in &env.extra {
            if *cmd != proto::CMD_SC_ITEM_BAG_CHANGE_NTF {
                continue;
            }
            let f = parse_fields(body);
            let reason = field_varint(&f, 1).unwrap_or(0) as u32;
            let mut changes = Vec::new();
            for fl in f {
                if let Field::Bytes(2, b) = fl {
                    let e = parse_fields(&b);
                    changes.push((
                        field_varint(&e, 1).unwrap_or(0) as u32,
                        field_varint(&e, 2).unwrap_or(0) as u32,
                    ));
                }
            }
            out.push((reason, changes));
        }
        out
    }

    #[test]
    fn item_use_vitality_restores_authored_amount_and_persists() {
        ensure_tables();
        let mut st = State::default();
        st.stamina = Some(240);
        let mut env = TestEnv::new(
            "vitality_use",
            st,
            vec![
                (ITEM_VITALITY, 5),
                (ITEM_VITALITY_60, 2),
                (11201003, 1),
            ],
            Vec::new(),
        );

        // 770003 restores Param[1]=1 each: item_num=3 -> +3 exactly.
        let (rcmd, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 3));
        assert_eq!(rcmd, 10214);
        assert_eq!(item_use_reply(&resp), (0, ITEM_VITALITY, 3, 3));
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY), 2);
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY_60), 2);
        assert_eq!(pg::bag_count(&env.items, 11201003), 1);
        assert_eq!(env.state.stamina, Some(243));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(attr_updates(&env), vec![(3, 243, false), (4, 0, true)]);
        assert_eq!(
            bag_change_frames(&env),
            vec![(3, vec![(ITEM_VITALITY, 2)])]
        );
        assert_eq!(
            env.state.activity.daily.progress.get("26"),
            Some(&3),
            "successful manual uses advance the consumable-use mission"
        );
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(
            (loaded.stamina, loaded.stamina_fulltime_ms),
            (Some(243), 0)
        );
        assert_eq!(loaded.activity.daily.progress.get("26"), Some(&3));
        let prog =
            crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&prog.items, ITEM_VITALITY), 2);

        // 21308001 restores 60 each: item_num=2 -> +120, stack removed at 0.
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY_60, 2));
        assert_eq!(item_use_reply(&resp), (0, ITEM_VITALITY_60, 2, 2));
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY_60), 0);
        assert_eq!(env.state.stamina, Some(363));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(attr_updates(&env), vec![(3, 363, false), (4, 0, true)]);
        assert_eq!(
            bag_change_frames(&env),
            vec![(3, vec![(ITEM_VITALITY_60, 0)])]
        );
        assert_eq!(env.state.activity.daily.progress.get("26"), Some(&5));
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.stamina, Some(363));
        let prog =
            crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&prog.items, ITEM_VITALITY_60), 0);
        assert_eq!(pg::bag_count(&prog.items, 11201003), 1);
    }

    #[test]
    fn item_use_vitality_enforces_total_cap_without_mutation() {
        ensure_tables();
        let mut st = State::default();
        st.stamina = Some(9996);
        let mut env = TestEnv::new(
            "vitality_cap",
            st,
            vec![(ITEM_VITALITY, 5), (ITEM_VITALITY_60, 2)],
            Vec::new(),
        );

        // 9996 + 60 > 9999: reject before consuming or writing anything.
        let snap = env.snapshot();
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY_60, 1));
        assert_eq!(item_use_reply(&resp), (1, ITEM_VITALITY_60, 0, 1));
        assert!(env.extra.is_empty());
        assert_eq!(
            (env.state.stamina, env.state.stamina_fulltime_ms),
            (Some(9996), 0)
        );
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY_60), 2);
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY), 5);
        assert_eq!(env.snapshot(), snap);

        // Exact boundary allowed: 9996 -> 9997 -> 9999.
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 1));
        assert_eq!(item_use_reply(&resp), (0, ITEM_VITALITY, 1, 1));
        assert_eq!(env.state.stamina, Some(9997));
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 2));
        assert_eq!(item_use_reply(&resp), (0, ITEM_VITALITY, 2, 2));
        assert_eq!(env.state.stamina, Some(9999));
        assert_eq!(env.state.stamina_fulltime_ms, 0);

        // 9999 + 1 exceeds the authored total cap and must not debit the bag.
        let snap = env.snapshot();
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 1));
        assert_eq!(item_use_reply(&resp), (1, ITEM_VITALITY, 0, 1));
        assert!(env.extra.is_empty());
        assert_eq!(env.state.stamina, Some(9999));
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY), 2);
        assert_eq!(env.snapshot(), snap);
        let loaded = State::load(&env.dir, &env.account).unwrap();
        assert_eq!(loaded.stamina, Some(9999));
    }

    #[test]
    fn item_use_vitality_enforces_authored_use_limit_without_mutation() {
        ensure_tables();
        let mut st = State::default();
        st.stamina = Some(100);
        let mut env = TestEnv::new(
            "vitality_use_limit",
            st,
            vec![(ITEM_VITALITY_60, 100)],
            Vec::new(),
        );
        let snap = env.snapshot();

        // 21308001 UseLimit=99: count 100 rejected before any debit/grant.
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY_60, 100));
        assert_eq!(item_use_reply(&resp), (1, ITEM_VITALITY_60, 0, 100));
        assert!(env.extra.is_empty());
        assert_eq!(env.state.stamina, Some(100));
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY_60), 100);
        assert_eq!(env.snapshot(), snap);

        // Exactly UseLimit allowed: 100 + 99*60 = 6040, above natural cap so
        // attr4 clears; stack count/debit and persistence match the request.
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY_60, 99));
        assert_eq!(item_use_reply(&resp), (0, ITEM_VITALITY_60, 99, 99));
        assert_eq!(env.state.stamina, Some(100 + 99 * 60));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(
            attr_updates(&env),
            vec![(3, 100 + 99 * 60, false), (4, 0, true)]
        );
        assert_eq!(
            bag_change_frames(&env),
            vec![(3, vec![(ITEM_VITALITY_60, 1)])]
        );
        assert_eq!(env.state.activity.daily.progress.get("26"), Some(&99));
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(
            (loaded.stamina, loaded.stamina_fulltime_ms),
            (Some(100 + 99 * 60), 0)
        );
        let prog =
            crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&prog.items, ITEM_VITALITY_60), 1);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn item_use_vitality_rejects_wire_count_overflow_and_zero_without_mutation() {
        ensure_tables();
        let mut st = State::default();
        st.stamina = Some(100);
        let mut env = TestEnv::new(
            "vitality_overflow",
            st,
            vec![(ITEM_VITALITY, 2)],
            Vec::new(),
        );
        let snap = env.snapshot();

        // item_num = 2^32 + 1 would truncate to 1 if parsed as u32; reject.
        // 770003 UseLimit=0 means no per-use cap, so this exercises the wire
        // range guard rather than the UseLimit guard.
        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, (1u64 << 32) + 1));
        assert_eq!(item_use_reply(&resp), (1, ITEM_VITALITY, 0, u32::MAX));
        assert!(env.extra.is_empty());

        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 0));
        assert_eq!(item_use_reply(&resp), (1, ITEM_VITALITY, 0, 0));
        assert!(env.extra.is_empty());

        assert_eq!(env.state.stamina, Some(100));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY), 2);
        assert_eq!(env.snapshot(), snap);
    }

    #[test]
    fn item_use_vitality_below_cap_moves_regen_anchor_earlier() {
        ensure_tables();
        let cfg = stamina_cfg();
        let interval = cfg.regen_interval_ms;
        let now = now_ms();
        let mut st = State::default();
        st.stamina = Some(210);
        st.stamina_fulltime_ms = now + 30 * interval;
        let mut env = TestEnv::new("vitality_anchor", st, vec![(ITEM_VITALITY, 1)], Vec::new());

        let (_, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 1));
        assert_eq!(item_use_reply(&resp), (0, ITEM_VITALITY, 1, 1));
        assert_eq!(env.state.stamina, Some(211));
        // Derived below-cap timer: anchor moves earlier by one interval
        // (240 - 211 = 29 remaining ticks).
        let expected_ft = now + 29 * interval;
        assert_eq!(env.state.stamina_fulltime_ms, expected_ft);
        assert_eq!(
            attr_updates(&env),
            vec![(3, 211, false), (4, expected_ft, true)]
        );
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(
            (loaded.stamina, loaded.stamina_fulltime_ms),
            (Some(211), expected_ft)
        );
    }

    #[test]
    fn item_use_vitality_commit_failure_rolls_back_bag_and_state() {
        ensure_tables();
        let mut st = State::default();
        st.stamina = Some(240);
        let mut env = TestEnv::new(
            "vitality_rollback",
            st,
            vec![(ITEM_VITALITY, 3), (11201003, 1)],
            vec![1002],
        );
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let roster_path = pg::roster_file(&env.dir, &env.account);
        let progress_before = std::fs::read(&progress_path).ok();
        let roster_before = std::fs::read(&roster_path).ok();
        // Make the final state write fail after bag and roster succeed.
        std::fs::remove_file(&state_path).unwrap();
        std::fs::create_dir(&state_path).unwrap();

        let (rcmd, resp) = env.send(10213, &item_use_body(ITEM_VITALITY, 2));
        assert_eq!(rcmd, 10214);
        assert_eq!(item_use_reply(&resp), (1, ITEM_VITALITY, 0, 2));
        assert!(env.extra.is_empty(), "failed commit must not emit frames");
        assert_eq!(
            (env.state.stamina, env.state.stamina_fulltime_ms),
            (Some(240), 0)
        );
        assert_eq!(pg::bag_count(&env.items, ITEM_VITALITY), 3);
        assert_eq!(pg::bag_count(&env.items, 11201003), 1);
        assert!(env.state.activity.daily.progress.get("26").is_none());
        assert_eq!(std::fs::read(&progress_path).ok(), progress_before);
        assert_eq!(std::fs::read(&roster_path).ok(), roster_before);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    struct CommitHookGuard;

    impl CommitHookGuard {
        fn new() -> Self {
            super::COMMIT_TEST_HOOK.with(|cell| *cell.borrow_mut() = None);
            CommitHookGuard
        }

        fn set(&self, hook: impl FnMut(&str) -> bool + 'static) {
            super::COMMIT_TEST_HOOK.with(|cell| *cell.borrow_mut() = Some(Box::new(hook)));
        }
    }

    impl Drop for CommitHookGuard {
        fn drop(&mut self) {
            super::COMMIT_TEST_HOOK.with(|cell| *cell.borrow_mut() = None);
        }
    }

    fn bak_path(path: &std::path::Path) -> PathBuf {
        path.with_extension("json.bak")
    }

    // The tests below cover the narrow ordinary-error rollback rule only:
    // restore earlier successful writes only if their bytes are unchanged;
    // never rewrite a path whose atomic save failed before replacement. They do
    // not claim cross-file atomicity, crash consistency, or session isolation.
    #[test]
    fn commit_bag_save_failure_preserves_foreign_progress_bytes_and_no_ack() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("rollback_bag_fail", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let roster_path = pg::roster_file(&env.dir, &env.account);
        let state_before = std::fs::read(&state_path).unwrap();
        let roster_before = std::fs::read(&roster_path).unwrap();
        let foreign_progress = b"foreign progress bytes; failed bag save must not rewrite".to_vec();
        let progress_hook = progress_path.clone();
        let foreign_hook = foreign_progress.clone();
        let guard = CommitHookGuard::new();
        guard.set(move |point| {
            if point == "save_bag" {
                std::fs::write(&progress_hook, &foreign_hook).unwrap();
                true
            } else {
                false
            }
        });

        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(rcmd, 22601);
        assert_eq!(reward_reply(&resp).0, 1, "failed bag save must not acknowledge reward");
        assert!(env.extra.is_empty(), "failed commit must not emit reward frames");
        assert_eq!(env.state.stamina, Some(240));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(pg::bag_count(&env.items, 11406001), 0);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), None);
        assert!(env.state.activity.daily.progress.get("22").is_none());
        assert!(env.state.activity.daily.progress.get("113").is_none());

        // A failed bag atomic save was never replaced by this commit, so
        // rollback must not rewrite progress_path (or touch state/roster).
        assert_eq!(
            std::fs::read(&progress_path).unwrap(),
            foreign_progress,
            "bag failure rollback must preserve unrelated progress bytes"
        );
        assert!(!bak_path(&progress_path).exists(), "rollback must not rewrite progress snapshot");
        assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        assert_eq!(std::fs::read(&roster_path).unwrap(), roster_before);
        drop(guard);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn commit_roster_save_failure_skips_rollback_of_foreign_progress_bytes() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("rollback_roster_fail", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let roster_path = pg::roster_file(&env.dir, &env.account);
        let state_before = std::fs::read(&state_path).unwrap();
        let roster_before = std::fs::read(&roster_path).unwrap();
        let foreign_progress = b"foreign progress written after this commit's bag save".to_vec();
        let progress_hook = progress_path.clone();
        let foreign_hook = foreign_progress.clone();
        let guard = CommitHookGuard::new();
        guard.set(move |point| match point {
            "after_bag" => {
                std::fs::write(&progress_hook, &foreign_hook).unwrap();
                false
            }
            "save_roster" => true,
            _ => false,
        });

        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(rcmd, 22601);
        assert_eq!(reward_reply(&resp).0, 1, "failed roster save must not acknowledge reward");
        assert!(env.extra.is_empty(), "failed commit must not emit reward frames");
        assert_eq!(env.state.stamina, Some(240));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(pg::bag_count(&env.items, 11406001), 0);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), None);
        assert!(env.state.activity.daily.progress.get("22").is_none());
        assert!(env.state.activity.daily.progress.get("113").is_none());

        // Bag was written earlier, but the path no longer matches this commit's
        // bytes, so roster-failure rollback must skip it and leave foreign bytes.
        assert_eq!(
            std::fs::read(&progress_path).unwrap(),
            foreign_progress,
            "rollback must not overwrite foreign progress bytes"
        );
        // Failed roster save did not replace roster_path; rollback must not
        // rewrite it (which would also create a backup of the unchanged file).
        assert_eq!(std::fs::read(&roster_path).unwrap(), roster_before);
        assert!(!bak_path(&roster_path).exists(), "rollback must not rewrite failed roster path");
        assert_eq!(std::fs::read(&state_path).unwrap(), state_before);
        drop(guard);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn commit_state_save_failure_does_not_rewrite_state_and_restores_unchanged_earlier_writes() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("rollback_state_fail", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let roster_path = pg::roster_file(&env.dir, &env.account);
        let progress_before = std::fs::read(&progress_path).unwrap();
        let roster_before = std::fs::read(&roster_path).unwrap();
        let foreign_state = b"foreign state bytes; failed state save must not rewrite".to_vec();
        let state_hook = state_path.clone();
        let foreign_hook = foreign_state.clone();
        let guard = CommitHookGuard::new();
        guard.set(move |point| {
            if point == "save_state" {
                std::fs::write(&state_hook, &foreign_hook).unwrap();
                true
            } else {
                false
            }
        });

        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(rcmd, 22601);
        assert_eq!(reward_reply(&resp).0, 1, "failed state save must not acknowledge reward");
        assert!(env.extra.is_empty(), "failed commit must not emit reward frames");
        assert_eq!(env.state.stamina, Some(240));
        assert_eq!(env.state.stamina_fulltime_ms, 0);
        assert_eq!(pg::bag_count(&env.items, 11406001), 0);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), None);
        assert!(env.state.activity.daily.progress.get("22").is_none());

        // Failed state save did not replace state_path, so rollback must leave
        // it completely alone (preserving foreign bytes, no backup).
        assert_eq!(
            std::fs::read(&state_path).unwrap(),
            foreign_state,
            "state failure rollback must not overwrite state_path"
        );
        assert!(!bak_path(&state_path).exists(), "rollback must not rewrite failed state path");
        // Earlier successful bag/roster writes are unchanged since this commit
        // made them, so rollback restores their prior snapshots.
        assert_eq!(std::fs::read(&progress_path).unwrap(), progress_before);
        assert_eq!(std::fs::read(&roster_path).unwrap(), roster_before);
        drop(guard);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn commit_success_still_persists_all_files_and_acknowledges_reward() {
        ensure_tables();
        let st = reward_state(Some(240), 1);
        let mut env = TestEnv::new("commit_ok", st, Vec::new(), vec![1002]);
        copy_reward_data(&env);
        let state_path = pg::state_file(&env.dir, &env.account);
        let progress_path = env
            .dir
            .join(crate::progress::Progress::file_for(&env.account));
        let state_before = std::fs::read(&state_path).unwrap();
        let progress_before = std::fs::read(&progress_path).unwrap();

        let (rcmd, resp) = env.send(22600, &business_reward_body(REWARD_PARAM, None));
        assert_eq!(rcmd, 22601);
        assert_eq!(reward_reply(&resp).0, 0);
        assert!(!env.extra.is_empty(), "successful commit must emit reward frames");
        assert_eq!(env.state.stamina, Some(210));
        assert_eq!(pg::bag_count(&env.items, 11406001), 17);
        assert_eq!(env.state.dungeon.rewards_claimed.get("203061"), Some(&1));
        assert_ne!(std::fs::read(&state_path).unwrap(), state_before);
        assert_ne!(std::fs::read(&progress_path).unwrap(), progress_before);
        let loaded = State::load(&env.dir, &env.account).expect("state persisted");
        assert_eq!(loaded.stamina, Some(210));
        let prog =
            crate::progress::Progress::load_for(&env.dir, &env.account).expect("bag persisted");
        assert_eq!(pg::bag_count(&prog.items, 11406001), 17);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    fn dungeon_group_states(resp: &[u8]) -> BTreeMap<u32, u64> {
        let outer = parse_fields(resp);
        let data = field_bytes(&outer, 2).expect("20704 data field");
        let df = parse_fields(data);
        let gs = field_bytes(&df, 4).expect("group_state_data");
        let mut out = BTreeMap::new();
        for fl in parse_fields(gs) {
            if let Field::Bytes(1, b) = fl {
                let e = parse_fields(b);
                if let (Some(gid), Some(state)) =
                    (field_varint(&e, 1), field_varint(&e, 2))
                {
                    out.insert(gid as u32, state);
                }
            }
        }
        out
    }

    #[test]
    fn dungeon_enter_custom_training_requires_owned_character_condition() {
        ensure_tables();
        let mut env = TestEnv::new("dungeon_custom_owned", State::default(), Vec::new(), vec![1002]);
        env.install_unlock_tables();

        // 301001 -> 111001101 -> owned CharacterID 1001; 1002-main only rejects.
        let (rcmd, resp) = env.send(20202, &id_body(301001));
        assert_eq!(rcmd, 20203);
        assert_ne!(reply_fields(&resp).0, 0, "unowned 1001 must reject 301001");
        assert_eq!(env.state.dungeon.dungeons_id, 0);
        assert!(env.extra.is_empty(), "rejected enter must not push temp team");

        env.roster.push(1001);
        let (_, resp) = env.send(20202, &id_body(301001));
        assert_eq!(reply_fields(&resp).0, 0, "owned 1001 allows 301001");
        assert_eq!(env.state.dungeon.dungeons_id, 301001);
        assert!(
            env.extra.iter().any(|(c, _)| *c == 23302),
            "successful enter keeps temp-team preload frames"
        );

        // 301509 -> 111509101 -> owned CharacterID 1509.
        let (_, resp) = env.send(20202, &id_body(301509));
        assert_ne!(reply_fields(&resp).0, 0, "unowned 1509 must reject 301509");
        assert_eq!(env.state.dungeon.dungeons_id, 301001);
        env.roster.push(1509);
        let (_, resp) = env.send(20202, &id_body(301509));
        assert_eq!(reply_fields(&resp).0, 0, "owned 1509 allows 301509");
        assert_eq!(env.state.dungeon.dungeons_id, 301509);
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn dungeon_enter_basic_training_requires_feature3_step_11003222() {
        ensure_tables();
        let mut env = TestEnv::new(
            "dungeon_basic_feature3",
            State::default(),
            Vec::new(),
            vec![1001, 1002],
        );
        env.install_unlock_tables();
        env.load_task_engine();
        env.set_step_11003222(false);

        // 320000 -> 415004101 -> feature 3 -> finished step 11003222.
        let (_, resp) = env.send(20202, &id_body(320000));
        assert_ne!(
            reply_fields(&resp).0,
            0,
            "Basic Training must stay hidden until feature 3 is unlocked"
        );
        assert_eq!(env.state.dungeon.dungeons_id, 0);
        assert!(env.extra.is_empty());

        env.set_step_11003222(true);
        let (_, resp) = env.send(20202, &id_body(320000));
        assert_eq!(
            reply_fields(&resp).0,
            0,
            "feature 3 / step 11003222 unlocks Basic Training 320000"
        );
        assert_eq!(env.state.dungeon.dungeons_id, 320000);
        assert!(env.extra.iter().any(|(c, _)| *c == 23302));
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn dungeon_full_data_validates_group_conditions_and_training_defaults() {
        ensure_tables();
        let mut env = TestEnv::new(
            "dungeon_full_conditions",
            State::default(),
            Vec::new(),
            vec![1001, 1002],
        );
        env.install_unlock_tables();
        env.load_task_engine();
        env.set_step_11003222(false);

        let (rcmd, resp) = env.send(20703, &[]);
        assert_eq!(rcmd, 20704);
        let gs = dungeon_group_states(&resp);
        // Official progressed captures report 30001/30002 active; 20700/20100
        // are the pre-existing baseline defaults.
        assert_eq!(gs.get(&30001), Some(&2));
        assert_eq!(gs.get(&30002), Some(&2));
        assert_eq!(gs.get(&20700), Some(&2));
        assert_eq!(gs.get(&20100), Some(&2));
        // bAutoUnlock group stays visible for the baseline sweep.
        assert_eq!(gs.get(&20101), Some(&2));
        // Authored-condition groups whose conditions are unmet are omitted.
        assert!(!gs.contains_key(&20201), "20201 needs finished task 11031");
        assert!(!gs.contains_key(&20401), "20401 needs feature 32");
        assert!(!gs.contains_key(&20102), "20102 needs feature 3");

        // Feature 3 satisfied: conditioned groups appear with their stored
        // state (1 until 20212/auto), not auto-unlocked by the condition.
        env.set_step_11003222(true);
        let (_, resp) = env.send(20703, &[]);
        let gs = dungeon_group_states(&resp);
        assert_eq!(gs.get(&20102), Some(&1));
        assert_eq!(gs.get(&20202), Some(&1));
        assert!(!gs.contains_key(&20201));
        assert!(!gs.contains_key(&20401));
        let _ = std::fs::remove_dir_all(&env.dir);
    }

    #[test]
    fn dungeon_group_unlock_validates_authored_condition() {
        ensure_tables();
        let mut env = TestEnv::new(
            "dungeon_group_cond",
            State::default(),
            Vec::new(),
            vec![1001, 1002],
        );
        env.install_unlock_tables();
        env.load_task_engine();
        env.set_step_11003222(false);

        // 20306 -> 415004101 -> feature 3 (unmet now): reject, no state/frame.
        let (_, resp) = env.send(20212, &id_body(20306));
        assert_eq!(reply_fields(&resp).0, 1, "unmet group condition rejected");
        assert_eq!(reply_fields(&resp).1, 20306);
        assert!(!env.state.dungeon.groups.contains_key("20306"));
        assert!(env.extra.is_empty());

        // Unknown group fails closed instead of inventing a stored group.
        let (_, resp) = env.send(20212, &id_body(99999));
        assert_eq!(reply_fields(&resp).0, 1);
        assert!(!env.state.dungeon.groups.contains_key("99999"));

        // No authored condition => unconditional (training group 30001).
        let (_, resp) = env.send(20212, &id_body(30001));
        assert_eq!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.dungeon.groups.get("30001"), Some(&2));
        assert!(env.extra.iter().any(|(c, _)| *c == 20211));

        // bAutoUnlock group keeps baseline sweep behavior even before feature 3.
        let (_, resp) = env.send(20212, &id_body(20101));
        assert_eq!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.dungeon.groups.get("20101"), Some(&2));

        // Feature 3 satisfied => authored group unlock succeeds.
        env.set_step_11003222(true);
        let (_, resp) = env.send(20212, &id_body(20306));
        assert_eq!(reply_fields(&resp).0, 0);
        assert_eq!(env.state.dungeon.groups.get("20306"), Some(&2));
        assert!(env.extra.iter().any(|(c, _)| *c == 20211));
        let _ = std::fs::remove_dir_all(&env.dir);
    }
}
