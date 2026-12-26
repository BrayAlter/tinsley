# TINSLEY — CONSOLIDATED TESTER5 QA REPORT & CORE GAMEPLAY DEVELOPMENT MISSION

## 1. Mission objective

Our target is to deliver a genuinely playable Tinsley Alpha by December 31, 2026.

The priority is natural gameplay progression, functional gameplay systems, reliable persistence, and compatibility with the expected player experience.

Minor visual and notification bugs are acceptable for the initial Alpha. Critical progression blockers, missing dungeon encounters, broken core interactions, and incorrect persistent gameplay state are not.

This instruction is self-contained. It includes both complete tester5 QA reports, player observations, technical hypotheses, development priorities, implementation requirements, and verification criteria.

The original QA reports were previously retained in my ChatGPT conversation and were never sent directly to Hermes. Therefore, do not search for separately attached QA checklist files. Both reports are included below.

If you have already started working on the previous Session 2 development instruction, incorporate this consolidated instruction into the existing work. Do not discard completed investigations, restart workers unnecessarily, or duplicate implementation work.

---

# PART A — COMPLETE REAL-CLIENT QA EVIDENCE

## 2. Testing environment

- Project: Tinsley — Silver Palace Private Server
- Branch: `feature/official-gameplay-systems`
- Account: tester5
- Account origin: completely fresh account created through normal initialization
- Testing mode: natural gameplay progression
- No GM assistance
- No artificial EXP, items, currency, or progression
- Session 1 build: `6e93c1d`
- Session 2 build: `fac6319`
- Date: December 26, 2026

### Combined reported results

| Session | Total | PASS | FAIL | SKIP | PENDING |
|---|---:|---:|---:|---:|---:|
| Session 1 | 229 | 126 | 22 | 73 | 8 |
| Session 2 | 79 | 45 | 19 | 10 | 5 |
| Combined | 308 | 171 | 41 | 83 | 13 |

These are raw checklist results, not unique defect counts or an overall compatibility percentage.

Some test cases overlap between sessions. Some failed cases are consequences of a single upstream blocker. Some PASS entries represent player-visible behavior rather than complete technical verification.

The following reports preserve the original QA statuses and observations, translated into English.

---

## 3. RAW QA REPORT — SESSION 1

Build: `6e93c1d`

Account: tester5

Total: 229 | PASS: 126 | FAIL: 22 | SKIP: 73 | PENDING: 8

### 3.1 Preflight & Login — P0

- [PASS] Recorder is active and event counter increases.
- [PASS] Startup without Resource Error 103.
- [PASS] New-account login succeeds.
- [PASS] Character creation opens.
- [PASS] World loading reaches 100%.

### 3.2 Character Creation & Prologue — P0

- [PASS] Selected Hugin/Munin matches the character that appears.
- [PASS] Character model is complete, not only head and hands.
- [PASS] Cutscenes work normally.
- [PASS] Movement, camera, and interaction work.
- [PASS] Temporary characters appear according to the story.
- [PASS] Temporary characters have reasonable attributes.
- [PASS] Combat tutorials follow the correct sequence.
- [PASS] First boss appears.
- [PASS] First boss can be defeated normally.
- [PASS] Quest objective changes after victory.
- [PASS] Temporary team ends at the appropriate time.
- [PASS] Prologue completes without a softlock.

### 3.3 Main Story & Lorin — P0

- [PASS] Main quest appears and can be tracked.
- [PASS] Quest marker points to the correct location.
- [PASS] NPC interaction advances the quest.
- [PASS] Lorin is successfully obtained.
- [PASS] Tutorial for adding Lorin to the team appears.
- [PASS] Partners menu unlocks at the appropriate time.
- [PASS] Lorin can be added to the team.
- [PASS] Character switching works.
- [PASS] Werewolf encounter uses the correct team.
- [PASS] The Return can be completed.
- [PASS] The Case can be continued.

### 3.4 Mind Palace & Evidence Board — P0

- [PASS] Lost in Thoughts can be entered without loading issues.
- [PASS] Temporary team matches instance requirements.
- [PASS] Investigation objectives appear.
- [PASS] Investigation objects can be interacted with.
- [PASS] Clues and evidence are obtained.
- [SKIP] Evidence Board Assistant works.
- [SKIP] Evidence can be placed and removed.
- [SKIP] Deduction and conclusion can be completed.
- [SKIP] Case can be published.
- [SKIP] Case publication triggers the appropriate tasks.
- [SKIP] Leaving an unfinished instance does not incorrectly advance the quest.
- [SKIP] Re-entering the instance restores objectives.
- [PASS] Returning to the city does not cause a black screen.
- [SKIP] Main story can continue after investigation.

Player observation: skipped tests were blocked by the Revelation/Gacha tutorial quest.

### 3.5 Side Quests & Reputation — P0

- [SKIP] Side quests appear according to prerequisites.
- [PASS] Future quests do not unlock prematurely.
- [PASS] Side quests can be accepted or activated naturally.
- [SKIP] Side quest objectives can be completed.
- [SKIP] Item rewards are delivered after completion.
- [SKIP] Reputation EXP increases after completion.
- [SKIP] Reputation level increases according to accumulated EXP.
- [SKIP] Reputation notifications appear at the correct time.
- [SKIP] Subsequent side quests appear after prerequisites are completed.
- [SKIP] Completed quests do not incorrectly reappear.
- [SKIP] Main-story reputation requirements can be reached naturally.
- [SKIP] Progression does not become blocked due to insufficient side quests.

Player observation: testing was limited by the Revelation quest blocker. The two PASS entries must not be interpreted as complete verification of the side quest lifecycle.

### 3.6 Tutorials, Achievements & Unlocks — P1

- [PASS] Tutorials appear at the appropriate time.
- [PASS] Completed tutorials do not repeat.
- [PASS] Tutorial Reactor Crystal rewards enter the inventory when offered.
- [FAIL] Achievement popups correspond to actual accomplishments.
  - Observation: some achievement popups still appear for incorrect accomplishments or at inappropriate times.
- [PASS] Achievement rewards can be claimed.
- [PASS] Achievement rewards enter the inventory.
- [PASS] Achievement rewards cannot be claimed twice.
- [PASS] Feature unlocks follow progression.
- [PASS] Red dot notifications generally appear and disappear correctly.

### 3.7 Revelation & Gacha — P1

- [PASS] Revelation tutorial appears.
- [FAIL] Banners and gacha information are displayed correctly.
  - Observation: some banners display "The feature is locked."
- [PASS] Currency decreases according to pull cost.
- [PASS] Gacha animation works.
- [PASS] Obtained characters or Motives enter the inventory.
- [PASS] Duplicate rewards are converted according to the displayed mechanism.
- [FAIL] Tutorial quest completes after the pull.
  - Observation: the quest remains stuck despite completing a pull.
- [FAIL] Gacha history and pity can be inspected when available.
  - Observation: history and pity cannot be checked.

### 3.8 Character Progression — P1

- [PASS] Character overview displays attributes.
- [PASS] Detailed attributes are not incorrectly empty or zero.
- [PASS] Level upgrades consume the correct materials.
- [PASS] Attributes increase after level upgrades.
- [SKIP] Character ascension works.
  - Observation: insufficient materials.
- [SKIP] Level cap increases after ascension.
  - Observation: insufficient materials.
- [SKIP] Talent menu opens.
- [SKIP] Talent prerequisites are enforced.
- [SKIP] Talent activation consumes materials.
- [SKIP] Talent provides its described effects.
  - Observation for talent tests: progression had not reached this feature.
- [FAIL] Constellation can be activated when requirements are met.
  - Observation: activation actually works, but the constellation red dot notification is missing.
- [PASS] Constellation effects work according to their descriptions.
- [PASS] World skill tree can be used.
- [PASS] Character progression persists after reconnect.

### 3.9 Motive & Equipment — P1

- [PASS] First-time Motive tutorial grants the required item.
- [PASS] Motive can be equipped and unequipped.
- [PASS] Motive upgrades work.
- [PASS] Motive ascension works.
- [PASS] Motive refinement works.
- [PASS] Materials and currency decrease according to costs.
- [SKIP] Main equipment can be equipped.
- [SKIP] Sub-equipment can be equipped.
- [SKIP] Equipment rarity is displayed correctly.
- [SKIP] Equipment substats are displayed correctly.
- [SKIP] Changing equipment modifies attributes.
  - Observation: insufficient story progression due to the Revelation blocker.
- [SKIP] Motive and equipment remain equipped after reconnect.
  - Observation: progression had only reached Motive.

### 3.10 Combat & Temporary Teams — P1

- [PASS] Normal attacks and skills work.
- [PASS] Ultimate and resource gauges work.
- [PASS] Character switching during battle works.
- [PASS] HP and damage change reasonably.
- [PASS] Healing and buffs appear to work according to their descriptions.
- [PASS] Character upgrades visibly affect battle performance.
- [PASS] Temporary teams contain the correct characters.
- [PASS] Temporary teams do not incorrectly modify permanent teams.
- [FAIL] Battle victory produces the expected outcome.
  - Observation: no rewards were received.
- [SKIP] Battle defeat does not grant victory rewards.
- [PASS] Leaving or abandoning a battle does not cause a softlock.

### 3.11 Open-world Monsters — P1

- [PASS] Monsters appear in appropriate locations.
- [PASS] Monsters can be interacted with or fought.
- [PASS] Battles start successfully.
- [PASS] Monsters disappear after defeat.
- [FAIL] Battle rewards enter the inventory.
  - Observation: no rewards received.
- [PASS] Defeated monsters do not immediately reappear incorrectly.
- [PASS] Cooldown state persists after map transitions.
- [PASS] Cooldown state persists after reconnect.
- [PASS] Respawn can be observed after cooldown expires.

### 3.12 Collections & Exploration — P1

- [PASS] Treasure chests can be opened.
- [PASS] Treasure chests grant rewards.
- [PASS] Previously opened chests do not incorrectly grant rewards again.
- [PASS] Collection objects can be collected.
- [PASS] Collection rewards enter the inventory.
- [PASS] Quest-dependent objects appear after prerequisites are completed.
- [PASS] Container child objects appear according to conditions.
- [PASS] Minimap displays markers correctly.
- [FAIL] Exploration progress increases.
- [FAIL] Region and Expose counts change according to activities.
- [PASS] Collection state persists after reconnect.

Note: the final collection-state PASS is superseded by a more specific visual persistence failure discovered in Session 2.

### 3.13 Map, Teleport & World Clock — P1

- [PASS] Savepoints can be activated.
- [PASS] Teleporting to savepoints works.
- [PASS] Map transitions do not cause black screens.
- [PASS] Character position after teleporting is correct.
- [PASS] Wind Roads can be discovered.
- [PASS] Wind Roads can be unlocked according to prerequisites.
- [PASS] Unlock costs match displayed costs.
- [PASS] Wind Roads can be used.
- [PASS] World clock progresses normally.
- [PASS] Time adjustment works after unlocking.
- [PASS] Quests requiring a particular time can be continued.
- [PASS] Teleport and unlock states persist.

### 3.14 Acquaintances & Affinity — P1

- [SKIP] Acquaintances menu opens.
- [SKIP] Character list matches owned characters.
- [SKIP] Gifts can be given.
- [SKIP] Giving gifts consumes inventory items.
- [SKIP] Affinity EXP increases.
- [SKIP] Affinity level increases correctly.
- [SKIP] Gift quota is displayed and decreases.
- [SKIP] Invitations work.
- [SKIP] Invitation counter changes.
- [SKIP] Trust rewards can be claimed.
- [SKIP] Claim-all grants all eligible rewards.
- [SKIP] Assistant position can be changed.
- [SKIP] Dialogue and interaction stages work.
- [SKIP] Intel and voice read states persist.
- [SKIP] Couple interactions work when available.
- [SKIP] Memoir events appear according to conditions.
- [SKIP] Affinity-related letters are received.
- [SKIP] Affinity state persists after reconnect.

Player observation: insufficient story progression due to the Revelation blocker.

### 3.15 Dungeons, Business & Breakthrough — P1

- [SKIP] Dungeon menu and stage list are displayed.
- [SKIP] Dungeons can be entered.
- [SKIP] Dungeon enemies appear.
- [SKIP] Dungeons can be completed.
- [SKIP] Completion rewards are granted.
- [SKIP] Business rewards can be claimed.
- [SKIP] Money, EXP, and equipment rewards are received.
- [SKIP] The same reward cannot be claimed twice incorrectly.
- [SKIP] Repeatable dungeons can be replayed.
- [SKIP] Breakthrough dungeons can be completed.
- [SKIP] World level increases according to prerequisites.
- [SKIP] Dungeon progress persists.

Player observation: insufficient story progression due to the Revelation blocker.

### 3.16 Coffee Minigame — P2

- [SKIP] Café NPC appears and can be interacted with.
- [SKIP] Coffee stage list opens.
- [SKIP] Available stages can be started.
- [SKIP] Ingredients and add-ins appear.
- [SKIP] Minigame can be completed.
- [SKIP] Score and star rating are recorded.
- [SKIP] Stage rewards enter the inventory.
- [SKIP] Subsequent stages unlock according to prerequisites.
- [SKIP] Replay and rank rewards work when available.

Player observation: insufficient story progression due to the Revelation blocker.

### 3.17 Urban Memory — P2

- [PENDING] Urban Memory objects can be discovered.
- [PENDING] Observation interactions work.
- [PENDING] Observation state is recorded.
- [PENDING] Memory EXP increases.
- [PENDING] Memory level increases.
- [PENDING] Rewards can be claimed when available.
- [PENDING] Observations and rewards do not duplicate after reconnect.

Player observation: I did not recognize the term "Urban Memory" or know where to find this feature.

The later terminology investigation identified its player-facing name as Urban Recollections.

### 3.18 Wallborne Maze & Other Puzzles — P2

- [FAIL] Wallborne Maze can be opened.
- [FAIL] Puzzle board is displayed completely.
- [FAIL] Movable ball appears.
- [FAIL] Ball can be moved.
- [FAIL] Puzzle can be completed.
- [FAIL] Completion reward is granted.
- [FAIL] Puzzle state persists.
- [PENDING] Lock-picking works when encountered.
- [FAIL] Puzzle reset works when available.

### 3.19 Activities & Partner Debut — P1

- [PASS] Activity menu displays available events.
- [PASS] Activity prerequisites are enforced.
- [PASS] Partner Debut event can be opened.
- [PASS] Trial dungeon can be entered.
- [PASS] Temporary trial character appears.
- [FAIL] Trial enemies appear.
- [FAIL] Trial battle can be completed.
- [FAIL] Trial rewards can be claimed.
- [FAIL] Activity completion state persists.
  - Observation: enemies do not appear, making completion and subsequent verification impossible.
- [PASS] Sign-in and newcomer rewards can be claimed.

### 3.20 Economy, Shops & Other Menus — P2

- [PASS] NPC shops can be opened.
- [PASS] Item lists and prices are displayed correctly.
- [PASS] Item purchases succeed.
- [PASS] Currency and inventory change according to transactions.
- [PASS] Purchase limits are enforced.
- [PASS] Exchange shop works.
- [SKIP] Blind box can be used when available.
  - Observation: progression had not reached this feature.
- [PASS] Mail can be opened and rewards claimed.
- [FAIL] Compose or crafting works.
  - Observation: material conversion is still buggy.
- [SKIP] Housing can be accessed when unlocked.
- [SKIP] Intel menu can be used.
- [PASS] Profile can be opened and modified.

### 3.21 Final Persistence & Stability — P0

- [PASS] Normal logout works.
- [PASS] Reconnect succeeds without loading issues.
- [PASS] Reputation level and EXP persist.
- [PASS] Main and side quest states persist.
- [PASS] Character, Motive, equipment, and talent persist.
- [PASS] Inventory and currency persist.
- [PASS] Affinity and Acquaintances state persists.
- [PASS] Exploration and collection state persists.
- [PASS] Dungeon and activity rewards remain recorded.
- [PASS] Rewards do not duplicate after reconnect.
- [PASS] Gameplay can continue after reconnect.
- [PASS] Recorder capture completes and can be read.

Important interpretation: these are the original player-marked statuses. Some persistence entries include systems that were not independently tested. Do not use these entries as proof that equipment, talent, affinity, or dungeon persistence was fully verified in Session 1.

### Session 1 general observation

Many technical terms in the QA checklist were unfamiliar to me and did not match recognizable names in the game. Urban Memory was one example.

Future QA instructions should use verified player-facing terminology and explain where features can be found.

---

## 4. DEVELOPMENT BETWEEN SESSION 1 AND SESSION 2

The Revelation progression blocker was investigated and fixed.

### Root cause

- Task `11002`, step `11002061`, requires server wait type 3 for item `11041004`, which grants character 1004.
- Tester5's first single pull on beginner pool 1001 incorrectly granted Motive `12036003`.
- Official recording evidence showed the first single pull granting character 1004 with extra item `21100003 x3`.
- The tutorial guarantee was missing from the private-server implementation.

### Implemented changes

Commit `1db1007`:

- Implements the first-single-pull tutorial guarantee for pool 1001.
- Implements one-time legacy reconciliation.
- Allows the authored task completion predicate to resolve naturally.
- Does not force-complete the quest.

Tester5 reconciliation:

- Previous task: 11002.
- Recovered task: 11003.
- Character 1004 granted.
- Extra item `21100003 x3` granted.
- Authored quest reward 600002 granted.
- Wallet increased from 44820 to 84820.
- Successor task 99971 activated.
- Reconnect did not duplicate the reward during verification.

Commit `fac6319`:

- Corrects Revelation banner availability.
- Removes phantom pools.
- Applies tutorial gating.
- Rejects premature locked pulls.
- Hides capped pools.

Latest deployed build before Session 2: `fac6319`.

Documentation commit: `b487042`.

Reported verification:

- Rust tests: 112 passed.
- Revelation lifecycle regression: PASS.
- Tester5 reconciliation regression: PASS.
- Patrol monster regression: PASS.
- CONFIG PASS.
- RESOURCE CHECK PASS.
- PRESTART PASS.
- All 16 required gameplay datasets available.
- Private-client resource backup preserved.
- No Astra delegation used.

Session 2 provides real-client verification of the Revelation recovery.

Do not reopen the already-resolved Revelation blocker unnecessarily.

---

## 5. RAW QA REPORT — SESSION 2

Build: `fac6319`

Account: tester5

Total: 79 | PASS: 45 | FAIL: 19 | SKIP: 10 | PENDING: 5

### 5.1 Revelation Recovery — P0

- [PASS] Tester5 login succeeds.
- [PASS] Previously stuck Revelation quest is complete.
- [PASS] Next main-story quest appears and can be continued.
- [PASS] New tutorial character is available in Partners.
- [PASS] Quest completion reward is received.
- [PASS] Revelation banners are available according to progression.
- [PASS] No banners are incorrectly locked.
- [PASS] Reconnect does not grant additional tutorial rewards.

### 5.2 Main Story & Investigation — P0

- [PASS] Main story continues beyond Revelation.
- [PASS] Evidence Board Assistant works.
- [PASS] Evidence can be placed and removed.
- [PASS] Deduction and conclusion work.
- [PASS] Case can be published.
- [PASS] Subsequent quests appear after investigation.
- [PASS] Mind Palace can be entered and exited without softlocks.

### 5.3 Side Quests & Reputation — P0

- [PENDING] New side quests appear naturally.
- [PENDING] Side quests can be completed.
- [PENDING] Side quest rewards are received.
- [PASS] Reputation EXP increases.
- [PASS] Reputation level increases.
- [FAIL] Subsequent side quests appear after completion.
- [PASS] Reputation-gated main-story progression can be continued.
- [FAIL] Sufficient quests remain available for further reputation progression.

### 5.4 Character & Equipment — P1

- [PASS] Character ascension succeeds.
- [PASS] Level cap increases after ascension.
- [SKIP] Talent menu opens.
- [SKIP] Talents can be activated or upgraded.
- [SKIP] Talent materials decrease according to costs.
- [SKIP] Equipment can be equipped.
- [SKIP] Sub-equipment can be equipped.
- [SKIP] Equipment rarity and substats are displayed.
- [SKIP] Equipment modifies character attributes.
- [PASS] Character progression persists after reconnect.

### 5.5 Acquaintances — P1

- [PASS] Acquaintances menu opens.
- [PASS] Gifts can be given.
- [PASS] Affinity EXP increases.
- [PASS] Affinity level increases.
- [PASS] Gift quota works.
- [PASS] Invitations work.
- [PASS] Trust rewards can be claimed.
- [SKIP] Claim-all works when available.
- [PASS] Assistant can be changed.
- [PASS] Character dialogue and interactions work.
- [PASS] Voice, Intel, and Memoir can be accessed when available.
- [PASS] Affinity progress persists after reconnect.

### 5.6 Dungeons & World Progression — P1

- [PASS] Dungeon or Simulation can be accessed.
- [FAIL] Dungeon enemies appear.
- [FAIL] Dungeon can be completed.
  - Observation: enemies do not appear.
- [FAIL] Completion rewards are received.
  - Observation: enemies do not appear.
- [FAIL] Additional dungeon rewards can be claimed when available.
  - Observation: enemies do not appear.
- [FAIL] Repeatable dungeons can be replayed.
  - Observation: enemies do not appear.
- [FAIL] Breakthrough dungeon can be completed.
  - Observation: enemies do not appear.
- [FAIL] World level increases.
  - Observation: enemies do not appear.
- [FAIL] Dungeon progress persists after reconnect.
  - Observation: enemies do not appear.

Important: these are dependent failures. Missing enemies prevent completion and therefore prevent verification of downstream rewards, world progression, and persistence.

Do not interpret all eight FAIL entries as independently reproduced defects.

### 5.7 Exploration & Combat — P1

- [FAIL] Open-world victories grant rewards.
  - Observation: no rewards received.
- [PASS] Inventory can be inspected before and after battle.
- [FAIL] Expose increases after relevant activities.
- [FAIL] Exploration progress increases after opening treasure chests.
- [FAIL] Exploration progress increases after discovering new areas.
- [FAIL] Urban Recollections can be discovered.
- [FAIL] Urban Recollections can be interacted with.
- [FAIL] Urban Recollections progress is recorded.

Important: failure to locate Urban Recollections does not independently prove that the feature is missing. Determine whether objects are absent, locked, incorrectly initialized, or simply not encountered.

### 5.8 Coffee & Other Features — P2

- [PASS] Café NPC can be found and interacted with.
- [PASS] Coffee minigame can be started.
- [PASS] Coffee minigame can be completed.
- [PASS] Score and star rating are recorded.
- [PENDING] Coffee minigame rewards are received.
- [PENDING] Subsequent stages unlock.
- [FAIL] Material conversion can be performed.
- [SKIP] Blind box can be used when available.
- [SKIP] Housing can be accessed when available.

### 5.9 Final Stability — P0

- [PASS] Logout and reconnect succeed.
- [PASS] Latest main-story progress persists.
- [PASS] Reputation and side quest progress persist.
- [PASS] Inventory and currency persist.
- [PASS] Newly unlocked features remain unlocked.
- [FAIL] No duplicate rewards.
  - Observation: after reconnecting, some treasure chests and other city objects that were already opened or collected appear again. Interacting with them again does not grant any rewards.
- [PASS] Gameplay can continue after reconnect.
- [PASS] Recorder remains active throughout the session.

Important correction: the observation does not demonstrate duplicate rewards. It demonstrates incorrect visible world-object or collection-state restoration while duplicate reward prevention appears to work.

### 5.10 Session 2 general observation — Grab mechanic hypothesis

I have a theory about the puzzle problems.

Silver Palace has a Grab mechanic that allows players to lift and manipulate certain world objects.

On the private server, it appears that some objects that should be grabbable cannot be lifted. Some objects also appear to be missing entirely, such as the movable object in Wallborne Maze.

My hypothesis is that the private server may not have fully implemented the mechanism that determines which objects can be grabbed, initializes manipulable objects, or synchronizes their interaction state.

Please investigate whether this missing or incomplete system is responsible for multiple puzzle and object-interaction failures.

This is my observation and hypothesis as a player, not a confirmed technical root cause.

---

# PART B — CONSOLIDATED QA INTERPRETATION

## 6. Current real-client verified functionality

The following systems have demonstrated substantial working player-visible behavior across the two sessions:

- Startup and login.
- Resource initialization.
- Character creation.
- Hugin/Munin selection.
- Complete character appearance.
- Prologue.
- Initial boss.
- Temporary teams.
- Lorin recruitment.
- Partners tutorial.
- The Return.
- Early main-story progression.
- Mind Palace entry and investigation.
- Return to the city.
- Evidence Board Assistant.
- Evidence placement and removal.
- Deduction and conclusion.
- Case publication.
- Revelation tutorial recovery.
- Revelation banner availability.
- Tutorial reward delivery.
- Achievement reward claims.
- Character level upgrades.
- Character ascension.
- Motive equipment, upgrades, ascension, and refinement.
- Character attribute display.
- Constellation activation.
- World skill tree.
- Combat controls.
- Open-world monster encounters.
- Monster disappearance after defeat.
- Patrol cooldown and respawn.
- Treasure chest reward delivery.
- Collection rewards.
- Savepoints.
- Teleportation.
- Wind-road interactions.
- World clock and time adjustment.
- Acquaintances.
- Affinity gifts, EXP, level progression, invitations, and trust rewards.
- Assistant selection.
- Character interactions.
- Coffee minigame gameplay and scoring.
- NPC shops.
- Exchange shop.
- Mail.
- Profile.
- General account persistence.

Protect these working systems.

Do not interpret visible PASS results as proof of exact formula, packet, reward-distribution, or protocol parity.

## 7. Consolidated defect and investigation register

| ID | System | Priority | Current interpretation |
|---|---|---|---|
| QA-001 | Revelation tutorial | P0 | Recovery fixed and real-client verified |
| QA-002 | Revelation banners | P1 | Fixed and real-client verified |
| QA-003 | Side quest successors and reputation | P0 | Active progression concern |
| QA-004 | Dungeon enemy initialization | P0 | Active progression blocker |
| QA-005 | Partner Debut enemies | P1 | Confirmed missing enemies; possible shared dungeon dependency |
| QA-006 | Grab and object manipulation | P1 | New player observation and technical hypothesis |
| QA-007 | Wallborne Maze | P1 | Confirmed nonfunctional puzzle |
| QA-008 | Collection state after reconnect | P1 | Confirmed visual/state inconsistency |
| QA-009 | Exploration and region progress | P1 | Observed progression failure; exact formulas unverified |
| QA-010 | Expose progression | P1 | Observed failure; eligibility and contribution rules unverified |
| QA-011 | Urban Recollections | P1 | Access or discovery failure; root cause unconfirmed |
| QA-012 | Open-world battle rewards | P1 | No observed rewards; legitimate eligibility must be established |
| QA-013 | Craft/material conversion | P1 | Repeated player-visible failure |
| QA-014 | Gacha history and pity UI | P2 | Unresolved or unverified |
| QA-015 | Achievement popup timing | P2 | Confirmed player-visible inconsistency |
| QA-016 | Constellation red dot | P2 | Notification issue; activation works |
| QA-017 | Coffee rewards and stage progression | P2 | Pending verification, not confirmed broken |
| QA-018 | Tutorial reconciliation integrity | P1 | Crash safety and compensation policy require review |

The original 41 FAIL entries across both sessions must not be reported as 41 unique bugs.

Classify each finding as:

- Confirmed defect.
- Resolved defect.
- Dependent failure.
- Legitimately locked feature.
- Insufficient materials.
- Untested behavior.
- Incorrect QA expectation.
- Evidence-gated investigation.
- Player hypothesis.

---

# PART C — DEVELOPMENT MISSION

## 8. Preserve the complete testing evidence

Before implementing further changes:

1. Locate and preserve all tester5 Session 2 recordings.
2. Preserve client logs, server logs, recorder logs, HTTP logs, and relevant state files.
3. Create a protected checkpoint of tester5's current state.
4. Generate and verify a SHA-256 manifest.
5. Record the exact tested build and session timestamps.
6. Verify capture completeness and account attribution.
7. Preserve the existing Session 1 evidence and pre/post-Revelation reconciliation checkpoints.
8. Preserve tester1 through tester4 and their checkpoints.
9. Save the complete QA reports included in this instruction into durable project documentation.
10. Verify the working private-client deployment configuration.

Do not reset tester5.

Do not require another prologue playthrough.

Do not modify protected checkpoint contents.

## 9. Independently reconstruct the gameplay recordings

My responsibility is to play the game and record gameplay.

Your responsibility is to independently reconstruct what happened from the available recording evidence.

The QA reports are supplementary player observations, not a replacement for technical recording analysis.

Reconstruct both relevant sessions, particularly Session 2:

- Main-story progression.
- Case publication.
- Reputation gains.
- Side quest activation and completion.
- Character ascension.
- Acquaintances interactions.
- Affinity transactions.
- Dungeon selection and entry.
- Missing enemy encounters.
- Open-world battles.
- Expose-related activity.
- Region discovery.
- Chest and collection interactions.
- Object manipulation and Grab attempts.
- Urban Recollections-related interactions, if any.
- Coffee minigame completion.
- Material conversion attempts.
- Logout and reconnect.
- Reappearing world objects.

Identify relevant:

- Requests and responses.
- Task IDs, steps, and actions.
- Map and instance IDs.
- Object IDs.
- Encounter IDs.
- State transitions.
- Reward transactions.
- Missing or malformed notifications.
- Client-side exceptions.
- Persisted-state changes.

Correlate observations with the actual recording timeline.

Discover additional defects independently, even if they were not explicitly listed in the QA reports.

Do not ask me to manually explain every recorded action.

If an interaction generated no network request, distinguish a client-side rejection or local interaction failure from an unimplemented server handler.

---

## 10. P0 — Side quest and reputation progression

This is a primary Alpha blocker.

Tester4 previously encountered insufficient reputation progression and missing side quests.

Tester5 is a completely fresh account but now demonstrates similar symptoms:

- Reputation EXP increases.
- Reputation levels increase.
- Some reputation-gated main quests can be continued.
- Expected subsequent side quests do not appear.
- Available quests become insufficient for further reputation progression.

This does not yet establish that tester4 and tester5 share the same root cause.

### Investigation requirements

Determine tester5's exact current progression state:

- Active main quest.
- Current step and action.
- Reputation level.
- Reputation EXP.
- Required reputation threshold.
- Available side quests.
- Completed side quests.
- Unclaimed rewards.
- Missing successors.
- Authored prerequisites.
- Remaining legitimate progression opportunities.

Compare tester4 and tester5.

Investigate:

- Authored side quest definitions.
- Initial activation rules.
- Task acceptance conditions.
- Prerequisite evaluation.
- Successor graph traversal.
- Main-story dependencies.
- Case publication dependencies.
- Region dependencies.
- Exploration dependencies.
- Reputation and team-level conditions.
- Task completion events.
- Reward-triggered progression.
- Server-authoritative waits.
- Login reconciliation.
- Persistent completion ledgers.
- Task reward ledgers.
- Missing or incomplete authored datasets.

Review previous successor-closure implementations.

The previous official recording reconstruction found that initial side tasks were consistent with successor closure rather than unconditional activation of every root task.

Re-evaluate this conclusion against all available evidence and identify any additional activation mechanisms that were not implemented.

### Required implementation

Implement a reusable, evidence-backed side quest lifecycle.

Ensure legitimate quests become available when their actual prerequisites are met.

Ensure completed quests grant their authored rewards exactly once.

Ensure eligible successors are activated naturally.

Ensure reputation progression is sufficient when the player completes the legitimate available content.

Test current tester5 recovery on an isolated checkpoint clone.

Do not:

- Activate every side quest root indiscriminately.
- Grant artificial reputation EXP.
- Lower legitimate reputation requirements.
- Force-complete tasks.
- Fabricate missing quests.
- Add account-specific progression shortcuts.
- Reset tester5.

The acceptance criterion is natural progression through the authored gameplay graph.

---

## 11. P0 — Shared dungeon and instanced combat initialization

Previously, missing enemies were observed in Partner Debut trial dungeons.

Session 2 demonstrates a similar problem in the tested ordinary dungeon or Simulation encounter.

This potentially indicates a shared instanced-combat initialization gap rather than an isolated Partner Debut configuration defect.

### Required investigation

Identify the exact dungeon and encounter IDs from the recording.

Trace the complete lifecycle:

1. Dungeon selection.
2. Entry request.
3. Instance creation.
4. Map initialization.
5. Dungeon-specific configuration.
6. Team selection.
7. Temporary-team setup when applicable.
8. Encounter definitions.
9. Enemy definitions.
10. Enemy spawning.
11. Wave initialization.
12. Battle activation.
13. Victory and defeat.
14. Dungeon completion.
15. Reward eligibility.
16. Reward delivery.
17. Exit and host-world restoration.
18. Persistent dungeon state.

Compare:

- Working story battles.
- Working open-world encounters.
- Previously captured official dungeon encounters.
- Failing ordinary dungeons.
- Failing Partner Debut trials.
- Breakthrough encounters.

Identify the first missing or incorrect state transition.

Review authored:

- Dungeon definitions.
- Map definitions.
- Encounter configurations.
- Battle rows.
- Monster rows.
- Enemy groups.
- Wave definitions.
- Temporary-team definitions.
- Dungeon completion conditions.
- Reward definitions.

Investigate whether enemy initialization requires a shared lifecycle that is currently absent.

Review the previously reported Partner Debut enemy-row substitution involving row 42010 and sibling 42001.

Do not treat a cloned unrelated enemy row as proof of correct encounter implementation.

### Required implementation

Implement the legitimate encounter initialization lifecycle using reliable evidence.

Where supported, make the implementation reusable across ordinary dungeons, Simulation, breakthrough encounters, and Partner Debut.

Do not:

- Fabricate enemy definitions.
- Invent enemy statistics.
- Clone unrelated enemy rows merely to make something appear.
- Fabricate battle waves.
- Force dungeon completion.
- Grant unearned dungeon rewards.
- Bypass legitimate progression requirements.

If exact enemy data is missing, identify the precise missing dependency.

Continue implementing independently supported dungeon lifecycle components rather than repeatedly applying speculative encounter patches.

### Acceptance criteria

- Eligible dungeon entry succeeds.
- Legitimate enemies appear.
- Battle can be initiated.
- Victory and defeat are handled correctly.
- Completion state is recorded.
- Eligible rewards are delivered exactly once.
- Repeatable encounters remain repeatable.
- Breakthrough and world progression work when prerequisites are satisfied.
- Returning to the host world restores the correct state.

Real-client verification is mandatory.

---

## 12. P1 — Grab and shared world-object interaction architecture

This is a new investigation direction based on direct player observations.

Do not restrict the investigation to Wallborne Maze.

Determine whether multiple existing defects share an incomplete world-object initialization or manipulation system.

### Investigate the object lifecycle

- Static object definitions.
- Dynamic object definitions.
- Object templates.
- Object instance IDs.
- Map-specific object configuration.
- Object spawning.
- Object despawning.
- Parent and child relationships.
- Object visibility.
- Activation conditions.
- Interaction eligibility.
- Grabbable versus non-grabbable properties.
- Manipulation initialization.
- Physics initialization where relevant.
- Grab acquisition.
- Object movement.
- Object rotation.
- Object release.
- Object placement.
- Puzzle-specific state.
- Collection interaction state.
- Reset behavior.
- Persistence where appropriate.

### Determine client/server responsibilities

Establish:

- Which object properties are authored locally.
- Which object definitions are delivered by the server.
- Which interactions are entirely client-side.
- Which interactions require server participation.
- Which state changes require synchronization.
- Which objects are temporary.
- Which objects require persistent state.

Do not assume that every movable object shares the same protocol or persistence rules.

### Compare actual observations

Use the tester5 recordings and client logs to identify:

- Objects that were visible but could not be grabbed.
- Objects that were expected but absent.
- Grab attempts that generated network traffic.
- Grab attempts that generated no network traffic.
- Relevant client-side exceptions.
- Object configuration differences.
- Missing initialization responses.
- Missing or incorrect interaction-state transitions.

Compare against available official recordings and authorized local authored data.

### Required outcome

Produce an evidence-backed explanation of the Grab mechanic and its dependencies.

If sufficient evidence exists, implement the missing reusable object-interaction lifecycle.

Do not invent:

- Packet fields.
- Object IDs.
- Interaction flags.
- Physics properties.
- Object templates.
- Puzzle configurations.

If evidence is insufficient, document the exact missing dependency and the shortest targeted evidence-collection scenario needed.

Do not declare the player's Grab hypothesis confirmed without supporting evidence.

---

## 13. P1 — Wallborne Maze and other puzzles

Wallborne Maze remains nonfunctional.

Previous investigations focused on:

- Collection state.
- Board reset.
- Container state.
- Child objects.
- Movable-ball initialization.

The new Grab observation introduces another possible shared dependency.

Determine whether the actual Maze failure originates from:

- Missing dynamic-object initialization.
- Missing movable-object definitions.
- Incorrect object visibility.
- Incorrect interaction eligibility.
- Missing Grab lifecycle handling.
- Missing puzzle-specific configuration.
- Incorrect collection state.
- Incorrect parent-child relationships.
- Another independent dependency.

Review previous Maze investigations and relevant authored data.

Investigate other affected puzzle types where evidence is available.

Do not simply spawn a guessed ball or force the puzzle into a completed state.

The objective is correct puzzle initialization, legitimate manipulation, completion, reward delivery, and appropriate persistence.

If the Maze remains evidence-gated after investigating shared object systems, stop speculative patching and provide a precise targeted evidence requirement.

---

## 14. P1 — Collection and chest state after reconnect

New confirmed player observation:

Some treasure chests and other collectible objects in the city reappear after reconnecting even though they were previously opened or collected.

Interacting with these reappearing objects does not grant rewards again.

This indicates that duplicate reward prevention appears to work for the observed objects, but their visible world state is incorrect.

### Investigate independently

- Reward claim ledger.
- Collection completion ledger.
- Persistent collection status.
- Container state.
- Child-object state.
- Static collection definitions.
- Dynamic collection definitions.
- Login collection snapshots.
- Map-entry snapshots.
- Object deletion notifications.
- Object destruction notifications.
- Client-side object reconstruction.
- Legitimately resettable objects.
- Legitimately respawnable objects.

Determine whether the issue shares a dependency with Grab, dynamic objects, or puzzle initialization.

### Required implementation

Ensure completed non-repeatable objects remain correctly completed after reconnect and map transitions.

Preserve legitimate reset and respawn behavior.

Preserve existing reward deduplication.

Do not:

- Grant additional rewards to hide the visual inconsistency.
- Permanently delete legitimately respawnable objects.
- Globally suppress every completed object without considering authored behavior.

Add regression coverage using the actual observed tester5 object IDs and lifecycle where available.

Verify both reward state and visible object state.

---

## 15. P1 — Exploration, Expose, region progression, and Urban Recollections

The player observed:

- Chest rewards work.
- Collection rewards work.
- Open-world combat works.
- Defeated monsters disappear.
- Region discovery is accessible.
- Exploration progress does not appear to increase correctly.
- Expose does not appear to increase correctly.
- Urban Recollections could not be located or interacted with.

### Investigation

Determine the exact contribution rules for:

- Region discovery.
- Subregion discovery.
- Savepoint activation.
- Chest completion.
- Collection completion.
- Patrol victories.
- Expose activities.
- Wind-road unlocks.
- Puzzle completion.
- Urban Recollections.
- Other authored exploration activities.

Review relevant:

- Region progression definitions.
- Exploration formulas.
- Collection categories.
- Expose state.
- Progress counters.
- Reward thresholds.
- Unlock conditions.
- Notifications.
- Persistent state.

Previous investigation reported:

- `21201` derives only from discovered subregions.
- Sampled `20020` and `20024` responses were empty.
- Expose increments only on battle victory.
- Region percentage formulas remain unverified.

Validate these findings against the latest recordings and authored data.

Do not assume every chest, battle, or discovery contributes to every exploration counter.

### Urban Recollections

Determine:

- Actual player-facing name.
- Unlock requirements.
- Object locations.
- Object definitions.
- Observation interactions.
- Required initialization.
- EXP and level progression.
- Reward eligibility.
- Persistence.

Distinguish an actual missing implementation from a feature that is locked or has not yet been encountered.

Provide recognizable in-game instructions explaining where the player should go and what interaction to perform.

Do not fabricate exploration percentages or contribution formulas.

---

## 16. P1 — Open-world battle rewards

Both QA sessions reported no visible rewards or inventory gains after tested open-world victories.

However, the legitimate reward eligibility of those encounters has not been established.

Previous analysis found that the tested victory lifecycle emitted patrol kill/cooldown and collection-related updates without a corresponding reward grant path.

### Required investigation

Identify the exact:

- Encounter IDs.
- Monster IDs.
- Battle types.
- Victory results.
- Authored reward definitions.
- Reward eligibility conditions.
- Drop groups.
- Relevant official reward evidence.

Determine whether the tested encounters should legitimately grant:

- Items.
- Currency.
- Reputation EXP.
- Character EXP.
- Other rewards.

Investigate:

- Battle completion.
- Victory registration.
- Reward selection.
- Inventory grants.
- Wallet updates.
- EXP updates.
- Reward notifications.
- Duplicate prevention.
- Persistence.

Implement missing reward behavior only where supported by authored definitions or reliable evidence.

Do not assume every open-world battle must grant rewards.

Do not fabricate drops or reward quantities.

Preserve the currently working monster disappearance, cooldown, respawn, and collection unlock behavior.

---

## 17. P1 — Craft and material conversion

Material conversion failed in both QA sessions.

Previous Session 1 analysis did not identify corresponding Compose requests and reported that no Compose handler exists.

The previous investigation mentioned candidate commands:

- `22500/22501`
- `22510/22511`
- `20156/20157`

These are investigation leads, not confirmed mappings for the actual failed conversion.

### Required investigation

Analyze Session 2 and determine:

- Whether a conversion request was transmitted.
- Whether the client rejected the action locally.
- Whether the feature was legitimately locked.
- Whether required recipe definitions were missing.
- Whether inventory state was incorrect.
- Whether the relevant server handler was absent.
- Whether the client expected a missing initialization response.

Identify the actual recipe and conversion operation.

Review authored:

- Recipe definitions.
- Input materials.
- Conversion ratios.
- Output items.
- Currency costs.
- Unlock conditions.
- Transaction rules.

### Required implementation

Implement the legitimate conversion lifecycle where supported.

Ensure:

- Valid conversions consume the correct materials.
- Correct output items are granted.
- Currency costs are applied correctly.
- Failed conversions do not consume materials.
- Invalid requests do not mutate state.
- Successful conversions cannot duplicate output.
- Notifications and inventory updates are correct.
- State persists after reconnect.

Do not fabricate recipe definitions or conversion ratios.

---

## 18. P2 — Coffee rewards and stage progression

Coffee gameplay is now real-client verified:

- Café NPC appears.
- Interaction works.
- Minigame starts.
- Minigame completes.
- Score is recorded.
- Star rating is recorded.

The following remain pending:

- Reward delivery.
- Subsequent stage unlocks.
- Replay behavior.
- Rank rewards.

Inspect the latest recording and authored stage definitions.

Determine whether the completed stage should have granted rewards and unlocked subsequent content.

Implement independently supported missing reward and progression behavior.

Do not rewrite the working coffee gameplay unnecessarily.

Do not classify pending tests as confirmed defects.

---

## 19. P2 — Remaining Revelation, achievement, and notification issues

### Gacha history and pity UI

Previous analysis found no pull-history request in the available recordings.

Pity counters were reportedly present in fields 10, 11, 12, and 17, but their UI behavior remains unverified.

Investigate available authored definitions and existing recording evidence.

Implement only verified behavior.

Do not invent pity thresholds, probability distributions, or banner-specific rules.

Do not introduce real-money transactions.

### Achievement popup timing

Some achievement popups appear at incorrect times or for incorrect accomplishments.

Investigate actual achievement triggers and authored conditions.

Correct premature, unrelated, or duplicate notifications.

Preserve working achievement reward claims.

### Constellation red dot

Constellation activation works.

The remaining observed issue is the missing red dot notification.

Investigate the notification eligibility and emission lifecycle.

Do not unnecessarily rewrite the working constellation system.

These issues are secondary to natural progression and dungeon initialization.

---

## 20. P1 — Revelation reconciliation integrity review

The Revelation recovery has passed real-client testing.

Review the one-time reconciliation introduced in `1db1007`.

Determine:

- Whether the original incorrectly granted Motive `12036003` remains in tester5's inventory.
- Whether retaining it is an intentional compensation policy.
- Whether reconciliation markers and item grants are crash-safe.
- Whether the tutorial character can be granted twice if a crash occurs during persistence.
- Whether extra items can duplicate.
- Whether quest reward finalization remains idempotent.
- Whether partially persisted reconciliation can recover correctly.

Do not revoke existing player items without explicit approval.

Do not modify the working Revelation progression unnecessarily.

Add fault-injection or equivalent regression coverage where appropriate.

---

# PART D — MULTI-AGENT EXECUTION

## 21. Model allocation

DeepSeek remains the primary orchestrator and implementation model.

Use DeepSeek workers for:

- Recording reconstruction.
- Log analysis.
- Authored data extraction.
- Routine implementation.
- Regression preparation.
- Independent secondary investigations.
- Documentation.

A maximum of two Astra High delegations is authorized for this development session, subject to available quota.

Do not automatically consume both delegations if DeepSeek can resolve the investigations independently.

### Astra Worker 1 — Progression architecture specialist

Focus:

- Side quest lifecycle.
- Successor graph.
- Reputation progression.
- Authored prerequisites.
- Main-story dependencies.
- Case publication dependencies.
- Tester4 versus tester5 comparison.
- Persistent-state reconciliation.
- Natural early-to-mid-game progression.

Required output:

- Exact current tester5 progression blocker.
- Evidence-backed root-cause analysis.
- Identification of missing activation mechanisms.
- Reusable implementation recommendations.
- Safe account-recovery requirements.
- Regression test requirements.
- Remaining evidence gaps.

### Astra Worker 2 — World and instance architecture specialist

Focus:

- Shared dungeon encounter initialization.
- Missing dungeon enemies.
- Partner Debut dependencies.
- Ordinary dungeon and breakthrough dependencies.
- Dynamic world-object initialization.
- Grab and object manipulation.
- Wallborne Maze dependencies.
- Collection state reconstruction.

Prioritize dungeon initialization because it is a progression-critical blocker.

Determine whether the object-related failures share foundational dependencies.

Required output:

- First missing or incorrect dungeon initialization transition.
- Evidence-backed encounter lifecycle analysis.
- Required authored configuration dependencies.
- Grab and world-object architecture findings.
- Reusable implementation recommendations.
- Collection-state reconstruction findings.
- Regression requirements.
- Remaining evidence gaps.

### Worker coordination

Prepare focused evidence packages before delegation.

Assign clear ownership boundaries.

Avoid overlapping writes and conflicting modifications.

Prefer independent investigation and durable reports before integrating shared changes.

Require workers to save intermediate findings to durable files throughout their investigations.

Previous DeepSeek workers reached iteration caps before producing final reports. Do not allow useful investigation results to exist only in transient worker context.

DeepSeek must independently validate worker conclusions before integrating them.

Report actual model usage and delegation counts.

---

# PART E — IMPLEMENTATION AND VERIFICATION STRATEGY

## 22. Required execution order

### Phase 0 — Evidence preservation

- Preserve recordings and logs.
- Create tester5 checkpoint.
- Save both complete QA reports.
- Verify capture integrity.
- Reconstruct the latest gameplay timeline.
- Identify exact progression and encounter blockers.

### Phase 1 — Critical progression systems

- Resolve natural side quest and reputation progression.
- Resolve shared dungeon encounter initialization.
- Validate tester5 recovery on isolated checkpoint clones.

### Phase 2 — Shared world-object systems

- Investigate Grab and dynamic-object initialization.
- Implement evidence-supported shared object interactions.
- Correct collection and chest state after reconnect.
- Revisit Wallborne Maze using the newly established object lifecycle.

### Phase 3 — Exploration and economy

- Correct evidence-supported exploration and Expose progression.
- Investigate Urban Recollections.
- Implement legitimate battle rewards.
- Resolve Craft/material conversion.

### Phase 4 — Secondary findings

- Coffee rewards and stage progression.
- Revelation reconciliation integrity.
- Achievement popup timing.
- Constellation red dot.
- Gacha history and pity UI where supported.

### Phase 5 — Regression and deployment

- Run targeted tests.
- Run applicable full regression suites.
- Validate checkpoint recovery.
- Verify deployment configuration.
- Deploy the verified build.
- Prepare tester5 for real-client continuation.

Do not stop after resolving only the first blocker if other tasks remain independently solvable.

Do not repeatedly patch individual symptoms when a reusable foundational implementation is required.

Do not spend unlimited time on evidence-gated features.

When reliable evidence is insufficient:

1. Document the precise gap.
2. Record what has already been investigated.
3. Explain why the current evidence is insufficient.
4. Identify the shortest legitimate targeted evidence scenario needed.
5. Continue independently solvable work.

---

## 23. Protect existing working functionality

Preserve all real-client verified systems from both QA sessions.

Pay particular attention to:

- Startup and login.
- Prologue.
- Character creation.
- Temporary teams.
- Lorin recruitment.
- Partners tutorial.
- Revelation recovery.
- Revelation banners.
- Evidence Board.
- Mind Palace.
- Main-story progression.
- Character and Motive upgrades.
- Character ascension.
- Acquaintances.
- Affinity.
- Coffee gameplay.
- Open-world monster disappearance.
- Patrol cooldown and respawn.
- Chest rewards.
- Collection rewards.
- Teleportation.
- World clock.
- Shops.
- Mail.
- Inventory.
- Wallet state.
- Reward deduplication.
- General persistence.

Do not introduce regressions while fixing unrelated defects.

The objective is not to maximize the number of passing automated tests while leaving the actual game unplayable.

---

## 24. Tester5 account recovery

Tester5 must remain the primary real-client continuation account.

Do not create tester6 as a workaround.

Do not reset tester5.

Do not require another prologue playthrough.

Before applying any account reconciliation:

- Preserve the original state.
- Create an isolated checkpoint clone.
- Reproduce the actual issue.
- Implement reusable recovery logic.
- Verify the recovery against authored conditions.
- Verify reward deduplication.
- Verify persistence after reconnect.
- Verify recovery is idempotent.
- Document any persistent-state migration.

Only apply a live reconciliation after isolated verification.

Do not force-complete quests, grant artificial progression, or revoke player items without explicit approval.

---

## 25. Regression requirements

Add targeted regressions for each implemented fix.

Where evidence supports them, include:

### Progression

- Correct side quest activation.
- Correct successor traversal.
- Prerequisite enforcement.
- Reward delivery exactly once.
- Reputation progression.
- Tester5 checkpoint recovery.
- Tester4 comparison or recovery assessment.
- Reconnect idempotency.

### Dungeon lifecycle

- Valid dungeon entry.
- Correct instance initialization.
- Correct team setup.
- Legitimate enemy initialization.
- Victory and defeat handling.
- Completion eligibility.
- Reward deduplication.
- Repeatable encounters.
- Breakthrough progression.
- Host-world restoration.

### World objects

- Correct object initialization.
- Correct interaction eligibility.
- Parent-child relationships.
- Grab lifecycle where supported.
- Legitimate puzzle reset.
- Completed object state after reconnect.
- No duplicate collection rewards.
- Legitimate respawn behavior.

### Exploration and economy

- Correct authored progression contributions.
- Expose updates.
- Valid reward eligibility.
- Valid material conversion.
- Invalid conversion rejection.
- No material loss on failure.
- No duplicate outputs.
- Persistence.

### Integrity

- Interrupted transaction recovery.
- Reconciliation idempotency.
- Reward ledger consistency.
- Existing checkpoint integrity.
- Deployment configuration validation.

Run the applicable full regression suite in addition to targeted tests.

Distinguish synthetic tests, protocol replay tests, checkpoint-clone tests, and real-client verification.

---

## 26. Deployment safety

The previous Resource Error 103 incident deleted 1,102 private-client package files due to incomplete deployment configuration.

Do not repeat that failure.

Use the standardized deployment workflow.

Verify:

- Required environment variables.
- `TINSLEY_SAVED_DIR`.
- `TINSLEY_MANIFEST`.
- Correct private-client Saved directory.
- Correct manifest version.
- All 1,881 expected package files where the existing private manifest applies.
- Package backup availability.
- Resource integrity where supported.
- Fast-check cache handling.
- All 16 required gameplay datasets.
- Correct private-server and recorder architecture.
- Internal gate port 41000.
- Public recorder gate port 40000.
- HTTP resource service on 8080.
- Recorder HTTP service on 18080.
- Correct advertised endpoints.
- CONFIG PASS.
- RESOURCE CHECK PASS.
- PRESTART PASS.
- Runtime listener checks.

Do not allow an incomplete configuration to silently start.

Do not modify the official client installation.

Do not bypass resource integrity checks.

Do not return fake successful HTTP responses for missing resources.

Preserve the private-client package backup.

Do not begin unrelated Batch 6 or Batch 7 infrastructure projects.

---

# PART F — DOCUMENTATION AND FINAL DELIVERY

## 27. Gameplay terminology

Use verified player-facing terminology in future QA instructions.

Previously verified names include:

- Revelation / Revelations.
- Standard Repertoire.
- Limited-Time Repertoire.
- Standard Monologue.
- Limited-Time Monologue.
- Urban Recollections.
- Expose.
- High Peers.
- Partner Debut.
- Wallborne Maze.
- Motive.
- Talent.
- Simulation.
- Mind Shard Exchange.

Craft remains a candidate mapping for material conversion.

Constellation and Wind Road previously lacked verified localization strings.

Do not invent player-facing names.

Update the terminology reference when new evidence becomes available.

For features that are difficult to locate, provide:

- Actual displayed name.
- Menu location or world location.
- Unlock requirements.
- How to access the feature.
- Expected player interaction.
- Expected result.
- Current compatibility status.

This is particularly important for Urban Recollections and exploration-related systems.

---

## 28. Final consolidated development report

Provide one complete English report containing:

### Evidence and preservation

- Session 1 and Session 2 QA report storage locations.
- Recording bundle locations.
- Capture integrity results.
- Account attribution.
- Recording timestamps.
- Reconstructed gameplay timeline.
- Tester5 checkpoint integrity.
- Exact tested builds.

### Progression investigation

- Exact current tester5 main task and step.
- Reputation level and EXP.
- Available progression opportunities.
- Missing side quest activation mechanisms.
- Tester4 versus tester5 comparison.
- Confirmed root causes.
- Implemented progression fixes.
- Existing-account recovery results.

### Dungeon investigation

- Exact failing dungeon IDs.
- Exact failing encounter IDs.
- First missing initialization transition.
- Shared lifecycle findings.
- Enemy configuration dependencies.
- Implemented fixes.
- Remaining evidence gaps.

### World-object investigation

- Grab mechanic findings.
- Client-side versus server-side responsibilities.
- Dynamic-object initialization findings.
- Wallborne Maze dependencies.
- Collection-state reconstruction findings.
- Confirmed or rejected player hypotheses.
- Implemented fixes.
- Remaining evidence gaps.

### Secondary systems

- Exploration progression.
- Expose.
- Urban Recollections.
- Battle reward eligibility.
- Craft/material conversion.
- Coffee rewards and stage progression.
- Revelation reconciliation integrity.
- Remaining achievement and notification issues.

### QA disposition

For every consolidated QA issue, provide:

- Issue ID.
- Root cause.
- Evidence.
- Implementation status.
- Automated verification status.
- Real-client verification status.
- Remaining dependencies.

Do not claim that all 41 raw FAIL entries are resolved merely because some shared root causes were fixed.

### Technical delivery

- Changed files.
- Relevant commits.
- Generated dataset changes.
- Regression results.
- Full test-suite results.
- Worker reports.
- DeepSeek usage.
- Astra delegation usage.
- Exact deployed commit.
- Branch and push status.
- CONFIG status.
- RESOURCE CHECK status.
- PRESTART status.
- Runtime deployment status.

### Player continuation instructions

Provide a concise continuation checklist focused on:

- Tester5's current quest.
- Natural reputation progression.
- Newly repaired dungeon encounters.
- Newly repaired Grab or object interactions.
- Collection state after reconnect.
- Newly repaired exploration systems.
- Other newly implemented fixes.

Do not ask me to repeat previously verified prologue and early-game tests unless a specific regression makes that necessary.

Use recognizable in-game terminology.

---

## 29. Final operating constraints

- Do not access my official account.
- Do not interact with official services.
- Use existing authorized local data and recordings.
- Do not modify the official client.
- Do not bypass resource integrity checks.
- Do not fabricate gameplay data.
- Do not force progression.
- Do not introduce artificial rewards.
- Do not reset protected accounts.
- Do not perform speculative patches without supporting evidence.
- Do not confuse automated-test success with real-client compatibility.
- Do not stop halfway through independently solvable work.
- Do not expand into unrelated infrastructure projects.

The player should be able to progress naturally without requiring repeated developer intervention.

The final goal is a genuinely playable Alpha, not merely a server that accepts packets or passes synthetic tests.

Begin by preserving both QA reports and the latest tester5 recording, reconstruct the actual gameplay session, identify the exact progression and dungeon blockers, and proceed through the prioritized development phases.