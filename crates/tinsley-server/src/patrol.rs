//! Open-world hostile NPC (patrol monster) positions.
//!
//! The client's NPCMonsterManager asks for every block's clusters with
//! `21500`/`21503` and cannot instantiate static clusters without the
//! fixed-point world transforms returned in `21504`. `data/patrol_monsters.json`
//! holds the cluster ids/BlockIDs from `p_patrolmonsterclustertable` paired with
//! the exact official-server transforms (see `tools/capture/gen_patrol_monsters.py`).

use crate::proto::{self, parse_fields, Field};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub struct Cluster {
    pub id: u64,
    pub block_id: u64,
    pub pos: [i32; 3],
    pub rot: [i32; 3],
}

fn clusters() -> &'static Vec<Cluster> {
    static CLUSTERS: OnceLock<Vec<Cluster>> = OnceLock::new();
    CLUSTERS.get_or_init(|| {
        let path = crate::systems::data_path("patrol_monsters.json");
        let Ok(s) = std::fs::read_to_string(path) else { return Vec::new() };
        let Ok(v) = serde_json::from_str::<Value>(&s) else { return Vec::new() };
        let mut out = Vec::new();
        for c in v.get("clusters").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            let id = c.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
            let block_id = c.get("block_id").and_then(|x| x.as_u64()).unwrap_or(0);
            if id == 0 || block_id == 0 {
                continue;
            }
            let vec3 = |key: &str| -> [i32; 3] {
                let arr = c.get(key).and_then(|x| x.as_array());
                let g = |i: usize| arr.and_then(|a| a.get(i)).and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                [g(0), g(1), g(2)]
            };
            out.push(Cluster { id, block_id, pos: vec3("pos"), rot: vec3("rot") });
        }
        out
    })
}

fn requested_blocks(body: &[u8]) -> HashSet<u64> {
    let mut out = HashSet::new();
    for f in parse_fields(body) {
        match f {
            Field::Varint(1, v) => {
                if v != 0 {
                    out.insert(v);
                }
            }
            Field::Bytes(1, b) => {
                let mut i = 0usize;
                while let Some(v) = proto::get_varint(b, &mut i) {
                    if v != 0 {
                        out.insert(v);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// 21500 CS_PATROL_MONSTER_REQ -> 21501 SC_PATROL_MONSTER_RES.
/// Official sends result 0 (omitted) plus packed `cd_monsters` (field 2) for
/// every killed cluster, while the clusters stay in the 21504 catalog.
pub fn patrol_monster_res(killed: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    if !killed.is_empty() {
        let mut packed = Vec::new();
        for id in killed {
            proto::put_varint(&mut packed, u64::from(*id));
        }
        proto::put_bytes_field_always(&mut b, 2, &packed);
    }
    b
}

/// True when an id is an authored patrol cluster (battle play id).
pub fn is_patrol_monster(id: u32) -> bool {
    id != 0 && clusters().iter().any(|c| c.id == u64::from(id))
}

/// 21502 SC_Patrol_Monster_Kill_Ntf: monster_id (field 1).
pub fn patrol_monster_kill_ntf(monster_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    proto::put_varint_field(&mut b, 1, u64::from(monster_id));
    b
}

/// 21503 CS_PATROL_MONSTER_POS_REQ -> 21504 SC_PATROL_MONSTER_POS_RES.
/// Returns the official leading empty placeholder followed by the static
/// clusters whose BlockID was requested, with fixed-point x100 pos/rot.
pub fn patrol_monster_pos_res(body: &[u8]) -> Vec<u8> {
    let blocks = requested_blocks(body);
    if blocks.is_empty() {
        return Vec::new();
    }
    let mut rows: Vec<(u64, [i32; 3], [i32; 3])> = clusters()
        .iter()
        .filter(|c| blocks.contains(&c.block_id))
        .map(|c| (c.id, c.pos, c.rot))
        .collect();
    rows.sort_by_key(|(id, _, _)| *id);
    if rows.is_empty() {
        return Vec::new();
    }
    let mut b = Vec::new();
    // Official placeholder has pos and rot sub-messages present but empty;
    // omitting them crashes the client's NPC monster server data Lua on world entry.
    proto::put_pos_rot_placeholder(&mut b, 2);
    proto::put_pos_rot_entries(&mut b, &rows);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init_data() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        crate::systems::init(&root);
    }

    #[test]
    fn requested_block_returns_only_that_blocks_clusters_with_official_shape() {
        init_data();
        // Latest tester4 21503 packed request (23 blocks, decoded from
        // mitm-1798130571-1): 22 distinct blocks with clusters, one empty.
        let body = [
            0x00, 0xe1, 0xf3, 0x98, 0xc4, 0xf4, 0x02, 0xe2, 0xf3, 0x98, 0xc4, 0xf4, 0x02,
            0xa9, 0xcc, 0x97, 0xa4, 0xf5, 0x07, 0xaa, 0xdc, 0x98, 0xc4, 0xf4, 0x02, 0xab, 0xdc,
            0x98, 0xc4, 0xf4, 0x02, 0xac, 0xdc, 0x98, 0xc4, 0xf4, 0x02, 0x95, 0xe8, 0x96, 0xec,
            0xd5, 0x0b, 0x91, 0xe4, 0x98, 0xc4, 0xf4, 0x02, 0x92, 0xe4, 0x98, 0xc4, 0xf4, 0x02,
            0x93, 0xe4, 0x98, 0xc4, 0xf4, 0x02, 0x94, 0xe4, 0x98, 0xc4, 0xf4, 0x02, 0x95, 0xe4,
            0x98, 0xc4, 0xf4, 0x02, 0x96, 0xe4, 0x98, 0xc4, 0xf4, 0x02, 0xa9, 0xc0, 0xb0, 0x94,
            0x87, 0x03, 0xa9, 0xa4, 0xf7, 0xb4, 0xff, 0x05, 0xa9, 0x94, 0xfd, 0x8e, 0xac, 0x06,
            0xa9, 0xf4, 0x81, 0xc9, 0xd9, 0x0b, 0xa9, 0xd4, 0x9b, 0xf1, 0x8a, 0x03, 0xa9, 0xdc,
            0x98, 0xc4, 0xf4, 0x02, 0xa9, 0xcc, 0xab, 0x8f, 0xd2, 0x0b, 0xac, 0x98, 0xda, 0xda,
            0xff, 0x02, 0xa9, 0xb8, 0x91, 0xe2, 0xe8, 0x08,
        ];
        // Wrap the packed bytes as field 1 (length-delimited).
        let mut req = Vec::new();
        proto::put_bytes_field_always(&mut req, 1, &body);
        let resp = patrol_monster_pos_res(&req);
        let fields = parse_fields(&resp);
        let entries: Vec<&[u8]> = fields
            .iter()
            .filter_map(|f| match f {
                Field::Bytes(2, b) => Some(*b),
                _ => None,
            })
            .collect();
        assert_eq!(entries.len(), 314, "313 clusters plus the official leading placeholder");
        let ph = parse_fields(entries[0]);
        let ph_pos = ph.iter().find_map(|f| match f { Field::Bytes(2, b) => Some(*b), _ => None });
        let ph_rot = ph.iter().find_map(|f| match f { Field::Bytes(3, b) => Some(*b), _ => None });
        assert!(ph_pos.is_some() && ph_pos.unwrap().is_empty(), "placeholder pos sub-message present and empty");
        assert!(ph_rot.is_some() && ph_rot.unwrap().is_empty(), "placeholder rot sub-message present and empty");
        let find = |want: u64| -> Option<Vec<u64>> {
            for e in &entries {
                let mut id = 0u64;
                for f in parse_fields(e) {
                    if let Field::Varint(1, v) = f {
                        id = v;
                    }
                }
                if id == want {
                    let mut vals = Vec::new();
                    for f in parse_fields(e) {
                        if let Field::Bytes(2, b) = f {
                            let mut got = [0u64; 3];
                            for x in parse_fields(b) {
                                if let Field::Varint(n, v) = x {
                                    if (1..=3).contains(&n) {
                                        got[(n - 1) as usize] = v;
                                    }
                                }
                            }
                            vals.extend_from_slice(&got);
                        }
                        if let Field::Bytes(3, b) = f {
                            let mut got = [0u64; 3];
                            for x in parse_fields(b) {
                                if let Field::Varint(n, v) = x {
                                    if (1..=3).contains(&n) {
                                        got[(n - 1) as usize] = v;
                                    }
                                }
                            }
                            vals.extend_from_slice(&got);
                        }
                    }
                    return Some(vals);
                }
            }
            None
        };
        assert_eq!(
            find(11120701),
            Some(vec![12111842, 4008579, 3157735, 0, (-9858i64) as u64, 0]),
            "cluster 11120701 exact official transform"
        );
        assert!(find(11410402).is_some());
    }

    #[test]
    fn empty_block_list_returns_no_clusters_and_22400_result_is_empty() {
        init_data();
        assert!(patrol_monster_pos_res(&[]).is_empty());
        assert!(patrol_monster_res(&[]).is_empty());
        // Unknown block returns empty body.
        let mut req = Vec::new();
        proto::put_varint_field(&mut req, 1, 999_999_999_999);
        assert!(patrol_monster_pos_res(&req).is_empty());
    }

    #[test]
    fn killed_clusters_are_reported_in_packed_cd_monsters_and_keep_catalog() {
        init_data();
        assert_eq!(patrol_monster_res(&[11210308]), vec![0x12, 0x04, 0xc4, 0x9c, 0xac, 0x05]);
        let body = patrol_monster_res(&[11210308, 11120703]);
        let f = parse_fields(&body);
        let packed = f
            .iter()
            .find_map(|x| match x {
                Field::Bytes(2, b) => Some(*b),
                _ => None,
            })
            .expect("packed cd_monsters field");
        let mut i = 0usize;
        let mut ids = Vec::new();
        while let Some(v) = proto::get_varint(packed, &mut i) {
            ids.push(v as u32);
        }
        assert_eq!(ids, vec![11210308, 11120703]);
        assert_eq!(patrol_monster_kill_ntf(11210308), vec![0x08, 0xc4, 0x9c, 0xac, 0x05]);
        assert!(is_patrol_monster(11210308));
        assert!(!is_patrol_monster(110100701), "battle play ids outside the cluster catalog are not patrol kills");
    }
}
