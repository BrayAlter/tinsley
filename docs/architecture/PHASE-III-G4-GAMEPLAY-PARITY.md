# Phase III G4 — Database-Mode Gameplay-Domain Parity Verification

Status: **representative live DB-mode parity pass (13/13 domains)** against the
current `feature/phase-iii-persistence` tree, dedicated database
`tinsley_g4_parity`, schema version 5, policy `operator_only`.

This report is the gameplay-domain companion to
`docs/architecture/PHASE-III-G4-AUDIT.md`,
`docs/architecture/PHASE-III-G4-BLUEPRINT-COMPATIBILITY.md` and the G3
persistence contract/coverage matrix. It records what was actually executed
against a live gated PostgreSQL-backed server, what was checked on the wire and
in PostgreSQL, and what remains unverified.

## 1. Verdict

- **13 / 13 domain flows passed** in run `f50ca79c`
  (`2026-12-28T14:59:54Z` → `2026-12-28T15:01:13Z`).
- All flows authenticated with disposable operator-enrolled accounts through
  `tinsley-tools g4-session`, committed through the gated server, and were
  cross-checked by direct read-only PostgreSQL queries plus
  `tinsley-tools account state` envelopes.
- Evidence is sanitized under `$HOME/tinsley-dev/g4-evidence/parity`
  (139 scanned evidence files, **0 secret files**).
- No commit, push, deployment or protected change was made. Only
  `tools/parity/**` and this document were added.

### Run provenance

| Item | Value |
|---|---|
| Repository / branch | `$HOME/silver-palace-ps`, `feature/phase-iii-persistence` |
| Database | dedicated `tinsley_g4_parity` created via local superuser/migrator; migrations 0001–0005 applied (`from=0 to=5` on first run, subsequent runs `already_current=true`) |
| PostgreSQL | 17.12 local `127.0.0.1:55432` (secrets read in-process from `dev-secrets.json`, never printed) |
| Registration policy | `operator_only` (set via `tinsley-tools account policy-set --policy operator_only --actor operator:g4-parity`) |
| Welcome template | revision `1` published + activated via `tinsley-tools account welcome-template-publish --subject "Welcome to Tinsley (G4 parity)" --attachments-json '[{"item_id":"21100008","count":1}]' --activate` using `tinsley_blueprint` role |
| Server | `target/debug/tinsley-server.exe` (current tree), gates `TINSLEY_STORAGE_MODE=postgres`, `TINSLEY_ENABLE_G2_ACCOUNT_DB=1`, `TINSLEY_DATABASE_URL=<tinsley_server>`, loopback gate 41800 / public 41801 / HTTP 18180 / account API 18181 |
| Tools | `target/release/tinsley-tools.exe` (rebuilt from current tree: `cargo build --release -p tinsley-tools`; debug build overflows stack on clap help), `target/debug/tinsley-db.exe` for migrations/schema/`g3-import-state` |
| Stage data | isolated static authored datasets only under `g4-evidence/parity/stage/data` (no per-account legacy save files copied) |
| Harness | `tools/parity/g4_domain_parity.py` (`--domains all`), `tools/parity/check_evidence_secrets.py` |
| Latest report | `$HOME/tinsley-dev/g4-evidence/parity/reports/latest.json` (copy `parity-f50ca79c.json`) |
| Server log | `$HOME/tinsley-dev/g4-evidence/parity/logs/server.log` (scrubbed) |

### Fixture / protocol mechanism

1. One disposable account per domain created with
   `tinsley-tools account register --username g4p_<run>_<slug> --policy operator_only --actor operator:g4-parity`;
   generated disposable passwords passed only through
   `TINSLEY_ACCOUNT_PASSWORD` / `TINSLEY_G4_PASSWORD` env vars.
2. A schema-version-1 envelope seeded through
   `tinsley-db g3-import-state --account-id <uuid> --file <tmp> --import-run <uuid> --source-sha256 <hex> --source-file parity-<domain>.json`
   using the `tinsley_migrator` URL; imported state is reconstructed from G3
   relational tables/documents.
3. One live `tinsley-tools g4-session` per domain (or a second connection for
   welcome/mail read-claim), sending exact protobuf bodies (`--script` JSON)
   and recording all replies in JSONL.
4. Post-session checks via read-only `psql` row queries
   (`game.accounts`, `account_progress`, `bag_items`, `wallets`, `characters`,
   `account_roster`, `unique_items`, `team_state`, `team_members`,
   `quest_states`, `quest_completions`, `account_claims`, `achievement_state`,
   `account_mail`, `welcome_deliveries`, `account_documents`) and
   `tinsley-tools account state --account-id <uuid>` envelope comparison.
5. `tools/parity/check_evidence_secrets.py` scans all evidence for raw/URL/hex/base64
   encodings of every role password/token; latest scan: 139 files, 0 hits.

## 2. Domain parity matrix

Field-encoding shorthand: `fv(n,v)` = varint field, `fb(n,bytes)` = length-delimited
field, `inst(cid)` = owned instance id `7362406472674000000 + cid`.

| # | Domain | Exact commands / requests exercised | Result | Evidence (under `g4-evidence/parity/`) |
|---|---|---|---|---|
| 1 | Inventory & currency | `10210`; GM `104` `fb(1,"grant 11201003 3")`; GM `104` `fb(1,"addmoney 3 1000")`; `10213` `fv(1,770003)+fv(2,1)`; `10210` | **PASS** | `sessions/inventory_currency.jsonl`, `state/inventory_currency.json`, `state/inventory_currency-db.json` |
| 2 | Character acquisition & progression | `10101`; GM `104` `"grant 11041004 1"`; `10101`; `10103` `fv(1,inst(1001))+fb(2,fv(1,11201003)+fv(2,2))`; `23932`; `23930` | **PASS** | `sessions/character_progression.jsonl`, `state/character_progression*.json` |
| 3 | Welcome entitlement & claim | Login auto-delivery; `20600` `fv(1,0)`; `20602` `fv(1,mail_id)`; `20604` `fv(1,mail_id)`; `20600` | **PASS** | `sessions/welcome_entitlement.jsonl`, `state/welcome_entitlement*.json` |
| 4 | Mail pagination/read/single/claim-all | `20600` `fv(1,0)`; `20600` `fv(1,m2)+fv(2,1)`; `20602` `fv(1,m1)`; `20604` `fv(1,m1)`; `20610`; `20600` | **PASS** | `sessions/mail_flow.jsonl`, `state/mail_flow*.json` |
| 5 | Quest progression/rewards/successors | Seed task `11020` at step `11020054`; `20012` `fv(1,360)` | **PASS** | `sessions/quest_progression.jsonl`, `state/quest_progression*.json` |
| 6 | Achievements progress/claim | `20450`; `20452` `fb(1,vi(10101))`; duplicate `20452`; `20451`/`20453` replies | **PASS** | `sessions/achievements.jsonl`, `state/achievements*.json` |
| 7 | Gacha & store purchases | `10722`; `10720` `fv(1,1001)+fv(3,123456789)`; `10722`; `10400` `fv(1,202)`; `10402` `fv(1,202)+fb(2,fv(1,20100001)+fv(2,1))`; `10400` | **PASS** | `sessions/gacha_store.jsonl`, `state/gacha_store*.json` |
| 8 | Equipment & Epiphanies | `22000` `fv(1,1)`; `22002` `fv(1,uid)+fv(2,inst(1001))`; `22012` `fv(1,uid)+fv(3,1)`; `22000` | **PASS** | `sessions/equipment_epiphanies.jsonl`, `state/equipment_epiphanies*.json` |
| 9 | Psyche / constellation | `22800`; `22802` `fv(1,inst(1001))+fv(2,1)`; `22800`; `10500` talent query | **PASS** | `sessions/psyche_constellation.jsonl`, `state/psyche_constellation*.json` |
| 10 | Team & Reactor Catalysts | `10120`; `10108` `fb(1, TeamData{3:[{1:1,2:inst(1001),3:1001,4:[{1:1,2:21501028,3:1}]},{1:2,2:inst(1002),3:1002}]})`; `10149` | **PASS** | `sessions/team_reactor.jsonl`, `state/team_reactor*.json` |
| 11 | Vitality & reward/economy policies | `10213` `fv(1,21308001)+fv(2,1)`; `20800` attr query; read `admin.reward_policy_*`/`admin.economy_*` | **PASS** (vitality); policy override live-apply untested | `sessions/vitality_economy.jsonl`, `state/vitality_economy*.json` |
| 12 | World state & collections | `20000` `fv(1,12020003)`; `20012` `fv(1,600)+fv(2,2)+fv(3,1)`; `20102` `fv(1,1104045)+fv(3,1)` twice | **PASS** | `sessions/world_collections.jsonl`, `state/world_collections*.json` |
| 13 | Affinity & side systems | `22300`; `22306` `fv(1,inst(1004))+fb(2,fv(1,21900006)+fv(2,1))`; `22300`; `23000`; `23003` `fv(1,31150007)` | **PASS** | `sessions/affinity_side.jsonl`, `state/affinity_side*.json` |

## 3. Domain details and comparisons

### 1. Inventory and currency — PASS

- **Requests:** `10210` read bag; GM `104` `grant 11201003 3`; GM `104`
  `addmoney 3 1000`; `10213` use Vitality item `770003` ×1; `10210` read bag.
- **Response checks:** initial `10211` listed `11201003=5, 770003=2`; GM `105`
  text `ok: granted item 11201003 x3`; `10404` money type 3 amount `6000`;
  `10214` result `0`, item `770003`, success `1`; final `10211` listed
  `11201003=8, 770003=1`.
- **DB persistence:** `game.bag_items` `{11201003:8, 770003:1}`,
  `game.wallets` `{1:5000, 3:6000}`; `account state` envelope
  `progress.items` matched DB; `account.state_rev=5` after commits.
- **File-mode/official comparison:** equivalent to
  `tools/capture/test_manual_vitality.py` AddStamina `10213` semantics and
  `test_gameplay_systems.py` bag/money reads; DB relational projection matches
  the G3 contract (`bag_items` positive counts, `wallets` non-negative).
- **Untested/limits:** GM grant/addmoney (private-server path) used rather than
  a natural drop/reward path; negative/rollback constraints not injected live.

### 2. Character acquisition and progression — PASS

- **Requests:** `10101` list; GM `104` `grant 11041004 1` (acquire character
  1004); `10101` list; `10103` level up `inst(1001)` with two exp books
  `11201003`; `23932` claim level rewards; `23930` query.
- **Response checks:** `10102` initially `1001/1002`; after grant included
  `1004`; `10104` returned character level `9` and exp `800`; `23933` claim
  result `0` with packed claimed levels `1..6`.
- **DB persistence:** `account_roster` `[1001,1002,1004]`; `characters`
  1001 `level=9, exp=800`; exp books `11201003` reduced `5 → 3` (other
  login/tutorial item grants also recorded by server); `claimed_levels`
  persisted `[1..6]` in the envelope; relational rows plus `account_documents`
  round-tripped through `account state`.
- **File-mode/official comparison:** level-up cost/books semantics match
  `crates/tinsley-server/src/progression_net.rs` and `test_manual_vitality.py`
  / `test_gameplay_systems.py` level-reward checks; roster/level relational
  projection per G3 contract.
- **Untested/limits:** character break/ascension, skills/talents, tutorial
  recruitment branch, and non-GM character acquisition are not exercised here.

### 3. Welcome entitlement delivery and claim — PASS

- **Requests:** active template revision 1 with attachment
  `21100008 ×1`; first login triggers automatic delivery; `20600` full list;
  second connection: `20602` read, `20604` single claim, `20600` refresh.
- **Response checks:** `game.welcome_deliveries` row created on login with
  subject `Welcome to Tinsley (G4 parity)`, `delivered=true`,
  `claimed=false`; `20603` echoed `mail_id` in field 2; `20605` result `0`,
  field 2 = welcome `mail_id`; refreshed `20601` still listed the mail.
- **DB persistence:** `welcome_deliveries.delivered_at`/`claimed_at` non-null;
  `game.account_mail` row `delivered=true, read=true, claimed=true`;
  attachment stored as item `21100008` (use_type 9 → money type 17) resulted in
  `game.wallets money_type 17 = 1`; envelope `mail_state.claimed` included the
  welcome `mail_id` (`900000027` in the documented run).
- **File-mode/official comparison:** matches `welcome_mail.rs` entitlement /
  immutable snapshot / claim semantics and the G3 Welcome delivery tests; DB
  mode skipped file welcome ledger writes (`ensure_entitlement_for_new_account`
  returns `None` and G3 stores the snapshot in PostgreSQL).
- **Untested/limits:** test-mode Welcome deliveries, disable/enable transitions
  and repeated-login idempotence beyond one re-login are not separately checked.

### 4. Mail pagination, read, single claim and claim-all — PASS

- **Fixture:** two `admin.mail_messages`/`admin.mail_recipients` rows seeded
  directly in PostgreSQL for the disposable account (attachments
  `21100008 ×1` and `770002 ×3`; batch `parity_<run>_mail_flow`), plus the
  automatic Welcome mail and 7 static authored mailbox entries.
- **Requests:** `20600` `fv(1,0)` full list; `20600`
  `fv(1,m2=1004)+fv(2,1)` older page; `20602` `fv(1,m1=1005)`; `20604`
  `fv(1,m1)`; `20610` claim all; `20600` refresh.
- **Response checks:** full list contained static mails `1..7`, seeded mail 2
  (`1004`), seeded mail 1 (`1005`) and welcome `900000028`; paged response
  echoed `from=1004,count=1` and returned exactly `[1005]` (strictly older,
  no duplicate of `1004`); `20603` echoed `1005`; `20605` result `0` mail
  `1005`; `20611` returned claimed id list including seeded, static and
  welcome ids.
- **DB persistence:** `game.account_mail` rows for `1004`, `1005` and welcome
  all `delivered=true, read=true, claimed=true`; wallet 17 = `2`
  (two `21100008` grants: seeded mail + welcome) and wallet 3 = `5103`
  (`770002 ×3`); envelope `mail_state` `{claimed, delivered, read}` listed all
  claimed ids.
- **Observed limitation:** `admin.mail_recipients.delivered_at` stayed `NULL`
  after login/list/claim; delivery/claim projections are written to
  `game.account_mail`, matching the documented Blueprint Sparrow-history
  partial state. The harness notes this rather than treating it as a failure.
- **File-mode/official comparison:** matches `gateway.rs`
  `mail_list_action_paged` pagination contract, `mail_recv_one_result_code`
  semantics and `mail_claim_all` idempotence tests (`mail_pagination_contract...`,
  `mail_claim_all_mixed...`).
- **Untested/limits:** mail delete (20606/20608/20609), expired mail filtering,
  character-acquisition attachments, admin-mail live push to an online session
  and Blueprint Sparrow send/preview path are not exercised here. Because
  `tinsley-tools` has no mail-send subcommand, admin mail rows were fixture
  seeded via superuser SQL (clearly non-gameplay admin recipient tables).

### 5. Quest progression, rewards and successor activation — PASS

- **Fixture:** task `11020` at authored step index for `11020054`, finished
  `[10001,11001,11002,11003]`, `team_level=15` (mirrors
  `tools/capture/test_quest_lifecycle_edges.py::test_duplicate_finalization_rewards`).
- **Requests:** `20012` `fv(1,360)` (world-time advance triggers task
  finalization).
- **Response checks:** `10302` contained a finish update (`update_type=2`) for
  task `11020`; `10217` reward frames were emitted once.
- **DB persistence:** `game.quest_completions` row task `11020` with
  `finish_claimed=true` (`completed=false` because `completed_tasks` is a
  separate store concept from the finish ledger, matching file-mode
  `task_finish_claimed`); `quest_states` included successor side tasks
  `11024` and `11025` (scope `side`); bag had `11201003=5` and `12240001=5`
  (plus unrelated tutorial login grant `22100001=2`); envelope
  `task_finish_claimed=[11020]` and `side_tasks` contained `11024`/`11025`.
- **File-mode/official comparison:** matches the accepted file-mode
  `test_duplicate_finalization_rewards` expectations for finish ledger,
  reward drop and successor activation.
- **Untested/limits:** full 910-task DB sweep, action-driven quest chains
  (type 2/3 hand-in, letter waits, type 26 waits, case actions, map transitions),
  duplicate/reconnect suppression after finalize and interrupted-journal
  recovery were not repeated in this harness (covered by file-mode tests and
  G3 store tests).

### 6. Achievements progress and claim — PASS

- **Fixture:** achievement `10101` completed with progress/finish time.
- **Requests:** `20450` query; `20452` `fb(1, vi(10101))`; duplicate `20452`.
- **Response checks:** `20451` query reply present; first `20453` result `0`;
  `10217` source `16` carried `(770002, 5)`; duplicate `20452` produced no
  source-16 `10217`.
- **DB persistence:** `game.achievement_state` row `10101`
  `completed=true, claimed=true`, finish time persisted; `770002` is use_type
  9 → money type 3, wallet 3 `5000 → 5005`; `state_rev=3`.
- **File-mode/official comparison:** matches
  `test_integrated_gameplay.py` achievement claim/duplicate checks.
- **Untested/limits:** achievement progress emission from gameplay events,
  group claim and claim-all UI flows are not exercised live in this run.

### 7. Gacha and store purchases — PASS

- **Fixture:** wallet types 1/3/7/16 at 5,000,000; bag
  `21100001=20, 21100002=20, 21100003=10`; roster `1001,1004` (avoids the
  deterministic fresh-pool-1001 tutorial branch so ordinary draw runs).
- **Requests:** `10722`; `10720` `fv(1,1001)+fv(3,123456789)`; `10722`;
  `10400` `fv(1,202)`; `10402`
  `fv(1,202)+fb(2,fv(1,20100001)+fv(2,1))`; `10400`.
- **Response checks:** `10723` pool info present; `10721` pull result `0`;
  `10401` shop 202 rows included `20100001 cost 1000` (and `20100002 1800`,
  `20100003 3000`, `20200001 1000`, `20200002 2000`, `20200003 3500`);
  `10403` result `0`, shop `202`.
- **DB persistence:** bag `21100001` `20 → 19`; store purchase granted
  `21207001=1`; `progression.gacha` document pool `1001` stored
  `total_draws=1, daily_draws=1, first_single_done=true`; `progression.shop`
  document present in `account_documents`.
- **File-mode/official comparison:** matches `test_gameplay_systems.py`
  gacha pool/cost/persistence and shop 202 goods/purchase checks.
- **Untested/limits:** ten-pull cost, pity/featured guarantees, duplicate
  conversion, tutorial deterministic branch, daily/max draw caps, shop limit
  quotas/insufficient-currency rejection and multi-goods `10405` are not
  exercised live.

### 8. Equipment and Epiphanies — PASS

- **Fixture:** equipment uid `9000000000000000001`, tid `72205015` (first
  authored main equipment row from `data/progression.json`), bag
  `13000001=5`, wallet 1 = 5,000,000.
- **Requests:** `22000` `fv(1,1)`; `22002`
  `fv(1,uid)+fv(2,inst(1001))`; `22012` `fv(1,uid)+fv(3,1)`; `22000`.
- **Response checks:** `22001` result `0`; `22003` result `0`, uid and owner
  echoed; `22013` result `0` with refine levels `[1,1,1]`.
- **DB persistence:** `game.unique_items` row `kind=equipment, uniq_id=...`,
  `item_id=72205015`, JSONB `owner_uid=inst(1001), refine=[1,1,1],
  is_lock=false, enchant_slots=[]`; refine cost consumed `13000001 5 → 4` and
  wallet 1 `5,000,000 → 4,950,000`.
- **File-mode/official comparison:** matches
  `progression_net.rs` equipment data/wear/refine contract and G3
  `unique_items` round-trip tests.
- **Untested/limits:** sub-equipment, lock/unlock, enchant/Epiphany effect
  overlay, equipment break/conversion, motive equip/level/refine/break,
  character ascension (`10105`/`10143`) and Blueprint catalog/Epiphany UI read
  models were not exercised (Epiphany catalog/overlay is a static Blueprint
  read model, not a server gameplay mutation).

### 9. Psyche / constellation — PASS

- **Fixture:** roster `1001,1002`; awaken item `11801001 ×3` (read from
  `progression.json` character 1001 `awaken_item`).
- **Requests:** `22800`; `22802` `fv(1,inst(1001))+fv(2,1)`; `22800`; `10500`
  talent query.
- **Response checks:** `22801` result `0`; `22803` activation success; second
  `22801` showed point `1` for character 1001; `10500` request was sent and
  returned a reply without disrupting the session.
- **DB persistence:** `progression.constellation` document
  `{"activated":{"1001":[1]}}`; bag `11801001` `3 → 2`; no duplicate row.
- **File-mode/official comparison:** matches
  `systems_world.rs` constellation activation (authored awaken item, one
  point consumed, persisted activated set) and G3 document split contract.
- **Untested/limits:** talent/Psyche level-up mutation (`10502`), urban memory
  / observe collection and constellation rejection cases (unowned/duplicate
  points, max level) are not exercised live.

### 10. Team configuration and Reactor Catalysts — PASS

- **Fixture:** roster `1001,1002`; gem/Reactor Catalyst item `21501028 ×2`
  (asserted to exist in authored items; fallback `770002`).
- **Requests:** `10120` teams query; `10108` team update with member slot 1
  `inst(1001)` carrying gem slot 1 item `21501028` state 1 and member slot 2
  `inst(1002)`; `10149` current team query.
- **Response checks:** `10121` teams reply; `10109` result `0`; `10150`
  current-team reply present.
- **DB persistence:** `game.team_state.slot=1`; `game.team_members` positions
  0/1 for char `1001`/`1002` with `gems=[[1,21501028,1]]` on 1001 and `[]` on
  1002.
- **File-mode/official comparison:** matches the accepted team update/gem
  validation and `team_state`/`team_members` G3 projection (`sc_character_team`
  wire shape and gem round-trip tests).
- **Untested/limits:** multi-slot teams, duplicate/invalid gem rejection,
  temp/story/map teams (`10132`, `23300`), cost/element validation (client-side
  per QA-006) and full 10108 error-code matrix are not exercised live.

### 11. Vitality and reward/economy policies — PASS (vitality) / policy-override limitation

- **Fixture:** `progression.stamina=100`, `stamina_fulltime_ms=0`, bag
  `21308001=3` (`Param[1]=60` AddStamina), `770003=10`.
- **Requests:** `10213` `fv(1,21308001)+fv(2,1)`; `20800` attribute query.
- **Response checks:** `10214` result `0`, item `21308001`, success `1`;
  `10205` attr rows reported Vitality attr 3 = `160`.
- **DB persistence:** `progression.vitality` document and account envelope both
  reported `stamina=160`; `stamina_fulltime_ms` updated; bag `21308001 3 → 2`,
  `770003` unchanged at `10`.
- **Reward/economy policy inspection:** `admin.reward_policy_versions` was
  empty (0 versions) and `admin.economy_active.profile_id` was NULL at run
  time; the server startup/session path loaded the active documents as
  implemented in G3 and verified by existing Blueprint DB tests. A live
  Blueprint-authored reward-policy/economy override applied to an already
  running session was **not** exercised by this harness.
- **File-mode/official comparison:** `test_manual_vitality.py` AddStamina
  amount/cap/use-limit semantics and `progression.rs` Vitality persistence.
- **Untested/limits:** regeneration timing/cap boundaries, use-limit rejection,
  economy profile activation (Blueprint admin write path), reward-policy
  reward amount override and live reload remain unverified in this run.

### 12. World state and collections — PASS

- **Fixture:** `world` document `savepoints=[1101], current_savepoint=1101`;
  chest/collection object `1104045`.
- **Requests:** `20000` `fv(1,12020003)`; `20012`
  `fv(1,600)+fv(2,2)+fv(3,1)`; `20102` `fv(1,1104045)+fv(3,1)` twice.
- **Response checks:** `20001` echoed savepoint `12020003` in field 2;
  `20013` echoed slip `600`, weather `2`; both `20103` collection replies
  present, second returning already-completed state.
- **DB persistence:** `world` document savepoints `[1101,12020003]`;
  `progression.world_clock` document `world_time=600, world_weather=2,
  world_time_locked=true`; `collect` document contains one completed chest row;
  bag `41030001=1` granted exactly once (repeat operate did not duplicate the
  drop).
- **File-mode/official comparison:** matches `test_integrated_gameplay.py`
  collection chest 1104045 drop `41030001 ×1`/no-duplicate behavior and the
  file-mode 20012 world-clock semantics.
- **Untested/limits:** map entry/leave (`10013`/`10015`/`10016`), map task
  91001, savepoint teleport unlock (`20010`), NPC interactions, expose/wind
  roads/coffee/urban memory and UDP world drain path are not exercised here
  (UDP path is covered by G4 audit tests).

### 13. Affinity and other side systems — PASS

- **Fixture:** roster `1001,1004`, affinity gift item `21900006 ×2`,
  `story_letters` document `delivered=[31150007]`.
- **Requests:** `22300`; `22306`
  `fv(1,inst(1004))+fb(2,fv(1,21900006)+fv(2,1))`; `22300`; `23000`; `23003`
  `fv(1,31150007)`.
- **Response checks:** `22301` initial info; `22307` gift result `0`; second
  `22301` included character 1004 affinity entry; `23001` listed letter
  `31150007`; `23004` result `0`, letter id echoed.
- **DB persistence:** `progression.affinity` document stored
  `exps["1004"]=100`, `levels["1004"]=2`, `per_level["1004"]=1`,
  `gifts_today["1004"]=1`; bag `21900006 2 → 1`; envelope `letters_read`
  included `31150007`; `story_letters` document persisted.
- **File-mode/official comparison:** matches `test_gate4_mechanics.py` affinity
  gift/exp/item consumption and `test_gameplay_systems.py` affinity checks;
  story-letter delivery/read matches `test_gate4_mechanics.py` and
  `systems_world.rs` letter handlers.
- **Untested/limits:** affinity 41012 quota/type-42 gift scenario, assistant /
  reward / invite / memoir / cover / read-intel flows, letter reply
  (`23005`), letter reward (`23007`), quota consumption and multi-gift daily cap
  are not exercised live.

## 4. What the harness actually verifies vs. file-mode evidence

- **Verified live in DB mode:** gated login + Argon2id account auth for every
  domain account; G3 envelope import; protocol dispatch, validation and
  response frames for the exact commands listed above; commit-before-reply
  behavior implied by every post-session read; relational projection
  (`bag_items`, `wallets`, `characters`, `account_roster`, `unique_items`,
  `team_state`/`team_members`, `quest_states`/`quest_completions`/
  `account_claims`, `achievement_state`, `account_mail`,
  `welcome_deliveries`) and named `account_documents` (gacha, shop, affinity,
  constellation, vitality, world clock, helpers, meta); account-state envelope
  reconstruction consistent with DB rows; `state_rev` advancing; no legacy
  per-account files created in the stage data directory.
- **Comparison basis:** this run did not launch a side-by-side file-mode server
  in the same harness. File-mode/official comparison is against the accepted
  file-mode regression scripts under `tools/capture` named in each domain row
  and the accepted G3 persistence contract/coverage matrix; the request/response
  shapes and assertions were derived from those scripts and the server source.
- **Secret handling:** database credentials and generated account passwords are
  read/generated only in Python memory, passed to child processes via
  environment variables, and scrubbed from all JSON/log evidence; the
  evidence scanner reports zero secret-bearing files.

## 5. Gaps and limitations (not claimed as passed)

1. **Side-by-side file-mode diff:** no automated byte-level diff between a live
   file-mode server and DB-mode server was produced; parity is semantic (same
   checks as accepted file-mode tests). A future harness extension could start
   both servers from the same commit and compare decoded replies/state.
2. **Mail fixture seeding:** two admin mail rows were inserted directly through
   `psql` as superuser because `tinsley-tools` exposes no Sparrow send command.
   Blueprint Sparrow preview/send/history API behavior remains covered only by
   Blueprint DB-mode tests; `admin.mail_recipients.delivered_at` was observed
   `NULL` after delivery/claim (projected state lives in `game.account_mail`).
3. **Quest breadth:** only one deterministic finalize/reward/successor flow
   (`11020` → successors `11024`/`11025`) was exercised live in DB mode. The
   910-task sweep, action chains, type 2/3 hand-ins, letter waits, type 26
   waits, case side-tasks, map transitions and crash/journal recovery remain
   file-mode/G3-store-test evidence.
4. **Gacha/store breadth:** single ordinary pull and one shop purchase only;
   tutorial deterministic pull, ten-pull, pity, duplicates, shop quotas,
   insufficient-currency rejection and `10405` multi-goods untested.
5. **Equipment/Epiphanies:** only main-equipment wear + refine. Enchant,
   sub-equipment, lock, motive flows, character break/ascension and Epiphany
   catalog/effect overlays untested.
6. **Psyche/talents:** constellation point 1 activation only; `10500` query
   sent but talent upgrade (`10502`) and observe/urban-memory systems untested.
7. **Team:** one 2-member team with one gem; validation errors, duplicate gems,
   slots, temp/story/map teams and client-side gem cost rules (QA-006) untested.
8. **Vitality/economy:** AddStamina item use only; regen/cap boundaries,
   use-limit rejection and live Blueprint reward-policy/economy overrides
   untested (policy tables were empty at run time).
9. **World/collections:** server-returned collection chest 1104045 tested; map
   transitions (`10013`/`10015`), UDP world drain, NPC lifecycle, expose/wind
   roads/coffee/urban memory untested.
10. **Affinity/side systems:** gift v1 and letter read only; affinity quest
    quotas (41012/type 42), assistant/reward/invite/memoir, letter reply/reward
    and multi-gift daily caps untested.
11. **Concurrency/restart:** flows ran sequentially against one server process;
    multi-connection concurrency, lease takeover/expiry failure paths, crash
    recovery and restart-between-commands are covered by G4 audit/store tests,
    not this parity run.
12. **Operation idempotency / no-op commit gates:** store-level coverage and G4
    audit tests exist, but protocol-level lost-reply retry idempotency is still
    the documented open limitation and is not exercised here.

## 6. Reproduce

```bash
cd $HOME/silver-palace-ps
cargo build --release -p tinsley-tools          # debug clap help overflows stack on this host
python3 tools/parity/g4_domain_parity.py --domains all
python3 tools/parity/check_evidence_secrets.py
```

- `g4_domain_parity.py` creates/migrates `tinsley_g4_parity` if absent, sets
  `operator_only`, publishes/activates the parity Welcome template if no active
  template exists, copies static authored data to
  `g4-evidence/parity/stage/data` (excluding legacy save files), starts the
  gated DB-mode server on free loopback ports, runs all selected domains with
  new disposable accounts, writes sanitized evidence, and stops the server.
- Use `--domains a,b,...` for a subset; `--keep-server` leaves the server
  running for inspection.
- Evidence paths:
  - report: `$HOME/tinsley-dev/g4-evidence/parity/reports/latest.json`
  - sessions: `$HOME/tinsley-dev/g4-evidence/parity/sessions/<domain>.jsonl`
  - account envelopes: `$HOME/tinsley-dev/g4-evidence/parity/state/<domain>.json`
  - DB snapshots: `$HOME/tinsley-dev/g4-evidence/parity/state/<domain>-db.json`
  - server log: `$HOME/tinsley-dev/g4-evidence/parity/logs/server.log`
