# Letter predicate evidence: type41 p2=0 and type50

Date: 2026-12-27. Scope: task wait rows `server_target_type=41` with `server_param2=0`
(action `11100100101`, letter `31150009`) and `server_target_type=50`
(4 actions). Sources are files already in the repository: plaintext authored
tables (`data/gameplay.json`, `data/tasks.json`), client Lua (`recon/scripts_src/`),
and the official capture timelines (`captures/`). No extraction from protected
files, no official services, no crypto/auth work, no chemistry. No server code
was changed; this file is the only artifact.

**Bottom line**

- **type41 p2=0**: not "any reply". For `31150009` the authored reply template
  `ReplyTemp=46` has exactly one option, `46001`, and the client cannot send
  `option_id=0`. The observationally equivalent predicate is "letter `31150009`
  replied with option `46001`". Rule: resolve `p2=0` only when the letter's
  `ReplyTemp` yields exactly one option id, and require that exact pair.
- **type50**: "letter has been read" (state `READ` or later). All four target
  letters have no `ReplyTemp`, so a reply is not producible; delivery happens at
  task start (or earlier in `21001`'s case), before the type50 step is entered.
  Each of the four rows is paired (same step or immediately preceding step) with
  the client `target_type=65` OpenLetterUI action, whose only server-visible
  effect is the `23003 CS_LETTER_READ_REQ` (three of four; `21001`'s letter,
  triggered by ancestor `11010`, has no task-level open action and is opened
  from the mailbox).
- Neither predicate has official capture confirmation (no capture contains these
  actions). Both are derived from authored tables + client code + the captured
  read/reply flow of other letters. Falsifiers are listed below.

## 1. Authored tables

### 1.1 `p_letters` rows involved (data/gameplay.json)

| Letter | Event | TriggerIntArgs | ReplyTemp |
|---|---|---|---|
| 31150009 | 3 (TaskRecv) | [1, 111001] | 46 |
| 31150056 | 3 | [1, 111004] | absent |
| 31150078 | 3 | [1, 111017] | absent |
| 31150091 | 3 | [1, 80801] | absent |
| 31150092 | 3 | [1, 11010] | absent |

`p_letter_replycontent` has 70 rows for 46 templates. Template 46 has one row:
`31160070 {TempId: 46, OptionId: 46001, OptionType: 1}`. `OptionType 1` is
`LetterOptionType.Text` (`recon/scripts_src/DataEnumTypeConfig.lua:2666-2670`);
it has no `CommitItem`. No row in the table has `OptionId 0`.

`LetterTriggerType.TaskRecv = 3` and the letter state enum
`UNREAD=1, READ=2, REPLIED=3` are in `DataEnumTypeConfig.lua:2672-2681` and
`ProtoCommMacroEnum.lua:1570-1575`.

### 1.2 All type41 rows (data/tasks.json)

| Action | Step | Letter | p2 | ReplyTemp | OptionIds in template | p2 == option? |
|---|---|---|---|---|---|---|
| 4100200900 | 41002009 | 31150008 | 6001 | 6 | [6001] | yes |
| 4100400200 | 41004002 | 31150014 | 34001 | 34 | [34001] | yes |
| 4100500900 | 41005009 | 31150007 | 5001 | 5 | [5001] | yes |
| 11100500101 | 111005001 | 31150058 | 20001 | 20 | [20001] | yes |
| 11100800200 | 111008002 | 31150066 | 24001 | 24 | [24001] | yes |
| 11101400101 | 111014001 | 31150074 | 28001 | 28 | [28001] | yes |
| **11100100101** | **111001001** | **31150009** | **0** | **46** | **[46001]** | **no (template is single-option)** |

Every type41 row targets a single-option reply template. The only Event=3
letter in the whole `p_letters` table whose template has more than one option is
`31150087` (`ReplyTemp 14`, options `14001`/`14002`), and no type41 row
references it, so "p2=0 on a multi-option letter" does not occur in authored
data.

### 1.3 All type50 rows and their step context (data/tasks.json)

Step order is the task's `steps` array order.

| Action | Task / step (index) | Letter | Letter delivered when | Adjacent `target_type=65` OpenLetterUI action |
|---|---|---|---|---|
| 11100400200 | 111004 / 111004002 (2) | 31150056 | task `111004` starts | 11100400100, step 111004001 (1, previous step) |
| 11101700101 | 111017 / 111017001 (2) | 31150078 | task `111017` starts | 11101700100, **same step** 111017001 |
| 8080100200 | 80801 / 80801002 (2) | 31150091 | task `80801` starts | 8080100100, step 80801001 (1, previous step) |
| 2100100200 | 21001 / 21001002 (1) | 31150092 | task `11010` starts | none in task `21001` |

Notes:

- `21001`'s letter is not triggered by `21001`: `11010.next=[11011,11012]`,
  `11011.next` includes `11014`, `11014.next` includes `11017`, and
  `11017.next=[99993,21120,21122,31011,21001]`. `11010` is an ancestor of
  `21001`, so letter `31150092` is delivered long before step `21001002` is
  entered. In `21001` the preceding step `21001001` is a `target_type=70`
  (guide `3001`) action; there is no open-letter client action, so the player
  must open the mailbox letter.
- The seven `target_type=65` actions in the entire action table all name one of
  these seven letters (`31150009/56/78/91` + type41 letters `31150058/66/74`),
  and each is paired with a type41 or type50 wait for the same letter at the
  same step index or exactly one step later:

| OpenLetterUI action (step idx) | Paired wait (step idx) |
|---|---|
| 11100100100 (0) | 11100100101 type41 p2=0 (0) |
| 11100500100 (0) | 11100500101 type41 (0) |
| 11101400100 (0) | 11101400101 type41 (0) |
| 11100800400 (1) | 11100800200 type41 (2) |
| 11100400100 (1) | 11100400200 type50 (2) |
| 11101700100 (2) | 11101700101 type50 (2) |
| 8080100100 (1) | 8080100200 type50 (2) |

## 2. Client letter UI / protocol behavior

All references are `recon/scripts_src/` (decompiled from the client bytecode
already in the repo).

- `bNeedReply = ReplyTemp and ReplyTemp > 0` (`s_CSM_L_LetterData.lua:107`).
  Reply option ids are registered only from `p_letter_replycontent.OptionId`
  (`s_CSM_L_LetterData.lua:471-504`).
- **Opening an unread letter sends `23003`.** Content UI `OnShow` calls
  `RefreshCurrentLetter` (`c_UMG_LetterUI_Content.lua:84-86`); when
  `Data.State == UNREAD` it calls `RequestLetterRead(LetterId)` once per letter
  (`:265-271`), which sends `23003 CS_LETTER_READ_REQ {letter_id}`
  (`s_CSM_L_LetterData.lua:205-216`). On `23004` success the client sets state
  `READ` (`:218-234`). The `target_type=65` task action opens exactly this
  Content UI: `lt_Common_TaskSystem_Action_OpenLetterUI.lua:41-49` calls
  `OpenLetterUIFromTaskLevelAction(letter)` (`SM_Common_Letter.lua:27-32`), and
  the UI switcher picks `ContentWidgetName` when `bFromTaskLevelAction` is true
  (`s_CSM_LUI_LetterUI.lua:111-121`). The task action ends immediately
  (`OnActionEnd_Base`), which is why the paired server wait row exists.
- **Reply flow.** Only when `bNeedReply` is true does the Content UI continue
  past the read request (`c_UMG_LetterUI_Content.lua:273-275`). It accepts 1-2
  reply options, each with `ReplyOptionId > 0` and `OptionType == Text`
  (`:173-195`), renders `Btn_Reply` for option 1 and `Btn_Reply_1` for option 2
  (`:197-212`), and clicking calls
  `RequestLetterReply(LetterId, OptionData.ReplyOptionId, {})` (`:331-345`).
  `RequestLetterReply` refuses any id not present in the table-derived
  `LetterReplyOptionDataByOptionId` and sends `option_id = ReplyOptionId`
  (`s_CSM_L_LetterData.lua:284-334`).
- **Consequences**
  1. A no-`ReplyTemp` letter (all four type50 letters) never shows reply
     controls and cannot produce a client `23005`; the only client state change
     is `23003` on open.
  2. For `31150009` (`ReplyTemp 46`, one Text option `46001`) the only `23005`
     the client can produce is `{letter_id: 31150009, option_id: 46001}`.
     The client cannot send `option_id = 0`; `0` is not a table `OptionId` and
     `RequestLetterReply` would reject it before sending.
  3. The task-level open action's only server-visible effect is `23003`.

## 3. Official gameplay evidence (sanitized captures, different letters)

`captures/mitm-1797997335-1.timeline.txt` (lines 12044-13231, 19118):

- `1600097` s2c `23002 SC_LETTER_RECV_NTF` letter `31150007` state `1`
  (`Received`), at task `41005` start (`10302` step `41005009` same ms).
- `1748371` c2s `23003 CS_LETTER_READ_REQ {letter_id: 31150007}` ->
  `1748504` s2c `23004 {letter_id: 31150007}`.
- `1751705` c2s `23005 CS_LETTER_REPLY_REQ {letter_id: 31150007, option_id: 5001}`
  -> `1751848` s2c `23006` (result 0, letter state `3`, option `5001`) and in the
  same burst `10302` progress 1 for action `4100500900` (step `41005009`) and
  `10302` entering step `4100500100`.
- `23001` list at `2507866` shows `31150001` state `2` (read, never replied) and
  `31150007` state `3`, option `5001`.

`captures/mitm-1797912105-1.timeline.txt` lines 1916/2140/2146: `31150001`
`23002` state 1 at `443868` -> `23003` at `467651` -> `23004` at `467923`.
`captures/mitm-1797929621-1.timeline.txt` lines 3598/3806/3812: same sequence
for `31150001` (`707916` / `730393` / `730667`); the `23001` list at line 5241
shows `31150001` state `2` with `read_time`.

No capture contains `31150009`, `31150056`, `31150078`, `31150091`,
`31150092`, or any of the five affected actions/tasks
(`grep -al` over `captures/*.timeline.txt` returns nothing). The capture
evidence proves the state machine and reply-ordering, not these rows directly.

## 4. Server code as it stands

- `crates/tinsley-server/src/gateway.rs:8530-8544` `server_wait_satisfied`
  arm `41`: requires `opt != 0` and exact `(letter, opt)` in
  `pstate.letters_replied`; comment marks p2=0 as a pending barrier.
- No arm `50` exists in `server_wait_satisfied`; `50` is also absent from the
  `matches!(def.server_target_type, ...)` dispatch in `progress_server_waits`
  (`gateway.rs:8710`) and from `server_authoritative_action`
  (`gateway.rs:8746-8747`).
- `crates/tinsley-server/src/systems_world.rs:50` routes `23003` to
  `letter_read` (`:2426`), which appends the id to `state.letters_read` and
  returns `23004` with field 1 = 0. `letter_reply` (`:2442`) validates the
  option against the letter's `ReplyTemp` and stores `(letter, option)` in
  `letters_replied` (also appending to `letters_read`).
- Event=3 delivery: `story_letters::deliver_for_task` (`story_letters.rs:178`)
  emits `23002` once per account for each Event=3 letter whose trigger task is
  active; `deliver_story_letters_active` (`gateway.rs:8664`) runs for the active
  main task and all active side tasks (called at `gateway.rs:3828`, `4914`).
- Server-wait burst hook: `gateway.rs:4561` evaluates pending server waits in
  the same reply burst only for `23005 | 22306 | 10702 | ...`; `23003` is not in
  that set, so a read currently records state but does not push `10302`/`10304`
  in the `23004` burst.

## 5. Disposition

### 5.1 type41 p2=0 (action `11100100101`, letter `31150009`)

Resolved locally to: **reply received for letter `31150009` with its template's
single option `46001`**.

Reasoning: six of seven type41 rows author `p2` = the single `OptionId` of the
letter's `ReplyTemp` (table 1.2). The seventh (`11100100101`) has `p2=0` on a
letter whose template has exactly one `OptionId` (`46001`, Text), and it is
authored in the same step-plus-OpenLetterUI pattern as the single-option rows
`111005001` and `111014001`. The client cannot emit `option_id=0` and cannot
emit any option other than `46001` for this letter, so "letter replied" and
"letter replied with `46001`" are the same observation. This is **not** evidence
that `p2=0` means "any option on any letter"; no multi-option type41 row exists.

### 5.2 type50 (actions `2100100200`, `11100400200`, `11101700101`, `8080100200`)

Resolved locally to: **letter `server_param1` is in `READ` state or later**
(`letters_read` contains the id; `letter_reply` also appends to `letters_read`,
so state `REPLIED` counts as >= READ).

Reasoning:

1. Reply is impossible: all four letters lack `ReplyTemp`, so `bNeedReply` is
   false, the Content UI returns before reply rendering, and no `23005` is
   produced. READ is the only client-achievable state above UNREAD.
2. Delivery is already true before each type50 step is reached: for
   `111004`/`111017`/`80801` the letter is an Event=3 trigger on the owning task
   itself (delivered at task start, while the type50 wait sits at step index 2);
   for `21001` the letter triggers on ancestor task `11010`. A
   "delivered/received" predicate would therefore be satisfied at step entry
   and make the dedicated wait row vacuous — including `11101700101`, which
   shares its step with the OpenLetterUI action `11101700100`.
3. Opening the letter is the authored action that changes state: three of the
   four type50 rows have a `target_type=65` OpenLetterUI action for the same
   letter in the same or the immediately preceding step (table 1.3), and that
   action calls `RequestLetterRead` -> `23003` -> `READ` (section 2). For
   comparison, the same-step open+wait pattern on reply letters (`111001001`,
   `111005001`, `111014001`) does **not** complete on opening; the official
   `41005` capture shows the type41 row completing only on the `23005` reply.
   So the shared-step type50 row is waiting for the state the open action
   produces, which is READ.

Not proven: the exact official ordering/timing of the `10302`/`10304` push
relative to `23004` (no capture of a type50 completion), and whether the
original server coalesces or delays the push. The predicate itself is the
locally supported reading; the burst behavior is chosen to mirror the captured
`23005/23006` + `10302` ordering.

## 6. Narrow implementation contract

Only the predicate and dispatch wiring; no new protocol, no seeding, no
client changes. All references `crates/tinsley-server/src/gateway.rs` unless
noted.

1. **`server_wait_satisfied` arm `41` (line ~8530)**
   - Keep the existing exact-match branch for `opt != 0`.
   - For `opt == 0`: resolve the letter's `ReplyTemp` from `p_letters`
     (`crate::systems::tables()`, same accessor used by `letter_reply`) and
     collect `OptionId` values from `p_letter_replycontent` with
     `TempId == ReplyTemp`. If there is exactly one `OptionId X`, return
     `letters_replied.iter().any(|(l, o)| *l == letter && *o == X)`; otherwise
     return `false` (fail closed).
   - Never match `opt == 0` literally and never accept "any option" for a
     multi-option template. Suggested helper in `story_letters.rs`
     (`single_reply_option(letter_id) -> Option<u32>`) so it is unit-testable.
2. **`server_wait_satisfied` arm `50` (new)**
   - Parse `letter = server_param1`; return
     `letter != 0 && pstate.letters_read.contains(&letter)`.
   - Do not require `ReplyTemp`/replied; `letters_read` already covers read and
     replied (state >= READ).
3. **Wait dispatch allowlists**
   - Add `50` to `progress_server_waits` at `gateway.rs:8710`
     (`matches!(def.server_target_type, ...)`).
   - Add `50` to `server_authoritative_action` at `gateway.rs:8747`, so client
     `10303` reports for type50 are gated by `action_authorized` (1202 while
     pending) like the other server waits.
4. **Burst hook**
   - Add `23003` to the `matches!(env.cmd, 23005 | 22306 | ...)` list at
     `gateway.rs:4561`, so a successful `23004` and the `10302`/`10304` wait
     progress share one reply burst (same path the official `23005` capture
     uses).
5. **Out of scope / do not change**
   - `letter_reply` option validation and immutability (`systems_world.rs:2442`).
   - `letter_read` accepting an arbitrary id without a delivery check
     (`systems_world.rs:2426`) is pre-existing; not needed for this predicate
     and not evidenced either way. Do not bundle a behavior change here.
   - `story_letters.rs` Event=3 delivery already covers all four type50 letters
     and `31150009`; no new seeding or delivery code.
   - No client Lua changes: `target_type=65` already issues `23003`.

## 7. Narrow test contract

1. **Type41 p2=0** (extend `tools/capture/test_server_waits.py`, next to the
   existing `type41-letter` block at line 391)
   - Account with task `111001` at step index 0 (step `111001001`), letter
     `31150009` delivered (task start delivers it).
   - Before reply: login / `10303 {task_type:1, action_id:11100100101}` does
     not advance; the report gets `1202`; `progress` unchanged.
   - `23005 {31150009, 0}` -> `23006` result != 0; state unchanged.
   - `23005 {31150009, 5001}` (option from another template) -> rejected by
     `letter_reply`; state unchanged.
   - `23005 {31150009, 46001}` -> `23006` result 0; same burst contains `10302`
     progress 1 for `11100100101` and step advance to `111001002`; later `10304`
     echo for `11100100101`; persisted `letters_replied` contains
     `(31150009, 46001)`; reconnect persists; duplicate `23005`/`10303` does not
     double-advance.
   - Guard unit test: a synthetic `p_letters`/`p_letter_replycontent` fixture
     with a two-option template and `p2=0` must stay unsatisfied (guards against
     "any reply" regression).
2. **Type50** (new blocks in `test_server_waits.py`; same harness helpers
   `seed_progress`, `no_advance_login`, `reconnect_persists`,
   `duplicate_report_no_double`)
   - Representative `11100400200` (task `111004`, step index 2, letter
     `31150056`): seed at index 2 and login. Login delivers `23002` for
     `31150056` (Event=3 at task start) with state `1`; the wait must **not**
     advance on delivered/unread. `23003 {31150056}` -> same-burst `23004`
     result 0 plus `10302` progress 1 for `11100400200` and step advance to
     `111004003`; persisted `letters_read` contains `31150056`; reconnect
     persists; duplicate `23003`/`10303` does not double-advance.
   - Negative: `23003` for a different delivered letter (e.g. `31150009`) does
     not satisfy `11100400200`.
   - Cover the other three rows the same way; note the fixtures differ:
     `11101700101` letter `31150078` delivers on login (same step as open
     action `11101700100`); `8080100200` letter `31150091` delivers on login
     (side-task path `80801`, exercises `progress_side_waits`); `2100100200`
     letter `31150092` does **not** deliver from active task `21001` — seed
     `story_letters_<account>.json {"schema":1,"delivered":[31150092]}` (or
     arrive via `11010`) and assert pending while unread, then advance on
     `23003`.
   - `2100100200` step index is 1 (step `21001002`), not 2.
3. **Out of scope for tests**: official capture conformance (no capture has
   these rows); no gacha/economy/resources assertions.

## 8. Follow-ups for other file owners

- `tools/capture/quest_progression_framework.py:212-213`: the
  `type41 p2=0` prerequisite barrier for `111001`/`111002` can be removed once
  section 6 lands; add `50` to the supported wait list.
- `tools/capture/quest_support_matrix.json` (`server_target_types.41` and
  `.50`) and `docs/QUEST-EVIDENCE-BLOCKER-REPORT.md` §5B /
  `docs/UNSUPPORTED-TYPES-PRIORITY.md` §10 / "Unknowns" lines 519-521 describe
  both rows as unresolved; update after implementation.
  The current `.50` evidence string also lists non-existent action ids
  (`6100100100`, `91000100100`) and swaps letters; the authored rows are
  `2100100200 -> 31150092`, `11100400200 -> 31150056`,
  `11101700101 -> 31150078`, `8080100200 -> 31150091`.
- Do not append a speculative "any reply" rule, do not seed letters/replies in
  the framework, and do not modify `letter_read`/`letter_reply` behavior as part
  of this fix.

## 9. Falsifiers (what would overturn this disposition)

- type41 p2=0: a capture where `11100100101` clears without a reply, or with an
  option id other than `46001` (no such option exists in the table, so any
  accepted reply must be `46001`), or any local evidence that
  `p_letter_replycontent` TempId 46 has another row.
- type50: a capture where a type50 action clears while its letter is still
  state `1` (unread) — that would mean delivered/received and contradict
  section 5.2; or a capture where reading the letter (state `2`, `23004`
  observed) does not clear the type50 action — that would mean the predicate is
  something else.
