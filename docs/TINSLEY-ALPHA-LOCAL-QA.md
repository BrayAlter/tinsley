# Tinsley alpha local QA — private real-client acceptance checklist

Date: 2026-12-27. Status: checklist only — no QA run, no deployment, no result claimed.
Applies to an eventual pinned candidate in an isolated private install over loopback.

This is acceptance of already-implemented P0/P1 paths on the private build. It is **not**
the evidence collection planned in `docs/TINSLEY-ALPHA-EVIDENCE-PLAN.md` (cards O1–O9/B1):
those remaining evidence gates, official-behavior questions and hidden-value research stay
out of this checklist (e.g. Case Back/alternate endings, linked-task waits, board mode 2,
type 51/27 collection predicates, type 47/48 buffs, map/scene waits, Vitality/Free Time
official behavior, tutorial/recruitment edges, missing battle rows). Private-build
reproduction is verification, not official conformance, and no evidence state is upgraded
by a result here.

Not allowed in this QA: official services/accounts/credentials, live hosts, packet capture,
proxy/mitm/forwarding, official recordings, crypto or protection work, client/launcher
changes, GM/console/dev commands, save or state edits, seeded/pre-owned/pre-unlocked state,
forced quest activation, deployment or restarting the shared server, commits/push. This file
contains no script that contacts a live or official resource.

## 1. Candidate pin gate — required before launch

- [ ] Clean committed build: candidate SHA recorded; tree has no candidate-relevant
      uncommitted edits. Use the newest tested candidate identified in the implementation checklist.
- [ ] Candidate binaries (server/tools), staged dataset set (25 allowlisted / 16 required),
      manifest and loopback test ports recorded. QA runs only against this isolated staged
      instance; shared private deployment stays untouched.
- [ ] Pinned verification is complete for **this** candidate: pinned stage, smoke and full
      sweep plus CLI audit on the exact frozen gameplay/progression inputs. If absent, stop
      and mark `not ready for QA`; do not partially accept.

Pin status lives in `docs/QUEST-IMPLEMENTATION-CHECKLIST.md`, not in this acceptance plan.
Smoke and full reports from older builds are not coverage for a newer build.

## 2. Save protection, rollback, checkpoint preservation — P0 gate

Run on a disposable `qa_<tag>` account only. Never use tester1–tester5 as the QA account.

Before:

- [ ] Private Saved directory is a separate copy, never the official Saved path. The package
      backup mirror (`_tinsley_backup`) is present and matches the manifest; no update is
      accepted during QA. If a launch/update guard or patch mismatch appears, stop.
- [ ] Record SHA-256 for all existing `data/checkpoints/` entries (including archive_tester*,
      pre_cafe_20261224_2330, tester4_*, tester5_* and any `_rollback/`) and for protected
      tester account saves. Treat every existing checkpoint as read-only; never delete or
      overwrite one, and never pass `--allow-protected`.
- [ ] QA account is fresh (`qa_<tag>`) or a clone made only with
      `tools/capture/checkpoint_manager.py clone <name> --to-account qa_<tag>`. Record the
      source checkpoint; cloned state is checkpoint-assisted, not natural progression.
- [ ] Snapshot the QA account before the run and record its provenance label. Stop client
      and server before any snapshot/restore; only one server process owns the staging data
      directory; no overlapping QA sessions for one account.

Rollback drill (required, on the QA account only):

- [ ] Advance or change something on the QA account, stop client/server, restore its
      pre-run snapshot with `checkpoint_manager.py restore <qa-snapshot> --account qa_<tag>`.
- [ ] Restore succeeds; QA account files are byte-identical to the pre-run snapshot;
      `data/checkpoints/_rollback/<account>_<timestamp>/` holds the replaced files; no
      `*.tmp*` or pending `txn_<qa_account>_finalize.json` remains; QA login loads the
      pre-run map/step. No protected file changed.

After: all protected checkpoint/account hashes unchanged, package mirror intact, only QA
account files (and QA snapshot/rollback records) added. Any protected hash change is a stop
condition and a failure.

## 3. Normal private launch — P0 gate

- [ ] Launch the patched private client copy through the normal launcher flow, pointed at
      the loopback private server. No debug/CLI overrides, no bypassing the SDK/login gate,
      no second server, no shared data directory.
- [ ] Log in with the QA account. No update/SDK/official-login screen, no patch/quarantine
      error; character loads at the saved map and step; task tracker and panels respond.
- [ ] Standard gameplay input only — mouse/keyboard/normal UI. No GM/console, no save
      injection, no pre-spawned/pre-owned objects, no forced quest activation; let the
      objective marker lead.
- [ ] Server output is the candidate build, on the designated loopback ports only; no
      official-host traffic. If official credentials/2FA, an official host, or a
      circumvention step is requested, stop and mark blocked.

## 4. P0 gameplay acceptance — required

All paths below are already automated by the named local suites; QA confirms the real client
drives the same visible path. Checkpoint-cloned state must be labelled.

**P0-1 — 31015 ordered hand-in and terminal reward once**
Basis: `tools/capture/test_item_handin_retirement.py`; `72ed563` full audit (observed natural).

- [ ] QA account at task 31015 before step 3101520 has 21400001–21400004, one each, from
      the four earlier authored task rewards (310150600, 310151000, 310151400, 310151700).
- [ ] Attempt the hand-in with three of four items (only if the normal UI permits the
      attempt; otherwise record `not exercisable via UI` — do not seed the bag): rejected,
      no items consumed, no step/task advance, no reward; a later retry is accepted.
- [ ] With all four items, the hand-in consumes all four atomically, leaves no cost items,
      advances step 3101520 → 3101526 and shows no error. Finish the task: exactly one
      FINISH/completion and one reward; successors behave once.
- [ ] Re-opening the hand-in, reconnecting and relogging do not repeat the spend,
      acknowledgement or reward; the state persists. On the same session (or task 11020 if
      already there), terminal completion emits one notification/reward and leaves no
      pending finalize journal.

**P0-2 — Evidence Board investigation to conclusion (case 1002)**
Basis: `tools/capture/test_evidence_board.py` (tester4 stuck state).

- [ ] QA checkpoint at case 1002 stage 1002103 / task 11003 step 11003220 with the three
      clues 1002201–1002203 already owned. Place them on the board through the ClueBoard UI.
- [ ] The third placement places and auto-deduces all three; stage 1002103 finishes and the
      phase advances to 1002104; task 11003 advances to step 11003221 in the same
      interaction, not on relog. No "owned but not on slot/deduced" stuck state.
- [ ] The board shows the placed/deduced marks; invalid or duplicate clue-put does not
      corrupt the board or grant screens; relog preserves stage and task step.

**P0-3 — NPC shop/café identity, price and debit**
Basis: `tools/capture/test_shop_motive.py`, `test_npc_lifecycle.py` (reproduces tester4
purchases; do not use tester4).

- [ ] Shop 201: 20100001 ×2 at 800 each grants 21207007 ×2 (not a buff-shop item);
      20100002 lists at 1600. Shop 202: 20100001 at 1000 grants 21207001 ×1; 20200003 at
      3500 grants 21207012 ×1. Wallet debit equals displayed total for each purchase.
- [ ] An unaffordable purchase is rejected with no item and no debit. Quota/stock and bag
      counts persist after relog; no swapped catalog rows.
- [ ] Café ordering (task 11003 step 11003040, NPC 17010100): the NPC appears with the
      authored transform, ordering dialogue advances the task, and interaction records
      persist after relog.

**P0-4 — Mind Palace scope and temporary-team cleanup**
Basis: `docs/ALPHA-READINESS.md` P0 rows; `temp_team_state.rs`; `test_npc_lifecycle.py`.

- [ ] Enter Mind Palace from the current step: objectives/destination and map match the
      Mind Palace instance, not another map or an unrelated completed side task. Temporary
      team appears and its objectives advance.
- [ ] Complete or leave through the intended exit: return to the city loads, quest step
      advances or rolls back as authored, original team is restored and temporary-team
      entries are cleaned up (23303), with no leftover temporary team on re-entry or relog.
- [ ] A completed side task is not re-offered or duplicated on login; no crash or softlock.

## 5. P1 gameplay acceptance — targeted, required before Alpha sign-off

Do not add playthroughs just to reach these; use a QA clone at the named step where
available and record checkpoint assistance.

- [ ] **First Motive** (step 11002018): reward 12031001 and Motive menu appear; equip on a
      character with an empty motive slot, unequip/re-equip, relog persists, no duplicate
      grant. Basis: `test_shop_motive.py`.
- [ ] **Time adjustment / world clock** (step 11002033): slider is unlocked; set about 1140
      (19:00); 11002033 → 11002034 → 11002028 → 11002035; relog keeps the time and unlock.
      If task 31081 step 31081020 is active, its 1140 wait clears from real clock passage,
      not a seeded clock. Weather/wall-clock edge cases remain evidence-gated (not here).
- [ ] **Acquaintances trust and invites**: claim one eligible trust-level reward once
      (exact items, marked claimed); repeat/relog does not duplicate; invite flow adds +30
      within the displayed limit and sends the invite-gift letter/memoir. Basis:
      `test_affinity_trust.py`, `test_affinity_per_level.py`.
- [ ] **Partner Debut activity 1008**: lists feature lock 17 and four trial tasks
      10601–10604; trial entry brings the temporary team (2001501) on map 203001001001;
      finishing the trial advances 10601; claim gives 770002 ×20 and 14300002 ×3 once;
      leaving cleans up the temporary team; relog does not duplicate the claim. Basis:
      `test_partner_debut.py`.
- [ ] **Patrol monsters**: in blocks with patrol clusters (313 clusters / 22 blocks in
      `data/patrol_monsters.json`) hostiles appear at authored transforms instead of
      "ClusterWorldTransform is missing"; a won battle registers one kill (21501/21502)
      and persists, a defeat does not. Respawn/cooldown timing is not asserted. Basis:
      `test_patrol_monsters.py`.
- [ ] **Gate 4 affinity quota and Event=3 letter**: at task 41012 step 41012003 the
      affinity quota is prepared once and a real 22306 gift consumes it and advances;
      repeating does not double-consume. On accepting the trigger task, Event=3 letter
      23002 is delivered once, appears unread in the letter list and does not duplicate on
      relog. Basis: `test_gate4_mechanics.py` (case-stage setup is fixture-assisted).

## 6. Recording, stop and completion

Record per check: check id, candidate SHA, QA account (never credentials), checkpoint
source and label (fresh / checkpoint-assisted), observed before → after, result
`pass / fail / blocked / not exercisable`, artifacts (local sanitized screenshots/notes and
server log excerpt only), and evidence status `none — local private acceptance only`.
Keep artifacts local; no credentials, account identifiers or raw official material in the
repo.

Stop immediately and roll back the QA account only if: client or server crashes; a save
file or `*.tmp*` / finalize journal is corrupt or stuck; a protected hash changes; the client
contacts an official service or requests official credentials; or a step cannot be completed
without a forbidden aid. Mark the rest `blocked`, not passed.

Done only when §1–§4 gates pass, §5 rows are pass/fail/blocked with evidence recorded, the
rollback drill succeeds on the QA account, all protected checkpoint/account hashes are
unchanged, and this checklist still contains no claimed results. Any candidate change after
QA invalidates the run.
