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

Remaining immediate verification:

- Tester5 real-client run from a fresh account through Mind Palace completion, first Motive
  equip, temporary team combat stats and Time adjustment. Checklist: `docs/TESTER5-CHECKLIST.md`.
- Confirm the generated derived temporary-character profiles are close enough to official stats
  for non-prologue teams; capture official `23302` for another team if needed.

## Next priorities from scanner data

Priority 1 - main-story blockers and high-quest-count gaps:

- `server_target_type 15` (start authored main subquest; 191 actions, 50 quests): currently client
  reports can advance the parent without a child-quest lifecycle. Investigate against official
  evidence and implement start/wait semantics with configuration-driven child task handling.
- `server_target_type 8` (grant authored clue ids; 179 actions, 137 quests) and `17` (wait clue
  ownership; 140 actions, 27 quests): implement the clue/case ownership store and notifications
  instead of accepting a client skip.
- `server_target_type 34` (advance eligible task stage; 60 actions, 57 quests) and `36` (wait
  stage completion; 38 actions, 18 quests): needs authored task-stage model and verification.
- `server_target_type 23` (187 actions, 2 quests), `54` (86 actions, 32 quests), `18` (31 actions,
  23 quests), `7` (25 actions, 23 quests), `6`, `3`, `2`: inventory exact quests/steps from report
  and collect official evidence where available.
- Audit permissive client action acceptance: server-tracked actions must not silently complete
  when the client reports `10303`; define which types require server evaluation.

Priority 2 - reusable lifecycle hardening:

- Generalize reward execution to remaining reward-bearing action types and resource sources, with
  atomic rollback and duplicate-request tests.
- Complete feature unlock graph evaluation (420 conditions / 91 features) and tutorial
  prerequisites; expose per-feature evidence in the scanner.
- Implement development checkpoint system (GM dashboard / dev CLI) with list/create/clone/restore
  for designated test accounts only, preserving tester4 and all real accounts.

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
- Astra authorized: 2; used so far: 1 (read-only systemic architecture review dispatched, result
  pending); remaining: 1. No Astra usage-limit retries; DeepSeek remains primary implementer.
