# G4 Idempotency: Shop Purchase Retry Duplication

Scope: protocol-grounded idempotency for `CS_Shop_Buy` (10402) and other
non-repeatable gameplay mutations after a commit whose reply was lost.
Conclusion up front: **the wire protocol carries no client operation identity
for shop purchases (10402), store purchases (24053) or gacha draws (10720).**
A retried request is byte-identical to a legitimate second click, so the
server cannot safely deduplicate it. The only safe behaviour today is to leave
operation metadata unset for those commands, keep them out of any
payload-derived dedup scheme, and document the client/operator handling below.

A reusable, tested idempotency module (`crates/tinsley-server/src/idempotency.rs`)
is provided for commands that *do* carry a real client operation id, plus a
concrete gateway integration spec. It is **not** wired into 10402/24053/10720.

## 1. Wire protocol evidence

| Command | Proto message | Wire fields | Operation identity? |
|---|---|---|---|
| `CS_SHOP_BUY` = 10402 | `CS_Shop_Buy` — `recon/project_extract/SilverPalace/Content/Proto/cs/cs_shop.proto:48-52` | `int32 shop_id = 1; repeated ShopGoodsDesc goods = 2;` (`ShopGoodsDesc { uint32 id = 1; uint32 num = 2; }`, lines 40-44) | **None** |
| `CS_STORE_GOODS_BUY_REQ` = 24053 | `CS_Store_Goods_Buy_Req` — `.../Proto/cs/cs_store.proto:56-61` | `uint32 charge_type = 1; uint32 id = 2; uint32 num = 3;` | **None** |
| `CS_Do_Gacha_Req` = 10720 | `CS_Do_Gacha` — `.../Proto/cs/cs_gacha.proto:27-31` | `uint32 pool_id = 1; bool is_mult = 2; uint64 action_id = 3; // 行为ID,埋点使用` | **No** (analytics stamp, see below) |
| `CS_CHARGE_GOODS_ORDER` = 20300 | `CS_Charge_Goods_Order` — `.../Proto/cs/cs_charge.proto:38-46` | `... uint32 request_id = 6; // 客户端请求唯一ID` | Yes, but payment-order creation, not an item purchase, and process-local (see §4) |

Command ids: `recon/project_extract/SilverPalace/Content/Proto/comm/cmd_id.proto:168`
(10402), `:209` (10720), `:365` (20300), `:1108` (24053). A repository-wide
search of all protos for `request_id|seq|token|nonce|serial|uuid|operation`
finds `request_id` only in `cs_charge.proto`; `last_recv_seq`/`seq` only in
chat, and `sequence_id` only in `cs_player_region_progress.proto`; none on
shop/store/gacha.

### Envelope and transport

- App envelope (`crates/tinsley-server/src/proto.rs:4-6`, parser at `:249-262`,
  builder `:264-277`): field 1 is a header `{1: 1, 2: cmd, 3: 1}`, field 2 is
  the command body. There is no per-request id in the app envelope; unknown
  header fields are ignored by `parse_envelope` (it only reads header field 2).
- Transport frame sequence (`crates/tinsley-server/src/handshake.rs:13-28`,
  `:186-229`) is the AEAD nonce / anti-replay per-connection counter. The
  gateway initializes `tx_seq = 0`, `last_rx_seq = None` per connection
  (`crates/tinsley-server/src/gateway.rs:4416-4417`) and only warns when the
  incoming `seq` is non-increasing (`:4701-4706`). It restarts on reconnect, so
  the same retried operation after a lost reply arrives with a new `seq` (and
  possibly a new session key). **Not usable as operation identity.**
- Observed official captures confirm the body shape: e.g.
  `captures/mitm-1798130571-1.timeline.json` shows 10402 c2s bodies containing
  only `shop_id` and `goods[{id,num}]`.

### Client Lua / request builders

- `recon/scripts_src/s_Common_ShopMain.lua:212-216`:
  `local ShopGoods_BuyList = {shop_id = ShopID, goods = ShopItemList}` then
  `SendPak(CS_SHOP_BUY, ...)`. No id is added.
- `recon/scripts_src/s_CSM_S_StoreManager.lua:232-245`: builds the same
  `{shop_id, goods}` table for `CS_SHOP_BUY`. Note the store manager sends
  shop-buy traffic too, so the missing identity affects both entry points.
- `recon/scripts_src/s_CSM_S_CommonStoreBase.lua:353-358`: store goods buy body
  is `{charge_type = self.ChargeType, id = goodsID, num = num}` — no id.
- `recon/scripts_src/s_CSM_G_Gacha.lua:108-123`: gacha body is
  `{pool_id, is_mult, action_id = _SP.TrackSystem:GetActionID("Gacha") or 0}`.
  `TrackSystem:GetActionID` only returns the value last stored by
  `UpdateActionID` (`recon/scripts_src/g_TrackSystem.lua:252-260, 295-299`);
  no Lua call updates `"Gacha"` (only `GetActionID("Gacha")` exists), so the
  field is usually `0` and is explicitly commented `埋点使用` (analytics).
  Treating it as an id would merge distinct draws when it is 0 or stale.
- Payment flow (`recon/scripts_src/g_PaymentSystem.lua:27-33, 616-623`):
  `NewRequestId()` increments a Lua local starting at 0 (`nextRequestId = 0`)
  and wraps at `u32::MAX`; this is the only client-generated request id found.
  It is used for 20300 order creation only.

### Reconnect/retry behaviour in the client

`recon/scripts_src/s_Common_ShopMain.lua:77-83` (`OnEstablish`) re-sends only
`self.PendingShopRequest` (the 10400/10405 goods-list request set at lines
124-152), never a pending buy. There is no automatic buy retransmission in
Lua; the duplication scenario is a user re-click / harness retry after the
client reconnects, which sends a brand-new identical 10402 body. This matches
the G4 live result in `docs/operations/G4-LIVE-CONCURRENCY.md` D1 and test 8b:
after a committed purchase whose reply was lost, the retry charged again
(wallet 100000→98800→97600, bag ×1→×2, `shop_purchases["1"]` 1→2, rev 3→4).

## 2. Why payload hashing / sequence cannot substitute

- Hashing `{shop_id, goods}` would treat every legitimate repeat purchase of
  the same goods (`num=1` clicked twice) as a duplicate and drop the second
  purchase. That violates the "never dedup legitimate repeat clicks" rule.
- Transport `seq` resets per connection and is not present after reconnect.
- Envelope header has no sequence; the only constant extra fields are the
  version markers `{1, 1}`.
- Gacha `action_id` is analytics data (often 0), not unique per request.
- `CS_Shop_Buy` has no free-form client token; adding a new field is a
  protocol change on both client and server.

## 3. Existing server-side hooks (and their gaps)

- Store commit already has optional operation metadata:
  `G3WriteOptions { operation_kind, operation_key, request_hash,
  expected_revision }` (`crates/tinsley-store/src/g3.rs:20-29`), validated at
  `:1131-1160`, checked before applying state at `:2500-2528` (same
  key+hash → `idempotent_replay: true` with the original `result_revision`,
  does not write; same key with different hash → `StoreError::Conflict`), and
  inserted into `game.account_operations` at `:2568-2585`. Migration
  `crates/tinsley-store/migrations/0004_g3_gameplay.sql:209-226` defines the
  table and unique index `(account_id, operation_kind, operation_key)`.
- Server bridge: `crates/tinsley-server/src/g3.rs:720-751`
  `commit_boundary(envelope, options)` passes options through.
- **Current gap 1:** the gateway always passes
  `G3WriteOptions::default()` (`crates/tinsley-server/src/gateway.rs:4385`),
  so `account_operations` stays empty and no dedup happens.
- **Current gap 2:** the store replay path returns only the stored revision;
  it does not persist or replay the SC response bytes. A caller must keep the
  response for exact replay (see module) and must skip post-commit side effects
  such as the shop purchase counter increment at
  `crates/tinsley-server/src/gateway.rs:6313-6326` (`shop_purchases` is bumped
  outside `progression_net::handle`, after the handler reply).
- **Current gap 3:** `account_operations` has no TTL or cleanup job, and its
  unique index is permanent. Any operation key that can be reused later (e.g.
  a client process restart resetting `request_id` to 1) would collide forever
  unless rows are expired or keys are made restart-unique.
- **Current gap 4:** shop buy itself commits inside
  `progression_net::shop_buy` (`crates/tinsley-server/src/progression_net.rs:1911-2015`,
  commit at `:2001`), invoked through `progression_net::handle`
  (`gateway.rs:6310`). There is no request id to pass down. Store purchase
  (`24053`) is `systems_store.rs:366`; gacha (`10720`) is
  `systems_gacha.rs:119`.

Because of gap 1 and the missing 10402 field, no dedup key can be produced for
shop purchases without rejecting legitimate repeats.

## 4. Idempotency helper module (new)

File: `crates/tinsley-server/src/idempotency.rs` (registered with
`mod idempotency;` in `crates/tinsley-server/src/main.rs`). The module is
reusable and tested; **nothing in the gateway calls it yet**.

- Protocol identity extraction:
  `wire_operation_identity(cmd, body) -> Option<OperationIdentity>`.
  Returns `Some` **only** for `CS_Charge_Goods_Order` (20300) when field 6
  `request_id` is non-zero and fits `u32`: `operation_kind = "cmd:20300"`,
  `operation_key = request_id`. Returns `None` for 10402, 24053, 10720 and
  every other command. It deliberately ignores gacha `action_id`.
- Scope: `OperationScope { account, command }` (validated: non-empty account
  ≤128 chars, no control chars, command != 0); `OperationKey` adds the opaque
  operation key (non-empty, ≤256 visible ASCII chars, not `"0"`). Keys are
  therefore isolated per account and per command, matching the store's
  `(account_id, operation_kind, operation_key)` index.
- Request fingerprint: `request_hash(cmd, body)` = truncated BLAKE2b-512 (32
  bytes, server already depends on `blake2`), covering command id + body
  length + raw body. Used for conflict detection only.
- TTL/cleanup: `IdempotencyRegistry::new(ttl_ms, max_entries)`, defaults
  10 minutes / 4096 entries. Expired entries are removed on lookup and by
  `purge_expired(now_ms)`; capacity eviction removes the oldest completed
  entry. TTL must cover the client retry/reconnect window; a legitimate repeat
  purchase is never deduped because it gets no operation key (or, with a
  future client id, a new key).
- Replay/conflict semantics:
  - `lookup(key, hash, now_ms)` → `Fresh` (execute normally), `Replay(stored)`
    (same key+hash; return the exact stored `response_cmd`,
    `response_body`, `result_revision`; do not execute/commit/bump revision),
    or `Conflict` (same key, different payload).
  - `record(key, hash, response, now_ms)` → `Stored`, `AlreadyCompleted`
    (original response/revision preserved), or `Conflict` (never overwrites).
  - `forget(key)` for a failed commit before recording.
- Wall-clock helper `now_ms()`.

Test command and result:

```
cargo test -p tinsley-server --bin tinsley-server idempotency
```

10 tests, all pass: `shop_store_and_gacha_carry_no_operation_identity`,
`identical_shop_buy_bodies_are_not_collapsed_into_one_operation`,
`charge_order_request_id_is_a_valid_operation_identity`,
`replay_returns_exact_original_response_and_conflict_never_overwrites`,
`scope_is_isolated_by_account_and_command`,
`ttl_expiry_allows_fresh_retry_and_purges_entries`,
`capacity_evicts_oldest_entries`, `invalid_keys_and_scopes_are_rejected`,
`forget_removes_entry`, plus the pre-existing account_api test matched by the
filter.

## 5. Concrete gateway integration spec (not applied; gateway.rs owned elsewhere)

Apply only when a command has a real client operation id. For a future
protocol extension add e.g. `bytes client_op_id = 3` (or `uint64`) to
`CS_Shop_Buy`, `CS_Store_Goods_Buy_Req` and `CS_Do_Gacha` and update
`wire_operation_identity` accordingly. For 20300, the extractor already works.

1. In the app-command path, after session/account validation and before
   handler dispatch (shop buy dispatch is `gateway.rs:6310`; generic gameplay
   commit is `gateway.rs:4385`):
   ```rust
   let op = crate::idempotency::wire_operation_identity(env.cmd, env.body)
       .and_then(|id| {
           let scope = crate::idempotency::OperationScope::new(&account, env.cmd)?;
           let key = crate::idempotency::OperationKey::new(scope, id.operation_key)?;
           Some((key, id.operation_kind, crate::idempotency::request_hash(env.cmd, env.body)))
       });
   ```
2. If `op` is `None` (10402/24053/10720 today), run the existing path
   unchanged: no lookup, no record, no `G3WriteOptions` operation fields.
3. If `Some((key, kind, hash))`, call `registry.lookup(&key, &hash, now_ms())`:
   - `Replay(resp)`: send `proto::build_envelope(resp.response_cmd,
     &resp.response_body)` through the normal `seal_frame` reply path, skip
     `progression_net::handle`, skip `commit_boundary`, skip the
     `shop_purchases` increment at `gateway.rs:6313-6326`, and do not bump
     `state_rev`. Log `idempotent replay` with account/cmd/key only.
   - `Conflict`: do not execute; reply with a stable error result (or close if
     the handler owns reply format) and warn with account/cmd/key.
   - `Fresh`: execute the handler and commit with
     `G3WriteOptions { operation_kind: Some(kind), operation_key:
     Some(key.operation_key.clone()), request_hash: Some(hex(hash)),
     expected_revision: None }` at `gateway.rs:4385` /
     `g3.rs::commit_boundary`. After commit success, call
     `registry.record(key, hash, StoredResponse { response_cmd, response_body,
     result_revision: Some(result.revision.0) }, now_ms())`. Only record after
     a successful commit; if the commit returns `idempotent_replay: true`,
     replay the stored response if present, otherwise treat as replay/conflict
     per store result. On commit failure call `forget`.
4. Keep the registry per account/session and load/rebuild on reconnect if
   in-memory replay is required across sessions; otherwise use the store's
   `account_operations` row as the durable source of truth (requires the
   owning agent to extend the replay path to return/persist response bytes and
   add TTL cleanup).
5. The `shop_purchases` increment and task-progress propagation currently in
   `gateway.rs:6313-6326` must move inside the "Fresh + committed" branch or
   be skipped on replay; otherwise a replayed purchase still inflates quest
   progress and saves state outside the revision fence.

## 6. Limitation and safe handling strategy (today)

**Limitation (proved above):** after a 10402 commit succeeds but the 10403
reply is lost, the client cannot tell whether the purchase applied. Its only
retry is a fresh identical `{shop_id, goods}` request, indistinguishable from
an intentional second purchase. The server has no operation key on the wire and
`account_operations` is unused for gameplay. Deduplicating by body hash would
break legitimate repeat purchases, so it must not be done.

Safe handling:

- Server: accept 10402 as a new operation every time; do not add TTL dedup by
  body. Keep naturally idempotent claims (achievements 20452, mail claim,
  welcome mail) relying on state re-checks; they are already safe on retry
  (`docs/operations/G4-LIVE-CONCURRENCY.md` 4a/4b/8a/9).
- Client UX (needs client-side change, not server): disable the buy button
  while a buy request is in flight; on disconnect before 10403, do **not**
  auto-retry; show "purchase may have completed, check wallet/bag before
  retrying"; re-open shop via 10400/10405 to refresh balances and stock before
  allowing another click. The existing `OnEstablish` only resends the goods
  list (`s_Common_ShopMain.lua:77-83`), which is already safe and should stay
  that way.
- Operational correction: if 8b-style duplication is reported, reconcile from
  account state/`state_rev` history and `shop_purchases`, then issue a manual
  compensating refund/removal. Do not invent an automatic rollback; no
  operation row exists to key it on.
- Protocol fix (recommended): add an optional client-generated `client_op_id`
  to `CS_Shop_Buy`, `CS_Store_Goods_Buy_Req` and `CS_Do_Gacha`, persisted by
  the client across reconnect (not a per-process counter that resets to 1), and
  use `idempotency::wire_operation_identity` + `G3WriteOptions` operation
  metadata + `account_operations` so replay is durable across server restarts.
  Until that ships, the limitation above stands.
- Even `CS_Charge_Goods_Order.request_id` is process-local (`NewRequestId`
  starts at 1 each Lua init), so if 20300 is ever served it must use a bounded
  TTL and explicit conflict handling rather than an unbounded permanent unique
  index; a client restart could otherwise reuse key `1` with a different body.

## 7. Files changed

- New: `crates/tinsley-server/src/idempotency.rs` (module + unit tests).
- Modified: `crates/tinsley-server/src/main.rs` (one line `mod idempotency;`).
- New: `docs/operations/G4-IDEMPOTENCY.md` (this document).
- Not modified: `gateway.rs`, `g3.rs`, `progression_net.rs`,
  `systems_store.rs`, `systems_gacha.rs`.
