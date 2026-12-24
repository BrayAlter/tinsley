# Tester5 gameplay verification checklist

Environment: latest `tinsley-server` build on HTTP `8080` / internal gate `41000`,
recorder on client-facing `40000` forwarding to `41000` (HTTP auxiliary `18080`).
Existing tester1 through tester4 accounts and recordings are preserved. Use a fresh login
account (tester5) for this session so the normal flow and Mind Palace can be verified cleanly.
See `docs/GAMEPLAY-COMPATIBILITY-MATRIX.md` and `docs/DEVELOPMENT-ROADMAP.md` for the full
compatibility snapshot and next priorities.

## Mind Palace normal completion (highest priority)

1. Progress the main story normally until the quest NPC and Mind Palace entry are available.
2. Before entering, open the task panel and confirm the main quest step and any visible mind
   palace entry objective. Enter Mind Palace.
3. Immediately after the map loads (after the short intro scenario `20027` finishes), confirm:
   - the temporary character/team appears;
   - the investigation objectives actually appear and advance inside Mind Palace;
   - the objective tracker, map interaction objects, and NPC/puzzle interactions respond.
4. Complete the investigation steps normally, following prompts and using the interaction objects.
5. Leave through the intended exit only after the investigation completes. Confirm:
   - the return to the city loads normally without a black screen;
   - the main quest advances to the next step (`11002027`) and the NPC can be interacted with again.
6. Relog and confirm the completed steps and rewards persist.

## Early abandonment and legitimate recovery

7. Re-enter Mind Palace on a later step if still available, or use another fresh tester5 run that
   reaches the same entry. This time leave **before** finishing the investigation using the menu Exit.
8. Confirm immediately after returning to the city:
   - the main quest rolls back to the map-entry/abandonment step (`11002006`), not `11002009`;
   - the quest NPC interaction works again (dialog/objective responds);
   - the investigation objectives are available again on re-entry.
9. Re-enter Mind Palace normally and confirm objectives appear and can be completed. Do not expect
   any forced completion, skipped step, or automatic objective progress.

## First Motive reward and equipment tutorial (new fixes)

14. Continue past Mind Palace to step `11002018`. After interacting with the quest NPC, confirm:
   - a Motive reward popup/notification appears (item `12031001`, Motive menu available);
   - the Motive is visible in the Motive list and can be equipped on the main character;
   - unequip and re-equip work, and the state persists after relog.
15. If logging into tester4, confirm it receives the previously missed Motive on login without
   duplicating existing bag items, and can equip it normally.

## Temporary team combat stats (new fixes)

16. During the temporary team encounter after the Motive tutorial (team referencing `100120` /
   `100620`), confirm combat stats/damage are not level-1 flat values and the encounter feels
   normal. Report the team/character attributes if anything looks wrong; derived profiles for
   non-prologue teams are approximations pending capture confirmation.

## Time adjustment tutorial and lock (current blocker fix)

17. At the Time adjustment tutorial guide, open the Time menu and confirm the time slider is
   **not locked**. If it is still locked, record immediately.
18. Use the time adjustment feature to set time to approximately `1140` (19:00) when prompted.
   Confirm the time changes and the main quest advances from `11002033` -> `11002034` ->
   `11002028` -> `11002035`.
19. Relog and confirm the saved time persists and the Time menu remains unlocked.

## Previously passing systems (regression spot checks)

10. Prologue, naming, boss, reputation popup, Lorin tutorial/Partners/combat/Reactor Crystal.
11. Chest/container children, rewards, popup and bag updates, duplicate prevention, relog persistence.
12. Red dots reflect real claimable/pending state; marking one read clears only that dot.
13. Existing tester4-style saved account recovery: if you log into tester4, confirm it loads in the
    city on step `11002006` with the investigation available instead of staying stuck on `11002009`.

## Evidence to send back

- Client log at `SilverPalace/Saved/Logs/SilverPalace.log`.
- The new recorder file(s) under `data/logs/` and the server log.
- Which step failed, what was clicked, and the approximate time. Do not delete old recordings.
