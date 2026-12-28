# Phase III G3 Domain Persistence Coverage Matrix

Status: G3 engineering coverage matrix for the isolated PostgreSQL development
environment (schema version 5). It maps every mutable gameplay domain in the
G3 authorization to its authoritative PostgreSQL representation, transaction
path and verification evidence, and records remaining legacy file writers with
their justification.

## 1. Storage principles applied

- PostgreSQL is authoritative for migrated gameplay state in gated database
  mode. There is no dual write to per-account JSON files and no automatic
  fallback to file mode.
- Identity, ownership, uniqueness, quantities and references use relational
  tables/constraints where practical: bag items and counts, wallets and
  balances, characters/levels, roster order, unique motives/equipment, team
  members/gems, quest state/completions/claims, achievements, account mail,
  Welcome deliveries and operation idempotency.
- Complex nested legacy structures that do not have relational semantics as a
  whole are stored as explicit named, schema-versioned `game.account_documents`
  domains (never one monolithic `prog_<account>.json` copy). Every document
  write increments `doc_rev`.
- All gameplay mutations commit through `Store::commit_account_state` in one
  account transaction with lease/revision fencing before successful protocol
  frames are sent.
- Static authored datasets, configuration catalogs, recordings and artwork
  remain file-based.

## 2. Domain-by-domain coverage

| Domain | Authoritative PostgreSQL representation (schema 5) | Transaction / runtime path | Verification |
|---|---|---|---|
| Inventory and item ownership | `game.bag_items` (`position`, positive count, item id) projected from `progress.items` | Envelope commit in `g3.rs`; server bag helpers write cache; gateway commit boundary | Round-trip/constraint tests in `g3_state.rs`; live `probe-battle` smoke |
| Currency wallets | `game.wallets` (`money_type`, `amount >= 0`) plus `game.wallet_legacy` scalar | Same commit; wallet helpers redirect to cache | Round-trip, negative-amount and rollback tests |
| Character roster and acquisition | `game.characters`, `game.character_levels`, `game.account_roster` ordered rows | Same commit; roster/chars helpers redirect; acquisition flows mutate cache then commit | Round-trip, unique roster/level constraints, live smoke progress flags |
| Shared reward application | Relational bag/wallet/roster/characters/unique items updated in same transaction; reward policy evaluated server-side | `progression_net`/gateway task and collection rewards enqueue, then common commit before frames | Reward-policy unit tests (file/DB override path), transactional rollback test |
| Account-scoped transaction boundaries | One PostgreSQL transaction per authenticated command; account/session row locks | `Store::commit_account_state` + gateway commit before reply | Injected failure rollback leaves zero partial changes |
| Session lease and revision fencing | `ops.account_sessions`, `game.accounts.state_rev` checked inside commit transaction | `g3::commit_boundary` with current `SessionLease`; failure closes connection without success frame | Real-DB stale/superseded/expired/inactive and concurrent commit tests; server real-DB test |
| Runtime state synchronization after commit | Task-local `g3::SessionHandle` envelope cache and updated lease revision | `init_session` load; helper redirection; commit updates revision; restart reload | Live smoke restart 0 -> 8 -> 9 revisions; server reload test |
| Registration and Welcome entitlement delivery | `game.accounts`, `game.welcome_deliveries` (immutable snapshot, entitlement key, timestamps); Blueprint `admin.welcome_*` | G2 registration creates entitlement; G3 login delivers due notices idempotently | Store G3 Welcome delivery/claim tests; Blueprint DB-mode tests; live login |
| Mail delivery and attachment claims | `game.account_mail`, `game.welcome_deliveries`, `admin.mail_batches`/`mail_messages`/`mail_recipients`; `mail_state` projected | DB mail provider loads cache; claim mutates bag/wallet/mail state then same commit updates timestamps | G3 mail/welcome read and claim tests; server mail snapshot unit test |
| Quest completion, rewards, successor activation | `game.quest_states`, `game.quest_accepted`, `game.quest_completions`, `game.account_claims` quest rewards plus `progression.quest_aux` and progress task state | Task-action/enter-map branches commit before reply frames; rewards in same transaction | G3 round-trip/constraints/rollback tests; live gameplay smoke |
| Achievement progression and reward claims | `game.achievement_state` (`progress`, completed, claimed, claimed_group, finish_time) | Achievement helpers cache; commit at boundary | Round-trip, rollback and live smoke |
| Gacha purchases and results | `progression.gacha` named doc plus relational wallet/bag/characters/roster changes in same commit | Gacha handlers mutate state; common commit before frames | G3 document split/round-trip and rollback tests; live gameplay smoke |
| Store purchases | `progression.store`, `progression.shop`, `progression.shop_counts/purchases` docs plus wallet/bag relational rows | Same common commit | G3 document split/round-trip; transaction/constraint tests |
| Currency and item consumption | Relational wallet/bag constraints enforce nonnegative/positive quantities | Same commit; validation rejects invalid envelope before SQL writes | Negative/zero constraint and validation tests |
| Character acquisition and reward conversion | `game.characters`, `game.character_roster`, `game.unique_items`, `game.character_levels`, wallet/bag rows | Same commit; roster/team/chars cache helpers | Round-trip/conversion fields and rollback tests |
| Character progression | `game.characters` and `character_levels` plus `game.unique_items` nested JSONB for refinement/skills where needed | Progression state cache; commit boundary | Full envelope round-trip for chars/motives/equipment; constraint tests |
| Equipment and Epiphanies | `game.unique_items` (kind equipment, unique id, item id, owner) with versioned JSONB attributes/refine/enchant | Same commit | Unique-index/round-trip/rollback tests |
| Psyche and constellation | Named docs `progression.constellation`, `progression.talents`, `progression.observe` (versioned JSONB) | Cache + commit | Document split/round-trip tests |
| Team configuration and Reactor Catalysts | `game.team_state` (slot) and `game.team_members` (`position`, inst id, char id, gems JSONB) | Team helpers cache; commit | Member uniqueness/gem round-trip tests |
| Vitality regeneration and consumption | `progression.vitality` doc; regeneration constants and supported overrides from active `admin.economy_profiles`/`economy_active` | Server `progression.rs` uses session-loaded DB economy doc; commit | Extension tests with DB path; Blueprint economy DB-mode tests |
| Economy and reward policies | `admin.reward_policy_versions`/`reward_policy_active`, `admin.economy_profiles`/`economy_active` (Blueprint owns writes; server read-only via 0005) | `Store::load_active_reward_policy_doc`/`load_active_economy_doc` at session init; file mode unchanged | Blueprint DB-mode tests; migration 0005 grant; live DB smoke login load |
| World state, collection and exploration | Relational quest/item/wallet tables plus helper docs `world`, `collect`, `interact`, `npc_interact`, `guide`, `unlock_read`, `events` (login days), `newbie`, `acttask` | Gateway helper cache redirection; common commit | Helper redirection unit tests, full helper round-trip DB test, live file audit |
| Affinity and side systems | `game.quest_states`/completions for side tasks plus docs `progression.affinity`, `progression.social`, `progression.quest_aux`, `affinity_quest`, `story_letters` | Affinity/story modules + gateway helpers cache; commit | Round-trip tests for all 11 helper docs and affinity/story; live file audit |
| Other mutable per-account state | Remaining explicit docs: `progression.profile`, `activity`, `gacha`, `store`, `shop`, `house`, `coffee`, `intel`, `case`, `world_skill`, `world_clock`, `buffs`, `team_temp`, `misc`, `overflow`, `meta` | Named document synchronization in same commit; `doc_rev` increments | Document split/`doc_rev`/rejection tests and full round-trip |

All 11 helper documents (`unlock_read`, `collect`, `interact`,
`npc_interact`, `guide`, `world`, `events`, `newbie`, `acttask`,
`affinity_quest`, `story_letters`) are explicit named documents; unknown
document keys are rejected by store envelope validation.

## 3. Legacy JSON writers remaining and justification

In gated database mode the following remain file-based by design, not as
mutable gameplay state:

- Static authored data under `data/` (tasks, items, tables, drops, locale,
  catalogs, recordings, artwork) is read-only input.
- Server logs, diagnostic captures and Blueprint admin/auth/session files are
  operational or administrative data, not per-account gameplay saves.
- Blueprint database mode keeps local admin authentication/audit files and
  process-local Welcome drafts until activation; unsupported file mutations
  return `503 DB_MODE_UNAVAILABLE` instead of writing local JSON.
- Legacy migration tooling (`tools/migration/g3_envelope.py`) reads read-only
  legacy copies and writes per-account envelope/manifest evidence outside
  `data/`; it never writes gameplay state into the server data directory.
- The file backend remains supported only when the PostgreSQL gate is off; it
  is the accepted Phase II behavior and is not dual-written while DB mode is
  active.
- Server runtime per-account save writers (`progress_*`, `prog_*`, `ach_*`,
  `mail_*`, `chars_*`, `wallet_*`, helper files, welcome ledger/admin mail)
  are redirected to the G3 cache; `welcome_mail` file writes and direct
  per-account writes fail closed in DB mode. Live smoke filesystem audit found
  zero account save files before or after gameplay/restart.

## 4. Schema and migration record

- Migration `0004_g3_gameplay.sql` adds/extends the G3 gameplay relational
  tables, account documents, `game.account_operations`, indexes, CHECK/FK
  constraints, updated-at triggers and least-privilege grants; schema version 4.
- Migration `0005_server_policy_reads.sql` grants `tinsley_server` read-only
  SELECT on active Blueprint reward-policy/economy admin tables; schema
  version 5. Both applied once as `tinsley_migrator`; second `migrate` was a
  no-op; health reports schema version 5.
- Live isolated database now has 43 application tables (`game` 23, `access` 4,
  `admin` 12, `ops` 4) plus `public._sqlx_migrations` metadata; G2 had 34
  application tables and 9 G3 gameplay tables were added by migration 0004
  (0005 adds only grants). Backup/restore inventory counts the metadata table.
