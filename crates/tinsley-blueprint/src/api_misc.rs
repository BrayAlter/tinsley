//! Capabilities, overview, builds and audit endpoints.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::sha256::sha256_file;
use crate::util::{modified_ms, now_ms, read_json, redact};
use crate::AppState;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::sync::Arc;

pub fn capabilities_value() -> Value {
    capabilities_value_for_mode(false, false)
}

/// Build one capability entry. `note` is the short, user-facing description
/// (no table/view/migration names); implementation details live under
/// `technical` and failure blockers under `diagnostics`.
#[allow(clippy::too_many_arguments)]
fn capability(
    id: &str,
    label: &str,
    status: &str,
    note: &str,
    mode: &str,
    endpoints: &[&str],
    storage: &[&str],
    migrations: &[&str],
    implementation: &str,
    blockers: &[&str],
    failure_mode: &str,
) -> Value {
    json!({
        "id": id,
        "label": label,
        "status": status,
        "note": note,
        "mode": mode,
        "technical": {
            "mode": mode,
            "endpoints": endpoints,
            "storage": storage,
            "migrations": migrations,
            "implementation": implementation,
        },
        "diagnostics": {
            "blockers": blockers,
            "failure_mode": failure_mode,
        },
    })
}

pub fn capabilities_value_for_mode(db_mode: bool, account_api_configured: bool) -> Value {
    capabilities_value_for_config(db_mode, account_api_configured, true, None)
}

pub fn capabilities_value_for_config(
    db_mode: bool,
    account_api_configured: bool,
    protected_configured: bool,
    protected_error: Option<&str>,
) -> Value {
    let mode = if db_mode { "database" } else { "file" };
    let protection_ok = !db_mode || protected_configured;
    let protection_error = protected_error.unwrap_or(
        "TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS is not configured; account mutations fail closed",
    );
    let protection_blocker_owned = format!(
        "Account mutation protection is misconfigured: {protection_error}; all account mutations fail closed with 503 PROTECTED_ACCOUNT_CONFIG_INVALID"
    );
    let protection_blocker = protection_blocker_owned.as_str();
    let api_ready = db_mode && account_api_configured && protection_ok;
    let api_blocker = "Server account API is not configured (requires loopback TINSLEY_SERVER_ACCOUNT_API_URL and a scoped TINSLEY_SERVER_SERVICE_TOKEN); mutation fails closed with 503 DB_MODE_UNAVAILABLE";
    let mut api_blockers: Vec<&str> = Vec::new();
    if db_mode && !protection_ok {
        api_blockers.push(protection_blocker);
    }
    if !account_api_configured {
        api_blockers.push(api_blocker);
    }
    let protection_disabled_note = |action: &str| {
        format!(
            "Account mutation protection is misconfigured (TINSLEY_BLUEPRINT_PROTECTED_ACCOUNT_IDS missing or malformed); {action} fails closed with 503 PROTECTED_ACCOUNT_CONFIG_INVALID."
        )
    };
    let account_creation_protection_note = protection_disabled_note("account creation");
    let password_reset_protection_note = protection_disabled_note("credential reset");
    let kick_protection_note = protection_disabled_note("session revocation");
    let invite_protection_note = protection_disabled_note("invite creation");
    let status_protection_note = protection_disabled_note("status changes");
    let mut features = vec![
        capability(
            "overview",
            "Overview command center",
            "implemented",
            "Real service, process and dataset status; unavailable metrics are reported as null.",
            mode,
            &["GET /api/overview"],
            if db_mode { &["game.v_account_summary", "ops.v_online_sessions", "admin.audit_log"][..] } else { &["local saves", "sessions.json", "local diagnostics"][..] },
            &[],
            if db_mode { "Account/session counters read from database views; local telemetry and services remain local." } else { "Local save discovery, session registry, service probes and metrics." },
            &[],
            "Read-only endpoint",
        ),
        capability(
            "players",
            "Players list and detail",
            "implemented",
            if db_mode { "Database mode: account identity, sessions, gameplay, inventory, roster, quests and mail are read-only from the database; local save files are never read and gameplay edits are disabled." } else { "Read from real save files in the data directory." },
            mode,
            &["GET /api/players", "GET /api/players/{account}"],
            if db_mode { &["game.v_account_summary", "ops.v_online_sessions", "game.v_player_*", "game.v_account_snapshots", "game.v_mail_claims", "admin.mail_*", "admin.audit_log"][..] } else { &["progress_*.json", "prog_*.json", "local saves"][..] },
            if db_mode { &["0006"][..] } else { &[] },
            if db_mode { "Read-only security_invoker views plus admin mail tables; world-level and current-task-objective placeholders remain explicit." } else { "Save file parsing with metadata resolution." },
            if db_mode { &["Gameplay/snapshot mutations remain server-owned; Blueprint holds no write grant on game/access tables."][..] } else { &[][..] },
            if db_mode { "Read-only views; mutation endpoints return 503 DB_MODE_UNAVAILABLE" } else { "Read-only endpoints" },
        ),
        capability(
            "catalog",
            "Game catalog",
            "implemented",
            "Merged authored item and progression data with optional local enrichment and assets.",
            mode,
            &["GET /api/catalog", "GET /api/catalog/meta", "GET /api/catalog/entities", "GET /api/catalog/raw"],
            &["local authored datasets", "local assets"],
            &[],
            "Read-only local dataset/catalog resolution.",
            &[],
            "Read-only endpoints",
        ),
        capability(
            "sparrow_post_mail",
            "Sparrow Post mail",
            if db_mode { "partial" } else { "implemented" },
            if db_mode { "Database mode: options, preview, send and history use database admin mail tables and read-only account views. Delivery is pushed to online sessions by the server; mailbox claim details beyond the read-only projection remain server-owned." } else { "Writes the shared admin mail file read by the game server (mail ids from 1000)." },
            mode,
            &["GET /api/mail/options", "POST /api/mail/preview", "POST /api/mail/send", "GET /api/mail"],
            if db_mode { &["game.v_account_summary", "game.v_player_roster", "game.v_mail_claims", "admin.reward_policy_*", "admin.mail_batches", "admin.mail_messages", "admin.mail_recipients", "admin.audit_log"][..] } else { &["mail.json", "mail_deliveries.json", "per-account mail state files"][..] },
            if db_mode { &["0006", "0007"][..] } else { &[] },
            if db_mode { "Transactional admin.mail_* writes plus admin audit; duplicate-character ownership checked against game.v_player_roster; server live_notify + poll fallback delivers to online sessions and stamps delivered_at once via the 0007 column grant." } else { "Shared mail.json with recipient snapshots; local mail_deliveries.json history." },
            if db_mode { &["Mailbox read/delete/claim timestamps beyond the readable game.v_mail_claims projection are server-owned; live push depends on the server notify path or 2s poll fallback.", "Broadcast recipients are materialized at send time; future accounts are not included."][..] } else { &[][..] },
            if db_mode { "Partial read projection; send fails closed on duplicate character ownership or missing canonical id" } else { "Local file writes; corrupt files fail closed" },
        ),
        capability(
            "reward_policy",
            "Reward policy engine",
            "implemented",
            if db_mode { "Database mode: reward policy versions and the active pointer are stored immutably in the database; changes are audited in one transaction." } else { "Deterministic preview, protected items and versioned immutable history." },
            mode,
            &["GET /api/rewards/policy", "PUT /api/rewards/policy", "POST /api/rewards/reset", "POST /api/rewards/preview"],
            if db_mode { &["admin.reward_policy_versions", "admin.reward_policy_active", "admin.audit_log"][..] } else { &["reward_policy.json"][..] },
            if db_mode { &["0001"][..] } else { &[] },
            if db_mode { "Immutable version insert plus active-pointer update and admin audit in one transaction; shared tinsley-policy evaluation for preview." } else { "Atomic local policy file with versioned history." },
            &[],
            "Read-only preview; mutations require owner/admin, confirmation and reason",
        ),
        capability(
            "economy_profiles",
            "Economy profiles",
            "partial",
            if db_mode { "Database mode: economy profiles and the active pointer are stored in the database; only supported Vitality fields are applied by the server, and unsupported fields are reported honestly." } else { "Profiles can be stored and activated, but only supported Vitality fields are applied by the server; unsupported fields are reported honestly." },
            mode,
            &["GET /api/economy/profiles", "POST /api/economy/profiles", "PUT /api/economy/profiles/{id}", "POST /api/economy/profiles/{id}/activate", "POST /api/economy/profiles/{id}/deactivate"],
            if db_mode { &["admin.economy_profiles", "admin.economy_active", "admin.audit_log"][..] } else { &["economy_profiles.json", "economy_active.json"][..] },
            if db_mode { &["0001"][..] } else { &[] },
            if db_mode { "Profile JSONB rows plus active pointer and admin audit in one transaction." } else { "Atomic local profile files." },
            &["Server-side application is limited to supported Vitality fields; other stored fields are not applied (v1 scope)."][..],
            "Unsupported fields are stored and reported in unsupported_fields",
        ),
        capability(
            "quest_inspector",
            "Quest inspector",
            if db_mode { "implemented" } else { "partial" },
            if db_mode { "Database mode: read-only quest diagnostics combine authored task definitions with database player quest state; local save files are never read." } else { "Read-only diagnostics over authored task definitions and local saves with static evidence-blocked predicates." },
            mode,
            &["GET /api/quests/inspect", "GET /api/quests/export"],
            if db_mode { &["local tasks.json", "game.v_player_quest_states", "game.v_player_quest_completions", "game.v_player_quest_accepted", "game.v_player_progress"][..] } else { &["local tasks.json", "local saves"][..] },
            if db_mode { &["0006"][..] } else { &[] },
            if db_mode { "Authored task predicates plus read-only gameplay views; tracked_tasks helper document is not exposed; unknown account returns 404." } else { "Authored tasks plus local save/progression parsing." },
            &[],
            "Read-only endpoints",
        ),
        capability(
            "monitoring",
            "Clockwork monitoring",
            "implemented",
            "Bounded log tails with secret redaction; native process and host telemetry without shell subprocesses.",
            mode,
            &["GET /api/monitor/status", "GET /api/monitor/logs", "GET /api/monitor/history", "GET /api/monitor/export"],
            &["local logs", "local metrics history"],
            &[],
            "Native Win32 probes (no PowerShell/netstat subprocesses); bounded history.",
            &[],
            "Read-only endpoints; export is read-only",
        ),
        capability(
            "archive_checkpoints",
            "Archive checkpoints",
            if db_mode { "partial" } else { "implemented" },
            if db_mode { "Database mode: legacy local checkpoints remain readable, inspectable and verifiable; snapshot metadata is read-only from the database. Create, clone and restore are unavailable until the server exposes a snapshot command API." } else { "List, inspect, verify, create, clone and restore; restore and clone require gateways stopped and refuse protected names." },
            mode,
            &["GET /api/archive/checkpoints", "GET /api/archive/checkpoints/{name}", "POST /api/archive/checkpoints/{name}/verify", "POST /api/archive/checkpoints", "POST /api/archive/clone", "POST /api/archive/restore"],
            if db_mode { &["local legacy checkpoint directories", "game.v_account_snapshots"][..] } else { &["local checkpoint directories", "local saves"][..] },
            if db_mode { &["0006"][..] } else { &[] },
            if db_mode { "Legacy read-only local listing/verify; metadata-only snapshot inventory from game.v_account_snapshots (payload excluded)." } else { "File checkpoints with cross-process advisory lock and pre-write checkpoints." },
            if db_mode { &["Server/store snapshot create/clone/restore command API is not exposed; Blueprint has no write grant on game.account_snapshots (503 DB_MODE_UNAVAILABLE)."][..] } else { &[][..] },
            if db_mode { "Create/clone/restore return 503 DB_MODE_UNAVAILABLE and write nothing locally" } else { "Owner/admin + Developer Mode + confirmation + offline gateway gate" },
        ),
        capability(
            "welcome_mail",
            "Welcome Mail configuration",
            "implemented",
            if db_mode { "Database mode: Welcome Mail drafts stay in memory until activation; revisions and the active template are immutable in the database, and test mail is written to the admin mail tables. Automatic delivery and claims are server-owned." } else { "File-backed template, ledger and test history under the canonical Blueprint shared directory." },
            mode,
            &["GET /api/mail/welcome", "PUT /api/mail/welcome/draft", "POST /api/mail/welcome/activate", "POST /api/mail/welcome/disable", "POST /api/mail/welcome/enable", "POST /api/mail/welcome/test"],
            if db_mode { &["admin.welcome_template_revisions", "admin.welcome_active", "admin.mail_*", "admin.audit_log", "process-local draft"][..] } else { &["welcome_mail.json", "welcome_deliveries.json", "welcome_test_history.json"][..] },
            if db_mode { &["0001", "0006"][..] } else { &[] },
            if db_mode { "Immutable revision publish + active pointer via tinsley_store; test mail single transaction; draft in memory only." } else { "Atomic local JSON files." },
            &["Unactivated Welcome drafts are process-local and do not survive a Blueprint restart until a persistent draft table exists."][..],
            "Exact confirmation tokens; protected item validation; corrupt files fail closed",
        ),
        capability(
            "developer_mode",
            "Developer Mode offline edits",
            if db_mode { "unavailable" } else { "implemented" },
            if db_mode { "Database mode: Developer Mode cannot edit player saves or create/restore snapshots because the game server exposes no admin gameplay command API; these actions fail closed without local or database writes. Account administration and service control remain separately available." } else { "Owner/admin plus password re-entry, confirmation token and automatic pre-edit checkpoint; gateways must be stopped." },
            mode,
            &["POST /api/players/{account}/dev/items", "POST /api/players/{account}/dev/wallet", "POST /api/auth/developer-mode"],
            if db_mode { &["no server gameplay command API", "no Blueprint write grant on game/access tables"][..] } else { &["local saves", "local checkpoints", "admins.json audit.jsonl"][..] },
            if db_mode { &["0006"][..] } else { &[] },
            if db_mode { "Blueprint refuses item/wallet/snapshot mutations; only read-only gameplay views and account administration are available." } else { "Offline-gated save edits with checkpoint and audit." },
            if db_mode { &["Server admin gameplay command API is not exposed: the loopback server account API provides only account administration (invites, account create/status/credential-reset/sessions-revoke); no item, wallet or snapshot command route exists.", "tinsley_blueprint holds no INSERT/UPDATE/DELETE grant on game or access tables (health reports game_write_privilege=false)."][..] } else { &[][..] },
            if db_mode { "503 DB_MODE_UNAVAILABLE; no local save writes and no database writes" } else { "Owner/admin + Developer Mode + confirm token + offline gate" },
        ),
        capability(
            "foundry",
            "Foundry diagnostics",
            "implemented",
            "Dataset hashes, blocker registry rows, recordings, compatibility report and redacted diagnostic bundle.",
            mode,
            &["GET /api/foundry/summary", "GET /api/foundry/blockers", "GET /api/foundry/recordings", "POST /api/foundry/diagnostic-bundle"],
            &["local datasets", "local docs", "local recordings"],
            &[],
            "Read-only local diagnostics; bundle export redacts secrets.",
            &[],
            "Read-only endpoints; bundle export writes no state",
        ),
        capability(
            "service_control",
            "Service control",
            "implemented",
            "Start, stop and restart the game gateway and recorder with configured-binary and tracked-child ownership verification; Developer Mode is required.",
            mode,
            &["GET /api/services", "POST /api/services/{id}/start", "POST /api/services/{id}/stop", "POST /api/services/{id}/restart"],
            &["local process supervision", "configured binaries"],
            &[],
            "Tracked-child ownership check; serialized lifecycle transitions; no game-state JSON writes.",
            &[],
            "Owner/admin + Developer Mode + CSRF",
        ),
        capability(
            "audit_log",
            "Persistent audit history",
            "implemented",
            if db_mode { "Database mode: merged read of the durable database admin audit trail and the local Blueprint audit file with secret redaction." } else { "Append-only local audit file with secret redaction." },
            mode,
            &["GET /api/audit"],
            if db_mode { &["admin.audit_log", "local audit.jsonl"][..] } else { &["local audit.jsonl"][..] },
            if db_mode { &["0001"][..] } else { &[] },
            if db_mode { "Merged admin.audit_log + blueprint_local_audit read model with near-duplicate dedupe and value redaction." } else { "Append-only local audit.jsonl." },
            &[],
            "Owner/admin read; secrets never recorded",
        ),
        capability(
            "builds",
            "Build information",
            "partial",
            "Read-only binary hashes and build provenance; deployment and rollback actions are unavailable.",
            mode,
            &["GET /api/builds"],
            &["local target binaries", "embedded build provenance"],
            &[],
            "Scans local release/verified baseline binaries; compares current binary hash and verified tag.",
            &["Deployment/rollback actions are unavailable (P2 scope)."][..],
            "Read-only report; deployment_supported=false",
        ),
        capability(
            "semantic_metadata",
            "Semantic metadata resolution",
            "implemented",
            "Read-only resolution of quest names, objectives, currency names/icons, map locations and gameplay terminology from authored local tables; unresolved values keep explicit technical-ID fallbacks.",
            mode,
            &["GET /api/metadata"],
            &["local metadata.json", "localization tables"],
            &[],
            "Authored-table resolution with explicit unresolved fallbacks.",
            &[],
            "Read-only endpoint",
        ),
        capability(
            "account_creation",
            "Account creation",
            if api_ready { "implemented" } else { "unavailable" },
            if api_ready { "Database mode: account creation is available through the server account API with owner/admin confirmation; passwords are sent only to the server and never logged." } else if db_mode && !protection_ok { account_creation_protection_note.as_str() } else if db_mode { "Database mode requires the loopback server account API URL and scoped service token; account creation fails closed." } else { "Account creation is unavailable in file mode because the game server exposes no file-based account integration." },
            mode,
            &["POST /api/accounts"],
            &["game.accounts (server-owned)", "admin.audit_log"],
            if db_mode { &["0001"][..] } else { &[] },
            "Proxy POST /api/accounts -> POST /account-api/v1/accounts (scope accounts:create; confirmation CREATE ACCOUNT).",
            if api_ready { &[][..] } else if db_mode { &api_blockers[..] } else { &["Account creation requires database mode and a configured loopback server account API."][..] },
            if api_ready { "Owner/admin + confirm CREATE ACCOUNT; password forwarded only to server" } else { "Unavailable (503 DB_MODE_UNAVAILABLE in both file mode and DB mode without account API)" },
        ),
        capability(
            "password_reset",
            "Player password reset",
            if api_ready { "implemented" } else { "unavailable" },
            if api_ready { "Database mode: password reset issues a one-time enrollment ticket and revokes sessions through the server account API." } else if db_mode && !protection_ok { password_reset_protection_note.as_str() } else if db_mode { "Database mode requires the loopback server account API URL and scoped service token; credential reset fails closed." } else { "Password reset is unavailable in file mode because the game server exposes no integration for it." },
            mode,
            &["POST /api/accounts/{id}/credential-reset"],
            &["access.enrollment_tickets (server-owned)", "admin.audit_log"],
            if db_mode { &["0001"][..] } else { &[] },
            "Proxy credential-reset request (scope accounts:reset); one-time tenr_ ticket returned once and never logged/audited.",
            if api_ready { &[][..] } else if db_mode { &api_blockers[..] } else { &["Password reset requires database mode and a configured loopback server account API."][..] },
            if api_ready { "Owner/admin + confirm RESET CREDENTIAL; protected accounts refused" } else { "Unavailable" },
        ),
        capability(
            "kick_player",
            "Kick player",
            if api_ready { "implemented" } else { "unavailable" },
            if api_ready { "Database mode: active session revocation is available through the server account API and invalidates the session lease." } else if db_mode && !protection_ok { kick_protection_note.as_str() } else if db_mode { "Database mode requires the loopback server account API URL and scoped service token; session revocation fails closed." } else { "Kick is unavailable in file mode because the game server exposes no kick operation to Blueprint." },
            mode,
            &["POST /api/accounts/{id}/sessions/revoke"],
            &["ops.account_sessions (server-owned)", "admin.audit_log"],
            if db_mode { &["0001"][..] } else { &[] },
            "Proxy sessions/revoke (scope sessions:revoke); server revokes active leases and bumps state_rev.",
            if api_ready { &[][..] } else if db_mode { &api_blockers[..] } else { &["Session revocation requires database mode and a configured loopback server account API."][..] },
            if api_ready { "Owner/admin + confirm REVOKE SESSIONS; protected accounts refused" } else { "Unavailable" },
        ),
        capability(
            "account_directory",
            "Account directory and access reads (database mode)",
            if db_mode { "implemented" } else { "unavailable" },
            if db_mode { "Database mode: account list and detail, invite history and registration policy are read-only database views with protected-account annotations; account mutations are proxied to the server account API." } else { "Account directory, invite history and registration-policy endpoints are only available in explicit database mode." },
            mode,
            &["GET /api/accounts", "GET /api/accounts/{id}", "GET /api/accounts/invites", "GET /api/accounts/registration-policy"],
            if db_mode { &["game.v_account_summary", "ops.v_online_sessions", "admin.audit_log", "access.v_invite_codes", "access.v_registration_settings"][..] } else { &[][..] },
            if db_mode { &["0001", "0006"][..] } else { &[][..] },
            if db_mode { "Read-only queries over account/session/audit views; protected accounts are annotated; invite code_hash is never exposed; registration policy is read-only." } else { "Unavailable outside explicit database mode." },
            if db_mode { &[][..] } else { &["Account directory endpoints require explicit database mode."][..] },
            if db_mode { "Read-only endpoints; account mutations are separate owner/admin routes via the server account API" } else { "503 DB_MODE_UNAVAILABLE in file mode" },
        ),
        capability(
            "invite_creation",
            "Invite code creation (database mode)",
            if api_ready { "implemented" } else { "unavailable" },
            if api_ready { "Database mode: invite codes are created through the server account API with owner/admin confirmation; the one-time code is returned once and never logged or audited." } else if db_mode && !protection_ok { invite_protection_note.as_str() } else if db_mode { "Database mode requires the loopback server account API URL and scoped service token; invite creation fails closed (503 DB_MODE_UNAVAILABLE)." } else { "Invite creation is unavailable in file mode because the game server exposes no file-based account integration." },
            mode,
            &["POST /api/accounts/invites"],
            &["access.invite_codes (server-owned)", "access.service_clients", "admin.audit_log"],
            if db_mode { &["0001"][..] } else { &[][..] },
            "Proxy POST /api/accounts/invites -> POST /account-api/v1/invites (scope accounts:invite; confirmation CREATE INVITE CODE).",
            if api_ready { &[][..] } else if db_mode { &api_blockers[..] } else { &["Invite creation requires database mode and a configured loopback server account API."][..] },
            if api_ready { "Owner/admin + confirm CREATE INVITE CODE; one-time tinv_ code returned once" } else { "Unavailable (503 DB_MODE_UNAVAILABLE in DB mode without API; 503 in file mode)" },
        ),
        capability(
            "ban_player",
            "Ban player",
            "unavailable",
            if db_mode { "Database mode: use account status management (suspend, disable or delete) instead; the legacy file-mode ban operation does not exist." } else { "The legacy file-mode ban capability is unavailable." },
            mode,
            &[],
            &[],
            &[],
            if db_mode { "Account status moderation is exposed separately via account_status_management." } else { "No gateway integration." },
            &["Legacy file-mode ban has no gateway integration; use account_status_management in database mode."][..],
            "Unavailable",
        ),
        capability(
            "unban_player",
            "Unban player",
            "unavailable",
            if db_mode { "Database mode: use account status management (restore) instead; the legacy file-mode unban operation does not exist." } else { "The legacy file-mode unban capability is unavailable." },
            mode,
            &[],
            &[],
            &[],
            if db_mode { "Account restore is exposed separately via account_status_management." } else { "No gateway integration." },
            &["Legacy file-mode unban has no gateway integration; use account_status_management restore in database mode."][..],
            "Unavailable",
        ),
        capability(
            "account_status_management",
            "Account status management (database mode)",
            if api_ready { "implemented" } else { "unavailable" },
            if api_ready { "Owner/admin can suspend, restore, disable or delete accounts through the server account API with confirmation echo and audit; Blueprint never writes game tables, and protected accounts are refused." } else if db_mode && !protection_ok { status_protection_note.as_str() } else if db_mode { "Database mode account API URL/token not configured; status mutations fail closed (503 DB_MODE_UNAVAILABLE)." } else { "Only available in explicit database mode." },
            mode,
            &["POST /api/accounts/{id}/status"],
            &["game.accounts (server-owned)", "ops.account_sessions (server-owned)", "admin.audit_log"],
            if db_mode { &["0001"][..] } else { &[] },
            "Proxy account status change (scope accounts:moderate); server transaction updates status, bumps state_rev, revokes active leases on suspend/disable/delete and writes admin audit. Blueprint refuses protected account ids before calling the API.",
            if api_ready { &[][..] } else if db_mode { &api_blockers[..] } else { &["Account status management requires explicit database mode."][..] },
            if api_ready { "Owner/admin + confirm echo account id; protected accounts refused with 409 PROTECTED_ACCOUNT" } else { "Unavailable" },
        ),
        capability(
            "economy_scheduling",
            "Economy scheduling",
            "unavailable",
            "Scheduled economy rotations are planned for a later phase and are not implemented.",
            mode,
            &[],
            &[],
            &[],
            "Not implemented.",
            &["Economy scheduling is deferred to P2/P3."][..],
            "Unavailable",
        ),
        capability(
            "deployment_rollback",
            "Build deployment/rollback",
            "unavailable",
            "Binary deployment and rollback are planned for a later phase; Blueprint only reports available binaries.",
            mode,
            &[],
            &[],
            &[],
            "Not implemented; read-only build report only.",
            &["Deployment/rollback is deferred to P2."][..],
            "Unavailable",
        ),
    ];
    if db_mode {
        features.push(capability(
            "database_mode",
            "Blueprint database mode",
            "implemented",
            "Explicit database mode connects as the least-privilege Blueprint role with read-only gameplay views, admin configuration tables and a loopback account API for account mutations; unsupported file mutations fail closed.",
            mode,
            &["GET /api/database/health"],
            &["game views", "admin tables", "access views"],
            &["0001", "0006", "0007"],
            "TINSLEY_BLUEPRINT_DB_MODE=1 gate; tinsley_blueprint role; schema version check; no local game-state JSON initialization.",
            &[],
            "Startup fails closed on gate/schema/connection error; no silent file-mode fallback",
        ));
        features.push(capability(
            "database_health",
            "Database health and privilege posture",
            "implemented",
            "Reports connectivity, schema version, least-privilege role, relation privileges, pool state and missing grants without exposing URLs or tokens.",
            mode,
            &["GET /api/database/health"],
            &["game.*", "ops.*", "admin.*", "access.*"],
            &["0006"],
            "Read-only probes for schema, role, pool, required/recommended relation SELECT grants and game/access write-privilege assertion.",
            &[],
            "503 DB_MODE_UNAVAILABLE in file mode; degraded status if a grant or schema check fails",
        ));
        features.push(capability(
            "gameplay_read_models",
            "Gameplay progression read models (database mode)",
            "implemented",
            "Read-only gameplay progression, characters, roster, inventory, wallets, unique items, quests and team state are available in the player dossier; all gameplay mutations remain server-owned.",
            mode,
            &["GET /api/players", "GET /api/players/{account}", "GET /api/quests/inspect"],
            &["game.v_player_progress", "game.v_player_characters", "game.v_player_roster", "game.v_player_inventory", "game.v_player_wallets", "game.v_player_wallet_legacy", "game.v_player_unique_items", "game.v_player_quest_states", "game.v_player_quest_completions", "game.v_player_quest_accepted", "game.v_player_team_state", "game.v_player_team_members"],
            &["0006"],
            "security_invoker views with narrow base-column SELECT grants; no write privilege on game/access tables; snapshot payload/code_hash/credentials excluded.",
            &["Gameplay mutations remain server-owned; no server admin gameplay command API is exposed (see developer_mode blockers)."][..],
            "Read-only views; gameplay mutation endpoints fail closed",
        ));
        features.push(capability(
            "account_snapshots",
            "Account snapshots and recovery (database mode)",
            "partial",
            "Snapshot metadata is listed read-only in the player dossier and archive view; snapshot create, clone and restore are server-owned and unavailable in Blueprint.",
            mode,
            &["GET /api/players/{account}", "GET /api/archive/checkpoints"],
            &["game.v_account_snapshots", "game.account_snapshots (server-owned)"],
            &["0006"],
            "Metadata-only view (snapshot_id, account_id, name, source, source_revision, created_at, sha256, payload_ref); payload column never granted.",
            &["Server/store snapshot create/clone/restore command API is not exposed; Blueprint has no write grant on game.account_snapshots."][..],
            "Read-only metadata; create/clone/restore fail closed with 503 DB_MODE_UNAVAILABLE",
        ));
        features.push(capability(
            "admin_gameplay_commands",
            "Server-owned admin gameplay commands",
            "unavailable",
            "Blueprint cannot grant items, adjust wallets or create/restore snapshots because the game server exposes no admin gameplay command route. Requests fail closed with no local or database writes.",
            mode,
            &["POST /api/players/{account}/dev/items", "POST /api/players/{account}/dev/wallet", "POST /api/archive/checkpoints", "POST /api/archive/clone", "POST /api/archive/restore"],
            &["none (no server gameplay command API)"],
            &["0006"],
            "Required server work: scoped loopback admin gameplay command API (item grant/remove, wallet adjust, snapshot create/restore) with confirmation, transaction, audit, checkpoint and lease protections; Blueprint would proxy only.",
            &["No server gameplay/admin command API exists: tinsley-server account API exposes only account administration routes (POST /account-api/v1/invites, POST /account-api/v1/accounts, GET /account-api/v1/accounts/{id}, POST /account-api/v1/accounts/{id}/credential-reset, POST /account-api/v1/accounts/{id}/status, POST /account-api/v1/sessions/revoke, POST /account-api/v1/enrollment/redeem).", "tinsley_blueprint holds no INSERT/UPDATE/DELETE privilege on game or access tables."][..],
            "503 DB_MODE_UNAVAILABLE; no local or database writes",
        ));
    }
    json!({
        "features": features,
        "mode": mode,
        "database_mode": db_mode,
        "account_api_configured": account_api_configured,
        "protected_account_config": {
            "valid": protection_ok,
            "configured": protected_configured,
            "env_var": crate::config::ProtectedAccountsConfig::ENV_VAR,
            "error": if db_mode && !protection_ok { Some(protection_error) } else { None },
        },
        "product": "BLUEPRINT",
        "phase": "Phase III",
        "stage": "G4",
        "capability_schema": 2,
        "expected_schema_version": if db_mode { json!(tinsley_store::expected_schema_version()) } else { Value::Null },
        "technical": {
            "metadata_only": true,
            "notes_are_user_facing": true,
            "implementation_details_field": "technical",
            "failure_blockers_field": "diagnostics.blockers",
        },
    })
}

pub async fn capabilities(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let db_mode = st.db.is_some();
    let account_api_configured = st
        .db
        .as_ref()
        .map(|d| d.account_api_configured())
        .unwrap_or(false);
    let (protected_configured, protected_error) = if db_mode {
        (
            st.cfg.protected_accounts.is_valid(),
            st.cfg.protected_account_config_error().map(str::to_string),
        )
    } else {
        (true, None)
    };
    Ok(Json(capabilities_value_for_config(
        db_mode,
        account_api_configured,
        protected_configured,
        protected_error.as_deref(),
    )))
}

fn dataset_summary(cfg: &crate::config::Config) -> Value {
    let mut files = 0usize;
    for name in crate::api_foundry::DATASET_FILES {
        if cfg.data_dir.join(name).is_file() {
            files += 1;
        }
    }
    let task_count = read_json::<Value>(&cfg.data_dir.join("tasks.json"))
        .and_then(|v| v.get("tasks").and_then(|t| t.as_object()).map(|m| m.len()))
        .unwrap_or(0);
    json!({
        "files": files,
        "task_count": task_count,
        "source": "data",
    })
}

fn mitm_stats(cfg: &crate::config::Config) -> (usize, Option<String>) {
    let mut count = 0usize;
    let mut newest: Option<(i64, String)> = None;
    if let Ok(rd) = fs::read_dir(cfg.data_dir.join("logs")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("mitm-") && name.ends_with(".log") {
                count += 1;
                let mt = modified_ms(&e.path()).unwrap_or(0);
                if newest.as_ref().map(|(m, _)| mt > *m).unwrap_or(true) {
                    newest = Some((mt, name));
                }
            }
        }
    }
    (count, newest.map(|(_, n)| n))
}

pub async fn overview_value(st: &Arc<AppState>) -> ApiResult<Value> {
    let now = now_ms();
    let (services, sys) = tokio::join!(
        crate::services::collect_services(&st.cfg),
        crate::services::system_metrics(st.cfg.probe_system, st.cfg.game_gate_port)
    );
    let db_stats = match &st.db {
        Some(rt) => Some(crate::db::overview_stats(rt.pool()).await?),
        None => None,
    };
    let gateway_up = services.iter().any(|s| s.id == "game_gateway" && s.healthy);
    let (online_players, online_source) = if let Some((_, _, online)) = &db_stats {
        (
            Some(*online as usize),
            format!(
                "ops.v_online_sessions (database mode; {} active session account(s))",
                online
            ),
        )
    } else if !gateway_up {
        (
            None,
            format!(
                "game gateway is not listening on port {}",
                st.cfg.game_gate_port
            ),
        )
    } else {
        match crate::data::load_sessions(&st.cfg) {
            Ok(Some(file)) => {
                let count = crate::data::fresh_session_count(&file, now);
                let age = (now - file.updated_at_ms).max(0);
                (
                    Some(count),
                    format!(
                        "sessions.json fresh ({} ms old, gateway_pid={}); {} fresh session(s)",
                        age,
                        file.gateway_pid
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "null".into()),
                        count
                    ),
                )
            }
            Ok(None) => (
                None,
                format!("session registry not written yet by the game gateway"),
            ),
            Err(e) => (None, format!("session registry unreadable: {e}")),
        }
    };
    let mut class_counts = serde_json::Map::new();
    for key in ["player", "tester", "synthetic", "unknown"] {
        class_counts.insert(key.to_string(), json!(0));
    }
    let registered_accounts: usize = if let Some((total, names, _)) = &db_stats {
        for name in names {
            let (class, _) = crate::api_players::classify_account(name);
            let cur = class_counts
                .get(class)
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            class_counts.insert(class.to_string(), json!(cur + 1));
        }
        *total as usize
    } else {
        let accounts = crate::data::discover_accounts(&st.cfg.data_dir);
        for info in &accounts {
            let (class, _) = crate::api_players::classify_account(&info.account);
            let cur = class_counts
                .get(class)
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            class_counts.insert(class.to_string(), json!(cur + 1));
        }
        accounts.len()
    };
    let last_backup = st
        .store
        .last_backup()
        .map(|(name, ts)| json!({"name": name, "created_at_ms": ts}));
    let (capture_files, latest_capture) = mitm_stats(&st.cfg);
    let recorder_healthy = services
        .iter()
        .filter(|s| s.id.starts_with("recorder"))
        .any(|s| s.healthy);
    let maintenance: Value = read_json(&st.store.bp_path("maintenance.json"))
        .unwrap_or_else(|| json!({"enabled": false, "message": ""}));
    let maintenance_enabled = maintenance
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let maintenance_message = maintenance
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut audit = st.store.read_audit();
    audit.reverse();
    let recent_audit: Vec<Value> = audit.iter().take(10).map(|e| json!(e)).collect();
    let recent_activity: Vec<Value> = audit
        .iter()
        .take(10)
        .map(|e| {
            json!({
                "ts_ms": e.ts_ms,
                "kind": e.action,
                "message": format!("{} {} {} ({})", e.actor, e.action, e.target, e.result),
            })
        })
        .collect();

    let blueprint_seconds = ((now - st.started_ms) as f64 / 1000.0).max(0.0);
    let cpu_available = sys.cpu_percent.is_some() || sys.memory_mb.is_some();
    let telemetry_sampled_at_ms = sys.sampled_at_ms;
    let game_unavailable = sys.game_process.is_none();
    Ok(json!({
        "environment": st.cfg.environment.to_json(),
        "server_time_ms": now,
        "build": {
            "commit": st.build.commit,
            "commit_short": st.build.commit_short,
            "commit_source": st.build.commit_source,
            "branch": st.build.branch,
            "repo_head": st.build.repo_head,
            "repo_head_matches_build": if st.build.commit == "unknown" { Value::Null } else { json!(st.build.repo_head.eq_ignore_ascii_case(&st.build.commit) || st.build.commit.starts_with(&st.build.repo_head)) },
            "working_tree_dirty": st.build.working_tree_dirty,
            "build_time_ms": st.build.build_time_ms,
            "client_version": st.build.client_version,
            "dataset_version": st.build.dataset_version,
            "binary_sha256": st.build.binary_sha256,
            "verified_tag": st.build.verified_tag,
            "verified_tag_is_baseline": st.build.verified_tag == "pre-blueprint-verified-7779935",
            "phase": "Phase III",
            "stage": "G4",
        },
        "services": services,
        "online_players": online_players,
        "online_source": online_source,
        "registered_accounts": registered_accounts,
        "account_class_counts": Value::Object(class_counts),
        "account_class_confidence": "heuristic",
        "account_class_authoritative": false,
        "database_mode": st.db.is_some(),
        "database": if st.db.is_some() {
            json!({
                "mode": "database",
                "accounts_view": "game.v_account_summary",
                "online_view": "ops.v_online_sessions",
                "note": "Registered accounts and online sessions are read from PostgreSQL; local save files are not read in database mode."
            })
        } else {
            Value::Null
        },
        "uptime": {
            "blueprint_seconds": blueprint_seconds,
            "gateway_seconds": sys.process_uptime_s,
        },
        "cpu_percent": sys.cpu_percent,
        "memory_mb": sys.memory_mb,
        "metrics_sampled_at_ms": telemetry_sampled_at_ms,
        "telemetry": {
            "sampled_at_ms": telemetry_sampled_at_ms,
            "game_server_process": sys.game_process,
            "blueprint_process": sys.blueprint_process,
            "host": {
                "cpu_percent": sys.host_cpu_percent,
                "memory_used_mb": sys.host_memory_used_mb,
                "memory_total_mb": sys.host_memory_total_mb,
                "memory_percent": sys.host_memory_percent,
            },
            "definitions": {
                "game_server_process": "tinsley-server.exe process metrics (cpu_percent/memory_mb at top level)",
                "blueprint_process": "Blueprint backend process metrics",
                "host": "host-wide CPU and physical memory",
                "gateway_probe": "loopback TCP connect probe, not player network latency"
            },
            "unavailable": {
                "game_server_process": game_unavailable,
                "blueprint_process": sys.blueprint_process.is_none(),
                "host_cpu": sys.host_cpu_percent.is_none(),
            },
        },
        "dataset": dataset_summary(&st.cfg),
        "last_backup": last_backup,
        "recorder": {
            "healthy": recorder_healthy,
            "capture_files": capture_files,
            "latest_capture": latest_capture,
        },
        "maintenance": {"enabled": maintenance_enabled, "message": maintenance_message},
        "recent_audit": recent_audit,
        "recent_activity": recent_activity,
        "availability": {
            "online_players": online_players.is_some(),
            "cpu_memory": cpu_available,
            "blueprint_metrics": sys.blueprint_process.is_some(),
            "host_metrics": sys.host_memory_used_mb.is_some(),
            "game_server_metrics": sys.game_process.is_some(),
            "last_backup": st.store.last_backup().is_some(),
        },
    }))
}

pub async fn overview(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    Ok(Json(overview_value(&st).await?))
}

pub async fn metadata_summary(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
) -> ApiResult<Json<Value>> {
    let _ = auth;
    let meta = &st.metadata;
    let catalog = crate::catalog::load_catalog(&st.cfg);
    let currencies = crate::semantic::resolve_currency_catalog(meta, &catalog);
    Ok(Json(json!({
        "loaded": meta.loaded,
        "loaded_from": meta.loaded_from,
        "schema": meta.schema,
        "generated_by": meta.generated_by,
        "sources": meta.sources,
        "localization": meta.localization,
        "coverage": meta.coverage,
        "terminology": meta.terminology,
        "categories": meta.categories,
        "currencies": currencies,
        "quests_count": meta.quests.len(),
        "maps_count": meta.maps.len(),
    })))
}

fn scan_binaries(cfg: &crate::config::Config) -> Vec<Value> {
    let mut out = Vec::new();
    let dirs = [
        cfg.repo_root.join("target").join("release"),
        cfg.repo_root.join("target").join("verified-pre-blueprint"),
    ];
    for dir in dirs {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.extension()
                .and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case("exe"))
                != Some(true)
            {
                continue;
            }
            if !p.is_file() {
                continue;
            }
            let rel = p
                .strip_prefix(&cfg.repo_root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let meta = fs::metadata(&p).ok();
            out.push(json!({
                "path": rel,
                "sha256": sha256_file(&p).ok(),
                "modified_ms": modified_ms(&p).unwrap_or(0),
                "size_bytes": meta.map(|m| m.len()).unwrap_or(0),
            }));
        }
    }
    out
}

pub async fn builds(State(st): State<Arc<AppState>>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let _ = auth;
    let baseline = crate::services::load_verified_baseline(&st.cfg.repo_root);
    let verified_baseline_binary_sha256 =
        baseline.as_ref().map(|(_, sha)| sha.clone()).or_else(|| {
            let dir = st
                .cfg
                .repo_root
                .join("target")
                .join("verified-pre-blueprint");
            fs::read_dir(dir).ok().and_then(|rd| {
                rd.flatten().find_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with("tinsley-server") && n.ends_with(".exe") {
                        sha256_file(&e.path()).ok()
                    } else {
                        None
                    }
                })
            })
        });
    Ok(Json(json!({
        "current_binary_sha256": st.build.binary_sha256,
        "verified_baseline_binary_sha256": verified_baseline_binary_sha256,
        "verified_tag": st.build.verified_tag,
        "verified_tag_is_baseline": st.build.verified_tag == "pre-blueprint-verified-7779935",
        "verified_baseline_tag": "pre-blueprint-verified-7779935",
        "available_binaries": scan_binaries(&st.cfg),
        "deployment_supported": false,
        "current_build": {
            "commit": st.build.commit,
            "commit_short": st.build.commit_short,
            "commit_source": st.build.commit_source,
            "branch": st.build.branch,
            "repo_head": st.build.repo_head,
            "working_tree_dirty": st.build.working_tree_dirty,
            "build_time_ms": st.build.build_time_ms,
            "client_version": st.build.client_version,
            "dataset_version": st.build.dataset_version,
            "binary_sha256": st.build.binary_sha256,
        },
        "note": "Build deployment/rollback is P2 and unavailable; Blueprint only reports local binaries and build provenance read-only.",
    })))
}

#[derive(Deserialize, Default)]
pub struct AuditQuery {
    pub limit: Option<usize>,
    pub actor: Option<String>,
    pub action: Option<String>,
    pub q: Option<String>,
}

pub async fn audit(
    State(st): State<Arc<AppState>>,
    auth: AuthUser,
    Query(q): Query<AuditQuery>,
) -> ApiResult<Json<Value>> {
    auth.require_admin()?;
    let actor = q.actor.unwrap_or_default().trim().to_ascii_lowercase();
    let action = q.action.unwrap_or_default().trim().to_ascii_lowercase();
    let needle = q.q.unwrap_or_default().trim().to_ascii_lowercase();
    let limit = q.limit.unwrap_or(100).clamp(1, 1000);
    let mut local_entries = Vec::new();
    let mut local = st.store.read_audit();
    local.reverse();
    for e in local {
        if !actor.is_empty() && e.actor.to_ascii_lowercase() != actor {
            continue;
        }
        if !action.is_empty() && !e.action.to_ascii_lowercase().contains(&action) {
            continue;
        }
        if !needle.is_empty() {
            let hay = format!(
                "{} {} {} {} {}",
                e.actor, e.action, e.target, e.result, e.detail
            )
            .to_ascii_lowercase();
            if !hay.contains(&needle) {
                continue;
            }
        }
        let mut v = json!(e);
        if let Some(obj) = v.as_object_mut() {
            if let Some(d) = obj.get("detail").and_then(|x| x.as_str()) {
                obj.insert("detail".into(), json!(redact(d)));
            }
        }
        local_entries.push(v);
        if local_entries.len() >= limit {
            break;
        }
    }
    if let Some(rt) = &st.db {
        let mut db_entries = crate::db::query_admin_audit(
            rt.pool(),
            &actor,
            &action,
            &needle,
            limit as i64,
        )
        .await?;
        for entry in db_entries.iter_mut() {
            if let Some(detail) = entry.get_mut("detail") {
                redact_value(detail);
            }
        }
        for v in local_entries.iter_mut() {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("source".into(), json!("blueprint_local_audit"));
            }
        }
        // Merge durable admin.audit_log entries with local Blueprint audit
        // entries, dropping near-duplicate mirror rows written to both stores.
        let mut merged: Vec<Value> = Vec::with_capacity(db_entries.len() + local_entries.len());
        for d in db_entries.iter() {
            let d_actor = d.get("actor").and_then(|v| v.as_str()).unwrap_or("");
            let d_action = d.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let d_target = d.get("target").and_then(|v| v.as_str()).unwrap_or("");
            let d_ts = d.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            merged.push(d.clone());
            // remove mirrored local entries within 3 seconds
            local_entries.retain(|l| {
                let l_actor = l.get("actor").and_then(|v| v.as_str()).unwrap_or("");
                let l_action = l.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let l_target = l.get("target").and_then(|v| v.as_str()).unwrap_or("");
                let l_ts = l.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
                !(l_actor.eq_ignore_ascii_case(d_actor)
                    && l_action == d_action
                    && l_target == d_target
                    && (l_ts - d_ts).abs() <= 3000)
            });
        }
        merged.extend(local_entries);
        merged.sort_by(|a, b| {
            let at = a.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            let bt = b.get("ts_ms").and_then(|v| v.as_i64()).unwrap_or(0);
            bt.cmp(&at)
        });
        merged.truncate(limit);
        return Ok(Json(json!({
            "entries": merged,
            "database_mode": true,
            "sources": ["admin.audit_log", "blueprint_local_audit"],
        })));
    }
    Ok(Json(json!({"entries": local_entries})))
}

fn redact_value(v: &mut Value) {
    match v {
        Value::String(s) => {
            *s = redact(s);
        }
        Value::Array(arr) => {
            for item in arr {
                redact_value(item);
            }
        }
        Value::Object(map) => {
            for (_, item) in map.iter_mut() {
                redact_value(item);
            }
        }
        _ => {}
    }
}

pub fn _unused() -> ApiError {
    ApiError::bad_request("")
}
