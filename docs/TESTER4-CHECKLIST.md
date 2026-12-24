# Tester4 gameplay verification checklist

Environment: latest `tinsley-server` build on HTTP `8080` / internal gate `41000`,
recorder on `40000` forwarding to `41000` (HTTP auxiliary `18080`). Do not start a second
server. Existing tester1/tester2/tester3 accounts and recordings are preserved; use a fresh
login account for this session so the prologue and new mechanics are exercised cleanly.

## Core flow

1. Log in, finish the prologue, name the character and complete the boss encounter.
2. Confirm reputation level-up appears once, at the correct time (no duplicate popups on map load).
3. Obtain Lorin: confirm the tutorial unlocks, Partners is available before the Werewolf fight,
   Lorin can be added to the team and used in combat, and tutorial completion grants the
   Reactor Crystal.
4. Confirm inventory and rewards persist after logging out and back in.

## Mind Palace and investigation

5. Enter Mind Palace (`212001001001`) from the Case Files / Lost in Thoughts flow.
   - Confirm the temporary character/team appears (official temp character `1006001`, map team 6)
     instead of only the normal party.
   - Confirm investigation objectives `91001002..` are visible and advance naturally.
6. Complete the investigation and follow the exit prompts to return to the city.
   - Confirm the city loads normally (no black screen), the minimap shows discovered sub-regions,
     and the next main task step (`11002027`) is active.
7. Re-enter Mind Palace and leave **early** before finishing the investigation.
   - Confirm the main task rolls back to the map-entry/abandonment step (`11002006`) and the
     investigation objectives are still available on re-entry; nothing is skipped or auto-completed.

## Chests, collection and rewards

8. Open a fixed-drop chest and a container (e.g. a board/container with four children).
   - Confirm the container spawns all children, each child can be collected once, and the reward
     popup and bag/currency updates appear together.
   - Confirm collecting the same object again does not grant duplicate rewards.
9. Trigger a dynamic maze board if available (Wallbourne Maze); confirm children/balls spawn without
   Lua errors or a black/frozen view.
10. Check the bag and currency before/after; confirm changes survive a relog.

## Red dots

11. Check the main menu and panels after login: red dots should reflect real pending items
    (unclaimed mail, claimable sign-in/activity rewards, unclaimed level rewards, active tasks,
    new bag items, new characters).
12. Open/mark-read one panel, then close and reopen it: only the read dot disappears, and the others
    reflect their own real state. Do not expect permanently lit dots.

## Evidence to send back

- The client log (`SilverPalace/Saved/Logs/SilverPalace.log`).
- The recorder log created for this session under `data/logs/` (do not delete it).
- A short note of which step failed, what you clicked, and the approximate time.
