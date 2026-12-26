# Tutorial recruitment next slice: assessment and bounded coding contract

Baseline: `772ec2a` on `feature/official-gameplay-systems`. Scope of this document: an
assessment and a bounded next coding contract only. No capture, official service, protected data,
or new protocol extraction was used; facts below are reused from the existing conformance note,
sanitized QA reports, and tracked source.

## 1. Verdict

A **narrow deterministic tutorial-only path is locally actionable** from already-recorded facts:
the exact observed case of a fresh account's first single draw on tutorial pool `1001`. That path
can be isolated from ordinary randomized gacha and can grant item `11041004` (character `1004`)
without reading draw weights or pity rules.

It is **not** currently isolated. The tracked implementation in `systems_gacha.rs` (commits
`1db1007`, `fac6319`) still takes the tutorial reward and the character-extra item from the
untracked, explicitly non-official `data/gacha_rules.json` policy, and it can charge the cost
without granting the tutorial item if that policy file is edited or incomplete. The remaining
gacha semantics are official-evidence blocked. The bounded next slice below fixes the isolation
and fail-closed behavior for the captured case only, without changing normal gacha odds and
without claiming general gacha conformance.

## 2. Reused evidence (sanitized)

| Fact | Existing source | Status |
|---|---|---|
| Official tutorial sequence: `10722` -> `10723` (`is_first_gacha:true`); `10720 {pool_id:1001, action_id:1797998151000}`; `10721`, bag/money changes, `10107` newcomer `1004`, `23916` head icon unlock, `10206`, `10217` including `11041004`, `20802`, unlock-condition updates; then step `1100206101` progresses and `10304` is sent. | `docs/TUTORIAL-GACHA-CONFORMANCE.md:5-11` (capture `mitm-1797997335-1`) | Official captured sequence; this doc does not re-open the capture. |
| First single pull on pool `1001` grants `11041004` with `is_new=true` and extra `21100003 x3`; `10206`/`10217`/`10721` follow immediately; tester5's pull cost `21100001 x1`; the earlier missing guarantee blocked task `11002`. | `docs/TESTER5-QA-REVELATION-FIX.md:15,21-23`; `docs/TESTER5-QA-REPORT.md:20-35` | Sanitized recorded facts; fixed in `1db1007` and banner gating in `fac6319`. |
| `10723` before first draw: `1001` open, `1002/2001/3001/4001` locked, top `is_first_gacha=1`, `is_first_mult=1`; after first single `1001` pull: all five open, `is_first_mult=1`, `is_first_gacha` absent; `4001` disappears at its 50-draw cap; `2002/3002` never appear. | `docs/TESTER5-QA-SECONDARY-ANALYSIS.md:20-28` | Official `10723` evidence as recorded there; implemented in `fac6319`. |
| Per-draw `10206` presentation before `10217`/`10721`; gacha cost reason `46`; successful `10720` replies immediately evaluate server waits and finalize task `11002` in the same burst. | `docs/TESTER4-REVELATION-ATTRIBUTE-MAZE-20261224.md:21-33`; `docs/GAMEPLAY-COMPATIBILITY.md:828` | Real-client verified for the Revelation lifecycle; not a general gacha rules source. |
| Client tables declare banner identities, pools and display lists; official draw probabilities, pity and duplicate conversion are **not** in the client tables. Pool `1001` observed single cost is `1` of `21100001`; `gacha_rules` output is labelled `local-default-not-official`. | `tools/capture/gen_gacha_rules.py:1-9,20-43,46-103`; `docs/EVIDENCE-BLOCKER-REGISTRY.md:12` | Explicit local-default policy, not official evidence. |
| Gacha item `11041004` is `use_type:6, param:[1004]` (auto-use character unlock for `1004`). | `docs/QUEST-IMPLEMENTATION-CHECKLIST.md:82`; `docs/TESTER5-QA-REVELATION-FIX.md:13` | Tracked documentation of client-table fact; unchanged by this assessment. |

The conformance note's status is stale relative to `1db1007`/`fac6319`: line 15 still says the
deterministic tutorial path is "Not implemented yet" and line 3 notes the provisional step-entry
script does not satisfy the separate conformance requirement, while the source does implement the
first-single guarantee and banner gating. The note's required split (deterministic tutorial vs
ordinary randomized gacha vs provisional compatibility) is still the correct target.

## 3. What is in tracked source at `772ec2a`

- `crates/tinsley-server/src/systems_gacha.rs`
  - `rules()` loads `data/gacha_rules.json` once (lines `82-91`); this file is generated/untracked
    and explicitly `local-default-not-official`. `handle` serves `10722/10720/10724/10726`
    (`116-124`).
  - Pool availability/gating is in `pool_unlocked` (`153-159`) and `pool_info` (`247-283`):
    pool `1001` is available first, other configured open pools are locked until a draw exists,
    top-level first flags are inferred from draw state.
  - `do_gacha` (`323-559`) has the tutorial branch at line `363`:
    `pool_id == 1001 && !is_mult && !ps.first_single_done && ps.total_draws == 0`.
    Its reward is looked up **inside the local-default reward list**:
    `p.rewards.iter().find(|x| x.item == 11041004)` (`395-396`).
  - Cost is charged before reward resolution (`370-374`). If the reward lookup returns `None`,
    line `407` executes `continue`, so the cost is already spent, no tutorial item is granted,
    and lines `534-539` still mark `first_single_done=true` / increment `total_draws`. The only
    later repair is the legacy reconciliation in `progression.rs` (`1521-1563`), not this pull.
  - Character extra `21100003 x3` is not authored for the tutorial; it comes from the
    local-default `p.duplicate.character` rule (`440-449`). Generic pulls use the same
    `Rng`/weighted picker/`pity`/duplicate pipeline (`376-429`).
  - On success the branch emits `10206` before `10217`/`10721`, `10107` via `grant_items`,
    `20802` via `attrib_ntf_for_state` (`519-558`), and commits atomically.
  - There are no Rust `#[test]` cases in this module.
- `crates/tinsley-server/src/gateway.rs`
  - Successful `10720|10724|10726` replies trigger main/side server-wait finalization in the same
    burst (`4511-4556`), which is how `1100206101` completes after a granted `1004`.
  - `grant_step_scripted_characters` (`8790-8827`, called at `8844`) still runs as a provisional
    step-entry unlock: when a step contains a type-3 wait on a `use_type=6` item, it grants the
    authored item at step entry. Its own comment says this is provisional and that the official
    captured `10107` followed the tutorial gacha. This helper is intentionally outside this slice.
- `crates/tinsley-server/src/progression.rs`
  - `GachaPoolState` (`650-673`) stores draw counts, first-single/multi flags, pity counters,
    rebate/self-select state.
  - One-time legacy reconciliation (`1521-1563`) hardcodes roster character `1004` plus
    `21100003 x3` for accounts whose `1001` first single happened before the guarantee.
- Tests and drift
  - `tools/capture/test_revelation_lifecycle.py` asserts the first single `1001` grants `1004`,
    `10206` shape/order, cost `1`, and task `11002` finish; it still requires the untracked
    generated `data/` tree. (The commented 4001 "pulls until 1004" loop is skipped in the normal
    first-single path, but remains as ordinary-gacha test code.)
  - `tools/capture/test_quest_lifecycle_regressions.py` proves task `11002` passes via the
    provisional step-entry helper, not via `10720`; it must not be cited as tutorial-gacha proof.
  - `tools/capture/test_gameplay_systems.py` still expects `>= 7` pool-info entries while the
    official repertoire is the five pools in `TESTER5-QA-SECONDARY-ANALYSIS.md` (2002/3002 are
    absent); that gacha block is stale relative to the gating change and is not conformance
    evidence.

## 4. Locally actionable vs official-evidence blocked

### Safe to encode now (captured case only)

- Request shape `10720` with `pool_id=1001`, single pull (`field 2` absent/false). `action_id` is
  observed on the official request, but its semantics are not established (see blockers); it is
  opaque correlation data and must not be validated against a hardcoded capture value.
- First-draw state: no prior pulls on any pool, pool `1001` available; post-pull draw count/flags
  and the `10723` changes recorded above.
- Cost: exactly `21100001 x1`, deducted through the normal bag path, reason `46`, returned in
  `10721` cost field.
- Outcome: exactly `11041004 x1` presented `is_new=true`, with character extra `21100003 x3`;
  resolve `11041004 -> 1004` through the item table (`use_type 6`, first `param`), not via a
  task/character special case. Fresh-account path has no duplicate conversion (`repeat_convert`
  empty).
- Presentation/ordering already asserted by existing tests/docs: `10107` for `1004`, `10206`
  one entry before `10217` and `10721`, `10217` containing `11041004`, `20802` for the new owned
  instance; then the existing gateway server-wait finalizer completes `1100206101` and task
  `11002` in the same burst.
- Authored evidence constants belong in tracked Rust code with citations to the conformance/doc
  lines above. Do not move them into the untracked local-default weights file.

### Blocked (do not guess in this slice)

| Blocked question | Why blocked / needed evidence |
|---|---|
| Whether the guarantee is tied to task `11002`/step `11002061`, guide `11201`, or simply the first single `1001` draw; whether a first ten-pull on `1001` or a prior draw on another banner consumes/alters it. | Only one fresh-account single-pull control is recorded. Need an official session that exercises a different first action (ten-pull, other pool, retry/reconnect). |
| `action_id` validation/echo semantics. | One observed value only; no error/alternate-value response. Treat it as opaque for the narrow path and list as open. |
| Exact `23916` head icon unlock payload (which icon id) and exact unlock-condition update frames listed generically in the conformance note. | `TUTORIAL-GACHA-CONFORMANCE.md:11` names `23916` and unlock updates but not their payloads/ids. Do not copy the story-newcomer icon `22210007` (`gateway.rs:9260`) into the gacha path without a payload match. |
| Strict total ordering of every frame in the `817598` burst and any money-bag frames beyond the verified `10206 < 10217/10721` and post-pull task completion. | Current docs/tests establish the subset above; the conformance note still lists notification ordering as needing official semantics. |
| Duplicate case for the tutorial item (account already owns `1004` or repeats the first single) and any ten-pull tutorial guarantee. | Fresh first single is `is_new=true`; duplicate conversion rules (`duplicate.character`, constellation base) are local defaults and not official. |
| Official probabilities, pity/guarantee tables, duplicate conversion tables, rebate/self-select rules for ordinary banners. | Explicitly absent from client tables (`gen_gacha_rules.py:1-9`), `data/gacha_rules.json` is `local-default-not-official`; remains out of scope. |
| Whether the provisional no-gacha step-entry grant for `11002` is a real client path or only a compatibility aid. | `gateway.rs:8796-8799` calls it product-confirmed but without a local official timeline; official capture shows `10107` after the tutorial gacha. Keep the helper; separate decision. |

## 5. Bounded next coding contract

### Goal

Replace the in-loop tutorial special case with one explicit, evidence-tagged deterministic
tutorial recruitment transaction for the captured pool-`1001` first-single case, independent of
ordinary gacha weights/pity/duplicate policy; keep ordinary randomized gacha behavior and local
defaults unchanged.

### Allowed changes (implementation boundary)

1. Add a small isolated module (proposed `crates/tinsley-server/src/tutorial_recruitment.rs`)
   containing the tracked tutorial spec and a pure, unit-testable plan/validate function plus
   apply path. The spec contains only the facts in section 4:
   - tutorial pool `1001`, single pull only;
   - cost `(21100001, 1)`;
   - reward item `11041004`, count `1`, granted through the existing item-table `use_type 6`
     route (character resolved from the table, not hardcoded);
   - tutorial extra `(21100003, 3)` (only for this captured tutorial grant);
   - fixed presentation shape (`10206` entry `is_new=true`, empty `repeat_convert`, extra above).
   Include inline citations to the source docs so future reviewers can see what is evidenced.
2. Make the minimal dispatch change in `systems_gacha.rs` so a matching `10720` takes this
   deterministic transaction before any `Rng`, weight, pity or duplicate-rule logic. Keep
   `10722/10723`, `10724/10726` and all non-tutorial `10720` pulls on their current paths. Do not
   alter ordinary weights, pity formulas, banner limits, or `data/gacha_rules.json` generation.
3. Leave `progression.rs` legacy reconciliation and `gateway.rs` provisional
   `grant_step_scripted_characters` unchanged in this slice. Do not change the type-3 ownership
   wait predicate; it remains a pure ownership check.

### Required invariants (validation must not be weakened)

- **Eligibility is exact and strict**: cmd `10720`, `pool_id == 1001`, `is_mult == false`, pool
  `1001` state has `total_draws == 0`, `first_single_done == false`, no other pool has any
  recorded draw, and the target character from the item table is not already owned. No task-id,
  guide-id, or character-id branch is added. If any condition is false, do **not** run the
  deterministic tutorial transaction.
- **Validate before mutating**: before spending, require the tutorial item exists in the table
  with `use_type == 6`, a nonzero character param, and that character exists in the table;
  require the pool metadata (if used) to agree that the currency/cost is `21100001 x1`; require
  the bag holds at least `1` of `21100001`. Missing/mismatched tutorial spec or tables must
  return a nonzero error reply (use the existing generic gacha error path; do not invent a new
  official error code) with **zero** bag/roster/state mutation and **no frames**.
- **No silent fall-through after spend**: remove the current `find(...) -> None -> continue`
  behavior for the tutorial case. Never deduct currency or mark `first_single_done` unless the
  complete grant and commit succeed. A failed commit must roll back all files/state (reuse the
  existing atomic `progression_net::commit` contract).
- **Grant semantics**: one `11041004` grant through `grant_items` (so `10107` comes from the
  existing use_type 6 path), one tutorial extra `21100003 x3`, `10206` with one entry
  (`item_id=11041004`, `is_new=true`, `repeat_convert=[]`, `extra_items=[(21100003,3)]`),
  `10217` containing `11041004`, `20802` for the new owned instance, cost bag-change reason
  `46`, and `10721` success with cost `(21100001,1)`. Keep `10206` before `10217` and `10721`.
  Do not emit `23916` or unlock-condition frames with guessed payloads in this slice.
- **Pool state**: on success set pool `1001` `total_draws=1`, `daily_draws=1` (normalized daily
  key), `first_single_done=true`; do not set `first_mult_done`; do not consult or modify
  `sr_left/ssr_left/ssrup_left` pity counters as part of the deterministic tutorial path (their
  post-pull official values are not evidenced). Existing `pool_info`/`pool_unlocked` logic must
  continue to produce the recorded post-pull `10723` shape.
- **Separation**: the tutorial transaction must not read `RulePool.rewards`, the `Rng`, pity
  fields, or `RulePool.duplicate` for its outcome/extra. A unit test must prove the tutorial
  grant still produces `11041004 + 21100003 x3` when the configured reward list omits
  `11041004`/has weight zero and when the duplicate rule is empty. Ordinary randomized gacha
  remains explicitly `local-default-not-official`; do not change or promote it.
- **Do not** hardcode a task-`11002`/Lorin-only grant, seed character `1004`, pre-grant
  `11041004`, bypass the cost check, change locked-pool rejection, or expand the provisional
  step-entry helper.

### Testing boundary (acceptance gates for the next coding slice)

Rust unit tests (new module, synthetic state/tables; no capture, no tester checkpoints):

1. **Happy path**: fresh state, bag `21100001 x1`, roster without `1004` -> successful tutorial
   `10720`; bag becomes `0`; roster/owned character `1004` added; extra `21100003` +3; frames
   contain expected `10206` entry shape, `10107` for `1004`, `10217` with `11041004`, `20802`
   for the owned instance, cost bag change reason `46`, and success `10721` cost
   `(21100001,1)`; `10206` precedes `10217` and `10721`; pool state has `total_draws=1`,
   `daily_draws=1`, `first_single_done=true`, `first_mult_done=false`, pity fields unchanged.
2. **Independence from local-default policy**: same request with a `RulePool` whose `rewards`
   omit `11041004` (or weight `0`) and whose `duplicate` fields are empty/zero still produces
   the exact evidenced grant/frames. This is the regression proof for the current defect.
3. **Fail-closed invalid tables/spec**: item `11041004` missing, wrong `use_type`, missing
   character, or mismatched cost/currency -> nonzero result, no cost deducted, no roster/bag/
   state change, no frames, no `first_single_done`.
4. **Insufficient currency**: bag `<1` -> nonzero result, no grant, no state/frame mutation.
5. **No repeat/duplicate path**: second single on `1001` (or pre-owned `1004` before any draw)
   must not emit another tutorial grant/extra or consume tutorial state; do not claim duplicate
   conversion semantics.
6. **Commit failure**: simulated save failure leaves files/state/roster/bag unchanged and emits
   no frames; result nonzero.
7. **Pool info after tutorial**: existing `10723` assertions still hold: `1001` available before,
   all five official pools open after, `is_first_mult=1`, `is_first_gacha` absent, `2002/3002`
   absent, `4001` cap behavior unchanged.

Integration/Python gates (synthetic accounts only; generated local `data/` as already required):

- `tools/capture/test_revelation_lifecycle.py` must pass with the first-single `1001` assertions
  (grant `1004`, exact `10206` entry/extra, cost `1`, finish `11002`/ledger, reconnect
  idempotence). Either extend it or add a tracked deterministic tutorial test, but the acceptance
  run must not depend on randomly pulling `4001` to obtain `1004`.
- Re-run `test_quest_lifecycle_regressions.py` and `test_server_waits.py` to prove no regression;
  do not count the former's `11002` result as tutorial-gacha conformance (it exercises the
  provisional step-entry grant).
- `cargo test --workspace` must pass.
- Do not use `test_gameplay_systems.py`'s stale gacha block as conformance evidence until its
  pool-count/cost expectations are reconciled; do not use protected tester checkpoints or official
  captures in this slice.

### Explicit out of scope

- Ordinary randomized gacha probabilities, pity, ten-pull guarantee, duplicate conversion,
  rebate/self-select, pull history, or pool catalog changes.
- Emitting `23916`, unlock-condition updates, or any unknown frame payload in the tutorial burst.
- Removing or relocating `grant_step_scripted_characters`, altering legacy reconciliation, or
  changing the type-3 ownership wait.
- Any capture/official-service access, security bypass, crypto/protected extraction, or secrets.

## 6. Missing evidence needed before widening the scope

1. Official capture of the first draw when it is a ten-pull on `1001`, when another pool is drawn
   first, and on reconnect/retry, to establish the trigger predicate and whether a guaranteed
   multi outcome exists.
2. Decoded `23916` head-icon id and unlock-condition update frames/payloads in the tutorial gacha
   burst; strict ordering of the full burst if it differs from the verified subset.
3. `action_id` semantics (server validation/echo/error behavior).
4. Tutorial duplicate case (already owns `1004` / guaranteed reward repeats) and first-ten-pull
   guarantee behavior.
5. Product decision and client trace for the no-gacha direct `11002` unlock path; only then can
   the provisional helper be retired without risking task progression.
6. Ordinary gacha probability/pity/duplicate/guarantee tables (or an authoritative server-data
   source) before any claim of ordinary gacha conformance.

## 7. Practical next step

Implement only the section 5 module, dispatch separation, fail-closed validation, and tests.
Update `docs/TUTORIAL-GACHA-CONFORMANCE.md` status/architecture references after the coding slice
lands (not part of this doc-only task), and keep the evidence blocker row for ordinary gacha and
the provisional `11002` compatibility note intact until section 6 evidence exists.
