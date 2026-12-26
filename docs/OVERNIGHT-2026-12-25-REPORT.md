# Tinsley overnight gameplay development report — 2026-12-25

## Executive summary

- Outcome: three gameplay batches completed on `feature/official-gameplay-systems`: Batch A (side-task and case-publish progression), Batch B (open-world patrol kill lifecycle), Batch C (per-level affinity EXP and Acquaintances invite/gift lifecycle).
- Deferred: Batch D (talents, full attribute pipeline, combat scaling re-analysis) and Batch E (business `22600/22601` rewards, wind roads, coffee/urban memory) remain incomplete; reasons are recorded below. No speculative combat or reward values were invented.
- Alpha readiness: improved player-facing progression, not yet a fully playable Alpha claim. Automated tests pass; real-client verification is still pending for all new behaviour.
- Deployed build: release server built from this branch after the Batch C commit `b45ce32`; see `## Git and documentation` for the exact deployment commit recorded at deployment time.

## Gameplay changes

### Batch A — Side tasks, unlock waves, case publish

- Previous behaviour: only `task_type 1` (QuestMain) successors were started from finished tasks; authored side tasks (`task_type 2`) existed in `data/tasks.json` (`p_taskslist_poiquest` extraction) but never activated; case catalog `task_ids` were not used on publish.
- Root cause: `gateway.rs` next-task filter rejected type 2; no root-side-task reconciliation existed; `CaseDef` did not load `task_ids`.
- Implemented:
  - Next-task start now accepts `QUEST_MAIN` or type 2 tasks with authored steps.
  - `ensure_root_side_tasks` deterministically reconciles authored root side tasks (type 2, active, predecessor-less, valid authored step) on login/task query, idempotently and without touching existing `side_tasks`/completed state; pushes `10302 NEW` progress.
  - Completed side tasks use the existing shared `finalize_finished_tasks` reward path; deferred award frames (for example team EXP `10117`) are flushed in the same reply burst.
  - `cases.rs` loads `task_ids`; `start_case_tasks` starts case tasks on publish, including family expansion when all linked tasks share one numeric prefix (case 3001 -> 701xx authored tasks, covering 70107/70113/70118/70123/70125 whose standalone relation is absent from `case_catalog.json`).
  - Side task `10315` removal / `10302` completion semantics use the existing shared task engine.
- Evidence: recovered official timeline `14:18:23-14:18:24` case 3001 publish start burst; official side-task unlock waves after `11241124/11251125`, `11221122`, `11141114`; `data/tasks.json` authored `next` lists; extracted `recon/tables_side/p_taskslist_poiquest.data`.
- Automated verification: `tools/capture/test_side_tasks.py` PASS — 75 root side tasks active on a fresh synthetic account, idempotent reconnect, root `9007` completion removes task, records completion, grants drop `500001` team EXP +20 (level 13 exp 530 -> level 14 exp 0) with `10117`, root `9006` completion starts successors (`9000`, `9003`, `11241124`, `11251125`, ...), case 3001 publish starts `70107/70113/70118/70123/70125` and republish emits no duplicate NEW.
- Assumption: family expansion starts all authored 701xx tasks for case 3001 because the authored case-task mapping is incomplete; real-client observation needed to confirm the intended visible subset.

### Batch B — Patrol monsters

- Previous behaviour: `21504` returned clusters without the official placeholder; `21501` always returned empty clusters; `21502` kill push absent; patrol kills not persisted.
- Root cause: official wire shape and kill lifecycle were partial; no per-account kill state.
- Implemented:
  - `patrol_monster_res` encodes packed field-2 `cd_monsters` cluster ids from killed/cooldown ids; `patrol_monster_kill_ntf` (field 1 monster id) and `is_patrol_monster` guards.
  - `21504` includes the official leading empty placeholder entry and never removes killed clusters from the 313-cluster catalog.
  - `20902` type-2 victories on a patrol cluster record persistent per-account `patrol_kills` and push `21502`; defeats and non-patrol battles do not.
- Evidence: official decoded bodies `21501 {'cd_monsters#2': ['bde0a605']}`, `21502 {'monster_id#1': 11210308}`, `21504` leading empty entry + clusters, `20903` battle result; `p_patrolmonsterclustertable` extraction.
- Automated verification: `tools/capture/test_patrol_monsters.py` PASS — placeholder, 313 clusters/22 blocks, packed `21501 == [11210308]`, persisted kill, catalog retention, defeat/non-patrol rejection.
- Limitation: exact respawn/cooldown expiry timing is not established from authored data; `21501` reports recorded kills without a fabricated timer. Real-client retest pending.

### Batch C — Affinity per-level EXP, invite and gift

- Previous behaviour: affinity EXP used cumulative thresholds; `22333` invite was an echo stub; `22306` invented `22303 update_type 4`; trust rewards used generic source 1; `22336` rollback had a payload.
- Root cause: `P_AffinityLevel.Exp` was treated as cumulative instead of per-level; invite/gift push lifecycle was incomplete.
- Implemented:
  - Per-level EXP: `P_AffinityLevel.Exp` row L is the requirement to advance L -> L+1 and remainder EXP carries on level-up (official 1004: L2 exp 410 + gift 400 = 810 -> L3 exp 310 because L2 Exp = 500).
  - Deterministic per-character migration: legacy cumulative `exps` without `per_level` marker normalize by subtracting sequential requirements (legacy 420 -> L2 exp 120); marker stored on next write; no duplicate rewards.
  - `22333` invite grants +30 EXP (authored `P_AffinityCommon` key 12 fallback 30), persists per-location invite counts/locations, enforces daily allowance 2, pushes `22303 update_type 1` and `22302`, returns `22334` fields uid2/loc3/count4/remaining5.
  - `22306` invite-gift removes the invented `22303 update_type 4`; pushes `23002` letter 31150017 and `22330` memoir event type 27, param letter id.
  - Trust rewards use reward reason/source 65; `22335` gets official empty `22336` body.
- Evidence: official `22301/22303/22307/22333/22334/22335/22336` bodies and 1004 level/exp sequence; `P_AffinityLevel` 1004 rows.
- Automated verification: `test_affinity_trust.py` PASS (eligible/duplicate/multi/legacy/reconnect) and `test_affinity_per_level.py` PASS (+30 invite, daily limit, invite-gift L2 410 + 400 -> L3 310, letter 31150017, memoir 27, empty rollback). Rust server tests 112/112 PASS.

### Deferred batches

- Batch D: talents (`10502/10503/10504`) and attribute pipeline/combat scaling were not implemented in this session. The recovered battle rows remain opaque/encrypted and the needed growth/fixed attribute tables were not available; inventing coefficients would violate the evidence rule. Recommended next step: targeted in-battle attribute recording and table extraction.
- Batch E: generic business reward `22600/22601` was not implemented. Official evidence gives exact `22601` items for 203061 and 204051 (`1x500`, `770004x150`, plus 204051 equipment `71201032x1`, `71201163x2`, `71201162x1`, `71202162x1`, `71202031x1`), but no authored business-reward table was found in local data to drive eligibility/repeatability generically; a hardcoded two-row handler would be brittle and was deferred rather than fabricated. Drop `337051` only carries the base money/EXP show list. Wind roads, coffee, urban memory and expose counts were also deferred.
- Partner Debut trial enemy spawning and Wallborne Maze movable-ball initialization remain evidence-gated; no speculative changes made.

## Tester4 status

- Protected account files were not modified. Read-only checkpoint `data/checkpoints/tester4_pre_overnight_20261225` verified: 18 files, 0 missing, 0 hash/size mismatches (manifest SHA-256).
- A clone was created only in the isolated scratch data directory as `itestt4clone`; the live `data/` was untouched.
- Clone login result with the new build: `team_level 13`, `team_exp 530` unchanged by login; task progress preserved at task `41012` step index 6 with 6 finished tasks; side tasks increased from 4 to 73 through authored root reconciliation (no rewards forced, no main task completion forced, no EXP added).
- Expected natural progression: newly visible authored side tasks can now be completed through their real objectives to earn their authored drop EXP and unlock successor waves. Remaining blocker: no automatic reputation EXP injection was performed; tester4 should test side-task availability and natural completion in client.

## Verification

- Rust workspace: `cargo test --workspace` -> 112 passed, 0 failed.
- Python integration against isolated scratch data copy: `test_side_tasks.py` PASS, `test_patrol_monsters.py` PASS, `test_affinity_trust.py` PASS, `test_affinity_per_level.py` PASS.
- Release build: `cargo build --release -p tinsley-server -p tinsley-tools` succeeds.
- Deployment/preflight: release build deployed on `127.0.0.1:40000` (gate) and `127.0.0.1:8080` (HTTP); `/server_info` advertises `127.0.0.1:40000` and `/query_client_url` references `http://127.0.0.1:8080`. `recording_preflight.py --mode prestart` was run and reported `PRESTART FAIL: expected one PS listener on 41000, got []` because this gameplay branch does not include the recorder GUI/recorder proxy process; the base server listeners are healthy and two-process recorder preflight requires the recorder branch build. Treat recorder preflight as not passing on this deployment. Known limitations: real-client verification pending for all new behaviour; patrol respawn timing evidence-gated; case 3001 701xx family expansion assumption; business rewards deferred.

## Model usage

- Primary implementation and orchestration: DeepSeek via this Hermes session (no Astra delegation was used in this overnight region).
- Earlier delegate batch `deleg_98f692fb` produced the recovered-session reconstruction and compatibility audit documents integrated on this branch (`bb3967a`).
- No additional specialist delegations were started; remaining gaps are evidence-gated and documented.

## Git and documentation

- Branch: `feature/official-gameplay-systems` (baseline `4baf83c`).
- Commits: `bb3967a` docs integration; `c3b77ea` Batch A; `cc79c1c` Batch B; `b45ce32` Batch C; plus this report/matrix documentation commit.
- Updated docs: `docs/GAMEPLAY-COMPATIBILITY.md`, `docs/ALPHA-READINESS.md`, `docs/OVERNIGHT-2026-12-25-REPORT.md`.
- Deployed build commit: `889ce1a` (includes code through `b45ce32` plus readiness/report docs); release binary rebuilt and running on ports 40000/8080. Working tree contains only untracked `recordings/` preserved locally.
- Remote synchronization: `feature/official-gameplay-systems` pushed to `origin` at `889ce1a` (`4baf83c..889ce1a`).

## Morning real-client checklist

1. Login tester4 (protected account) directly without resetting; confirm the expected side tasks appear in the side-task list and that reputation/EXP is unchanged at login.
2. Complete one newly available side task via real objectives; confirm notification, removal from active list, reward item, and team EXP increase (+20 for the recorded side roots).
3. Complete a task with `next` successors (for example a recorded wave root) and confirm successor side tasks activate once; reconnect and confirm no duplicates.
4. Publish/check case 3001 if reachable; confirm case tasks start once, no duplicate starts on republish, and no stuck task waits.
5. Kill a patrol cluster in open world; confirm victory push, cooldown/kill behavior, reconnect persistence, and that clusters stay visible with the expected placeholder list.
6. Open Acquaintances: verify per-level EXP display, invite one character (EXP +30, remaining invites decrements), send an invite-triggered gift and confirm level/EXP reset behavior (for example 410 + 400 -> L3 310), letter/memoir notifications, trust reward claim once, and rollback acknowledgement.
7. Report any mismatch with log/server output for targeted fixes rather than forcing progression.

## Remaining roadmap

- P0: confirm tester4 side-task recovery naturally unlocks reputation-gated main progression; real-client verification of new batches.
- P1: generic business reward table extraction/implementation (`22600/22601`), talents and attribute/combat pipeline (Batch D), wind roads/expose counts, coffee/urban memory.
- Evidence-gated: Partner Debut trial enemy spawn, Wallborne Maze movable ball, patrol respawn timing, 20909 combat scaling.
- Minimal targeted recordings later: one in-battle attribute+equipment snapshot (Batch D); one dungeon 204051 reward claim + open companion invite/gift flow; one Partner Debut trial entry and Wallborne Maze board interaction.
- Recommended next session: test client-side side-task availability first, then implement authored business reward table and talent data extraction.


---

# Overnight continuation — 2026-12-26

## Deployment gate restored

- Merged `feature/gameplay-recorder-gui` into `feature/official-gameplay-systems` (history preserved, backup ref `backup/overnight-81ebae2`). The gameplay branch now contains the recorder profile, official snapshot guards, pause controls and recorder GUI files without discarding gameplay commits.
- Deployed the verified two-process architecture: PS internal `127.0.0.1:41000` advertising public gate `40000` + HTTP `8080`; recorder MITM `127.0.0.1:40000` forwarding to `41000` + HTTP `18080`; logs `recon/server_ps.log` and `data/recorder.log`.
- `recording_preflight.py --mode prestart` PASS: listeners `41000/8080/40000/18080`, both advertised gate endpoints `40000`, no direct client bypass. Synthetic replay login through port `40000` recorded a valid capture (`data/logs/mitm-*.log`) and received PS responses; synthetic account was cleaned up.
- Soak: initial 601.4 s / 298 cycles found a recorder handle leak (122 -> 1,028 handles) from detached UDP tasks. Fixed in `mitm.rs` by moving the watcher spawn after handshakes and aborting all UDP tasks on close. Verification soak 180.9 s / 90 cycles: handles 119 -> 121 (max 121), 0 failures, 0 bad JSON lines, 0 recorder errors, working set ~37.8 MB. Details in `docs/RECORDER-SOAK-2026-12-26.md`; results in `docs/recorder-soak-results.json` and `docs/recorder-soak-leakfix-results.json`.

## Additional gameplay implementation

- **Talents (Batch D):** extracted the authored talent tables from `BaseSpecial-1.0.0.17` (`p_talentnodetable`, `p_talenttemplatetable`, `p_talentcontenttable`, `p_talentattributecontenttable`, `p_talentskillcontenttable`) and implemented `10500/10501` query, `10502/10503` level-up, `10504` push, persistence (`State::talents`), item/currency costs with `10212`/`10404`, `20802` refresh, prerequisite/parent/character-level/break checks, and talent attribute source 4 contributions. Official 10502 sequences (nodes 6,7,1,2,3) matched final-count/currency semantics. Not all nodes/tables beyond the extracted layer were cross-checked against a post-talent `20807`; source 4 numbers were inferred from the client enum and table, not observed in 20807.
- **Attribute pipeline:** added source constants Talent=4, Buff=6, Constellation=8; constellation table AttributeType rows and active outside-buff Temp/Immediate rows are mapped into `owned_attr_details` as table-driven contributions. AffixID indirection for constellation (`510011/510012`) lacks an extracted affix table; buff identity for the observed MAXHP multi 1600 source 6 remains unproven. Level/break template arithmetic mismatch (13,695,696 vs 1234/2337) remains open for dedicated parity work.
- **Urban memory (Batch E):** implemented `10810/10811` and `10812/10813`, persisted `observe_collection` state, level and EXP, first-observation reward source 67, duplicate prevention, and 10811 push. Added extracted `p_urbanmemorylevelgrouptable`/`p_urbanmemorylevelegrouptable` tables. `10821/10824/10825` bodies remain unsampled and unimplemented.
- **Coffee (Batch E):** implemented full `23500-23509` lifecycle from extracted `p_coffeestage/p_coffeeconfig/p_coffeeingre/p_coffeeaddins`: stage list/unlock chain, start, active stage with unlocked ingredient/addin lists, finish with best score/stars persistence and rank rewards (observed ordering star1=B, star2=A, star3=S for 20/20/10), replay claim with risk-cost caveat, push frames. Multi-stage rewards beyond 33671001 are table-driven but only stage 33671001 was observed; replay risk value consumption is not enforced because the risk-value state was not established.
- **Expose (Batch E):** implemented `20019/20020` line echo (empty request -> empty response) and `20023/20024` region count query, plus victory-triggered `20025` increment/persistence from `20902` battle_end_info block id (official first count 1, second 2).
- **Wind roads (Batch E):** generated `data/wind_roads.json` from the official 21207 catalog (13 subregions, 186 roads) plus observed unlockable 11112702 -> 100001001001; implemented `21206/21207`, `21209` unlock with `21208` push and `21210` echo, persistence. Cost currency and complete unlock prerequisites remain unproven (observed 10404 currency change not enforced).
- **Business rewards (Batch A remainder):** implemented `22600/22601` with authored repeatable-dungeon mapping (`203061 -> 331601`, `204051 -> 337051`), drop fixed/show rewards, unclaimed-finish eligibility and persistence. Added `data/business_rewards.json` evidence-pinned extras missing from the older drop table (203061 `11406001 x17`; 204051 five equipment items). Generic live-reward table unavailable; claim error codes inferred.
- **Task-driven collections:** added `unlock_task_collection_step` matching `unlock_type=2` world objects to completed step ids (param = step id, verified from task steps 9021 -> 902102 and 11214601 -> 1121460104), pushing collection status frames; battle unlock path preserved.
- **Type-36 wait regression:** restricted automatic type-36 server-wait completion to side/case tasks; main-task wait remains client-report driven so legacy report acceptance is preserved (`test_integrated_gameplay.py` PASS).

## Regression suite

Against isolated scratch data and the new release binary:
- Rust workspace/server tests: 112 passed, 0 failed.
- `test_affinity_per_level.py`, `test_affinity_trust.py`, `test_batchde_gameplay.py`, `test_evidence_board.py`, `test_gate4_mechanics.py`, `test_npc_lifecycle.py`, `test_partner_debut.py`, `test_patrol_monsters.py`, `test_revelation_lifecycle.py`, `test_shop_motive.py`, `test_side_tasks.py`, `test_wallborne_maze.py`, `test_integrated_gameplay.py`, `test_server_waits.py`: PASS.
- `test_gameplay_systems.py` PASS (86 requests, 86 grouped replies) when `TINSLEY_PROTOS_DIR` and `TINSLEY_MSGID_FILE` point at local extraction (the script defaults were updated to allow `--port`/80 ms waits for proxy/direct parity).
- `test_prologue_flow.py` still reports 19 failures confined to prologue temp-team 12/13 pushes/attribute frames; role/brief checks pass. Not caused by the new systems' unit paths (unchanged since baseline), but it remains an open regression item to diagnose.
- Side-task integrity: `docs/PROGRESSION-INTEGRITY-REVIEW.md`; global 69 authored roots, tester4 clone active 73 = 69 roots + 4 pre-existing tasks, no invalid/future roots; official 228 initial type-2 set differs due to local table layer gap.

## Remaining limitations / evidence gaps

- Live 1.0.1.21 task/business/drop tables not extracted; business extras are evidence-pinned for 203061/204051 only.
- Talent table layer is 1.0.0.17; source 4 attribute values and extra_level semantics unverified in official 20807.
- Constellation AffixID table missing; constellation source 8 only covers direct AttributeType rows.
- Buff source 6 identity unknown; current implementation uses active outside-buff table rows (Temp/Immediate) as best table-driven approximation.
- Character level/break attribute parity check 13,695,696 vs local template unresolved.
- Coffee replay risk cost and multi-stage observation limited; 10821/10824/10825 and 10821 obtain-item push unsampled.
- Wind-road unlock cost not consumed; catalog sourced from official 21207 evidence.
- Prologue temp-team 12/13 test failures remain open.


## Correction: side-task model and case publish (worker finding)

Worker 1's full evidence review found that the official initial 10301 snapshot (240 tasks, 228 type-2) consists entirely of `next` successors of the 31 finished tasks; none of the 69 authored roots was active, and no official frame started them. The earlier root reconciliation was therefore wrong. It was replaced with successor-closure reconciliation; `test_side_tasks.py` was rewritten and passes (25 successor-closure tasks from finished 9006, finishing 11241124 starts its 25-task wave, finishing 11241201 grants +20 EXP, root 9007 stays dormant). Case 3001 family expansion was replaced by evidence-pinned `data/case_publish_tasks.json` `[70107,70113,70118,70123,70125]`, avoiding ~26 unobserved 701xx starts. Deployment was rebuilt and restarted with this fix.


---

# Continuation session — 2026-12-26 (Alpha stabilization)

- Baseline commit: `244bcd1`; deployment preserved on two-process recorder architecture (41000 PS / 40000 recorder / 8080 / 18080).
- Recorder soak: extended 60-minute isolated soak started (scratch ports 41100/40100); results pending/recorded separately.
- Tester4 fresh clone after successor-closure fix: reputation 13/530 unchanged; active side tasks remain the 4 pre-existing tasks (`111002, 99971, 99972, 99988`); no root auto-activation; no artificial EXP; main task 41012 remains at step 6 and action 4101200600 returns 1203 on isolated clone (existing checkpoint state anomaly documented). No new legitimate EXP-yielding side task available under authored successor closure.
- Generated data reproducibility: added `tools/capture/gen_batchde_tables.py`, `gen_wind_road_catalog.py`, `gen_business_reward_supplement.py`, `validate_gameplay_data.py`, `docs/GENERATED-DATA.md`, `docs/DATA-COMPATIBILITY-1.0.1.21.md`; added server startup critical-data validation (`validate_critical_data`) that exits with clear error on missing/invalid datasets (not yet deployed until next build gate).
- Version data audit: found latest local patch layers 1.0.1.17 (questmain task updates) and 1.0.1.18 (`c_affixtable`, `c_affixatomtable`, `c_buffdata`, collection/equipment updates); POI tables remain 1.0.0.17 and official 228 initial type-2 tasks are reproducible by successor closure. Affix atoms are conditional trigger behaviors, explaining why constellation source 8 cannot simply use AffixID; raw latest tables extracted locally to `recon/tables_latest/` for future work.
- Prologue regression and attribute/combat specialist investigations dispatched concurrently; outcomes will be appended after completion.


## Continuation resolution — prologue and attribute/combat specialist

- All 19 prologue failures were diagnosed as one outdated-fixture cascade: `test_prologue_flow.py` sent story temp-team `10132` requests at task step 1000107, outside authored team-12/13 intervals. Gateway stale-interval rejection was correct. The fixture now advances task 10001 via 26 real 10303 actions to step 1000139 before team 12, then 44 actions to step 1000177 before team 13, and asserts `10133 result=0`. Test PASS for both Hugin and Munin (previous 19 failures: 0; server temp-team logic unchanged).
- Astra specialist attribute/combat report written to `docs/ASTRA-ATTRIBUTE-COMBAT.md`: reproduced 5,393 non-resource attribute triples across 535 observations; resolved L20 discrepancy as break-index comparison error (scale 1941 before break, 2337 after); recorded constellation activation was 1003 (not 1001); all 74 battle-entry character snapshots matched ten attribute mappings; 48/51 monster snapshots matched local rows; located affix/buff tables in 1.0.1.18 layer. High-confidence code fix applied: equipment rarity now read from authored item row instead of hardcoded 1 (`progression.rs`); Rust tests still 112/112. Remaining unapplied high-confidence recommendation: independent current HP/liquid state instead of MAXHP cloning in 20801/20802; recorded as next attribute work.


## Continuation follow-up — Astra integrity review and additional fixes

- Second Astra delegation completed read-only review (`docs/ASTRA-INTEGRITY-REVIEW.md`); all 12 documented hashes matched.
- Fixed after review: side-task type-15 subquest starts; stricter 16-dataset startup validation with nonempty/typed checks (replay utility exempt); generator refuses partial regeneration; prologue optional client reports excluded; equipment rarity from authored item rows; all-optional server-wait type-36 alternatives now complete when any one reports.
- Open P1 documented, not claimed fixed: case 3001 full completion chain (type-54 prerequisite on 70107, publish persistence/pin validation), recovery receipt for unpaid EXP/wallet, independent HP/liquid resource state and team-scoped buff eligibility, business reward sample variants/wind snapshot assumptions.
- Model usage: DeepSeek primary orchestration; DeepSeek worker prologue (39 API calls) + Astra attribute specialist (48 API calls) + Astra integrity reviewer (28 API calls) = 2 Astra delegations total, within authorization.


## Final continuation state — 2026-12-26 morning

- Starting commit this continuation: `244bcd1`. Final branch commit and **deployed commit**: `ab75466` (`feature/official-gameplay-systems`, pushed to origin). Prior deployment commits preserved (`244bcd1` stable until this build passed gates).
- Release build: alternate `target/alpha-release` verified (`cargo test -p tinsley-server` 112 passed / 0 failed), then copied to `target/release` and deployed. Runtime listeners: PS PID 14048 on 41000/8080, recorder PID 29248 on 40000/18080. `validate_gameplay_data.py`: `VALIDATION PASS: 16 required datasets`; `recording_preflight.py --mode prestart`: `PRESTART PASS: public gate advertised correctly, listeners ready, no direct client bypass`.
- Extended soak: 3,602.1 s (60m 2.1 s), 1,795 cycles, 0 failures, 0 malformed captures, 19,745 app events, 350 samples; recorder handles 121 -> 123, server handles 124 -> 124; recorder private memory flat; only 0 recorder error/warn lines. Backend-only synthetic soak (not GUI rendering; no six-hour claim). See `docs/RECORDER-SOAK-2026-12-26.md` and `docs/recorder-soak-60min-results.json`.
- Prologue: 0 remaining failures of the original 19 (all were one outdated-fixture cascade); both Hugin and Munin PASS with gateway stale-interval validation intact.
- Gameplay tests against final build: test_batchde_gameplay, test_side_tasks, test_affinity_per_level, test_integrated_gameplay, test_gate4_mechanics, test_patrol_monsters, test_server_waits, test_prologue_flow: PASS. Rust tests 112/112.
- Tester4 protected checkpoint untouched; fresh clone: level 13/exp 530 unchanged, 4 pre-existing side tasks, no root activation, main 41012 step 6 anomaly documented; no artificial EXP.
- Model usage: DeepSeek orchestrator + DeepSeek prologue worker (39 API calls) + Astra attribute specialist (48 calls) + Astra integrity reviewer (28 calls); exactly 2 Astra delegations, both completed.
- Real-client verification: **pending** for all new behavior. Suggested morning order without repeating prologue: (1) login existing tester4 clone/account and confirm no unexpected side tasks/reward changes; (2) enter prologue only if testing temp-team fixture changes, otherwise skip; (3) check a fresh account for story task 10001 action progression and 10015/10016 map/task frames; (4) exercise side task successor/reward (real existing account with authored side task), break/talent/equipment attribute displays after applying gear; (5) collection observe, wind-road unlock, coffee minigame, urban memory 10824/10825; (6) affinity gift/invite/trust/memoir; (7) business dungeon 203061/204051 claim; (8) reconnect after each save-sensitive step.
- Remaining Alpha blockers / evidence gaps: case 3001 complete recorded chain (type-54 prerequisite on 70107, publish phase/task crash atomicity, pin validation); recovery receipt for crash before EXP/wallet save; independent HP/liquid resource fields, team-scoped buffs, world-specific temp attributes; battle 20909/23800 exact derivation; Partner Debut trial enemies, Wallborne movable ball, exact patrol respawn timing, lock-picking interactions; real-client verification. Record targeted captures for these when convenient.


## P0 incident follow-up: real-client login stuck at 90% (2026-12-26)

- Preserved failed session logs/capture/tester4 state in `recordings/backups/incidents/20261226-0241-login90/`; recorder captured the failed session (mitm-1798252787-1.log, 02:39:47-02:41:01).
- Root cause: `21504` patrol-monster position response leading placeholder was encoded as an entirely empty MonsterPos entry. Official placeholder decodes as `{pos:{}, rot:{}}`; client Lua `s_BW_NPCM_NPCMonster_ServerData.lua:98` threw `attempt to index a nil value (field 'rot')` at 02:39:58 during world entry, blocking loading at 90%.
- Fix: `proto::put_pos_rot_placeholder` writes present-empty pos and rot sub-messages; patrol response uses it; Rust and Python patrol tests updated to assert official placeholder shape. Commit/deployed `8780e00`.
- Deployment verified: 112/112 Rust tests, patrol test PASS, 16 datasets validation PASS, `PRESTART PASS`; two-process recorder architecture preserved; tester4 state 18 files unchanged.
- Real-client retry pending; do not claim world entry resolved until user success. See `docs/INCIDENT-20261226-LOGIN-90.md`.


## P0 incident follow-up: Resource Download Error 103 before login (2026-12-26)

- Preserved evidence in `recordings/backups/incidents/20261226-err103/` (client logs, server/recorder logs, pre/post PS resource state, fast-check cache backup).
- Root cause: manual deployment omitted `TINSLEY_SAVED_DIR`, so the server served `data/manifest.json` without removing `Saved/FastCheckCache/fast_check_cache.json`. First launch passed full MD5 and wrote the cache; second launch used sampled xxHash3 and deleted 1,102 local packages; next launch requested `/private/*.zip`, received honest 404, and showed Error 103.
- Fix: restored 1,102 packages from Tinsley local hardlink backup (1,881/1,881 manifest files with matching sizes; official install untouched); deployed with `TINSLEY_SAVED_DIR` and `TINSLEY_MANIFEST`; `http_dir.rs` refuses unguarded manifest without saved dir; added `tools/capture/check_resource_service.py` regression check. Deployed `6e93c1d`.
- Verification: `RESOURCE CHECK PASS: manifest ver=1.0.1.16 files=1881 local=1881 cache_removed=true missing_probe=404`; `PRESTART PASS`; patrol test PASS; Rust 112/112. Real-client startup and world entry pending user verification.
