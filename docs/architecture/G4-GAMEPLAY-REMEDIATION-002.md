# G4-GAMEPLAY-REMEDIATION-002 — Combat Approaches / training unlock and dungeon data remediation

Status: implemented in `crates/tinsley-server/src/{unlock.rs,progression_net.rs}` only.
No commit, no gateway.rs edit, no live/owner account or DB mutation. Verification:
`cargo test -p tinsley-server` => **364 passed, 0 failed, 0 ignored** (disposable/file-mode tests;
no external database was required).

## 1. Confirmed fixes implemented

### 1.1 Subtype 61 character-ownership evaluation (`unlock.rs`)

- `UnlockFacts` now carries `owned_characters: HashSet<u32>`.
- `extend_owned_characters(roster)` inserts owned CharacterIDs from the live roster.
- `extend_owned_from_state(pstate)` decodes owned CharacterIDs from persisted
  `State.chars` keys (`proto::owned_character_id(inst)`), ignoring non-owned/temporary
  instance ids (e.g. `12345`).
- `extend_parallel(tables, pstate)` also calls `extend_owned_from_state(pstate)`, so
  existing callers that build facts from progression state pick up ownership without a
  gateway signature change.
- `event_count` now evaluates `GES_CHARACTER_OWNED = 61`:
  - `args[0]` -> `owned_characters.contains(&CharacterID)` (`need` comparison unchanged);
  - empty args -> number of owned characters.

Effect: authored conditions `111001101` … `111021101` and `111509101` emit once their
argument CharacterID is owned. Verified against the first official progressed capture
(`mitm-1798201404-1`), whose owned set
`{1001,1004,1003,1505,1006,1007,1009,1016,1008,1011,1013,1014,1010}` emits exactly
`[111001101, 111003101, 111005101, 111006101, 111007101, 111008101, 111013101,
111014101, 111015101, 111018101, 111019101, 111020101, 111021101]`; owning `1509`
adds `111509101`. Unowned characters emit nothing.

### 1.2 Feature-3 gating for Basic Training

`415004101` -> event `415004` (sub 58 `GES_UNLOCK_FEATURE`, args `3`) -> feature `3`
-> sub 5 finished step `11003222`. This chain was already table-authored; regression
tests assert it is absent without finished step `11003222` and present after it. No
process/appearance timing was invented.

### 1.3 Authored dungeon unlock validation (`progression_net.rs`)

Helpers `unlock_facts_for_ctx` / `unlock_conditions_for_ctx` / `unlock_condition_met`
mirror `gateway::build_unlock_facts` (task state/parallel progress, world-skill rows
subtype 129, owned characters from state **and** live roster). Unlock tables are read
from `ctx.data_dir/unlock.json`; missing tables fail closed for nonzero conditions.

- `20202 dungeon_enter`: after existence check, evaluates the dungeon row's authored
  `unlock_condition` (`P_RepeatableDungeonsTable.UnlockCondition`, `progression.json`
  `repeatable_dungeons.unlock_condition`). Unmet/unknown condition -> result `1`, no
  state change/frames. `unlock_condition == 0` (e.g. `310001`, baseline loops) stays
  allowed. This gates:
  - Custom Training `301001..301509` -> `111xxx101` (owned CharacterID);
  - Basic Training `320000..320008` -> `415004101` (feature 3 / step `11003222`).
  Existing temp-team preload (`23302`), entry clone/commit, finish/reward lifecycle
  untouched.
- `20212 dungeon_group_unlock`: validates the requested group row exists in
  `p_repeatabledungeonsgrouptable` (unknown/nonzero -> result `1`), then requires the
  authored `UnlockCondition` unless `UnlockCondition == 0` or `bAutoUnlock == true`.
  Success still stores state `2`, emits `20211`, and commits exactly as before.
- `20703 dungeon_full_data` (20704):
  - Groups with an authored `UnlockCondition` are omitted while that condition is
    unmet, matching official captures: `20401..20408` absent until feature 32, `20201`
    absent while task `11031` is incomplete. `bAutoUnlock` groups (`20101`) and groups
    without a condition remain visible. Condition satisfaction includes them with their
    stored state (`1` unless stored unlocked/auto), matching official `20401..20408`
    state `1` after feature 32.
  - Training hub groups `30001` / `30002` are emitted state `2`, and pre-existing
    defaults `20700` / `20100` are forced state `2` (official 20704 reports both
    training groups active before any 20212 request; previous `.entry().or_insert(2)`
    actually left table-derived state `1` for default rows).
  - Stored `state.dungeon.groups` overlays are preserved; group list shape/messages
    unchanged.

### 1.4 Tests added

`unlock.rs` (`unlock::tests`):
- `sub61_emits_conditions_for_owned_characters_matching_official_progress`
- `sub61_unowned_character_never_emits_training_conditions`
- `sub61_reads_owned_characters_from_progression_state`
- `feature3_requires_step_11003222_and_gates_basic_training_condition`

`progression_net.rs` (`progression_net::tests`):
- `dungeon_enter_custom_training_requires_owned_character_condition`
  (1001/1509 owned vs unowned; temp-team frames preserved)
- `dungeon_enter_basic_training_requires_feature3_step_11003222`
- `dungeon_full_data_validates_group_conditions_and_training_defaults`
  (30001/30002/20700/20100/20101 state; 20201/20401/20102 omission/filtering; state 1
  when condition satisfied but not unlocked/auto)
- `dungeon_group_unlock_validates_authored_condition`
  (unmet/unknown group rejected, no-condition 30001 and auto 20101 allowed, feature 3
  unlocks 20306)

## 2. Gateway patch status (gateway.rs NOT edited)

Runtime behavior is already fixed without touching `gateway.rs`: `build_unlock_facts`
calls `facts.extend_parallel(&engine.tables, pstate)`, and `extend_parallel` now
derives owned CharacterIDs from `pstate.chars`; `CMD_CS_UNLOCK_DATA_GET` (~9763-9779)
and `unlock_diff_frames`/`unlock_snapshot` therefore emit `111xxx101` and dungeon
eligibility from the same facts. Progression state loaded via `load_or_migrate`
(`gateway.rs:6941`) ensures a `chars` entry for every roster CharacterID.

Optional/literal roster wiring for the gateway owner (recommended if roster must be
authoritative even when `chars` is incomplete; no behavior change once applied):

1. `build_unlock_facts` (`gateway.rs:11564-11580`) — add `roster: &[u32]` parameter and
   before `facts` return:
   ```rust
   facts.extend_owned_characters(roster);
   ```
2. `unlock_snapshot` (`gateway.rs:11583-11596`) — add `roster: &[u32]`, pass through:
   ```rust
   let facts = build_unlock_facts(engine, task_state, pstate, roster);
   ```
3. `unlock_diff_frames` (`gateway.rs:11602-11635`) — add `roster: &[u32]` and pass to
   `unlock_snapshot(task_state, pstate, roster)`.
4. `CMD_CS_UNLOCK_DATA_GET` (`gateway.rs:9763-9779`) — line ~9770:
   ```rust
   let facts = build_unlock_facts(engine, &task_state, &pstate, &roster);
   ```
5. Thread `&roster` at call sites `gateway.rs:5228`, `5535-5540`, `5881-5886`,
   `6433`, `6759-6764`, `7318` (`unlock_snapshot(&task_state, &pstate, &roster)`).

Because the fallback in `unlock.rs` is active, applying this patch is optional.

## 3. Evidence-blocked / not fabricated

- **Basic Training unlock timing**: `415004101`/feature 3/step `11003222` gating is
  confirmed from authored tables and official progressed 10911/20704 captures (feature
  3 and `415004101` present once step `11003222` is finished). No official capture
  exercises the exact fresh-account Timing of when Combat Approaches/Basic Training
  becomes visible (session 01 had no 20202 enter or 20704 evidence; official captures
  contain no `320xxx` enter). The condition remains authored; no step timing or
  automatic unlock was invented.
- **Missing C tables**: `c_repeatabledungeonsbattletable` (stage -> battlefield ID
  25001013/14 etc.), `c_tmpdungeonsmonstertable`/summary, `p_dungeonstypetable`,
  `c_fixedattributetable`, `p_battlefieldreward*`, and source `.data` for
  `p_repeatabledungeons*` remain absent from the local extraction. Dungeon entry/gating
  is validated from `progression.json`/`gameplay.json` P-table rows only; no
  encounter/battlefield mapping or fight-attribute rows were fabricated.
- **Authored row gap**: `320004` is absent from both extracted
  `p_repeatabledungeonstable` (gameplay.json) and `repeatable_dungeons`
  (progression.json). It was not synthesized; `320000-320003, 320005-320008` all carry
  `415004101`.
- **Group state semantics beyond evidence**: full-data group filtering follows official
  progressed 20704 (`20401..20408`/`20201` omission and post-feature-32 inclusion);
  `bAutoUnlock` groups are kept visible/unlocked to preserve baseline sweep semantics
  (`test_gameplay_systems.py` expects group `20101`). Official fresh-account behavior
  for auto-unlock groups was not directly captured.
