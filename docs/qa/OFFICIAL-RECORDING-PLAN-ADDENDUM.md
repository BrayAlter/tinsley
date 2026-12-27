# Official recording / plaintext plan addendum — Pre-Blueprint QA

Consolidates only the new evidence needs raised by the pre-Blueprint real-client
session. Existing cards O1–O9/B1 in `docs/TINSLEY-ALPHA-EVIDENCE-PLAN.md` remain valid
and are not repeated. No official service, capture or extraction was contacted for this
plan.

| Issue | What is genuinely missing | Authorized evidence that would decide it | Impact if unavailable |
|---|---|---|---|
| QA-003 puzzle reward | Authored reward for type-0 puzzle instance `11421104` (root UID 1,142,110,400, block 100001004002, task 9013); table `p_puzzleinstancetable` not extracted | Official capture of a type-0 puzzle finish (22504 state 1) showing whether `10212/10217/10404` frames follow; or authorized plaintext dump of `p_puzzleinstancetable` / Safe reward tables | Puzzle `11421104` stays classified evidence-blocked; no reward invented |
| QA-004 Powerful Adversary | Fight row for `AttributeID 102`; wave composition tables | Authorized plaintext authored fight row for attribute 102 (encrypted data blob keyed by role/world/attribute); or official capture containing a successful `20909 SC_GET_BATTLE_DATA_RSP` rows payload for attr 102 / play `11410901` or `11210901`; plus `c_repeatabledungeonsbattletable` / `c_customworldbattle` / `c_battlefieldsystemtable[108112101]` | Encounter `11210901` (and 11410901) keeps refusing; client enters empty arena on refusal |
| QA-005 Challenger's Lockbox | Exact object identity and its authored config; `p_lockinstancetable`, `c_safetable`, `p_puzzleinstancetable`, `c_puzzleinteractingobjecttable` not extracted | One official/private recording of interacting with the Challenger's Lockbox (or the lockbox the user used) showing map/uniq or UI (Lockpick vs Safe), and for lockpicking a capture with `23960/23961` then `23962/23963` pin actions; authorized generic table dumps above (no account data) | LockPicking path (16 unlock_type-3 objects) cannot be implemented beyond hardcoded 23961; Safe failures stay client-table/evidence-blocked |
| QA-006 Reactor cost/element validation | Client tables `P_GemTable`, `P_GemGlobalConfig`, `P_WorldLevelTable` are not extracted | Authorized plaintext dumps of those tables if server-side cost/element validation is wanted; otherwise client remains the validator | Structural/ownership validation stays; cost/power-limit rules remain client-side and are not claimed as server-enforced |
| QA-001 resume temp team | No official capture of relogging mid-override exists; authored map_teams + in-session official 10132 are the basis | Optional: an official relog/resume inside an override interval showing which team the server restores | Fix relies on authored override table + official in-session sequence; real-client check listed in the acceptance checklist |
| QA-009 black screen, QA-008 waypoints | No new official evidence required for the malformed `10319` reply; type 27/29/32 first-step waypoint rendering still needs an official sample if it must be confirmed | Optional: official clip tracking a side quest whose first step is type 27/29/32 to confirm expected waypoint presence | `SC_TASK_GET_RSP` fix is locally verifiable; type-27 waypoint visibility stays a client/observation question |

## Recording hygiene

Follow `docs/TINSLEY-ALPHA-EVIDENCE-PLAN.md` §0/§4: natural play only, ~10 s before and
after each transition, keep raw captures local (gitignored), record only sanitized
notes in the repo, no credentials on screen or in metadata. Plaintext table requests
must stay limited to generic authored tables and must not include account identifiers.

## Non-claims

This is a planning document only; no capture, extraction, service contact or code change
is performed here. It does not upgrade any evidence status.
