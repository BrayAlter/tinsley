# systems_net: cumulative sign gift claim requires purchase

## Finding

`systems_net::sign_gift_claim` (20852) granted cumulative sign-gift day rewards
for any account whose signed-in days covered the reward day, without checking
the `SignGiftState.purchased` entitlement. It therefore paid the day 1–3 gifts
(`12051001=1`, `12230001=3`, `21100001=1`, `11201002=3`, `770002=160`, `1=6000`)
to unpurchased accounts, and the only server field for purchase
(`SignGiftInfo.purchased`, field 5) was emitted but never enforced.

## Evidence

- The local decoded `cs_sign_gift.proto` schema:
  `SignGiftInfo.purchased = 5` (是否已购买); `SC_Sign_Gift_Deliver_Ntf` is the
  purchase-success delivery ("发货回调后推"), and
  `SC_Sign_Gift_Claim_Rsp.got_items` is the items actually granted.
- `recon/scripts_src/s_CSM_S_CumulativeSignGiftStore.lua:544-550` only treats a
  day as claimable when `state.PurchaseState == PURCHASED`; `:821-833`
  `GetClaimableDays` returns empty for unpurchased state; `:839-866`
  `RequestClaim` refuses to send 20852 unless purchased.
- `crates/tinsley-server/src/progression.rs:690-700` already persists
  `SignGiftState { purchased, purchase_time, total_days, claimed_days }`, and
  `systems_net::sign_gift_info` already emits `purchased` (field 5) and
  `purchase_time` (field 6).
- Authored reward rows are `data/gameplay.json`
  `p_cumulativesigngiftrewardtable` GiftID 1001 days 1–3; `20852` must not pay
  them before the purchase delivery.

## Fix

`sign_gift_claim` now rejects `!entry.purchased` with `result = 4` plus the
current `sign_gift_info` before computing/committing rewards. No state, bag,
roster or `ctx.extra` frames are written on rejection; a second attempt still
returns 4. Purchased accounts retain the one-click claim-to-current-days
behavior and its persisted `claimed_days` ledger.

## Test

`crates/tinsley-server/src/systems_net.rs` `#[cfg(test)] mod tests`:

- `unpurchased_sign_gift_claim_is_rejected_before_commit`: state with 3 signed
  days but no purchase returns result 4, no items/motives/frames, state and bag
  bytes unchanged, repeat still result 4.
- `purchased_sign_gift_claim_grants_once_and_persists`: purchased day-1 gift
  returns result 0 with `got_items` `12051001=1, 12230001=3`, persists
  `claimed_days=[1]`, repeat returns 4 without duplicating rewards.

Verified with `CARGO_TARGET_DIR=target/alpha-release cargo test -p tinsley-server systems_net::tests -- --nocapture`
(2 passed, 0 failed). A full workspace run at the same time compiled and ran
185 tests green; 2 unrelated `systems_extras::daily_rollover_tests` failures
belong to another worker's concurrently edited `systems_extras.rs`.
