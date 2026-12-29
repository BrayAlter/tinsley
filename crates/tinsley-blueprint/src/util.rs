//! Shared helpers: time, ids, redaction, atomic file writes and backups.

use serde::{Deserialize, Deserializer};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn modified_ms(path: &Path) -> Option<i64> {
    let meta = fs::metadata(path).ok()?;
    let t = meta.modified().ok()?;
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    Some(d.as_millis() as i64)
}

pub fn random_hex(n_bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; n_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

pub fn random_password(len: usize) -> String {
    // Unambiguous alphabet, ~5.9 bits per char.
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    use rand::Rng;
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}

/// Account / identifier characters accepted from API paths and names.
pub fn is_safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && !s.contains("..")
}

pub fn is_safe_account(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Sanitize an account name the same way the game server does when building
/// `<prefix><account>.json` file names.
pub fn account_slug(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

/// Read and parse JSON while distinguishing a missing file from corrupt state.
///
/// Returns `Ok(None)` only when the file does not exist. Any other read error
/// or malformed JSON returns `Err(...)` so callers can fail closed instead of
/// silently replacing unreadable Blueprint state with defaults.
pub fn read_json_checked<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, String> {
    let label = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{label} unreadable: {e}")),
        Ok(raw) => serde_json::from_slice::<T>(&raw)
            .map(Some)
            .map_err(|e| format!("{label} is not valid JSON or has an unsupported shape: {e}")),
    }
}

/// Redact common secret patterns from a log line or audit detail.
pub fn redact(input: &str) -> String {
    const KEYS: [&str; 26] = [
        "password",
        "password_hash",
        "passwd",
        "passphrase",
        "pwd",
        "secret",
        "token",
        "auth_token",
        "auth_key",
        "auth",
        "csrf_token",
        "csrf",
        "authorization",
        "cookie",
        "bp_session",
        "session_token",
        "api_key",
        "apikey",
        "access_key",
        "access_token",
        "refresh_token",
        "id_token",
        "internal_token",
        "x-tinsley-internal-token",
        "credential",
        "credentials",
    ];
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let lower_b = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let mut matched: Option<(usize, usize)> = None;
        for key in KEYS {
            if lower_b[i..].starts_with(key.as_bytes()) {
                // Must be at a word boundary before the key.
                let boundary = i == 0
                    || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if !boundary {
                    continue;
                }
                let j = i + key.len();
                // allow a small gap of quotes/whitespace before '=' or ':'
                let gap_start = j;
                let mut k = j;
                while k < bytes.len()
                    && k < gap_start + 3
                    && (bytes[k] == b'"' || bytes[k] == b'\'' || bytes[k] == b' ')
                {
                    k += 1;
                }
                if k < bytes.len() && (bytes[k] == b'=' || bytes[k] == b':') {
                    k += 1;
                    while k < bytes.len()
                        && (bytes[k] == b' ' || bytes[k] == b'"' || bytes[k] == b'\'')
                    {
                        k += 1;
                    }
                    let val_start = k;
                    let mut end = k;
                    if key == "authorization" {
                        while end < bytes.len()
                            && !matches!(bytes[end], b'"' | b'\'' | b'}' | b'\n' | b'\r')
                        {
                            end += 1;
                        }
                        while end > val_start && bytes[end - 1].is_ascii_whitespace() {
                            end -= 1;
                        }
                    } else {
                        while end < bytes.len()
                            && !matches!(
                                bytes[end],
                                b' ' | b','
                                    | b';'
                                    | b'&'
                                    | b'"'
                                    | b'\''
                                    | b'}'
                                    | b']'
                                    | b'\n'
                                    | b'\r'
                                    | b'\t'
                            )
                        {
                            end += 1;
                        }
                    }
                    if end > val_start {
                        matched = Some((val_start, end));
                        break;
                    }
                }
            }
        }
        if let Some((start, end)) = matched {
            out.push_str(&input[i..start]);
            out.push_str("[REDACTED]");
            i = end;
            continue;
        }
        // Bearer tokens: "Bearer <token>"
        if lower_b[i..].starts_with(b"bearer ")
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let start = i + 7;
            let mut end = start;
            while end < bytes.len()
                && !matches!(bytes[end], b' ' | b',' | b';' | b'&' | b'"' | b'\'' | b'}' | b']' | b'\n' | b'\r')
            {
                end += 1;
            }
            out.push_str(&input[i..start]);
            out.push_str("[REDACTED]");
            i = end;
            continue;
        }
        // Advance whole UTF-8 char.
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn backup_dir(bp_dir: &Path) -> PathBuf {
    bp_dir.join("backups")
}

/// Copy `path` into `<bp_dir>/backups/<name>.<ts>.bak` before a write.
pub fn make_backup(path: &Path, bp_dir: &Path) -> io::Result<Option<PathBuf>> {
    if !path.is_file() {
        return Ok(None);
    }
    let dir = backup_dir(bp_dir);
    fs::create_dir_all(&dir)?;
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "state.json".to_string());
    let ts = now_ms();
    let dest = dir.join(format!("{fname}.{ts}.bak"));
    fs::copy(path, &dest)?;
    prune_backups(&dir, &fname, 20);
    Ok(Some(dest))
}

fn prune_backups(dir: &Path, fname: &str, keep: usize) {
    let prefix = format!("{fname}.");
    let mut items: Vec<(i64, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && name.ends_with(".bak") {
                let ts = name[prefix.len()..name.len() - 4]
                    .parse::<i64>()
                    .unwrap_or(0);
                items.push((ts, e.path()));
            }
        }
    }
    items.sort_by_key(|(ts, _)| *ts);
    while items.len() > keep {
        let (_, p) = items.remove(0);
        let _ = fs::remove_file(p);
    }
}

/// Atomically write bytes: optional backup, temp file, fsync, rename.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8], bp_dir: Option<&Path>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(bp) = bp_dir {
        let _ = make_backup(path, bp);
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp = path.with_file_name(format!(
        ".{}.tmp.{}.{}",
        fname,
        std::process::id(),
        seq
    ));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

pub fn atomic_write_json<T: serde::Serialize>(
    path: &Path,
    value: &T,
    bp_dir: Option<&Path>,
) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    atomic_write_bytes(path, &bytes, bp_dir)
}

pub fn append_line_sync(path: &Path, line: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(line.as_bytes())?;
    if !line.ends_with('\n') {
        f.write_all(b"\n")?;
    }
    f.sync_data()?;
    Ok(())
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = fs::read(path).ok()?;
    serde_json::from_slice(&raw).ok()
}

/// Deserialize an id that may arrive as a JSON string or number into String.
pub fn de_id<'de, D>(d: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(id_to_string(&v))
}

pub fn id_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => v.to_string(),
    }
}

pub fn json_id(v: &serde_json::Value) -> String {
    id_to_string(v)
}

/// Exact decimal string for an opaque JSON identifier (string or number).
/// Returns `None` for absent, null, empty or non-scalar values.
pub fn json_value_id_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Parse a JSON identifier that may arrive as a decimal string or a number
/// back into an integer (for internal lookups only, never for re-serializing
/// as a JSON number).
pub fn json_value_to_u64(v: &serde_json::Value) -> Option<u64> {
    match v {
        serde_json::Value::String(s) => s.trim().parse::<u64>().ok(),
        serde_json::Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

/// Parse a JSON identifier as i64 where negative values are possible in legacy
/// tooling. Strings are parsed exactly.
pub fn json_value_to_i64(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        serde_json::Value::Number(n) => n.as_i64(),
        _ => None,
    }
}

const ID_FIELD_NAMES: &[&str] = &[
    "uniq_id",
    "uid",
    "owner_uid",
    "owner",
    "item_id",
    "tid",
    "motive_id",
    "motive_uniq_id",
    "inst_id",
    "char_id",
    "character_id",
    "equip_uid",
    "owner_inst_id",
    "skin_id",
];

/// Recursively convert known opaque identifier fields inside free-form JSONB
/// payloads (unique item `data`, gem arrays, etc.) from JSON numbers into
/// exact decimal strings so 64-bit values survive JavaScript parsing.
pub fn stringify_id_fields(v: &serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, val) in map {
                let converted = if ID_FIELD_NAMES.contains(&k.as_str()) {
                    match val {
                        serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => {
                            serde_json::Value::String(n.to_string())
                        }
                        serde_json::Value::String(s) if s.trim().is_empty() => {
                            serde_json::Value::String(s.clone())
                        }
                        serde_json::Value::String(s) => {
                            serde_json::Value::String(s.trim().to_string())
                        }
                        other => stringify_id_fields(other),
                    }
                } else {
                    stringify_id_fields(val)
                };
                out.insert(k.clone(), converted);
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(stringify_id_fields).collect())
        }
        other => other.clone(),
    }
}

/// Normalize legacy gem arrays `[[slot, item_id, state], ...]` or object
/// entries into a payload where item identifiers are exact decimal strings.
pub fn normalize_gems_value(v: &serde_json::Value) -> serde_json::Value {
    let Some(arr) = v.as_array() else {
        return stringify_id_fields(v);
    };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        match entry {
            serde_json::Value::Array(parts) => {
                let mut row = Vec::with_capacity(parts.len());
                for (idx, part) in parts.iter().enumerate() {
                    if idx == 1 {
                        match part {
                            serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => {
                                row.push(serde_json::Value::String(n.to_string()));
                            }
                            other => row.push(other.clone()),
                        }
                    } else {
                        row.push(part.clone());
                    }
                }
                out.push(serde_json::Value::Array(row));
            }
            other => out.push(stringify_id_fields(other)),
        }
    }
    serde_json::Value::Array(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets() {
        assert_eq!(
            redact("{\"password\":\"hunter2\",\"user\":\"bob\"}"),
            "{\"password\":\"[REDACTED]\",\"user\":\"bob\"}"
        );
        assert_eq!(
            redact("Authorization: Bearer abc.def.ghi"),
            "Authorization: [REDACTED]"
        );
        assert_eq!(
            redact("GET /?bp_session=deadbeef&x=1"),
            "GET /?bp_session=[REDACTED]&x=1"
        );
        assert_eq!(
            redact("passwd: hunter2 auth=abc123 auth_token: zzz"),
            "passwd: [REDACTED] auth=[REDACTED] auth_token: [REDACTED]"
        );
        assert_eq!(redact("no secrets here"), "no secrets here");
    }

    #[test]
    fn read_json_checked_separates_missing_from_invalid() {
        let root = std::env::temp_dir().join(format!(
            "bp_util_json_test_{}_{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir_all(&root).unwrap();
        let missing = root.join("missing.json");
        let missing_value: Option<serde_json::Value> = read_json_checked(&missing).unwrap();
        assert!(missing_value.is_none());

        let corrupt = root.join("corrupt.json");
        fs::write(&corrupt, b"{not json").unwrap();
        let err = read_json_checked::<serde_json::Value>(&corrupt).unwrap_err();
        assert!(err.contains("corrupt.json"), "error was: {err}");

        let valid = root.join("valid.json");
        fs::write(&valid, b"{\"ok\":true}").unwrap();
        let parsed: Option<serde_json::Value> = read_json_checked(&valid).unwrap();
        assert_eq!(parsed.unwrap()["ok"], true);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn atomic_write_with_backup() {
        let root = std::env::temp_dir().join(format!(
            "bp_util_test_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let bp = root.join("bp");
        let p = root.join("state.json");
        atomic_write_json(&p, &serde_json::json!({"v":1}), Some(&bp)).unwrap();
        atomic_write_json(&p, &serde_json::json!({"v":2}), Some(&bp)).unwrap();
        let v: serde_json::Value = read_json(&p).unwrap();
        assert_eq!(v["v"], 2);
        let backups: Vec<_> = fs::read_dir(bp.join("backups")).unwrap().flatten().collect();
        assert!(!backups.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
