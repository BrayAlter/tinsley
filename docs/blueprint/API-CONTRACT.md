# Blueprint API contract (Phase II, v1)

Backend: `crates/tinsley-blueprint` (Axum, independent lifecycle, default
`http://127.0.0.1:8787`). Frontend: `crates/tinsley-blueprint/web` (React + TypeScript + Vite),
built into `crates/tinsley-blueprint/web/dist` and served by the backend at `/`.

All `/api/*` responses are JSON. Errors use `{"error":{"code":"...","message":"..."}}`
with an appropriate HTTP status. Auth uses an HttpOnly, SameSite=Strict cookie
`bp_session`. Every mutating request (`POST`, `PUT`, `PATCH`, `DELETE`) must send
`X-CSRF-Token` equal to the `csrf_token` returned by login / `GET /api/auth/me`.
Security headers on all responses: `X-Content-Type-Options: nosniff`,
`X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Content-Security-Policy`
(no inline scripts; `default-src 'self'`; `style-src 'self' 'unsafe-inline'` allowed
only if needed by the bundle; `img-src 'self' data:`).

## Runtime environment

`TINSLEY_BLUEPRINT_ENVIRONMENT` sets the explicit environment (case-insensitive):
`isolated` (default), `staging`, `live`. Missing/empty values default to isolated;
an invalid value falls back to isolated and logs a warning. Environment is never
inferred from ports. Both `GET /api/auth/status` and `GET /api/overview` expose it
at the top level:

```json
"environment": {
  "id": "isolated",
  "label": "Isolated development",
  "description": "Staged data and isolated services; no live player impact.",
  "is_live": false
}
```

Labels: `isolated` -> `"Isolated development"`, `staging` -> `"Staging"`,
`live` -> `"Live Tinsley"`; only `live` has `is_live: true`.

## Roles and capabilities

Roles: `owner`, `admin`, `gm`, `readonly`. Developer Mode is a per-session flag
enabled by `owner`/`admin` with password re-entry. Capabilities:
- read: any authenticated role.
- Sparrow Post options/preview/send/history, Welcome Mail state/draft/test: `owner`, `admin`, `gm`.
- policies / economy edits / archive create/clone/restore / services control / admins / audit log:
  `owner`, `admin`; `gm` and `readonly` are denied. Developer Mode required where noted.
- Direct player state mutations (Developer Mode): `owner`, `admin` + Developer Mode
  + Confirm token + target offline (game gateway not listening), automatic checkpoint.

Shared Blueprint files (including `mail.json`, `mail_deliveries.json`, `welcome_mail.json`,
`welcome_deliveries.json`, `welcome_test_history.json`, `reward_policy.json`,
`economy_profiles.json`, `economy_active.json`, and `sessions.json`) resolve from the single
canonical directory `<data_dir>/blueprint`. Private Blueprint state (admins, audit, backups,
service lifecycle, logs) lives under `bp_dir`, which defaults to `<data_dir>/blueprint`; startup
rejects a `TINSLEY_BLUEPRINT_DATA_DIR` override that points elsewhere. Present-but-corrupt
Blueprint/admin state files fail closed and are never silently reset or overwritten.

## Auth and admins

- `GET /api/auth/status` (public) ->
  `{initialized:boolean, product:"BLUEPRINT", tagline:"Engineer your own world.",
    environment:{id,label,description,is_live}}`
- `POST /api/auth/login` `{username,password}` -> `{user:{username,role,developer_mode},csrf_token}`;
  sets cookie. Rate limited per IP (5 failures -> 60s cooldown).
- `GET /api/auth/me` -> `{user,csrf_token}` (401 when signed out).
- `POST /api/auth/logout` -> `{ok:true}` (clears cookie).
- `POST /api/auth/password` `{current_password,new_password}` -> `{ok:true}`.
- `POST /api/auth/developer-mode` `{enable:boolean,password}` -> `{developer_mode:boolean}`
  (owner/admin only; password re-checked).
- `GET /api/admins` -> `{admins:[{username,role,created_at_ms,last_login_ms}]}` (no secrets).
- `POST /api/admins` `{username,password,role}` -> admin summary.
- `PATCH /api/admins/{username}` `{role?,password?}` -> admin summary.
- `DELETE /api/admins/{username}` -> `{ok:true}` (cannot delete self or last owner).

First run: when no admins exist, backend creates `owner` with a random password and
writes it to `<data_dir>/blueprint/bootstrap-owner-password.txt` (gitignored under `data/`);
`TINSLEY_BLUEPRINT_OWNER_PASSWORD` overrides for tests. Never return passwords/hashes.
A present but corrupt `admins.json` fails startup and authentication/admin mutations closed
instead of re-bootstrapping or overwriting it.

## Capabilities and overview

- `GET /api/capabilities` -> `{features:[{id,label,status:"implemented"|"partial"|"unavailable"|"evidence_blocked",note}]}`
  (UI uses this to avoid fake buttons).
- `GET /api/overview` ->
  `{environment:{id,label,description,is_live}, server_time_ms,
    build:{commit,branch,client_version,dataset_version,binary_sha256,verified_tag},
    services:[{id,label,port,healthy,pid,detail,ownership,owned}],
    online_players:number|null, online_source:string,
    registered_accounts:number, account_class_counts:{player,tester,synthetic,unknown},
    uptime:{blueprint_seconds,gateway_seconds|null},
    cpu_percent:number|null, memory_mb:number|null,
    telemetry:{sampled_at_ms,gateway_listening,gateway_latency_ms,online_players,
      game_server_process,blueprint_process,host:{cpu_percent,memory_used_mb,
      memory_total_mb,memory_percent}}|null,
    dataset:{files,task_count,source},
    last_backup:{name,created_at_ms}|null,
    recorder:{healthy,capture_files,latest_capture},
    maintenance:{enabled,message},
    recent_audit:[AuditEntry], recent_activity:[{ts_ms,kind,message}],
    availability:{online_players,cpu_memory,last_backup,blueprint_metrics,host_metrics,
      game_server_metrics}}`
  `ownership` is `not_running|blueprint_child|configured_binary|unverified`; only
  verified PIDs are `owned:true`. Telemetry groups are explicit: the top-level
  `cpu_percent`/`memory_mb` are the game server process (`tinsley-server.exe`), never
  Blueprint or host values. `gateway_latency_ms` is a loopback TCP connect probe (not
  player network latency) and is null while the gateway is not listening.
- `GET /api/metadata` (any authenticated role) -> `{loaded,loaded_from,schema,
    generated_by,sources:{table:{file,rows,sha256}},localization,coverage,terminology,
    categories,currencies:[{money_type,name,display_name,resolved,item_id,icon_url,
    premium,source}],quests_count,maps_count}`. Read-only summary of
  `data/blueprint/metadata.json`; unresolved names are `null` and the UI keeps explicit
  technical-ID fallbacks.

## Players

- `GET /api/players?q=&limit=&offset=&class=player|tester|synthetic|unknown` ->
  `{total,players:[{account,account_class:"player"|"tester"|"synthetic"|"unknown",
    account_class_basis:string,account_class_confidence:"heuristic",
    account_class_authoritative:false,uid,online,level,level_label,world_level,
    world_level_label,team_exp,team_exp_label,map_id,map_name:string|null,
    map_label:string|null,map_kind,map_kind_label,location:{...}|null,
    current_task:{task_id,step_id}|null,current_task_name:string|null,
    current_task_status:string|null,active_task_name:string|null,
    completed_tasks,roster_count,modified_ms,synthetic}]}`
  Classification is heuristic and explicitly non-authoritative:
  `tester` or `tester\d+` -> `tester`; QA/harness prefixes (`qa*`, `qareadinessprobe*`,
  `itest*`, `itestwait*`, `probe*`, `conformance*`, `regress*`, `verify-replay*`,
  `official-replay*`, `sysreplay*`, `sys-*`, `dbg*`, `bpe2e*`, `bp-*`, `qa_*`) ->
  `synthetic`; single-character/unclassifiable names -> `unknown`; otherwise `player`.
  `account_class_basis` is a readable `Heuristic: ...` explanation (never `basis prefix`).
  The legacy `synthetic` boolean remains for compatibility. `class` filters on
  `account_class`; an unknown value returns HTTP 400.
  `current_task_name`/`active_task_name` are populated only from resolved authored metadata
  (or secondary `tasks.json` names) and are `null` when unresolved; IDs remain the source
  of truth. `map_label`/`location` resolve through metadata and fall back explicitly.
- `GET /api/players/{account}` ->
  `{account,account_class,account_class_basis,account_class_confidence,
    account_class_authoritative,uid,online,level,level_label,world_level,world_level_label,
    team_exp,team_exp_label,map_id,map_name,map_label,map_kind,map_kind_label,
    location:{map_id,name,display_name,region_name,subregion_name,kind,kind_label,resolved,
    source},active_task_name,current_task_name,current_task_status,stamina,stamina_label,
    characters:[{inst_id,character_id,name,icon_url,level,break_level,motive_uniq_id}],
    roster:[character_id],
    wallet:[{money_type,amount,name,display_name,resolved,item_id,icon_url,premium,source}],
    currency_catalog:[...], inventory:[{item_id,count,name,category}],
    quests:{main:{task_id,name,display_name,category,category_id,area,set_name,description,
      status:"active"|"completed",is_active,objective,objectives,objective_resolved,
      step_id,step_idx,total_steps,progress_count,source,resolved},
      primary_active:{...}|null,tracked:[ResolvedQuest],accepted:[ResolvedQuest],
      active_quests:[ResolvedQuest],active:[ResolvedQuest],active_side_tasks:[ResolvedQuest],
      side_tasks_active:[...],completed:[task_id],completed_count,tracked_tasks,
      accepted_tasks},
    team:{slot,members:[{inst_id,character_id,name,gems:[{slot,item_id,state}]}]},
    reactor:{gems:[{inst_id,slot,item_id,state}]},
    mail:{claimed_ids,deleted_ids,admin_mails:[{mail_id,subject,claimed,delivered_at_ms}]},
    terminology:{...},metadata:{loaded,schema,coverage},
    files:[{name,size,modified_ms}]}`
  Resolved quests include `resolved:boolean`, `display_name` (authored name or
  `Quest #<id>` fallback), category, area/location, objectives/objective text, and
  `status` derived from the save's finished/completed lists before active tracking —
  a completed task is never labelled active because its ID remains in a progression
  field. Characters carry their verified portrait `icon_url`; the dossier labels the
  active team leader separately from the owned roster. Wallet entries use
  `c_moneytable + p_moneytable` names/items and catalog icon URLs; unresolved money
  types keep `Money type N`. `level_label`/`stamina_label` use verified terminology
  (`Reputation Level`, `Vitality`) with fallbacks where unverified. Never include
  raw secrets; missing files are reported as absent, not fabricated.
- Supported moderation/account actions in v1: reward delivery via Sparrow Post only.
  Account creation, password reset, kick, ban, unban are reported `unavailable` in
  `/api/capabilities` until gateway integration exists; UI must not fake them.

## Game Catalog

- `GET /api/catalog/meta` -> `{categories:[{id,label,count}],rarities:[number],
    total,provenance:{source,generated_at_ms,assets_extracted:boolean,notes:[string]}}`
- `GET /api/catalog?q=&category=&rarity=&sort=name|id|rarity&limit=&offset=` ->
  `{total,items:[{id,name,category,rarity,show_type,use_type,icon_url,description,
    hold_limit,provenance}]}`
- `GET /api/catalog/{id}` -> item plus `{fields, related:[{id,name,category}], provenance}`
- `GET /api/catalog/assets/{name}` -> extracted icon bytes (image/png) when available;
  when no extracted asset exists the UI renders an explicit fallback tile and the
  missing mapping is documented (no invented internet images).

Enrichment file (optional, generated by the asset/catalog pipeline):
`data/blueprint/catalog_enrichment.json` `{items:{ "<id>": {name?,description?,category?,
rarity?,icon?} }, assets_dir?}`. Backend merges it over `progression.json`/`items.json`
and records provenance per item.

## Sparrow Post (mail)

Admin mail file shared with the game server: `<data_dir>/blueprint/mail.json`:
`{schema:1,next_id:1000,mails:[{mail_id,account:"tester5"|"*",subject,body,sender,
attachments:[{item_id,count}],created_at_ms,expires_at_ms|null,created_by,batch_id}]}`.
Schema 2 adds immutable recipient snapshots for broadcasts
(`recipient_snapshot`, see `FINAL-REAL-CLIENT-CORRECTIONS.md`); server eligibility
rules are documented there and in `PROTOCOL.md`. The game server reads it for
`20600/20601` lists and claims (claim-once per account via authoritative
`mail_<account>.json` state; static mailbox ids 1..7 stay unchanged; admin ids
start at 1000). Delivery history is persisted by Blueprint in
`<data_dir>/blueprint/mail_deliveries.json`; a corrupt delivery file refuses sends/listing
instead of being reset to empty.

The `8a7bf93` claim-state correction changed no Blueprint endpoint or payload.
Blueprint `claims` fields still derive from per-account server state on each
request and can lag the live client only by polling. The server, not Blueprint,
writes `mail_<account>.json` (`claimed`, `deleted`, `delivered`, `read`). See
`PROTOCOL.md` for the `20600/20601` pagination contract and the idempotent
`20604/20605` already-claimed reply.

- `GET /api/mail/options` -> `{accounts:[string]}` (all accounts + "all")
- `POST /api/mail/preview` `{recipients:"all"|[string],subject,body,
    attachments:[{item_id,count}],expires_at_ms?:number|null}` ->
  `{recipient_count,recipients:[string],attachments_resolved:[{item_id,name,category,count}],
    errors:[string]}`
- `POST /api/mail/send` (same + `confirm:"SEND"`, optional `reason`) ->
  `{batch_id,sent_to:number,mail_ids:[number],sent_at_ms}`; audit entry.
- `GET /api/mail` -> `{deliveries:[{batch_id,created_at_ms,created_by,subject,body,
    recipients:[string],recipient_count,attachments:[{item_id,count,name}],
    expires_at_ms,claims:[{account,mail_id,claimed,deleted}]}]}`
  (claims derived from per-account `mail_<account>.json` / `progress_<account>_mails.json`).

## Reward policy engine

- `GET /api/rewards/policy` -> `{version,updated_at_ms,global:{item_multiplier,
    currency_multiplier,exp_multiplier},categories:{<category>:multiplier},
    sources:{<source>:{multiplier?,additions:[{item_id,count}],removals:[item_id],
    replacements:[{from_item_id,to_item_id,count}]}},
    protected_item_ids:[...],limits:{max_multiplier:10000}}`
- `PUT /api/rewards/policy` `{policy,reason,confirm:"APPLY POLICY"}` -> new state+version.
- `POST /api/rewards/reset` `{confirm:"RESET POLICY"}` -> default identity policy.
- `POST /api/rewards/preview` `{source,category,base_rewards:[{item_id,count}],policy?}` ->
  `{original,effective_multiplier,per_item:[{item_id,original_count,final_count,
    protected,action}],additions,removals,replacements,final:[{item_id,count}],
    policy_version,warnings:[string],evaluated_policy:"saved"|"draft",
    saved_policy_version:number}`
  When optional `policy` (full `RewardPolicy`: `global,categories,sources,
  protected_item_ids,limits`) is present it is normalized and validated with the
  same rules as `PUT /api/rewards/policy`; invalid drafts return HTTP 400 and
  never mutate state. Draft previews evaluate with the shared `tinsley-policy`
  engine without saving, bumping the version or writing audit; `evaluated_policy`
  is `"draft"`, `policy_version` is `0` (unsaved) and `saved_policy_version` is the
  active saved version. When `policy` is omitted, the saved policy is evaluated
  (`evaluated_policy:"saved"`, `policy_version == saved_policy_version`).
  Protected items remain protected in drafts. Deterministic precedence: authored base -> global multiplier -> category multiplier
(override, not multiplied with global unless `stack:false` default) -> source override
multiplier -> additions/removals/replacements; protected progression-critical items are
never multiplied or removed. Reward quantity multiplication never changes drop
probability or gacha rates. Policy versions are immutable history; policy changes never
retroactively pay claimed rewards.

## Economy profiles

- `GET /api/economy/profiles` -> `{active_profile_id,profiles:[{id,name,version,
    description,is_default,created_at_ms,activated_at_ms,fields:{...},
    applied_fields:[string],unsupported_fields:[{field,reason}]}]}`
- `POST /api/economy/profiles` `{name,description,fields}` -> profile
- `PUT /api/economy/profiles/{id}` `{name?,description?,fields}` -> profile
- `POST /api/economy/profiles/{id}/activate` `{confirm:"ACTIVATE PROFILE"}` ->
  `{active_profile_id}` (owner/admin; persisted to `<data_dir>/blueprint/economy_active.json`)
- `POST /api/economy/profiles/{id}/deactivate` -> default profile active.
Supported v1 fields are limited to values the server can apply from the active profile
file at startup (Vitality cap/regen if integrated); everything else is reported in
`unsupported_fields`, never silently saved as effective.

## Quest inspector

- `GET /api/quests/inspect?account=` -> `{account,main_task:{task_id,name,display_name,
    category,area,set_name,description,status,is_active,step_id,step_idx,step_index,
    total_steps,objective,objectives,objective_resolved,resolved},location:{...}|null,
    action:{action_id,description,target_type,server_target_type,params},
    conditions:[{kind,status:"verified"|"failed"|"unsupported"|"unknown"|
    "missing_evidence",detail}],dependencies,map_id,temp_team,blockers:[string],
    actions:[{action_id,description,target_type,necessary,status}],
    quests:{active:[ResolvedQuest],tracked:[ResolvedQuest],accepted:[ResolvedQuest]},
    exported_at_ms}`
  Task/step/action IDs remain secondary technical metadata; authored names, objective
  descriptions and locations come from the read-only metadata layer when available.
- `GET /api/quests/export?account=` -> same JSON with `Content-Disposition: attachment`.

## Clockwork monitoring

- `GET /api/monitor/status` -> `{services:[...with ownership/owned],system:{cpu_percent,
    memory_mb,process_uptime_s,sampled_at_ms,game_process:{pid,name,cpu_percent,
    memory_mb,uptime_s,creation_time_ms}|null,blueprint_process:{...}|null,
    host_cpu_percent,host_memory_used_mb,host_memory_total_mb,host_memory_percent,
    notes:{cpu_percent,blueprint_process,host_*}},logs:{server,recorder,gateway} sizes,
    updated_at_ms}`
- `GET /api/monitor/logs?service=gateway|recorder|server|blueprint&severity=&q=&limit=`
  -> `{entries:[{ts,service,severity,line}],total,truncated}` (bounded tail, secrets redacted)
- `GET /api/monitor/history?minutes=60` (any authenticated role; default 60, clamped
  to 1..=720) -> `{samples:[{ts_ms,cpu_percent,memory_mb,online_players,
  gateway_latency_ms,gateway_listening,game_pid,blueprint_cpu_percent,
  blueprint_memory_mb,host_cpu_percent,host_memory_used_mb,host_memory_total_mb}],
  interval_seconds:15,retention_minutes:720,generated_at_ms,notes:[string],
  last_valid:{any_sample_ms,blueprint_cpu_ms,blueprint_memory_ms,game_cpu_ms,
  game_memory_ms,gateway_latency_ms,gateway_listening_ms,host_cpu_ms,host_memory_ms,
  online_players_ms},definitions:{...}}`. The backend sampler records real samples
  immediately at startup and every 15 seconds into an in-memory ring (2880 samples)
  and `<bp_dir>/metrics_history.jsonl` (tail reloaded at startup). Measurements are
  `null` when unavailable (offline service, probe disabled, gateway not listening,
  session registry absent/stale); nothing is fabricated. Current values are only the
  latest sample; offline charts keep their history and expose `last_valid` separately.
  Works with zero samples. Legacy `cpu_percent`/`memory_mb` remain the game server
  process; Blueprint and host values are separate fields.
- `GET /api/monitor/export?limit=` -> diagnostic JSON bundle download.

## Archive (checkpoints)

- `GET /api/archive/checkpoints` -> `{checkpoints:[{name,kind,protected,
    source_immutable:true,files,size_bytes,created_ms,task_id,step_idx}]}`
- `GET /api/archive/checkpoints/{name}` -> `{name,protected,source_immutable:true,
    manifest,files:[{name,size_bytes,sha256}]}`
  `protected` is the union of an explicit manifest `protected: true` and the naming rule;
  a manifest `protected: false` never clears name protection. The naming rule protects
  case-insensitive substrings `pre_blueprint`, `tester5`, `protected`, and `tester1` to
  `tester4` as delimiter-bounded tokens (`tester1`, `tester1_snap`, `qa_tester1`; not
  `tester10`).
- `POST /api/archive/checkpoints/{name}/verify` -> `{ok:boolean,mismatches:[...]}`
- `POST /api/archive/checkpoints` `{name,account,kind?}` -> creates snapshot under
  `data/checkpoints/<name>/` with manifest + SHA256SUMS. Requires both the game gateway
  and recorder gateway to be stopped: the backend probes the configured gateway ports
  and returns HTTP 409 `CONFLICT` (`game gateway must not be listening ...`) before any
  checkpoint directory or artifact is created. Pending finalize journals and invalid
  JSON are refused before artifacts as well. Same offline gate and ordering apply to
  clone/restore.
- `POST /api/archive/clone` `{checkpoint,target_account,confirm:"CLONE"}` -> only
  disposable target prefix `qa_`/`cp_`/`auto_`, gateway must be stopped. Protected
  checkpoints are valid read-only clone sources. The source manifest, SHA256SUMS and
  files are verified before clone, re-verified under the cross-process lock before the
  pre-clone checkpoint/writes, and must be unchanged after; only renamed target
  account saves are written, never the source directory. Response adds
  `protected`, `source_immutable:true`, `source_verified:true` alongside existing
  fields (`ok,checkpoint,source_account,target_account,files_cloned,files,
  pre_checkpoint`). Unsafe paths are refused.
- `POST /api/archive/restore` `{checkpoint,account,confirm:"RESTORE"}` -> gateway must be
  stopped, creates automatic pre-restore checkpoint first, audit entry.
- **Concurrency (create/clone/restore)**: all three mutating archive endpoints acquire
  the cross-process advisory lock `data/checkpoints/.checkpoint.lock/` (atomic lock
  directory with `owner.json`: pid, host, acquired_ms, token, tool) shared with
  `tools/capture/checkpoint_manager.py`. A concurrent Blueprint or Python checkpoint
  operation fails with HTTP 409 `CONFLICT` (`checkpoint lock busy: ...`) and creates no
  checkpoint/target artifacts instead of interleaving writes. Stale locks from a dead
  same-host PID, unreadable metadata older than 60 s, or locks older than 12 h are
  reclaimed; locks held by a live same-host PID are never stolen early. The lock is
  advisory and does not block active game-server writes/flushes — offline quiescence is
  still required. `tools/capture/checkpoint_manager.py` mirrors the gates for
  create/clone/restore (loopback gateway port probe, `--game-gate-port` /
  `--recorder-gate-port`, explicit warned `--allow-online` override) and takes the same
  lock for create/clone/restore/delete.
- Restore/clone interruption signatures, guarantees, non-guarantees, and manual recovery
  using `pre_restore_*` / `_rollback` artifacts are documented in
  `docs/operations/CHECKPOINT-SAFETY.md`. Restores are per-file atomic with best-effort
  rollback, not crash-atomic multi-file transactions.
Protected checkpoints (names containing `pre_blueprint`, `tester5`, `protected`, or a
`tester1` to `tester4` token, or manifest `protected: true`) cannot be restored (and
protected accounts cannot be overwritten) and are never deleted or modified by Blueprint;
they remain readable clone sources. Checkpoint selectors are exact per save family and
exclude hidden/temp/`.pre_*` files; verify checks manifest coverage, SHA256SUMS, sizes,
SHA-256 and JSON parsing, and restore/clone roll back partial writes on failure.

## Foundry

- `GET /api/foundry/summary` -> `{commit,branch,datasets:[{name,size_bytes,sha256?}],
    compat:{...}|null, recordings:[{name,size_bytes,modified_ms}],
    blockers:[{severity,system,affected,note}], docs:[string]}`
- `GET /api/foundry/blockers` -> parsed rows from `docs/EVIDENCE-BLOCKER-REGISTRY.md`.
- `GET /api/foundry/recordings` -> `{recordings:[{name,kind,size_bytes,modified_ms}]}`
- `POST /api/foundry/diagnostic-bundle` -> JSON bundle (overview, caps, services,
  recent audit, bounded redacted logs, dataset metadata, blockers); no raw secrets/saves.

## Services (server control center)

- `GET /api/services` -> same service status list as overview, including `ownership`
  and `owned`.
- `POST /api/services/{id}/start|stop|restart` `{confirm:"START"|"STOP"|"RESTART"}`
  (owner/admin + Developer Mode; ids `game_gateway`, `recorder_gateway`; serialized;
  refuses duplicate instances and refuses to manage any PID whose executable is not
  the exact configured service binary or whose tracked creation time changed; uses
  native Win32 termination; logs audit). Blueprint remains accessible while supervised
  services are stopped.
- Build info: `GET /api/builds` -> `{current_binary_sha256,verified_baseline_binary_sha256,
    verified_tag,available_binaries:[{path,sha256,modified_ms}],deployment_supported:false,
    note}` (deployment/rollback actions are P2, reported unavailable rather than faked).

## Audit

- `GET /api/audit?limit=&actor=&action=&q=` -> `{entries:[{id,ts_ms,actor,role,action,
    target,result,detail,correlation_id}]}` (owner/admin only; `gm` and `readonly` return 403;
    newest first; secrets/passwd/password/token/auth values redacted from details).


## Final acceptance correction endpoints (Phase II closure)

Canonical catalog (authenticated read-only):
- `GET /api/catalog/entities?q=&category=&kind=&rarity=&sort=&limit=&offset=&full=` — canonical entities with variants, counts and `matched_variant`; searching a raw ID resolves its canonical entity.
- `GET /api/catalog/entities/{id}` — full canonical entity detail (variants, technical, provenance, raw IDs).
- `GET /api/catalog/raw` — generated artifact provenance, 22 icon corrections, unresolved raw record index.
- `GET /api/catalog/raw/{id}` — raw record plus canonical entity and variant relationship.
- `POST /api/catalog/sets/resolve` — `{entity_id, rarity?, equipment_level?}` resolves every set piece to exactly one authored variant, or returns `ok:false` with per-piece errors. No partial set is returned.
- `GET /api/catalog/meta` — now also includes `canonical` artifact metadata and `raw_catalog_records`.

Sparrow Post reward validation:
- `POST /api/mail/preview` and `POST /api/mail/send` accept optional attachment metadata `entity_id`, `rarity`, `equipment_level`, `variant_label` in addition to `item_id` and `count`. The backend validates exact variant match, catalog existence, grantability, hold limit, character acquisition quantity/mapping, duplicate character ownership across recipients (all owners → 400, partial → warning) and protected-item warnings. Preview returns `warnings` and enriched `attachments_resolved` (entity, rarity, level, reward class, icon, character id, special acquisition). Send re-runs the same validation.

Welcome Mail (GM+ for reads/draft/test/state changes; typed confirmation required for state changes). Files live under `<data_dir>/blueprint/`: template `welcome_mail.json`, server-owned entitlement ledger `welcome_deliveries.json`, and Blueprint test history `welcome_test_history.json`:
- `GET /api/mail/welcome` — template state, active revision, draft, revision history, automatic ledger entries and test history statistics, audit entries, persistence boundary note.
- `PUT /api/mail/welcome/draft` — `{sender, subject, body, attachments}` validates and saves draft only; never mutates active.
- `POST /api/mail/welcome/activate` — `{confirm:"ACTIVATE WELCOME MAIL"}` creates immutable revision and enables automatic delivery.
- `POST /api/mail/welcome/disable` — `{confirm:"DISABLE WELCOME MAIL"}`.
- `POST /api/mail/welcome/enable` — `{confirm:"ENABLE WELCOME MAIL"}` re-enables active revision.
- `POST /api/mail/welcome/test` — `{account, confirm:"SEND TEST WELCOME MAIL", source:"draft"|"active"}` validates against the tester account and writes a normal admin mail with `[Test] ` prefix + `welcome_test_*` batch id. Never creates an automatic entitlement.

Quest Inspector (`GET /api/quests/inspect`): adds `primary_selection` (`category`, `reason`, `task_id`, `step_idx`, priority order) and `persisted_pointer` (`task_id`, `step_idx`, `completed`). `main_task` reflects the selected priority quest. Priority: tracked_active → active_main → active_side → available_progression → completed_history.

Services (`/api/services`): each service status now includes `lifecycle_state` (`running|stopped|starting|stopping|degraded|failed|unknown`), `desired_state`, `last_transition_ms`, `lifecycle_reason`. Desired state is recorded by Blueprint start/stop actions in `bp/service_lifecycle.json`.

Build provenance: `/api/overview`, `/api/foundry/summary` and diagnostic bundles add `commit_short`, `commit_source:"embedded_at_build"`, `repo_head`, `working_tree_dirty`, `build_time_ms`; `commit` is now the compile-time embedded commit, never runtime repository HEAD.
