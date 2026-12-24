# Tinsley development roadmap

Persistent roadmap updated after each implementation batch. Source data is
`docs/reports/quest-compatibility-report.json` from
`python tools/capture/quest_compatibility_scan.py`; system status is in
`docs/GAMEPLAY-COMPATIBILITY-MATRIX.md`.

## Current batch (2026-12-24): tester4 progression blocker and systemic gaps

Implemented and automatically verified:

1. Mind Palace investigation exit step (`91001009`) auto-progresses when entered and pushes
   `91001010`; late client reports for the step just left are accepted without error.
2. Jump-to-action-step ordering fixed so a client report that jumps forward does not lose the
   reported progress; `10302` reaches the target step in the same update.
3. `server_target_type 1` quest rewards execute through the shared reward pipeline, with
   `task_rewards_claimed` idempotency and legacy-save recovery that skips rewards already held
   in bag/wallet/motive/roster storage.
4. First Motive reward emits `20166` (reason 10), `10217` (type 1, source 10, `is_new` field 3)
   before `10304`; motive query/equip/unequip and relog persistence tested.
5. Time adjustment: `20012` persists clock/weather/lock-unlock and echoes `unlock#5`; `20014`
   returns persisted state; `20013` is sent before post-reply `10302` frames; `server_target_type
   26` actions complete when the persisted clock reaches `server_param1`.
6. Temporary-character generator covers all 221 `P_TmpCharacterTable` rows (225 profiles):
   prologue profiles preserved, official 100120/100620 exact, remaining 215 derived approximations
   marked in provenance metadata.
7. Reusable quest compatibility scanner + support matrix + generated JSON/Markdown reports.

## Batch 2 (2026-12-24, after delegation results): type 15 and review fixes

Implemented and automatically verified:

1. `server_target_type 15` child subquest lifecycle from official `1797929621` events 4609-4614 /
   4662-4664: starts child `11000` as a persisted subquest side task, emits `10302 NEW` before
   parent `10304` and parent next step, child finish emits `10302 FINISH` without `10315`.
   Integrated section 4j covers action `110010600` -> child `11000` and `110010000` -> FINISH.
2. Type 1 reward gating: zero-progress reports no longer grant or advance (integrated 4h0); side
   path rewards only after real progress; payload saves before receipt; reward helper requires
   tables.
3. Lorin newcomer regression fixed: type 1 action `1100100100` defers to `story_newcomers`, which
   emits `10107`, `23916` head icon `22210007`, `10206`, and two-item `is_new` `10217` before
   `10304` (integrated section 3).
4. Temporary attribute `1150` no longer duplicated; uniqueness assertion added.
5. `SC_Enter_Map` returns persisted clock/weather instead of fixed 480/3.
6. Delegation outputs archived in `docs/DELEGATION-2026-12-24.md` and
   `docs/ASTRA-REVIEW-2026-12-24.md`.

Remaining immediate verification:

- Tester5 real-client run from a fresh account through Mind Palace completion, first Motive
  equip, temporary team combat stats and Time adjustment. Checklist: `docs/TESTER5-CHECKLIST.md`.
- Confirm the generated derived temporary-character profiles are close enough to official stats
  for non-prologue teams; capture official `23302` for another team if needed.

## Batch 3 and 5 (2026-12-24): progression integrity and checkpoints

Implemented and automatically verified:

1. Shared `finalize_finished_tasks` in gateway: every completion path (client
   action, map enter/exit, clock slip, side/subquest finish, login) now grants
   task reward drops, triggers finish achievements, and starts all configured
   parallel successors once. `task_finish_claimed` ledger prevents duplicates.
2. Crash-safe finalization journal (`txn_<account>_finalize.json`): written before
   payload mutations, removed after payload and ledger saves; login recovery
   reconciles missing stack deltas and unique rewards without duplication.
3. Forward-jump validation now rejects jumps across necessary server-tracked
   barriers; late reports require matching task type and a supported action;
   unsupported server action types return `1202` instead of silently advancing.
4. Integrated regression 4k uses task `11020`, terminal step `11020054`, time
   360, drop `600011`, successors `[11023,11024,11025]`: verifies FINISH, exact
   drop items, all successors, duplicate request and relog persistence. 4l tests
   interrupted journal recovery; 4m tests barrier rejection.
5. `tools/capture/checkpoint_manager.py` and `docs/CHECKPOINTS.md`: complete
   account snapshot create/list/inspect/validate/clone/restore/delete/auto with
   SHA-256 manifests, provenance, protected tester accounts and rollback backup.
   Selftest PASS.

Verification status: Rust tests 45 passing; integrated 22 synthetic accounts
passing. Real-client verification for batches 2/3 is still pending and will use
targeted checkpoints (`docs/TARGETED-VERIFICATION-PLAN.md`), not a fresh
prologue replay.

Remaining implementation work not yet done in this batch: lawful clue/case
types 8/17 and task-stage types 34/36 need extracted case/clue/stage tables and
official evidence; Mind Palace per-quest audit; temporary-team lifecycle and
authoritative wall-clock rate/weather derivation.

## Next priorities from scanner data and independent review

Priority 1 - progression integrity and main-story blockers:

- (Batch 3 completed shared finalization, terminal rewards, successors, barrier
  validation and journal recovery.) Remaining: audit optional-only step
  policies and decision branches across 117 optional-only steps.
- Complete type 15 variants: already-active/already-finished child, duplicate parent reports,
  separate type 15 -> type 20 pairs such as `7010005200` -> `7010005400`.
- `server_target_type 23` (187 actions, 2 quests), `54` (86 actions, 32 quests), `18` (31 actions,
  23 quests), `7` (25 actions, 23 quests), `6`, `3`, `2`: inventory exact quests/steps from report
  and collect official evidence where available.
- Audit permissive client action acceptance: server-tracked actions must not silently complete
  when the client reports `10303`; define which types require server evaluation.

Priority 2 - reusable lifecycle hardening:

- Account transaction/journal across task state, bag, wallet, roster, motives and clock; current
  saves span multiple independent files. Separate confirmed unique recovery from ambiguous
  fungible stack history.
- Authoritative WorldClock: wall-clock anchor/rate, lock precedence, weather derivation, midnight
  and invalid range handling; time conditions as predicates evaluated on step entry/login as well
  as explicit slips. Keep wall-clock accept condition 7 separate from game minutes.
- Scope map-entry/exit/rollback to owning task and destination; replay natural Mind Palace exit
  with interleaved client `9100101001`/`9100101000` reports before `10015`.
- Temporary team lifecycle: source-scoped inst ids, persist/restore real saved multi-member party
  on team clear, keep task/map/step lifetime fields, answer 20800/20801 consistently, validate
  world-level profile selection.
- Generalize reward execution to remaining reward-bearing action types and resource sources, with
  atomic rollback and duplicate-request tests; resolve `server_param2` semantics (7 actions).
- Complete feature unlock graph evaluation (420 conditions / 91 features) and tutorial
  prerequisites; expose per-feature evidence in the scanner.
- Implement development checkpoint system (GM dashboard / dev CLI) with list/create/clone/restore
  for designated test accounts only, preserving tester4 and all real accounts.
  Status: CLI/script completed in Batch 5 (`tools/capture/checkpoint_manager.py`, selftest PASS);
  GM dashboard integration remains optional. Catalog of available legitimate
  historical checkpoints is `docs/CHECKPOINT-CATALOG.md`; current tester4 read-only
  snapshot is `tester4_current_20261224`, archived saves cover steps
  11002006/11002008/11002009/11002033. Missing milestones are explicitly listed,
  not fabricated.

Priority 3 - verification infrastructure:

- Generate model-based regression cases from quest configuration variants (multiple quests per
  server action type, early abandon, duplicate packets, reconnect, invalid prerequisites).
- Add scanner-driven CI gate: fail or warn when newly introduced configuration references an
  unsupported server action type without a matrix entry.
- Maintain checkpoint accounts for chapter milestones so manual testing does not replay the
  prologue.

## Verification policy

- Automated tests passing is necessary, not sufficient.
- Real-client verification only for the exact scope observed and recorded.
- No forced completion, fake rewards, fabricated success, artificial unlocks or stat increases.
- Additional official recordings are requested only for specific missing evidence.

## Delegation state (this master-plan session)

- DeepSeek worker: temporary-character generator (completed): created
  `tools/capture/gen_temporary_characters.py`, regenerated `data/temporary_characters.json`
  (225 profiles; 4 prologue preserved, 2 official exact, 215 derived).
- Astra authorized: 2; used: 1 (read-only systemic architecture review `deleg_d108b0ad`,
  completed 20 API calls / 481.91s, summary in `docs/ASTRA-REVIEW-2026-12-24.md`); remaining: 1.
  No Astra usage-limit retries; DeepSeek remains primary implementer.
- DeepSeek tasks: temporary-character generator (17 API calls / 879.26s) and read-only systemic
  architecture review (44 API calls / 556.25s), both on the deepseek route. Full delegation
  accounting: `docs/DELEGATION-2026-12-24.md`.
- Batch 3 implemented shared task finalization, terminal reward/successor consistency, crash journal recovery, forward-jump/server-barrier validation. Batch 5 implemented checkpoint manager CLI; catalog `docs/CHECKPOINT-CATALOG.md`. Batch 4 part 1 extracted case catalog and implemented types 7/8/17/34/35/36 core plus nine-quest Mind Palace audit; scanner unsupported types 24 -> 19. Rust tests 45 passing; integrated replay 27 synthetic accounts passing.
