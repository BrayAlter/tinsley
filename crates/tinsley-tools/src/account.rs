//! Operator/service account commands for the G2 account database plus the
//! protocol-level `auth-smoke` gate login test.
//!
//! Secrets: passwords and tokens are never printed or logged except the raw
//! one-time values explicitly returned by the store (`tsvc_...` service token,
//! `tinv_...` invite code, `tenr_...` enrollment ticket) in the JSON output of
//! the command that created them. The database URL is read from
//! `TINSLEY_DATABASE_URL` and never printed.

use std::env;
use std::str::FromStr;
use std::time::Duration;

use chrono::Utc;
use clap::Subcommand;
use serde_json::{json, Value};
use tinsley_store::{
    AccountId, AccountStatusChange, AccountSummary, RegisterAccountRequest, RegistrationPolicy,
    Store, StoreConfig, StoreError, WelcomeTemplate,
};

use crate::probe;

#[derive(Subcommand)]
pub enum AccountCmd {
    /// Create a service client and print its bearer token once (tsvc_...)
    ServiceClientCreate {
        #[arg(long)]
        client_id: String,
        #[arg(long)]
        name: String,
        /// Comma-separated scopes, e.g. accounts:invite,accounts:create,accounts:read
        #[arg(long, value_delimiter = ',')]
        scopes: Vec<String>,
    },
    /// Issue an invite code and print the raw code once (tinv_...)
    InviteCreate {
        #[arg(long, default_value_t = 1)]
        max_uses: i32,
        #[arg(long)]
        expires_in_seconds: Option<u64>,
        #[arg(long)]
        note: Option<String>,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Register a new account (never prints the password)
    Register {
        #[arg(long)]
        username: String,
        /// Password (default: $TINSLEY_ACCOUNT_PASSWORD or $TINSLEY_PROBE_PASS)
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        display_name: Option<String>,
        #[arg(long)]
        invite_code: Option<String>,
        /// operator_only | invite_only | open (must be allowed by server policy)
        #[arg(long, default_value = "operator_only")]
        policy: String,
        #[arg(long)]
        idempotency_key: Option<String>,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Get one account by id or username
    Get {
        #[arg(long)]
        account_id: Option<String>,
        #[arg(long)]
        username: Option<String>,
    },
    /// Read one account's authoritative G3 gameplay state envelope + revision
    State {
        #[arg(long)]
        account_id: String,
    },
    /// List accounts (bounded page)
    List {
        #[arg(long, default_value_t = 50)]
        limit: i64,
        #[arg(long, default_value_t = 0)]
        offset: i64,
    },
    /// Change account status (suspend|restore|disable|delete)
    Status {
        #[arg(long)]
        account_id: String,
        #[arg(long)]
        action: String,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Revoke active sessions and issue an enrollment ticket (printed once)
    CredentialReset {
        #[arg(long)]
        account_id: String,
        #[arg(long, default_value_t = 3600)]
        expires_in_seconds: u64,
        #[arg(long, default_value_t = true)]
        must_change: bool,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Redeem an enrollment ticket with a caller-chosen password
    RedeemTicket {
        #[arg(long)]
        ticket: String,
        /// New password (default: $TINSLEY_ACCOUNT_PASSWORD or $TINSLEY_PROBE_PASS)
        #[arg(long)]
        password: Option<String>,
    },
    /// Revoke active session leases for an account
    SessionRevoke {
        #[arg(long)]
        account_id: String,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Read the registration policy
    PolicyGet,
    /// Set the registration policy (operator_only|invite_only|open|closed)
    PolicySet {
        #[arg(long)]
        policy: String,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Publish a Welcome Mail template revision (optionally activate it)
    WelcomeTemplatePublish {
        #[arg(long)]
        sender: String,
        #[arg(long)]
        subject: String,
        #[arg(long)]
        body: String,
        /// JSON array of attachment objects (default: [])
        #[arg(long)]
        attachments_json: Option<String>,
        #[arg(long)]
        activate: bool,
        #[arg(long, default_value = "tools-cli")]
        actor: String,
    },
    /// Gate protocol smoke: handshake + CS_Account_Login (10001) -> JSON summary
    AuthSmoke {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long)]
        port: u16,
        #[arg(long)]
        username: String,
        /// Password (default: $TINSLEY_PROBE_PASS or $TINSLEY_ACCOUNT_PASSWORD)
        #[arg(long)]
        password: Option<String>,
        /// Keep the connection open after the reply (tests concurrent leases)
        #[arg(long, default_value_t = 0)]
        hold_ms: u64,
    },
}

fn resolve_password(flag: Option<String>, label: &str) -> Result<String, String> {
    if let Some(p) = flag {
        if !p.is_empty() {
            return Ok(p);
        }
    }
    for key in ["TINSLEY_PROBE_PASS", "TINSLEY_ACCOUNT_PASSWORD"] {
        if let Ok(p) = env::var(key) {
            if !p.is_empty() {
                return Ok(p);
            }
        }
    }
    Err(format!(
        "{label} password required: pass --password or set TINSLEY_ACCOUNT_PASSWORD / TINSLEY_PROBE_PASS"
    ))
}

fn store_err(e: &StoreError) -> String {
    match e {
        StoreError::Config(m) => format!("configuration error: {m}"),
        StoreError::Unauthorized(m) => format!("unauthorized: {m}"),
        StoreError::Database(_) => "database error".to_string(),
        other => other.to_string(),
    }
}

fn parse_account_id(raw: &str) -> Result<AccountId, String> {
    AccountId::from_str(raw.trim()).map_err(|_| "invalid account id (expected UUID)".to_string())
}

fn account_json(a: &AccountSummary) -> Value {
    json!({
        "account_id": a.account_id.to_string(),
        "username_norm": a.username_norm,
        "username_display": a.username_display,
        "role_id": a.role_id,
        "status": a.status,
        "state_rev": a.state_rev,
        "existing_account": a.existing_account,
        "created_at": a.created_at,
        "updated_at": a.updated_at,
        "active_session": a.active_session,
    })
}

fn parse_policy(raw: &str) -> Result<RegistrationPolicy, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "operator_only" => Ok(RegistrationPolicy::OperatorOnly),
        "invite_only" => Ok(RegistrationPolicy::InviteOnly),
        "open" => Ok(RegistrationPolicy::Open),
        "closed" => Ok(RegistrationPolicy::Closed),
        other => Err(format!(
            "unknown policy '{other}': expected operator_only|invite_only|open|closed"
        )),
    }
}

fn parse_status_change(raw: &str) -> Result<AccountStatusChange, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "suspend" => Ok(AccountStatusChange::Suspend),
        "restore" => Ok(AccountStatusChange::Restore),
        "disable" => Ok(AccountStatusChange::Disable),
        "delete" => Ok(AccountStatusChange::Delete),
        other => Err(format!(
            "unknown status action '{other}': expected suspend|restore|disable|delete"
        )),
    }
}

async fn connect_store() -> Result<Store, String> {
    let url = env::var("TINSLEY_DATABASE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "set TINSLEY_DATABASE_URL (server role connection string; never printed)".to_string()
        })?;
    let store = Store::connect(&url, StoreConfig::default().with_max_connections(2))
        .await
        .map_err(|e| format!("database connect failed: {}", store_err(&e)))?;
    store
        .check_schema_version()
        .await
        .map_err(|e| format!("database schema check failed: {}", store_err(&e)))?;
    Ok(store)
}

pub fn run(cmd: AccountCmd) -> Result<(), String> {
    if let AccountCmd::AuthSmoke {
        host,
        port,
        username,
        password,
        hold_ms,
    } = cmd
    {
        let password = resolve_password(password, "auth-smoke")?;
        return probe::auth_smoke(probe::AuthSmokeArgs {
            host,
            port,
            username,
            password,
            hold_ms,
        });
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime: {e}"))?;
    rt.block_on(run_db(cmd))
}

async fn run_db(cmd: AccountCmd) -> Result<(), String> {
    let store = connect_store().await?;
    let value: Value = match cmd {
        AccountCmd::AuthSmoke { .. } => unreachable!("auth-smoke handled before DB connect"),
        AccountCmd::ServiceClientCreate {
            client_id,
            name,
            scopes,
        } => {
            if scopes.is_empty() {
                return Err("--scopes must list at least one scope".into());
            }
            let scope_refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
            let created = store
                .create_service_client(&client_id, &name, &scope_refs)
                .await
                .map_err(|e| store_err(&e))?;
            json!({
                "client_id": created.client_id,
                "name": created.name,
                "scopes": created.scopes,
                "token": created.token,
                "token_shown_once": true,
            })
        }
        AccountCmd::InviteCreate {
            max_uses,
            expires_in_seconds,
            note,
            actor,
        } => {
            let expires_at = match expires_in_seconds {
                None => None,
                Some(0) => return Err("--expires-in-seconds must be >= 1".into()),
                Some(secs) => {
                    if secs > 366 * 24 * 3600 {
                        return Err("--expires-in-seconds too large".into());
                    }
                    Some(Utc::now() + chrono::Duration::seconds(secs as i64))
                }
            };
            let note = note.as_deref().map(str::trim).filter(|n| !n.is_empty());
            let inv = store
                .issue_invite(&actor, max_uses, expires_at, note)
                .await
                .map_err(|e| store_err(&e))?;
            json!({
                "invite_id": inv.invite_id,
                "code": inv.code,
                "max_uses": inv.max_uses,
                "expires_at": inv.expires_at,
                "created_by": inv.created_by,
                "code_shown_once": true,
            })
        }
        AccountCmd::Register {
            username,
            password,
            display_name,
            invite_code,
            policy,
            idempotency_key,
            actor,
        } => {
            let password = resolve_password(password, "register")?;
            let policy = parse_policy(&policy)?;
            let req = RegisterAccountRequest {
                username,
                password,
                display_name,
                invite_code,
                policy,
                actor,
                idempotency_key,
                existing_account: false,
            };
            let resp = store
                .register_account(&req)
                .await
                .map_err(|e| store_err(&e))?;
            serde_json::to_value(&resp).map_err(|e| format!("serialize response: {e}"))?
        }
        AccountCmd::Get {
            account_id,
            username,
        } => {
            let acc = match (account_id, username) {
                (Some(id), _) => {
                    let id = parse_account_id(&id)?;
                    store.get_account(id).await.map_err(|e| store_err(&e))?
                }
                (None, Some(user)) => store
                    .get_account_by_username(&user)
                    .await
                    .map_err(|e| store_err(&e))?,
                (None, None) => return Err("pass --account-id or --username".into()),
            };
            account_json(&acc)
        }
        AccountCmd::State { account_id } => {
            let id = parse_account_id(&account_id)?;
            let acc = store.get_account(id).await.map_err(|e| store_err(&e))?;
            let state = store.load_account_state(id).await.map_err(|e| store_err(&e))?;
            json!({
                "account_id": id.to_string(),
                "username_norm": acc.username_norm,
                "role_id": acc.role_id,
                "state_rev": acc.state_rev,
                "state": state,
            })
        }
        AccountCmd::List { limit, offset } => {
            let accounts = store
                .list_accounts(limit, offset)
                .await
                .map_err(|e| store_err(&e))?;
            Value::Array(accounts.iter().map(account_json).collect())
        }
        AccountCmd::Status {
            account_id,
            action,
            reason,
            actor,
        } => {
            let id = parse_account_id(&account_id)?;
            let change = parse_status_change(&action)?;
            let acc = store
                .set_account_status(id, change, &actor, reason.as_deref())
                .await
                .map_err(|e| store_err(&e))?;
            account_json(&acc)
        }
        AccountCmd::CredentialReset {
            account_id,
            expires_in_seconds,
            must_change,
            actor,
        } => {
            let id = parse_account_id(&account_id)?;
            if !(1..=7 * 24 * 3600).contains(&expires_in_seconds) {
                return Err("--expires-in-seconds must be in 1..=604800".into());
            }
            let revoked = store
                .revoke_account_sessions(id, &actor)
                .await
                .map_err(|e| store_err(&e))?;
            let ticket = store
                .issue_enrollment_ticket(
                    &actor,
                    id,
                    Duration::from_secs(expires_in_seconds),
                    must_change,
                )
                .await
                .map_err(|e| store_err(&e))?;
            json!({
                "account_id": ticket.account_id.to_string(),
                "ticket_id": ticket.ticket_id,
                "ticket": ticket.token,
                "expires_at": ticket.expires_at,
                "must_change": ticket.must_change,
                "sessions_revoked": revoked,
                "ticket_shown_once": true,
            })
        }
        AccountCmd::RedeemTicket { ticket, password } => {
            let password = resolve_password(password, "redeem-ticket")?;
            let resp = store
                .redeem_enrollment_ticket(&ticket, &password)
                .await
                .map_err(|e| store_err(&e))?;
            json!({
                "account_id": resp.account_id.to_string(),
                "username_norm": resp.username_norm,
                "status": resp.status,
                "must_change": resp.must_change,
                "state_rev": resp.state_rev,
            })
        }
        AccountCmd::SessionRevoke { account_id, actor } => {
            let id = parse_account_id(&account_id)?;
            let revoked = store
                .revoke_account_sessions(id, &actor)
                .await
                .map_err(|e| store_err(&e))?;
            json!({
                "account_id": id.to_string(),
                "sessions_revoked": revoked,
            })
        }
        AccountCmd::PolicyGet => {
            let policy = store.get_registration_policy().await.map_err(|e| store_err(&e))?;
            json!({ "policy": policy.as_str() })
        }
        AccountCmd::PolicySet { policy, actor } => {
            let policy = parse_policy(&policy)?;
            let applied = store
                .set_registration_policy(policy, &actor)
                .await
                .map_err(|e| store_err(&e))?;
            json!({ "policy": applied.as_str() })
        }
        AccountCmd::WelcomeTemplatePublish {
            sender,
            subject,
            body,
            attachments_json,
            activate,
            actor,
        } => {
            let attachments: Vec<Value> = match attachments_json {
                None => Vec::new(),
                Some(raw) => serde_json::from_str(&raw)
                    .map_err(|e| format!("--attachments-json must be a JSON array: {e}"))?,
            };
            let template = WelcomeTemplate {
                sender,
                subject,
                body,
                attachments,
            };
            let rev = store
                .publish_welcome_template(&template, &actor)
                .await
                .map_err(|e| store_err(&e))?;
            let activated = if activate {
                store
                    .set_welcome_active(Some(rev.revision), true, &actor)
                    .await
                    .map_err(|e| store_err(&e))?;
                true
            } else {
                false
            };
            json!({
                "revision": rev.revision,
                "created_by": rev.created_by,
                "created_at": rev.created_at,
                "activated": activated,
            })
        }
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&value).map_err(|e| format!("serialize output: {e}"))?
    );
    Ok(())
}
