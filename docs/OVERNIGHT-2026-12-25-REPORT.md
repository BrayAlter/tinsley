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
