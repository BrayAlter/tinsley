//! Blueprint local state store: atomic JSON files, backups, append-only audit
//! log, admin bootstrap, and the single in-process mutation lock.

use crate::auth::{hash_password, AdminFile, AdminRecord};
use crate::config::Config;
use crate::util::{
    append_line_sync, atomic_write_bytes, atomic_write_json, now_ms, random_hex,
    random_password, read_json_checked, redact,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: u64,
    pub ts_ms: i64,
    pub actor: String,
    pub role: String,
    pub action: String,
    pub target: String,
    pub result: String,
    pub detail: String,
    pub correlation_id: String,
}

pub struct Store {
    pub cfg: Config,
    lock: Mutex<()>,
    audit_seq: Mutex<u64>,
}

impl Store {
    pub fn new(cfg: Config) -> io::Result<Self> {
        fs::create_dir_all(&cfg.bp_dir)?;
        fs::create_dir_all(cfg.bp_dir.join("backups"))?;
        // Fail closed at startup when the admin file exists but is corrupt or
        // uses an unsupported schema; never silently re-bootstrap over it.
        parse_admin_file(&cfg.bp_dir.join("admins.json"))?;
        let audit = read_audit_lines(&cfg.bp_dir.join("audit.jsonl"));
        let last_id = audit.iter().map(|e| e.id).max().unwrap_or(0);
        Ok(Self {
            cfg,
            lock: Mutex::new(()),
            audit_seq: Mutex::new(last_id),
        })
    }

    /// Single in-process lock covering mutations of Blueprint state and saves.
    pub fn lock(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn bp_path(&self, name: &str) -> PathBuf {
        self.cfg.bp_dir.join(name)
    }

    pub fn admin_path(&self) -> PathBuf {
        self.bp_path("admins.json")
    }

    pub fn audit_path(&self) -> PathBuf {
        self.bp_path("audit.jsonl")
    }

    /// Legacy convenience accessor retained for existing callers/tests.
    /// Authentication, bootstrap and admin mutations use `try_load_admins` so
    /// corrupt admins.json is surfaced instead of treated as empty.
    pub fn load_admins(&self) -> AdminFile {
        self.try_load_admins().unwrap_or_default()
    }

    /// Read admins.json, distinguishing a missing file (empty bootstrap file)
    /// from corrupt JSON or an unsupported schema.
    pub fn try_load_admins(&self) -> io::Result<AdminFile> {
        Ok(parse_admin_file(&self.admin_path())?.unwrap_or_default())
    }

    pub fn save_admins(&self, admins: &AdminFile) -> io::Result<()> {
        // Defense in depth: never overwrite an existing admins.json that cannot
        // be parsed, even if a caller skipped the checked load.
        parse_admin_file(&self.admin_path())?;
        atomic_write_json(&self.admin_path(), admins, Some(&self.cfg.bp_dir))
    }

    /// First-run bootstrap: create owner with a random password unless
    /// TINSLEY_BLUEPRINT_OWNER_PASSWORD overrides it. Returns the generated
    /// password file path when a random password was written.
    pub fn ensure_bootstrap_admin(&self) -> io::Result<Option<PathBuf>> {
        let _g = self.lock();
        let mut file = self.try_load_admins()?;
        if !file.admins.is_empty() {
            return Ok(None);
        }
        let (password, from_env) = match &self.cfg.bootstrap_password {
            Some(p) if !p.is_empty() => (p.clone(), true),
            _ => (random_password(24), false),
        };
        let (hash, salt) = hash_password(&password)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        file.schema = 1;
        file.admins.push(AdminRecord {
            username: "owner".to_string(),
            role: "owner".to_string(),
            password_hash: hash,
            salt,
            created_at_ms: now_ms(),
            last_login_ms: None,
        });
        self.save_admins(&file)?;
        if from_env {
            Ok(None)
        } else {
            let path = self.bp_path("bootstrap-owner-password.txt");
            let body = format!(
                "Blueprint initial owner credentials\nusername: owner\npassword: {password}\nGenerated: {}\nChange this password after first login.\n",
                now_ms()
            );
            atomic_write_bytes(&path, body.as_bytes(), None)?;
            Ok(Some(path))
        }
    }

    pub fn append_audit(
        &self,
        actor: &str,
        role: &str,
        action: &str,
        target: &str,
        result: &str,
        detail: &str,
    ) -> AuditEntry {
        let id = {
            let mut seq = self.audit_seq.lock().unwrap_or_else(|e| e.into_inner());
            *seq += 1;
            *seq
        };
        let entry = AuditEntry {
            id,
            ts_ms: now_ms(),
            actor: actor.to_string(),
            role: role.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            result: result.to_string(),
            detail: redact(detail),
            correlation_id: random_hex(8),
        };
        if let Ok(line) = serde_json::to_string(&entry) {
            let _ = append_line_sync(&self.audit_path(), &line);
        }
        entry
    }

    pub fn read_audit(&self) -> Vec<AuditEntry> {
        read_audit_lines(&self.audit_path())
    }

    pub fn write_json<T: Serialize>(&self, path: &Path, value: &T) -> io::Result<()> {
        atomic_write_json(path, value, Some(&self.cfg.bp_dir))
    }

    pub fn write_bytes(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        atomic_write_bytes(path, bytes, Some(&self.cfg.bp_dir))
    }

    pub fn last_backup(&self) -> Option<(String, i64)> {
        let dir = self.cfg.bp_dir.join("backups");
        let mut best: Option<(i64, String)> = None;
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                if let Ok(meta) = e.metadata() {
                    let ts = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0);
                    let name = e.file_name().to_string_lossy().into_owned();
                    if best.as_ref().map(|(b, _)| ts > *b).unwrap_or(true) {
                        best = Some((ts, name));
                    }
                }
            }
        }
        best.map(|(ts, name)| (name, ts))
    }
}

fn parse_admin_file(path: &Path) -> io::Result<Option<AdminFile>> {
    match read_json_checked::<AdminFile>(path) {
        Ok(None) => Ok(None),
        Ok(Some(file)) => {
            if file.schema != 1 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("admins.json has unsupported schema {}", file.schema),
                ));
            }
            Ok(Some(file))
        }
        Err(e) => Err(io::Error::new(io::ErrorKind::InvalidData, e)),
    }
}

fn read_audit_lines(path: &Path) -> Vec<AuditEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|l| serde_json::from_str::<AuditEntry>(l).ok())
        .collect()
}
