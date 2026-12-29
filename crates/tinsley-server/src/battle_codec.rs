//! Battle data row codec (P_SyncBattleDataSystem rows).
//!
//! The client decrypts each row of `SC_Get_Battle_Data_Rsp.data[i].data` with a
//! context derived from (role_id, world_id, attribute_id):
//!
//!   context = [mode, key8, key8]   (17 bytes, derived by a 64-bit mix)
//!   plain   = u32_le(payload.len()) || payload || zero padding
//!   mode 0  = AES-128 ECB (padded to 16 bytes)
//!   mode 1  = XXTEA      (padded to 4 bytes, at least 8)
//!   mode 2  = RC4        (no padding, 16-byte key)
//!
//! The payload is a protobuf message with 39 numeric fields (MAXHP, ATK, Def,
//! the spec/resist columns, stagger and counterattack values).

use aes::cipher::{BlockEncrypt, KeyInit};
use aes::Aes128;
use serde_json::Value;

/// Field number -> row column name (the 39 scalar fields of a fight row).
pub const FIELDS: [(u32, &str); 39] = [
    (2, "AttributeID"),
    (3, "AttributeGrowthID"),
    (4, "MAXHP"),
    (5, "ATK"),
    (6, "Def"),
    (7, "DEF_ElementDamage_Res"),
    (8, "DEF_Tenacity"),
    (9, "MaxStun"),
    (10, "ATK_Slash_Spec"),
    (11, "ATK_Strike_Spec"),
    (12, "ATK_Pierce_Spec"),
    (13, "ATK_Fire_Spec"),
    (14, "ATK_Ice_Spec"),
    (15, "ATK_Thunder_Spec"),
    (16, "ATK_Gravity_Spec"),
    (17, "ATK_Radiation_Spec"),
    (18, "ATK_Burst_Spec"),
    (20, "DEF_BloodElement_Silver"),
    (21, "DEF_BloodElement_BlackIron"),
    (22, "DEF_BloodElement_Fire"),
    (23, "DEF_BloodElement_Ice"),
    (24, "DEF_BloodElement_Thunder"),
    (25, "DEF_BloodElement_Gravity"),
    (26, "DEF_BloodElement_Radiation"),
    (27, "Stagger_Max"),
    (28, "Stagger_RecoveryDelay"),
    (29, "Stagger_RecoveryRate"),
    (30, "Stagger_ProtectionTime"),
    (31, "Counterattack_Max"),
    (32, "Counterattack_RecoveryDelay"),
    (33, "Counterattack_RecoveryRate"),
    (34, "Counterattack_ProtectionTime"),
    (35, "Counterattack_Multiplier"),
    (36, "DEF_AbnElem_Threshold"),
    (37, "ATK_PursueScale_Damage"),
    (38, "DEF_PursueScale_Damage_Sub"),
    (39, "ATK_Pursue_Damage"),
    (40, "DEF_Pursue_Damage_Sub"),
    (41, "Stagger_TriggerCount"),
];

fn mix(mut v: u64) -> u64 {
    v = (v ^ (v >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
    v = (v ^ (v >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    v ^ (v >> 33)
}

/// 17-byte cipher context: [mode, key[8], key[8]].
pub fn context(role: u64, world: u32, attribute: u32) -> Option<[u8; 17]> {
    if role == 0 || world == 0 || attribute == 0 {
        return None;
    }
    let v = mix(role.wrapping_add(0x9e37_79b9_7f4a_7c15));
    let v = mix(v ^ u64::from(world).wrapping_sub(0x40a7_b892_e31b_1a47));
    let v = mix(v ^ u64::from(attribute).wrapping_add(0x94d0_49bb_1331_11eb));
    let mut out = [0u8; 17];
    out[0] = (mix(v ^ 0x3c79_ac49_2ba7_b653) % 3) as u8;
    out[1..9].copy_from_slice(&mix(v ^ 0xa24b_aed4_963e_e407).to_le_bytes());
    out[9..].copy_from_slice(&mix(v ^ 0x9fb2_1c65_1e98_df25).to_le_bytes());
    Some(out)
}

fn put_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Encode a row object (column name -> integer) into the 39-field protobuf.
pub fn encode_row(row: &Value) -> Option<Vec<u8>> {
    let obj = row.as_object()?;
    let has_id = obj.contains_key("ID");
    if obj.len() != FIELDS.len() + usize::from(has_id) {
        return None;
    }
    let mut out = Vec::new();
    // Field 1 is the table row id (AttributeID * 1000 + variant); the 39
    // numeric columns start at field 2 (AttributeID).
    if let Some(id) = row.get("ID").and_then(|x| x.as_i64()) {
        if id != 0 {
            put_varint(1 << 3, &mut out);
            put_varint(id as u64, &mut out);
        }
    }
    for (field, key) in FIELDS {
        let v = row.get(key)?.as_i64()?;
        if v != 0 {
            put_varint(u64::from(field) << 3, &mut out);
            put_varint(v as u64, &mut out);
        }
    }
    Some(out)
}

fn aes_ecb_encrypt(data: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let cipher = Aes128::new_from_slice(key).ok()?;
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(16) {
        let b = aes::cipher::generic_array::GenericArray::from_mut_slice(block);
        cipher.encrypt_block(b);
    }
    Some(out)
}

fn xxtea_encrypt(data: &[u8], key: &[u8]) -> Vec<u8> {
    let mut v: Vec<u32> = data
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let k: [u32; 4] = std::array::from_fn(|i| {
        u32::from_le_bytes(key[i * 4..i * 4 + 4].try_into().unwrap())
    });
    let n = v.len();
    let rounds = 6 + 52 / n;
    let delta = 0x9e37_79b9u32;
    let mx = |z: u32, y: u32, sum: u32, p: usize, e: usize| -> u32 {
        ((z >> 5) ^ (y << 2)).wrapping_add((y >> 3) ^ (z << 4))
            ^ ((sum ^ y).wrapping_add(k[(p & 3) ^ e] ^ z))
    };
    let mut sum = 0u32;
    let mut z = v[n - 1];
    for _ in 0..rounds {
        sum = sum.wrapping_add(delta);
        let e = ((sum >> 2) & 3) as usize;
        for p in 0..n - 1 {
            v[p] = v[p].wrapping_add(mx(z, v[p + 1], sum, p, e));
            z = v[p];
        }
        v[n - 1] = v[n - 1].wrapping_add(mx(z, v[0], sum, n - 1, e));
        z = v[n - 1];
    }
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn rc4(data: &[u8], key: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + usize::from(s[i]) + usize::from(key[i & 15])) & 255;
        s.swap(i, j);
    }
    let (mut i, mut j) = (0usize, 0usize);
    data.iter()
        .map(|&b| {
            i = (i + 1) & 255;
            j = (j + usize::from(s[i])) & 255;
            s.swap(i, j);
            b ^ s[(usize::from(s[i]) + usize::from(s[j])) & 255]
        })
        .collect()
}

/// Encrypt an encoded row for the given (role, world, attribute) context.
pub fn encrypt(role: u64, world: u32, attribute: u32, payload: &[u8]) -> Option<Vec<u8>> {
    if payload.is_empty() || payload.len() > 65536 {
        return None;
    }
    let c = context(role, world, attribute)?;
    let key = &c[1..];
    let raw = payload.len() + 4;
    let size = match c[0] {
        0 => raw.div_ceil(16) * 16,
        1 => (raw.div_ceil(4) * 4).max(8),
        _ => raw,
    };
    let mut plain = vec![0u8; size];
    plain[..4].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    plain[4..4 + payload.len()].copy_from_slice(payload);
    match c[0] {
        0 => aes_ecb_encrypt(&plain, key),
        1 => Some(xxtea_encrypt(&plain, key)),
        _ => Some(rc4(&plain, key)),
    }
}

/// Decrypt a row (used by tests).
pub fn decrypt(role: u64, world: u32, attribute: u32, ciphertext: &[u8]) -> Option<Vec<u8>> {
    let c = context(role, world, attribute)?;
    let key = &c[1..];
    let plain: Vec<u8> = match c[0] {
        0 => {
            use aes::cipher::BlockDecrypt;
            let cipher = Aes128::new_from_slice(key).ok()?;
            let mut out = ciphertext.to_vec();
            for block in out.chunks_exact_mut(16) {
                let b = aes::cipher::generic_array::GenericArray::from_mut_slice(block);
                cipher.decrypt_block(b);
            }
            out
        }
        1 => {
            let mut v: Vec<u32> = ciphertext
                .chunks_exact(4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                .collect();
            let k: [u32; 4] = std::array::from_fn(|i| {
                u32::from_le_bytes(key[i * 4..i * 4 + 4].try_into().unwrap())
            });
            let n = v.len();
            let rounds = 6 + 52 / n;
            let delta = 0x9e37_79b9u32;
            let mx = |z: u32, y: u32, sum: u32, p: usize, e: usize| -> u32 {
                ((z >> 5) ^ (y << 2)).wrapping_add((y >> 3) ^ (z << 4))
                    ^ ((sum ^ y).wrapping_add(k[(p & 3) ^ e] ^ z))
            };
            let mut sum = (rounds as u32).wrapping_mul(delta);
            let mut y = v[0];
            while sum != 0 {
                let e = ((sum >> 2) & 3) as usize;
                for p in (1..n).rev() {
                    v[p] = v[p].wrapping_sub(mx(v[p - 1], y, sum, p, e));
                    y = v[p];
                }
                v[0] = v[0].wrapping_sub(mx(v[n - 1], y, sum, 0, e));
                y = v[0];
                sum = sum.wrapping_sub(delta);
            }
            v.iter().flat_map(|x| x.to_le_bytes()).collect()
        }
        _ => rc4(ciphertext, key),
    };
    if plain.len() < 4 {
        return None;
    }
    let n = u32::from_le_bytes(plain[..4].try_into().unwrap()) as usize;
    if n == 0 || n > 65536 || n > plain.len() - 4 {
        return None;
    }
    Some(plain[4..4 + n].to_vec())
}


/// Load the recovered rows as JSON objects (for cloning into sibling ids).
pub fn load_row_values(path: &std::path::Path) -> Vec<(u32, Value)> {
    let mut out = Vec::new();
    let Ok(s) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&s) else {
        return out;
    };
    if let Some(rows) = v.get("rows").and_then(|r| r.as_array()) {
        for r in rows {
            if let Some(attr) = r.get("AttributeID").and_then(|x| x.as_u64()) {
                out.push((attr as u32, r.clone()));
            }
        }
    }
    out
}

/// Clone a recovered row for another attribute id (same family fallback when
/// the exact row has not been recovered). Rewrites the row id and AttributeID.
pub fn clone_row_for(row: &Value, attr: u32) -> Option<Vec<u8>> {
    let mut r = row.clone();
    let obj = r.as_object_mut()?;
    obj.insert("AttributeID".to_string(), Value::from(attr));
    obj.insert("ID".to_string(), Value::from(u64::from(attr) * 1000 + 1));
    encode_row(&r)
}

/// Load the recovered fight rows: (attribute_id, encoded payload).
pub fn load_rows(path: &std::path::Path) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(s) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(v) = serde_json::from_str::<Value>(&s) else {
        return out;
    };
    if let Some(rows) = v.get("rows").and_then(|r| r.as_array()) {
        for r in rows {
            let Some(attr) = r.get("AttributeID").and_then(|x| x.as_u64()) else {
                continue;
            };
            if let Some(enc) = encode_row(r) {
                out.push((attr as u32, enc));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2)
            .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
            .collect()
    }

    /// The recovered rows must decrypt the rows captured from the official
    /// server (role <recorded-role-id>, world 976) and re-encrypt byte for byte.
    /// The recovered rows must decrypt the rows captured from the official
    /// server (role <recorded-role-id>, world 976) and re-encrypt byte for byte.
    #[test]
    fn debug_vectors() {
        let c = context(0x539, 1, 15).unwrap();
        let hexc: String = c.iter().map(|b| format!("{b:02x}")).collect();
        println!("ctx 539/1/15 = {hexc}");
        assert_eq!(hexc, "00df2ac23a1594160fd34a477ad8164ab7");
    }

    #[test]
    fn debug_captured() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("battle_data.json").exists() {
            eprintln!("skipping: data/battle_data.json not present");
            return;
        }
        let captured: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("battle_data.json")).unwrap()).unwrap();
        let role = captured["role_id"].as_u64().unwrap();
        let world = captured["world_id"].as_u64().unwrap() as u32;
        let rows = load_rows(&dir.join("battle_attributes.json"));
        println!("role={role} world={world} recovered={}", rows.len());
        for r in captured["rows"].as_array().unwrap() {
            let attr = r["attr_id"].as_u64().unwrap() as u32;
            let ct = hex(r["data_hex"].as_str().unwrap());
            let c = context(role, world, attr).unwrap();
            let found = rows.iter().find(|(a, _)| *a == attr).map(|(_, e)| e.len());
            let dec = decrypt(role, world, attr, &ct).map(|p| p.len());
            println!("attr={attr} mode={} ctlen={} rowlen={found:?} declen={dec:?}", c[0], ct.len());
            if let Some(pt) = decrypt(role, world, attr, &ct) {
                let hx: String = pt.iter().map(|b| format!("{b:02x}")).collect();
                println!("  pt={hx}");
                if let Some((_, enc)) = rows.iter().find(|(a, _)| *a == attr) {
                    let eh: String = enc.iter().map(|b| format!("{b:02x}")).collect();
                    println!("  en={eh}");
                }
            }
        }
    }

    #[test]
    fn captured_rows_roundtrip() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let captured: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("battle_data.json")).unwrap()).unwrap();
        let role = captured["role_id"].as_u64().unwrap();
        let world = captured["world_id"].as_u64().unwrap() as u32;
        let rows = load_rows(&dir.join("battle_attributes.json"));
        assert!(!rows.is_empty(), "no recovered rows");
        let mut checked = 0;
        for r in captured["rows"].as_array().unwrap() {
            let attr = r["attr_id"].as_u64().unwrap() as u32;
            let ct = hex(r["data_hex"].as_str().unwrap());
            let Some((_, enc)) = rows.iter().find(|(a, _)| *a == attr) else {
                continue;
            };
            let pt = decrypt(role, world, attr, &ct).expect("decrypt failed");
            assert_eq!(&pt, enc, "plaintext differs for attr {attr}");
            let re = encrypt(role, world, attr, enc).expect("encrypt failed");
            assert_eq!(re, ct, "ciphertext differs for attr {attr}");
            checked += 1;
        }
        assert!(checked >= 4, "expected 4 captured rows checked, got {checked}");
    }

    /// A different role id must produce a different ciphertext (per-account rows).
    #[test]
    fn per_account_ciphertext() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let rows = load_rows(&dir.join("battle_attributes.json"));
        let (attr, enc) = rows.iter().find(|(a, _)| *a == 42011).unwrap();
        let a = encrypt(1_000_000_001, 976, *attr, enc).unwrap();
        let b = encrypt(2_000_000_002, 976, *attr, enc).unwrap();
        assert_ne!(a, b);
        assert_eq!(decrypt(2_000_000_002, 976, *attr, &b).unwrap(), *enc);
    }
}
