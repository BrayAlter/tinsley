# Tester5 gameplay verification checklist

Environment: latest `tinsley-server` build on HTTP `8080` / internal gate `41000`,
recorder on client-facing `40000` forwarding to `41000` (HTTP auxiliary `18080`).
Existing tester1 through tester4 accounts and recordings are preserved. Use a fresh login
account (tester5) for this session so the normal flow and Mind Palace can be verified cleanly.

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
