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
