//! Character attribute profiles.
//!
//! Temporary (story) characters do not use the flat develop-table base: their
//! attributes come from their training group (level, main/sub equipment,
//! motive, talent, constellation). `data/temporary_characters.json` holds the
//! per-temporary-character profiles derived from the client tables:
//!
//!   { attrib_type, total_base, total_add, total_multi }
//!
//! The wire format (`SC_TmpCharacter_Add_Ntf.attrib_data`) carries the base
//! value of every profile row; HP (1001) already holds the final HP value
//! (MAXHP base + add), and the permanent liquid pool (1150) is 1,200,000 for
//! temporary characters.

use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

pub const ATTR_HP: u32 = 1001;
pub const ATTR_MAXHP: u32 = 101;
pub const ATTR_PERMANENT_LIQUID: u32 = 1150;
/// Permanent liquid pool the official server sends for temporary characters.
pub const TEMP_PERMANENT_LIQUID: u64 = 1_200_000;

/// (attrib_type, total_base, total_add, total_multi)
pub type ProfileRow = (u32, i64, i64, i64);

static TEMP_PROFILES: OnceLock<HashMap<u32, Vec<ProfileRow>>> = OnceLock::new();

/// Load the temporary character profiles from `data/temporary_characters.json`.
pub fn init(data_dir: &Path) -> usize {
    let map = load_temp_profiles(&data_dir.join("temporary_characters.json"));
    let n = map.len();
    let _ = TEMP_PROFILES.set(map);
    n
}

fn load_temp_profiles(path: &Path) -> HashMap<u32, Vec<ProfileRow>> {
    let mut out: HashMap<u32, Vec<ProfileRow>> = HashMap::new();
    let Ok(s) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&s) else {
        return out;
    };
    if let Some(profiles) = v.get("profiles").and_then(|p| p.as_array()) {
        for p in profiles {
            let Some(tmp_id) = p.get("tmp_character_id").and_then(|x| x.as_u64()) else {
                continue;
            };
            let tmp_id = tmp_id as u32;
            if out.contains_key(&tmp_id) {
                continue;
            }
            let mut rows = Vec::new();
            if let Some(attrs) = p.get("attributes").and_then(|a| a.as_array()) {
                for a in attrs {
                    let Some(t) = a.get("attrib_type").and_then(|x| x.as_u64()) else {
                        continue;
                    };
                    let base = a.get("total_base").and_then(|x| x.as_i64()).unwrap_or(0);
                    let add = a.get("total_add").and_then(|x| x.as_i64()).unwrap_or(0);
                    let multi = a.get("total_multi").and_then(|x| x.as_i64()).unwrap_or(0);
                    rows.push((t as u32, base, add, multi));
                }
            }
            if !rows.is_empty() {
                out.insert(tmp_id, rows);
            }
        }
    }
    out
}

/// One PBAttribDataElem row sent for a temporary character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TempAttr {
    pub attrib_type: u32,
    pub total_base: i64,
    pub total_add: i64,
    pub total_multi: i64,
}

/// OutsideAttributeSource enum values used by the detailed attribute response
/// (`SC_Outside_Attrib_Details_Query_Rsp`).
pub const ATTR_SOURCE_INIT: u32 = 1;
pub const ATTR_SOURCE_LEVEL: u32 = 2;
pub const ATTR_SOURCE_MOTIVE: u32 = 3;
pub const ATTR_SOURCE_TALENT: u32 = 4;
pub const ATTR_SOURCE_EQUIPMENT: u32 = 5;
pub const ATTR_SOURCE_BUFF: u32 = 6;
pub const ATTR_SOURCE_CONSTELLATION: u32 = 8;

/// One `PBAttribDetailSourceElem` row (per-source attribute contribution).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrSourceRow {
    pub attrib_source: u32,
    pub total_base: i64,
    pub total_multi: i64,
    pub total_add: i64,
}

/// One `PBAttribDetailDataElem` row (one attribute with its sources).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrDetailRow {
    pub attrib_type: u32,
    pub sources: Vec<AttrSourceRow>,
}

impl AttrDetailRow {
    /// Collapse the sources into the same `(attrib_type, total_base,
    /// total_multi, total_add)` tuple used by the overview/notification
    /// messages (20801/20802/23302).
    pub fn totals(&self) -> (u32, u64, u64, u64) {
        let mut base = 0u64;
        let mut multi = 0u64;
        let mut add = 0u64;
        for s in &self.sources {
            base = base.saturating_add(s.total_base.max(0) as u64);
            multi = multi.saturating_add(s.total_multi.max(0) as u64);
            add = add.saturating_add(s.total_add.max(0) as u64);
        }
        (self.attrib_type, base, multi, add)
    }

    /// Final value as the client computes it (OutsideAttributeData.RefreshValue
    /// in 1e-4 units): base + floor(base * multi * 1e-4) + add.
    pub fn value_units(&self) -> u64 {
        let (_, base, multi, add) = self.totals();
        let extra = ((u128::from(base) * u128::from(multi)) / 10_000) as u64;
        base.saturating_add(add).saturating_add(extra)
    }
}

/// Convert flat attribute rows into one-source detail rows. Used for
/// temporary-character profiles and the static base fallback: the flat row
/// already carries all three wire columns, matching OutsideAttributeData's
/// ParseProtocol (which stores them under the Init source).
pub fn detail_from_totals(rows: &[(u32, u64, u64, u64)]) -> Vec<AttrDetailRow> {
    rows.iter()
        .map(|&(attrib_type, base, multi, add)| AttrDetailRow {
            attrib_type,
            sources: if base == 0 && multi == 0 && add == 0 {
                Vec::new()
            } else {
                vec![AttrSourceRow {
                    attrib_source: ATTR_SOURCE_INIT,
                    total_base: base.min(i64::MAX as u64) as i64,
                    total_multi: multi.min(i64::MAX as u64) as i64,
                    total_add: add.min(i64::MAX as u64) as i64,
                }]
            },
        })
        .collect()
}

/// Detailed attribute rows for a temporary character (tmp_character_id), or
/// None when the profile is unknown. Uses the same profile rows as the
/// overview/notification messages, so detailed totals equal 20801/20802/23302.
pub fn temp_detail_attributes(tmp_character_id: u32) -> Option<Vec<AttrDetailRow>> {
    let rows = temp_attributes(tmp_character_id)?;
    let flat: Vec<(u32, u64, u64, u64)> = rows
        .into_iter()
        .map(|a| {
            (
                a.attrib_type,
                a.total_base.max(0) as u64,
                a.total_multi.max(0) as u64,
                a.total_add.max(0) as u64,
            )
        })
        .collect();
    Some(detail_from_totals(&flat))
}

/// Wire attributes for a temporary character (tmp_character_id), or None when
/// the profile is unknown (caller falls back to the develop base). The rows
/// keep all four PBAttribDataElem fields exactly like the official capture:
/// HP (1001) carries the final HP in total_base, MAXHP/ATK/DEF carry their
/// add/multi parts too.
pub fn temp_attributes(tmp_character_id: u32) -> Option<Vec<TempAttr>> {
    let rows = TEMP_PROFILES.get()?.get(&tmp_character_id)?;
    let mut out: Vec<TempAttr> = Vec::new();
    for &(t, base, add, multi) in rows {
        if out.iter().any(|x| x.attrib_type == t) {
            continue;
        }
        out.push(TempAttr {
            attrib_type: t,
            total_base: base,
            total_add: add,
            total_multi: multi,
        });
    }
    if !out.iter().any(|x| x.attrib_type == ATTR_PERMANENT_LIQUID) {
        out.push(TempAttr {
            attrib_type: ATTR_PERMANENT_LIQUID,
            total_base: TEMP_PERMANENT_LIQUID as i64,
            total_add: 0,
            total_multi: 0,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_profiles_match_official_capture() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("temporary_characters.json").exists() {
            eprintln!("skipping: data/temporary_characters.json not present");
            return;
        }
        init(&dir);
        let a = temp_attributes(1011001).expect("prologue main profile");
        let get = |t: u32| a.iter().find(|x| x.attrib_type == t).map(|x| x.total_base as u64);
        let types: std::collections::HashSet<u32> = a.iter().map(|x| x.attrib_type).collect();
        assert_eq!(types.len(), a.len(), "temp attributes must not repeat attrib_type");
        assert_eq!(get(ATTR_MAXHP), Some(43_524_744));
        assert_eq!(get(102), Some(5_082_323));
        assert_eq!(get(103), Some(3_348_897));
        assert_eq!(get(105), Some(5840));
        assert_eq!(get(317), Some(1882));
        assert_eq!(get(ATTR_HP), Some(54_108_744));
        assert_eq!(get(ATTR_PERMANENT_LIQUID), Some(1_200_000));

        let b = temp_attributes(1009001).expect("partner profile");
        let get = |t: u32| b.iter().find(|x| x.attrib_type == t).map(|x| x.total_base as u64);
        assert_eq!(get(ATTR_MAXHP), Some(19_568_976));
        assert_eq!(get(ATTR_HP), Some(23_096_976));
    }

    #[test]
    fn temp_detail_rows_match_overview_profile() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("temporary_characters.json").exists() {
            eprintln!("skipping: data/temporary_characters.json not present");
            return;
        }
        init(&dir);
        for tid in [1011001u32, 1009001, 1006001] {
            let flat = temp_attributes(tid).expect("temp profile");
            let details = temp_detail_attributes(tid).expect("temp detail profile");
            assert_eq!(details.len(), flat.len());
            for (row, detail) in flat.iter().zip(details.iter()) {
                assert_eq!(detail.attrib_type, row.attrib_type);
                assert_eq!(
                    detail.totals(),
                    (
                        row.attrib_type,
                        row.total_base.max(0) as u64,
                        row.total_multi.max(0) as u64,
                        row.total_add.max(0) as u64,
                    )
                );
                assert!(detail.sources.iter().all(|s| s.attrib_source == ATTR_SOURCE_INIT));
            }
            // 20807 builder carries the same attr ids and summed columns.
            let body = crate::proto::sc_outside_attrib_details_query_rsp(74_000_000_000_000_000 + tid as u64, &details);
            let f = crate::proto::parse_fields(&body);
            let rows: Vec<&[u8]> = f
                .iter()
                .filter_map(|x| match x {
                    crate::proto::Field::Bytes(3, b) => Some(*b),
                    _ => None,
                })
                .collect();
            assert_eq!(rows.len(), details.len());
            let maxhp_row = rows
                .iter()
                .find(|b| crate::proto::field_varint(&crate::proto::parse_fields(b), 1) == Some(ATTR_MAXHP as u64))
                .expect("MAXHP detail row");
            let detail_maxhp = details.iter().find(|d| d.attrib_type == ATTR_MAXHP).unwrap();
            let row_maxhp = flat.iter().find(|x| x.attrib_type == ATTR_MAXHP).unwrap();
            assert_eq!(
                detail_maxhp.value_units(),
                row_maxhp.total_base.max(0) as u64 + row_maxhp.total_add.max(0) as u64
            );
            let src = crate::proto::parse_fields(maxhp_row)
                .into_iter()
                .find_map(|x| match x {
                    crate::proto::Field::Bytes(2, s) => Some(s.to_vec()),
                    _ => None,
                })
                .expect("MAXHP source");
            let sf = crate::proto::parse_fields(&src);
            assert_eq!(
                crate::proto::field_varint(&sf, 1),
                Some(ATTR_SOURCE_INIT as u64)
            );
            assert_eq!(
                crate::proto::field_varint(&sf, 2),
                Some(detail_maxhp.totals().1)
            );
        }
    }
}

#[cfg(test)]
mod ntf_tests {
    use super::*;

    #[test]
    fn temp_add_ntf_carries_profile_values() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("temporary_characters.json").exists() {
            eprintln!("skipping: data/temporary_characters.json not present");
            return;
        }
        init(&dir);
        let body = crate::proto::sc_tmp_character_add_ntf(&[(1011001, 1011001)]);
        println!("23302 body len = {}", body.len());
        let two = crate::proto::sc_tmp_character_add_ntf(&[(1011001, 1011001), (1011002, 1011002)]);
        println!("23302 two chars len = {}", two.len());
        // walk: field 1 (char) -> field 4 (attrib entries) -> (type, value)
        let mut found_maxhp = None;
        for f in crate::proto::parse_fields(&body) {
            if let crate::proto::Field::Bytes(1, ch) = f {
                for cf in crate::proto::parse_fields(ch) {
                    if let crate::proto::Field::Bytes(4, e) = cf {
                        let ef = crate::proto::parse_fields(e);
                        let t = crate::proto::field_varint(&ef, 1).unwrap_or(0);
                        let v = crate::proto::field_varint(&ef, 2).unwrap_or(0);
                        if t == 101 {
                            found_maxhp = Some(v);
                        }
                    }
                }
            }
        }
        assert_eq!(found_maxhp, Some(43_524_744));

        // 20801 reply: field 1 result, field 2 PBCharacterAttribData
        let reply = crate::proto::sc_outside_attrib_query(&[1011001]);
        let f = crate::proto::parse_fields(&reply);
        assert_eq!(crate::proto::field_varint(&f, 1).unwrap_or(0), 0);
        let mut maxhp = None;
        let mut atk_multi = None;
        for x in &f {
            if let crate::proto::Field::Bytes(2, ch) = x {
                for cf in crate::proto::parse_fields(ch) {
                    if let crate::proto::Field::Bytes(2, e) = cf {
                        let ef = crate::proto::parse_fields(e);
                        let t = crate::proto::field_varint(&ef, 1).unwrap_or(0);
                        if t == 101 {
                            maxhp = crate::proto::field_varint(&ef, 2);
                        }
                        if t == 102 {
                            atk_multi = crate::proto::field_varint(&ef, 3);
                        }
                    }
                }
            }
        }
        assert_eq!(maxhp, Some(43_524_744));
        assert_eq!(atk_multi, Some(4500));
    }
}
