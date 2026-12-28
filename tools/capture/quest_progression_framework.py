#!/usr/bin/env python3
"""Executable quest progression framework (isolated protocol-level simulation).

Runs real protocol sessions against the server with isolated seeded accounts
and legitimate gameplay events. Current reusable drivers:
  * client-driven actions (server_target_type 0)
  * reward/start actions (1, 15)
  * case unlock/clue grant/hide actions (7, 8, 35)
  * referenced-completed-task waits (20): the referenced task is seeded as an
    active side task with its authored task_type and finished through its own
    authored actions, which fires the real side-task finish event and lets the
    server advance the main task's type-20 wait. No completed_tasks forcing.
  * letter waits (41 reply / 50 read): when the authored Event=3 letter is
    delivered by an active task and the exact reply option is derivable from
    the authored p_letters/p_letter_replycontent tables, the driver sends a
    real 23005 reply or 23003 read at the wait step. Undelivered or ambiguous
    rows are deferred as not_drivable with the exact reason; no letter
    read/reply state is seeded. Automatic Event=3 trigger activation is limited
    to the explicit proved fixture mapping 21001/31150092/11010 (target task,
    letter id, unique authored trigger task 11010): the driver activates 11010
    at step 0 as an explicit completion-affecting side-task fixture
    (`pre_activated_event3_trigger_task`) and still requires the server's real
    23002 delivery; this is clearly labeled fixture-assisted, never natural or
    setup-only. No other target/letter pair activates a trigger automatically
    and planning never guesses the first of several playable trigger tasks.
  * world-time waits (26): only the explicitly end-to-end verified quest 31081
    (single type26 wait, target minute 1140, no letter wait) is driven by a real
    20012 CS_GameTime_Setup request placed in authored order at the wait step.
    No world_time value is seeded; the driver verifies the 20013 slip echo
    precedes the 10302 wait-action progress/step advance, the persisted clock
    equals the target with an anchor, and reconnect is idempotent. Every other
    type26 shape (including 11017 and tasks that also have a type41/50 letter
    wait, multiple type26 waits, or an invalid target) keeps the legacy seeded
    `pre_seeded_world_time_type26` path.
  * item hand-in waits (type2): only the explicitly end-to-end verified quest
    31015 is driven without the seeded inventory fixture. Every cost item of
    its single type2 hand-in action is granted earlier in the same authored
    sequence by a real type1 reward action reported via 10303. The driver
    verifies the grant 10212/10217 reward responses, the hand-in 10304
    acknowledgement and 10212 reason-31 spend frame, the 10302 step advance,
    the persisted empty cost-item bag, task finish, reconnect idempotence and
    empty seed items; every other type2/3 action keeps the legacy seeded
    `pre_seeded_inventory_type2_3` path.
  * fixture-assisted affinity chain for 41012: starts at task 11002 step 0 and
    traverses 11002 -> 11003 -> 41005 -> 41012 through authored actions, a real
    10720 pool 1001 single tutorial pull (character 1004), a real 10402 shop
    purchase, a real 23005 letter reply, type53 quota preparation at step
    41012003, the pre-gift type42 block, and a real 22306 gift. No completed
    tasks, roster, items, letters, shop purchases, world_time or affinity are
    seeded; task 11002's cost item 21100001 x1 is granted by the authored type1
    reward action 1100205900 through the live 10303/reward path and character
    1004 comes from the real tutorial pull (no seeded unlock item or roster).
    The chain is still fixture-assisted (not fixture-free): the start cursor is
    seeded, the two type20 referenced side tasks (91001, 91003) are active side
    tasks driven through authored actions, and 11003's authored case stage
    1002103 is staged finished (completion-affecting; it satisfies the type18
    wait without driving case evidence clues). No pointer handoff is used.

Per-run results emit actual fixture provenance (`fixture_writes`,
`fixture_provenance`, completion/setup kinds, `seeded_prerequisites`) recorded
at the seed/write sites, instead of a static natural-driver claim.

Quests whose authored actions need other subsystems (map transitions, case
stages, affinity, timers, ownership, shop/letter, dungeon-clear) are classified
not_drivable with the exact action/type reason. This is protocol-level
simulation, not real-client verification. Per-request replay reads default to
80 ms; --replay-wait-ms selects a bounded wait (300-350 ms for isolated retests).
"""
from __future__ import annotations
import argparse, collections, copy, json, sys, time, os, uuid, tempfile
from pathlib import Path
HERE=Path(__file__).resolve().parent; ROOT=HERE.parents[1]; sys.path.insert(0,str(HERE))
import test_integrated_gameplay as base
from test_server_waits import Replay, cleanup_account
import g4_db_mode as dbmode

fv,fb=base.fv,base.fb
DRIVER_TYPES={0,1,2,3,6,7,8,15,17,18,20,26,28,31,34,35,36,41,50,52,54}
MAP_TYPES={4,44,46}
LETTER_WAIT_TYPES={41,50}
# Reconnect login advances the persisted world clock by elapsed real time
# (15x game speed: one game minute per four real seconds). A type26-driven row
# must stay within this forward window of its authored target after reconnect.
WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES=30
# Explicit end-to-end verified allowlist for retiring the seeded world_time
# fixture. Everything else with a type26 action keeps the legacy seed write.
ORDERED_WORLD_TIME_TASKS=frozenset({'31081'})
# Explicit end-to-end verified allowlist for retiring the seeded inventory
# fixture with ordered real type1 grants and a real type2 hand-in report.
# Everything else with type2/3 actions keeps the legacy seed write.
ORDERED_ITEM_HANDIN_TASKS=frozenset({'31015'})
# Bounded per-request replay read wait. The default preserves the historical
# 80 ms baseline for full sweeps; isolated retests use 300-350 ms to capture
# legitimately delayed server replies without widening the wait unboundedly.
DEFAULT_REPLAY_WAIT_MS=80
MIN_REPLAY_WAIT_MS=20
MAX_REPLAY_WAIT_MS=1000

# Fixture kinds mirror tools/capture/quest_verification_audit.py.
EVENT3_TRIGGER_FIXTURE_KIND = 'pre_activated_event3_trigger_task'
# Explicit, authored mapping of Event=3 letter-wait trigger fixtures. Key is
# (owner task id, letter id); value is the single trigger task proved from the
# authored TriggerIntArgs. Planning never guesses the first playable trigger
# from a multi-trigger list: only this exact proved mapping may be activated.
PROVED_EVENT3_TRIGGER_FIXTURES = {
    ('21001', 31150092): '11010',
}
# Activating the authored Event=3 trigger task manufactures the letter-delivery
# prerequisite; it is always completion-affecting, never setup-only/natural.
COMPLETION_FIXTURE_KINDS = {
    'pre_seeded_completed_task_type54',
    'pre_owned_clue_type17',
    'pre_finished_case_stage_type18',
    'pre_finished_case_stage_type36',
    'pre_current_case_stage_type34',
    'auto_granted_stage_clue_type34',
    'pre_seeded_inventory_type2_3',
    'pre_seeded_team_level_type6',
    'pre_seeded_letter_reply_type41',
    'pre_seeded_shop_purchase_type52',
    'pre_seeded_world_time_type26',
    EVENT3_TRIGGER_FIXTURE_KIND,
}
SETUP_FIXTURE_KINDS = {
    'map_position_override_type31',
    'active_side_task_activation',
    'main_task_as_side',
}
# The old provisional step-entry Lorin unlock (item 11041004 granted at 11002
# step entry) has been removed from the server. Task 11002's type3 ownership
# wait is now satisfied by the real first-Revelation tutorial pull below.
TUTORIAL_TASK = '11002'
TUTORIAL_POOL_ID = 1001
TUTORIAL_COST_ITEM = 21100001
TUTORIAL_COST_COUNT = 1
TUTORIAL_WAIT_ITEM = 11041004
TUTORIAL_REWARD_CHARACTER = 1004
# Captured request action_id is opaque correlation data; use the same
# synthetic opaque value as the focused tutorial tests, never validate it.
TUTORIAL_PULL_ACTION_ID = 1798120000000


def _fixture_write(kind, completion_affecting, detail, action_id=None, file=None):
    return {
        'kind': kind,
        'completion_affecting': bool(completion_affecting),
        'action_id': None if action_id is None else str(action_id),
        'detail': detail,
        'file': file,
    }


def _build_provenance(acct, files_written, baseline_defaults, fixture_writes, warnings=None):
    completion_kinds = sorted({w['kind'] for w in fixture_writes if w['completion_affecting']})
    setup_kinds = sorted({w['kind'] for w in fixture_writes if not w['completion_affecting']})
    return {
        'schema_version': 1,
        'account': acct,
        'isolation': {
            'files_written': list(files_written),
            'merge_behavior': 'state files replaced, not merged',
        },
        'baseline_defaults': baseline_defaults,
        'fixture_writes': list(fixture_writes),
        'completion_fixture_kinds': completion_kinds,
        'setup_fixture_kinds': setup_kinds,
        'completion_affecting': bool(completion_kinds),
        'setup_only': bool(setup_kinds) and not completion_kinds,
        'warnings': list(warnings or []),
    }


def _fixture_key(write):
    kind = write['kind']
    detail = write.get('detail') or {}
    if kind == 'pre_seeded_completed_task_type54':
        return str(detail.get('task_id'))
    if kind in ('pre_owned_clue_type17', 'auto_granted_stage_clue_type34'):
        return f"clue:{detail.get('clue_id')}"
    if kind in ('pre_finished_case_stage_type18', 'pre_finished_case_stage_type36',
                'pre_current_case_stage_type34'):
        return f"case_stage:{detail.get('stage_id')}"
    if kind == 'pre_seeded_inventory_type2_3':
        return f"item:{detail.get('item_id')}x{detail.get('count')}"
    if kind == 'pre_seeded_team_level_type6':
        return f"team_level:{detail.get('team_level')}"
    if kind == 'pre_seeded_letter_reply_type41':
        return f"letter_reply:{detail.get('letter_id')}:{detail.get('option_id')}"
    if kind == 'pre_seeded_shop_purchase_type52':
        return f"shop_purchase:{detail.get('shop_id')}"
    if kind == 'pre_seeded_world_time_type26':
        return f"world_time:{detail.get('world_time')}"
    if kind == 'map_position_override_type31':
        return f"map_override:{detail.get('map_id')}"
    if kind == 'active_side_task_activation':
        return f"side_task:{detail.get('task_id')}"
    if kind == 'main_task_as_side':
        return f"main_as_side:{detail.get('task_id')}"
    if kind == EVENT3_TRIGGER_FIXTURE_KIND:
        return f"event3_trigger_task:{detail.get('task_id')}"
    return kind


def _fixture_classification(provenance):
    writes = provenance.get('fixture_writes') or []
    completion = [w for w in writes if w.get('completion_affecting')]
    return {
        'verification_category': 'seeded_prerequisite' if completion else 'natural_driver',
        'seeded_prerequisites': sorted({_fixture_key(w) for w in completion}),
        'fixture_assisted': bool(completion),
        'completion_fixture_kinds': sorted({w['kind'] for w in completion}),
        'setup_fixture_kinds': sorted({w['kind'] for w in writes if not w.get('completion_affecting')}),
    }


def _fixture_notes(provenance):
    writes = provenance.get('fixture_writes') or []
    def fmt(w):
        bits = [w['kind']]
        if w.get('action_id') is not None:
            bits.append(f"action {w['action_id']}")
        bits.append(json.dumps(w.get('detail') or {}, sort_keys=True))
        bits.append('completion-affecting' if w.get('completion_affecting') else 'setup-only')
        return ' '.join(bits)
    completion = [fmt(w) for w in writes if w.get('completion_affecting')]
    setup = [fmt(w) for w in writes if not w.get('completion_affecting')]
    notes = [
        'completion-affecting fixtures: ' + ('; '.join(completion) if completion else 'none'),
        'setup-only fixtures: ' + ('; '.join(setup) if setup else 'none'),
    ]
    baseline = provenance.get('baseline_defaults') or {}
    if baseline:
        notes.append('baseline: ' + json.dumps(baseline, sort_keys=True))
    return ' | '.join(notes)


def _provisional_entries(task_ids):
    # 11002/41012 now use the real tutorial gacha pull; no provisional
    # compatibility metadata is emitted for current runs.
    return []


def chosen_actions(tid, tasks, steps, acts):
 seq=[]; problem=None
 for sid in tasks[str(tid)].get('steps',[]):
  st=steps.get(str(sid))
  if not st: problem=f'missing step {sid}'; break
  aids=st.get('actions',[])
  if not aids: problem=f'step {sid} has no actions'; break
  nec=[x for x in aids if acts.get(str(x),{}).get('necessary')]
  chosen=nec if nec else list(aids)
  for aid in chosen:
   ad=acts.get(str(aid))
   if not ad: problem=f'missing action {aid}'; break
   seq.append((str(aid),ad))
  if problem: break
 return seq,problem

def _world_time_target(ad):
 """Parse one type26 action's authored target minute (mod 1440 must be 1..1439)."""
 p1=(ad.get('server_param1') or '').strip()
 if not p1.isdigit():
  return None,f'non-numeric server_param1 {p1!r}'
 target=int(p1)%1440
 if target==0:
  return None,f'invalid target minute {p1!r}'
 return target,None


def plan_world_time_events(tid, seq, side_specs, seed_actions, letter_plans=None):
 """Plan ordered real 20012 requests for the validated single-wait shape.

 Returns (plan, has_type26, fallback_reason). plan maps action id string to
 {action_id, owner, role, target_minute, request_cmd}. It is populated only when
 the owning task is in ORDERED_WORLD_TIME_TASKS (currently only the
 end-to-end verified quest 31081), the driven main/side sequences contain
 exactly one type26 wait with a valid target minute, no type41/50 letter wait
 is present, and every type26 action in the seed action set is that driven
 wait. Any other shape keeps the legacy
 seeded `pre_seeded_world_time_type26` path (has_type26 reports whether any
 type26 action was present).
 """
 seed_t26=[str(aid) for aid,ad in seed_actions if int(ad.get('server_target_type') or 0)==26]
 if not seed_t26:
  return {},False,None
 if letter_plans:
  return {},True,'type26 wait combined with a letter wait keeps the legacy seeded world_time path'
 waits=[]
 for aid,ad in seq:
  if int(ad.get('server_target_type') or 0)==26:
   waits.append((str(aid),str(tid),'main',ad))
 for p,_pt,pseq in side_specs:
  for aid,ad in pseq:
   if int(ad.get('server_target_type') or 0)==26:
    waits.append((str(aid),str(p),'side',ad))
 if len(waits)!=1:
  return {},True,f'expected exactly one type26 wait in driven sequences, found {len(waits)}'
 aid,owner,role,ad=waits[0]
 if set(seed_t26)!={aid}:
  return {},True,f'type26 action(s) {sorted(set(seed_t26))} include non-driven actions'
 if str(owner) not in ORDERED_WORLD_TIME_TASKS:
  return {},True,(f'task {owner} is not an explicitly verified ordered 20012 case '
                  f'{sorted(ORDERED_WORLD_TIME_TASKS)}; keeping legacy seeded world_time path')
 target,err=_world_time_target(ad)
 if err:
  return {},True,f'type26 action {aid}: {err}'
 plan={aid:{'action_id':aid,'owner':owner,'role':role,
            'target_minute':target,'request_cmd':20012}}
 return plan,True,None


def _parse_item_cost(param):
 """Strict 'itemId#count|...' parser mirroring server item_spend::parse_cost."""
 raw=str(param or '').strip()
 if not raw:
  return None,'empty item cost'
 total=collections.OrderedDict()
 for part in raw.split('|'):
  part=part.strip()
  if not part: continue
  if part.count('#')!=1:
   return None,f'malformed item pair {part!r}'
  iid_s,cnt_s=part.split('#',1)
  iid_s=iid_s.strip(); cnt_s=cnt_s.strip()
  if not iid_s.isdigit() or not cnt_s.isdigit():
   return None,f'malformed item pair {part!r}'
  iid=int(iid_s); cnt=int(cnt_s)
  if iid==0 or cnt==0:
   return None,f'zero item pair {part!r}'
  total[iid]=total.get(iid,0)+cnt
 if not total:
  return None,'empty item cost'
 return sorted(total.items()),None


def _parse_task_reward_items(param):
 """Strict type1 authored reward list ('itemId#count' separated by |;,)."""
 raw=str(param or '').strip()
 if not raw:
  return [],None
 out=[]
 for part in raw.replace(';','|').replace(',','|').split('|'):
  part=part.strip()
  if not part: continue
  bits=part.split('#')
  if len(bits)>2:
   return [],f'malformed reward pair {part!r}'
  iid_s=bits[0].strip(); cnt_s=bits[1].strip() if len(bits)==2 else '1'
  if not iid_s.isdigit() or not cnt_s.isdigit():
   return [],f'malformed reward pair {part!r}'
  iid=int(iid_s); cnt=int(cnt_s)
  if iid==0 or cnt==0:
   return [],f'zero reward pair {part!r}'
  out.append((iid,cnt))
 return out,None


def load_progression_item_use_types(data_dir):
 """Load authored item use_type map from progression.json (fail-soft empty)."""
 out={}
 try:
  prog=json.loads((Path(data_dir)/'progression.json').read_text())
  items=prog.get('items') if isinstance(prog,dict) else None
  if not isinstance(items,dict):
   return out
  for k,v in items.items():
   if not isinstance(v,dict):
    continue
   try:
    iid=int(v.get('id',k)); ut=int(v.get('use_type') or 0)
   except Exception:
    continue
   out[iid]=ut
 except Exception:
  pass
 return out


def plan_item_handin_events(tid, seq, side_specs, seed_actions, item_use_types=None):
 """Plan retirement of the seeded inventory fixture for one verified hand-in.

 Returns (plan, has_item_seed_action, fallback_reason). plan maps the single
 driven type2 hand-in action id to {action_id, owner, role, request_cmd, cost,
 grants}; it is populated only when the owning task is in
 ORDERED_ITEM_HANDIN_TASKS (currently only the end-to-end verified task 31015),
 the task has exactly one driven type2 hand-in, every type2/3 action in the
 seed set is that hand-in, the cost is a valid non-empty item list of bag-owned
 items, and every cost component is granted earlier in the same authored
 sequence by real type1 reward actions with exact counts. Any other shape keeps
 the legacy seeded `pre_seeded_inventory_type2_3` path.
 """
 seed_item=[(str(aid),ad) for aid,ad in seed_actions
            if int(ad.get('server_target_type') or 0) in (2,3)]
 if not seed_item:
  return {},False,None
 if any(int(ad.get('server_target_type') or 0)==3 for _,ad in seed_item):
  return {},True,'type3 ownership waits keep the legacy seeded inventory path'
 driven=[]
 for aid,ad in seq:
  driven.append((str(aid),str(tid),'main',ad))
 for p,_pt,pseq in side_specs:
  for aid,ad in pseq:
   driven.append((str(aid),str(p),'side',ad))
 handins=[(aid,owner,role,ad) for aid,owner,role,ad in driven
          if int(ad.get('server_target_type') or 0)==2]
 if len(handins)!=1:
  return {},True,f'expected exactly one type2 hand-in in driven sequences, found {len(handins)}'
 aid,owner,role,ad=handins[0]
 if {a for a,_ in seed_item}!={aid}:
  return {},True,f'item action(s) {sorted({a for a,_ in seed_item})} include non-driven/extra hand-in actions'
 if str(owner) not in ORDERED_ITEM_HANDIN_TASKS:
  return {},True,(f'task {owner} is not an explicitly verified ordered type1-grant/type2-handin case '
                  f'{sorted(ORDERED_ITEM_HANDIN_TASKS)}; keeping legacy seeded inventory path')
 if 2 in AUTO_WAIT_TYPES or 2 in SIDE_AUTO_TYPES:
  return {},True,'type2 hand-in action is auto-waited by the driver'
 cost,err=_parse_item_cost(ad.get('server_param1'))
 if err:
  return {},True,f'hand-in action {aid}: {err}'
 if not isinstance(item_use_types,dict) or not item_use_types:
  return {},True,f'hand-in action {aid}: progression item table unavailable for use_type validation'
 for iid,_cnt in cost:
  if iid not in item_use_types:
   return {},True,f'hand-in action {aid}: item {iid} missing from progression items'
  ut=item_use_types[iid]
  if ut in (6,7,9,10,13):
   return {},True,f'hand-in action {aid}: item {iid} use_type {ut} is not bag-owned'
 if role=='main':
  owner_seq=[(str(a),d) for a,d in seq]
 else:
  owner_seq=None
  for p,_pt,pseq in side_specs:
   if str(p)==str(owner):
    owner_seq=[(str(a),d) for a,d in pseq]
    break
 if not owner_seq:
  return {},True,f'hand-in action {aid}: owner sequence not found'
 hidx=next((i for i,(a,_d) in enumerate(owner_seq) if a==aid),None)
 if hidx is None:
  return {},True,f'hand-in action {aid}: missing from owner sequence'
 if 1 in AUTO_WAIT_TYPES or 1 in SIDE_AUTO_TYPES:
  return {},True,'type1 grant actions are auto-waited by the driver'
 cost_map=dict(cost)
 granted={iid:0 for iid in cost_map}
 grants=[]
 for gaid,gad in owner_seq[:hidx]:
  if int(gad.get('server_target_type') or 0)!=1:
   continue
  items,gerr=_parse_task_reward_items(gad.get('server_param1'))
  if gerr:
   return {},True,f'grant action {gaid}: {gerr}'
  relevant=[]
  for iid,cnt in items:
   if iid not in cost_map:
    return {},True,f'grant action {gaid}: grants item {iid} not in hand-in cost {sorted(cost_map)}'
   granted[iid]=granted.get(iid,0)+cnt
   relevant.append([iid,cnt])
  if relevant:
   grants.append({'action_id':gaid,'items':relevant})
 if not grants:
  return {},True,f'hand-in action {aid}: no earlier type1 grant actions in owner sequence'
 for iid,need in cost_map.items():
  if granted.get(iid,0)!=need:
   return {},True,(f'hand-in action {aid}: item {iid} needs {need} but earlier type1 grants '
                   f'provide {granted.get(iid,0)}')
 plan={aid:{'action_id':aid,'owner':owner,'role':role,'request_cmd':10303,
            'cost':[[iid,cnt] for iid,cnt in cost],
            'grants':grants}}
 return plan,True,None


def plan_tutorial_pull(tid, seq, tasks, steps, acts):
    """Plan the real first-Revelation tutorial pull for task 11002.

    Evidence: official capture mitm-1797997335-1 (docs/TUTORIAL-GACHA-
    CONFORMANCE.md, docs/TUTORIAL-RECRUITMENT-NEXT-SLICE.md) shows action
    1100205900 (type1 reward) granting 21100001 x1 via 10303/10212 reason 10
    + 10217 source 10 immediately before 11002 enters step 11002061, and the
    client's 10720 {pool_id:1001} single pull triggers 1004 newcomer plus
    11002 FINISH/11003 start in the same burst. The cost item is therefore
    obtained through the authored real reward action, never seeded.

    Returns (plan, problem). plan is None for tasks other than 11002; a
    non-None problem means the task has the tutorial wait shape but is not
    safely drivable, so callers fail closed instead of falling back to a
    seeded 11041004 item or completing 11002 artificially.
    """
    if str(tid) != TUTORIAL_TASK:
        return None, None
    waits = []
    cost_grants = []
    for aid, ad in seq:
        st = int(ad.get('server_target_type') or 0)
        p1 = (ad.get('server_param1') or '').strip()
        p2 = (ad.get('server_param2') or '').strip()
        if st == 3:
            if not p1.isdigit() or int(p1) != TUTORIAL_WAIT_ITEM:
                return None, f'tutorial task {tid}: type3 action {aid} waits on item {p1!r}, expected {TUTORIAL_WAIT_ITEM}'
            if p2 and (not p2.isdigit() or int(p2) != 1):
                return None, f'tutorial task {tid}: type3 action {aid} has unexpected count p2={p2!r}'
            waits.append(str(aid))
        if st == 1:
            items, err = _parse_task_reward_items(p1)
            if err:
                return None, f'tutorial task {tid}: type1 action {aid}: {err}'
            for iid, cnt in items:
                if iid == TUTORIAL_COST_ITEM:
                    cost_grants.append((str(aid), cnt))
    if len(waits) != 1:
        return None, f'tutorial task {tid}: expected exactly one type3 ownership wait, found {waits}'
    wait_aid = waits[0]
    if not cost_grants:
        return None, (f'tutorial task {tid}: no earlier type1 reward action grants cost item '
                      f'{TUTORIAL_COST_ITEM} x{TUTORIAL_COST_COUNT}')
    grant_aid, grant_cnt = cost_grants[0]
    if grant_cnt != TUTORIAL_COST_COUNT:
        return None, (f'tutorial task {tid}: type1 action {grant_aid} grants cost item '
                      f'{TUTORIAL_COST_ITEM} x{grant_cnt}, expected x{TUTORIAL_COST_COUNT}')
    seq_ids = [str(a) for a, _ in seq]
    if seq_ids.index(grant_aid) >= seq_ids.index(wait_aid):
        return None, f'tutorial task {tid}: cost grant action {grant_aid} is not before wait action {wait_aid}'
    return {
        'owner': str(tid),
        'wait_action': wait_aid,
        'grant_action': grant_aid,
        'pool_id': TUTORIAL_POOL_ID,
        'request_cmd': 10720,
        'request_action_id': TUTORIAL_PULL_ACTION_ID,
        'cost': [TUTORIAL_COST_ITEM, TUTORIAL_COST_COUNT],
        'wait_item': TUTORIAL_WAIT_ITEM,
        'reward_character': TUTORIAL_REWARD_CHARACTER,
        'provenance': (
            'real 10720 pool 1001 single pull after authored type1 action '
            f'{grant_aid} grants cost item {TUTORIAL_COST_ITEM} x{TUTORIAL_COST_COUNT} '
            'via the live 10303/reward path; no seeded cost item, unlock item or roster'
        ),
    }, None


def _with_tutorial_pull(reqs, meta, plan, owner):
    """Insert the real 10720 pull immediately after the cost-grant 10303 row."""
    if not plan:
        return reqs, meta, False
    grant = str(plan['grant_action'])
    out_reqs = []
    out_meta = []
    inserted = False
    for req, m in zip(reqs, meta):
        out_reqs.append(req)
        out_meta.append(m)
        if (not inserted and req[0] == 10303 and len(m) >= 3
                and str(m[2]) == grant and m[0] in ('main', 'side')):
            out_reqs.append((10720, fv(1, int(plan['pool_id'])) + fv(3, int(plan['request_action_id']))))
            out_meta.append(('tutorial_pull', str(owner), str(plan['wait_action'])))
            inserted = True
    return out_reqs, out_meta, inserted


def _tutorial_precious_items(row):
    out = []
    for c, b in row.get('decoded', []):
        if c != 10206:
            continue
        f = base.parse_fields(b)
        src = base.get_var_from(f, 1)
        for fn, wt, v in f:
            if fn != 2 or wt != 2:
                continue
            e = base.parse_fields(v)
            entry = {
                'item_id': base.get_var_from(e, 1) or 0,
                'is_new': bool(base.get_var_from(e, 2) or 0),
                'extras': [],
            }
            for en, ewt, ev in e:
                if en == 4 and ewt == 2:
                    cf = base.parse_fields(ev)
                    entry['extras'].append([
                        base.get_var_from(cf, 1) or 0,
                        base.get_var_from(cf, 2) or 0,
                    ])
            out.append({'source': src, 'entry': entry})
    return out


def _tutorial_pull_evidence(plan, rows, L, pr, prg, roster, seed_items):
    """Validate the real 11002 tutorial grant/pull/ownership-wait sequence."""
    owner = str(plan['owner'])
    grant_aid = str(plan['grant_action'])
    wait_aid = str(plan['wait_action'])
    ev = {
        'driver': 'real_10720_pool1001_single',
        'owner': owner,
        'grant_action': grant_aid,
        'wait_action': wait_aid,
        'pool_id': int(plan['pool_id']),
        'cost': list(plan['cost']),
        'wait_item': int(plan['wait_item']),
        'provenance': plan.get('provenance'),
    }
    problems = []
    seeded = _bag_count_map(seed_items)
    forbidden = [[i, seeded.get(i, 0)] for i in (TUTORIAL_COST_ITEM, TUTORIAL_WAIT_ITEM)
                 if seeded.get(i, 0)]
    ev['seeded_cost_or_unlock_item'] = forbidden
    if forbidden:
        problems.append(f'tutorial {owner}: cost/unlock item pre-seeded {forbidden}')
    # The authored type1 reward action must grant the exact pull cost via 10303.
    grow, gack = _find_ack_row(rows, L, grant_aid)
    grant_ev = {
        'action_id': grant_aid, 'ack_10304': bool(gack), 'ack_result': None,
        'ack_progress': None, 'bag_change_10212': False, 'award_10217': False,
    }
    if gack is None:
        problems.append(f'tutorial {owner}: cost-grant action {grant_aid} missing 10304 ack')
    else:
        res = base.get_var(gack, 1)
        grant_ev['ack_result'] = 0 if res is None else res
        grant_ev['ack_progress'] = base.get_var(gack, 4) or 0
        if grant_ev['ack_result'] != 0 or grant_ev['ack_progress'] < 1:
            problems.append(
                f'tutorial {owner}: cost-grant action {grant_aid} ack result={grant_ev["ack_result"]} '
                f'progress={grant_ev["ack_progress"]}'
            )
        pre = _frames_before_ack(grow, grant_aid)
        bags = _decoded_bag_changes(pre)
        awards = _decoded_awards(pre)
        bag_ok = any(
            x['reason'] == 10 and x['item_id'] == TUTORIAL_COST_ITEM
            and (x['count'] or 0) >= TUTORIAL_COST_COUNT
            for x in bags
        )
        grant_ev['bag_change_10212'] = bag_ok
        if not bag_ok:
            problems.append(
                f'tutorial {owner}: cost-grant action {grant_aid} missing 10212 reason-10 '
                f'grant of {TUTORIAL_COST_ITEM} x{TUTORIAL_COST_COUNT} (saw {bags})'
            )
        award_ok = any(
            x['item_id'] == TUTORIAL_COST_ITEM and x['source'] == 10
            and (x['count'] or 0) >= TUTORIAL_COST_COUNT
            for x in awards
        )
        grant_ev['award_10217'] = award_ok
        if not award_ok:
            problems.append(
                f'tutorial {owner}: cost-grant action {grant_aid} missing 10217 source-10 '
                f'award of {TUTORIAL_COST_ITEM} (saw {awards})'
            )
    ev['grant_event'] = grant_ev
    # Locate the 10720 reply row.
    pull_row = None
    for row in rows[L:]:
        if base.replies_of(row, 10721):
            pull_row = row
            break
    pull_ev = {
        'reply_10720_present': pull_row is not None,
        'reply_10721': False, 'result': None, 'cost_reply': None,
        'newcomer_1004': False, 'precious_10206': [], 'award_11041004': False,
        'cost_bag_change_10212_reason46': False, 'task_updates': [],
        'finish_owner': False, 'entered_next_task': None,
    }
    if pull_row is None:
        problems.append(f'tutorial {owner}: no 10720/10721 tutorial pull row')
    else:
        reps = base.replies_of(pull_row, 10721)
        pull_ev['reply_10721'] = bool(reps)
        if not reps:
            problems.append(f'tutorial {owner}: 10721 reply missing')
        else:
            res = base.get_var(reps[0], 1)
            pull_ev['result'] = 0 if res in (None, 0) else res
            if res not in (None, 0):
                problems.append(f'tutorial {owner}: 10721 result code {res}')
            cost_raw = base.get_bytes(reps[0], 2)
            if cost_raw:
                cf = base.parse_fields(cost_raw[0])
                pair = [base.get_var_from(cf, 1) or 0, base.get_var_from(cf, 2) or 0]
                pull_ev['cost_reply'] = pair
                if pair != [TUTORIAL_COST_ITEM, TUTORIAL_COST_COUNT]:
                    problems.append(f'tutorial {owner}: 10721 cost {pair} != {plan["cost"]}')
            else:
                problems.append(f'tutorial {owner}: 10721 cost field missing')
        new_ids = _newcomer_10107_ids([pull_row])
        pull_ev['newcomer_1004'] = TUTORIAL_REWARD_CHARACTER in new_ids
        if not pull_ev['newcomer_1004']:
            problems.append(f'tutorial {owner}: 10107 newcomer {TUTORIAL_REWARD_CHARACTER} missing (saw {new_ids})')
        p06 = _tutorial_precious_items(pull_row)
        pull_ev['precious_10206'] = p06
        if not any(e['entry']['item_id'] == TUTORIAL_WAIT_ITEM for e in p06):
            problems.append(f'tutorial {owner}: 10206 missing entry for {TUTORIAL_WAIT_ITEM} (saw {p06})')
        awards = _decoded_awards(pull_row)
        pull_ev['award_11041004'] = any(
            x['item_id'] == TUTORIAL_WAIT_ITEM and (x['count'] or 0) >= 1 for x in awards
        )
        if not pull_ev['award_11041004']:
            problems.append(f'tutorial {owner}: 10217 missing {TUTORIAL_WAIT_ITEM} award (saw {awards})')
        cmds = [c for c, _ in pull_row.get('decoded', [])]
        if 10206 in cmds and 10217 in cmds and cmds.index(10206) > cmds.index(10217):
            problems.append(f'tutorial {owner}: 10206 must precede 10217')
        if 10206 in cmds and 10721 in cmds and cmds.index(10206) > cmds.index(10721):
            problems.append(f'tutorial {owner}: 10206 must precede 10721')
        bags = _decoded_bag_changes(pull_row)
        pull_ev['cost_bag_change_10212_reason46'] = any(
            x['reason'] == 46 and x['item_id'] == TUTORIAL_COST_ITEM and (x['count'] or 0) == 0
            for x in bags
        )
        if not pull_ev['cost_bag_change_10212_reason46']:
            problems.append(
                f'tutorial {owner}: missing 10212 reason-46 cost debit of {TUTORIAL_COST_ITEM} '
                f'to 0 (saw {bags})'
            )
        upds = base.task_updates(pull_row)
        pull_ev['task_updates'] = [list(u) for u in upds]
        pull_ev['finish_owner'] = any(int(t or 0) == int(owner) and int(u) == 2 for t, s, u in upds)
        if not pull_ev['finish_owner']:
            problems.append(f'tutorial {owner}: pull reply did not emit {owner} FINISH {pull_ev["task_updates"]}')
        next_ids = [int(t) for t, s, u in upds if t is not None and int(t) != int(owner)]
        pull_ev['entered_next_task'] = next_ids[0] if next_ids else None
    ev['pull_event'] = pull_ev
    # Persisted state checks: no seeded character; real roster/cost transition.
    persisted_roster = [int(x) for x in (roster or [])]
    ev['persisted_roster_1004_count'] = persisted_roster.count(TUTORIAL_REWARD_CHARACTER)
    if ev['persisted_roster_1004_count'] != 1:
        problems.append(
            f'tutorial {owner}: persisted roster 1004 count {ev["persisted_roster_1004_count"]} != 1'
        )
    bag = _bag_count_map(pr.get('items'))
    ev['persisted_cost_item_count'] = bag.get(TUTORIAL_COST_ITEM, 0)
    if ev['persisted_cost_item_count'] != 0:
        problems.append(
            f'tutorial {owner}: persisted cost item {TUTORIAL_COST_ITEM} count '
            f'{ev["persisted_cost_item_count"]} != 0'
        )
    ev['persisted_unlock_item_in_bag'] = bag.get(TUTORIAL_WAIT_ITEM, 0)
    if ev['persisted_unlock_item_in_bag']:
        problems.append(
            f'tutorial {owner}: unlock item {TUTORIAL_WAIT_ITEM} persisted in bag instead of roster'
        )
    finished = task_finished(pr, prg, owner)
    ev['persisted_finished'] = bool(finished)
    if not finished:
        problems.append(f'tutorial {owner}: ownership wait did not finish in persisted state')
    next_task = ((pr.get('task') or {}).get('task_id')
                 if isinstance(pr.get('task'), dict) else None)
    ev['persisted_next_task_id'] = next_task
    if next_task is not None and int(next_task) == int(owner):
        problems.append(f'tutorial {owner}: persisted task cursor still at {owner}')
    return ev, problems


def seed(data_dir, acct, task, task_type, actions, side_tasks, catalog, main_as_side=False, trigger_tasks=None, drive_world_time=False, drive_item_handin=False, write_files=True, state_out=None, tutorial_plan=None):
 conflict=None
 rid=base.role_id_for(acct)
 map_id=101001001001
 progress_file=f'progress_{acct}.json'
 prog_file=f'prog_{acct}.json'
 fixture_writes=[]
 warnings=[]
 # Accept (action_id, action_dict) pairs; keep dict-only input usable with empty ids.
 norm_actions=[]
 for item in actions:
  if isinstance(item,(tuple,list)) and len(item)==2 and isinstance(item[1],dict):
   norm_actions.append((str(item[0]),item[1]))
  elif isinstance(item,dict):
   aid=item.get('id',item.get('action_id'))
   norm_actions.append(('' if aid is None else str(aid),item))
 actions=norm_actions
 npc_map={}
 try:
  nd=json.loads((data_dir/'npcs.json').read_text()); nrows=nd.get('npcs',nd) if isinstance(nd,dict) else nd
  if isinstance(nrows,dict): nrows=list(nrows.values())
  for r in nrows:
   if isinstance(r,dict) and r.get('id') is not None: npc_map[int(r['id'])]=int(r.get('map_id') or 0)
 except Exception as e:
  warnings.append(f'npcs.json optional lookup failed: {e}')
 has_map_transition=any(int(a.get('server_target_type') or 0) in MAP_TYPES for _,a in actions)
 for aid,a in actions:
  if int(a.get('server_target_type') or 0)==31 and not has_map_transition:
   p1=(a.get('server_param1') or '').strip(); p2=(a.get('server_param2') or '').strip()
   tgt=int(p1) if p1.isdigit() and int(p1)!=0 else (npc_map.get(int(p2)) if p2.isdigit() else 0)
   if tgt:
    map_id=tgt
    fixture_writes.append(_fixture_write('map_position_override_type31',False,{'map_id':tgt},action_id=aid,file=progress_file))
    break
   if not p1.isdigit() or int(p1)==0:
    warnings.append(f'type31 action {aid} map target unresolved (p1={p1!r}, p2={p2!r}); default map kept')
 items=[]; team=15; replied=[]; shops={}; world_time=0; done=set()
 case_state={"evidence":{},"stages":{},"played_videos":[],"unlocked_cases":[1001,1002],"hidden_cases":[],
   "finished_cases":[],"clue_owned":{},"clue_on_slot":{},"clue_deduced":[],"current_stage":{},"finished_stages":[],
   "published_phases":{},"ending_phases":{},"reward_claimed":[]}
 stages=catalog.get('server_stages',{}) if catalog else {}
 def unlock_case(cid):
  if cid and cid not in case_state['unlocked_cases']: case_state['unlocked_cases'].append(cid)
 def own_clue(cid,deduce=True,action_id=None):
  case_state['clue_owned'][str(cid)]=1
  if deduce and cid not in case_state['clue_deduced']: case_state['clue_deduced'].append(cid)
  fixture_writes.append(_fixture_write('pre_owned_clue_type17',True,{'clue_id':cid,'deduced':True},action_id=action_id,file=prog_file))
 for aid,a in actions:
  st=int(a.get('server_target_type') or 0); p1=(a.get('server_param1') or '').strip(); p2=(a.get('server_param2') or '').strip(); p3=(a.get('server_param3') or '').strip()
  try:
   if st==54 and p3=='1' and p2=='1' and int(p1):
    if int(p1) not in done:
     done.add(int(p1))
     fixture_writes.append(_fixture_write('pre_seeded_completed_task_type54',True,{'task_id':int(p1)},action_id=aid,file=prog_file))
   elif st==6 and int(p1):
    if int(p1)>team:
     team=int(p1)
     fixture_writes.append(_fixture_write('pre_seeded_team_level_type6',True,{'team_level':team},action_id=aid,file=prog_file))
   elif st in (2,3) and p1:
    if tutorial_plan and st==3 and str(aid)==str(tutorial_plan.get('wait_action')):
     # Ownership wait is satisfied by the real 10720 tutorial pull at the wait
     # step; never seed the character-unlock item 11041004 into the bag.
     pass
    elif not drive_item_handin:
     for part in p1.split('|'):
      if '#' in part:
       iid,cnt=part.split('#',1); items.append([int(iid),int(cnt)])
       fixture_writes.append(_fixture_write('pre_seeded_inventory_type2_3',True,{'item_id':int(iid),'count':int(cnt)},action_id=aid,file=progress_file))
      elif part.strip().isdigit():
       items.append([int(part.strip()),1])
       fixture_writes.append(_fixture_write('pre_seeded_inventory_type2_3',True,{'item_id':int(part.strip()),'count':1},action_id=aid,file=progress_file))
   elif st==52 and p1:
    shops[p1]=1
    fixture_writes.append(_fixture_write('pre_seeded_shop_purchase_type52',True,{'shop_id':p1},action_id=aid,file=prog_file))
   elif st==26 and int(p1):
    if not drive_world_time:
     world_time=int(p1)
     fixture_writes.append(_fixture_write('pre_seeded_world_time_type26',True,{'world_time':int(p1)},action_id=aid,file=prog_file))
   elif st==17 and p2!='2':
    for part in p1.replace('#','|').replace(',','|').split('|'):
     if part.strip().isdigit(): own_clue(int(part.strip()),action_id=aid)
   elif st==18 and int(p1):
    sc=None
    if p1 in stages:
     sc=int(stages[p1]['case_id']); unlock_case(sc)
    if int(p1) not in case_state['finished_stages']:
     case_state['finished_stages'].append(int(p1))
     fixture_writes.append(_fixture_write('pre_finished_case_stage_type18',True,{'stage_id':int(p1),'unlocked_case':sc},action_id=aid,file=prog_file))
   elif st==36 and int(p1) and int(p2):
    unlock_case(int(p1))
    if int(p2) not in case_state['finished_stages']:
     case_state['finished_stages'].append(int(p2))
     fixture_writes.append(_fixture_write('pre_finished_case_stage_type36',True,{'unlocked_case':int(p1),'stage_id':int(p2)},action_id=aid,file=prog_file))
   elif st==34 and int(p1) and int(p2):
    ck=str(int(p1)); prev=case_state['current_stage'].get(ck)
    if prev is not None and int(prev)!=int(p2): raise ValueError(f'case34 stage conflict case {ck}: {prev} vs {p2}')
    unlock_case(int(p1)); case_state['current_stage'][ck]=int(p2)
    sdef=stages.get(p2) or {}
    clues=[]
    for cid in sdef.get('clue_ids',[]):
     clues.append(int(cid)); own_clue(int(cid),action_id=aid)
    fixture_writes.append(_fixture_write('pre_current_case_stage_type34',True,{'case_id':int(p1),'stage_id':int(p2),'clues':clues},action_id=aid,file=prog_file))
  except Exception as e:
   if str(e).startswith('case34 stage conflict'): conflict=str(e)
   else: warnings.append(f'action {aid} seed conversion ignored: {e}')
 progress={"role_id":rid,"gender":1,"role_name":"Tester","second_role_name":"Partner","named":True,
   "map_id":map_id,"task":({"task_id":int(task),"task_type":int(task_type),"step_idx":0,"progress":[],"finished":[]} if not main_as_side else None),"items":items}
 if write_files: (data_dir/progress_file).write_text(json.dumps(progress))
 side_map=dict(side_tasks)
 trigger_specs=list(trigger_tasks or [])
 trigger_ids=[]
 for spec in trigger_specs:
  tid=str(spec['task_id'])
  if tid not in trigger_ids: trigger_ids.append(tid)
  if tid not in side_map:
   side_map[tid]={"task_id":int(tid),"task_type":int(spec.get('task_type',1)),"step_idx":0,"progress":[],"finished":[],"subquest":False}
 trigger_id_set=set(trigger_ids)
 if main_as_side:
  side_map[str(task)]={"task_id":int(task),"task_type":int(task_type),"step_idx":0,"progress":[],"finished":[],"subquest":False}
 for k,v in side_map.items():
  if main_as_side and str(k)==str(task):
   fixture_writes.append(_fixture_write('main_task_as_side',False,{'task_id':str(k)},action_id=None,file=prog_file))
  elif str(k) in trigger_id_set:
   # Explicit completion-affecting fixture: activating the authored Event=3
   # trigger task manufactures the letter-delivery prerequisite. Never record
   # it as setup-only/natural and never seed letter delivery/read/reply state.
   for spec in trigger_specs:
    if str(spec['task_id'])!=str(k): continue
    spec_aid=spec.get('action_id')
    fixture_writes.append(_fixture_write(
     EVENT3_TRIGGER_FIXTURE_KIND,True,
     {'task_id':str(k),'task_type':int(spec.get('task_type',1)),'step_idx':0,
      'letter_id':spec.get('letter_id'),
      'action_id':None if spec_aid is None else str(spec_aid)},
     action_id=spec_aid,file=prog_file))
  else:
   pt=int(v.get('task_type',1)) if isinstance(v,dict) else 1
   fixture_writes.append(_fixture_write('active_side_task_activation',False,{'task_id':str(k),'task_type':pt,'step_idx':0},action_id=None,file=prog_file))
 prog={"migrated":2,"case":case_state,"side_tasks":side_map,"completed_tasks":sorted(done),
   "task_finish_claimed":[],"team_level":team,"team_exp":0,"letters_replied":replied,"shop_purchases":shops}
 if not drive_world_time:
  prog["world_time"]=world_time
 prog["completed_tasks"]=sorted(done)
 if write_files: (data_dir/prog_file).write_text(json.dumps(prog))
 if state_out is not None:
  state_out['progress']=progress
  state_out['prog']=prog
 baseline={
  'role_id':rid,'gender':1,'role_name':'Tester','second_role_name':'Partner','named':True,
  'map_id':map_id,
  'start_task':None if main_as_side else int(task),
  'start_task_type':int(task_type),
  'start_step_idx':0,
  'task_as_side':bool(main_as_side),
  'items_default':[],
  'migrated':2,
  'unlocked_cases_default':[1001,1002],
  'completed_tasks_default':[],
  'task_finish_claimed_default':[],
  'team_level_default':15,'team_exp_default':0,
  'letters_replied_default':[],'letters_read_default':[],'shop_purchases_default':{},
  'side_tasks_activated':sorted(str(k) for k in side_map),
  'trigger_tasks_activated':sorted(trigger_ids),
 }
 if drive_world_time:
  # No world_time field is seeded; the server uses its authored default (401)
  # until the ordered real 20012 request reaches the wait step.
  baseline['world_time_seed']='absent (server default 401); ordered real 20012 events'
 else:
  baseline['world_time_default']=0
 if drive_item_handin:
  # No inventory item is seeded; the authored type1 reward actions grant the
  # exact hand-in cost through the real server reward pipeline.
  baseline['inventory_handin_seed']='absent (items_default []); ordered real type1 grants and type2 hand-in events'
 if tutorial_plan:
  # No cost item or unlock item is seeded; authored type1 reward action
  # 1100205900 grants 21100001 x1 via the real 10303/reward path, then the real
  # first-Revelation 10720 pool 1001 single pull grants character 1004.
  baseline['tutorial_recruitment_seed']='absent (items_default [], no roster seed); real 10720 pool 1001 single pull after authored type1 cost grant'
  baseline['tutorial_recruitment_plan']={
   'owner':tutorial_plan.get('owner'),'grant_action':tutorial_plan.get('grant_action'),
   'wait_action':tutorial_plan.get('wait_action'),'pool_id':tutorial_plan.get('pool_id'),
   'cost':tutorial_plan.get('cost'),'provenance':tutorial_plan.get('provenance'),
  }
 provenance=_build_provenance(acct,[progress_file,prog_file] if write_files else [],baseline,fixture_writes,warnings)
 return conflict,provenance

def load_npc_maps(data_dir):
 out={}
 try:
  nd=json.loads((data_dir/'npcs.json').read_text()); rows=nd.get('npcs',nd) if isinstance(nd,dict) else nd
  if isinstance(rows,dict): rows=list(rows.values())
  for r in rows:
   if isinstance(r,dict) and r.get('id') is not None: out[int(r['id'])]=int(r.get('map_id') or 0)
 except Exception: pass
 return out

def load_letter_tables(data_dir):
    try:
        g = json.loads((Path(data_dir) / 'gameplay.json').read_text())
    except Exception:
        return {}, {}
    letters = ((g.get('p_letters') or {}).get('rows') or {})
    replies = ((g.get('p_letter_replycontent') or {}).get('rows') or {})
    if not isinstance(letters, dict):
        letters = {}
    if not isinstance(replies, dict):
        replies = {}
    return letters, replies


def _letter_row(letters, letter_id):
    row = letters.get(str(letter_id))
    if isinstance(row, dict):
        return row
    for value in letters.values():
        if isinstance(value, dict) and int(value.get('ID') or 0) == int(letter_id):
            return value
    return None


def _letter_reply_options(letters, replies, letter_id):
    row = _letter_row(letters, letter_id)
    if row is None:
        return [], f'letter {letter_id} missing from p_letters'
    temp = int(row.get('ReplyTemp') or 0)
    if temp == 0:
        return [], f'letter {letter_id} has no authored ReplyTemp'
    opts = []
    for value in replies.values():
        if not isinstance(value, dict):
            continue
        if int(value.get('TempId') or 0) != temp:
            continue
        oid = int(value.get('OptionId') or 0)
        if oid == 0:
            return [], f'letter {letter_id} ReplyTemp {temp} has OptionId 0'
        if oid not in opts:
            opts.append(oid)
    if not opts:
        return [], f'letter {letter_id} ReplyTemp {temp} has no p_letter_replycontent rows'
    return sorted(opts), None


def _letter_event3_triggers(letters, letter_id):
    row = _letter_row(letters, letter_id)
    if row is None:
        return None, f'letter {letter_id} missing from p_letters'
    event = int(row.get('Event') or -1)
    if event != 3:
        return None, f'letter {letter_id} has Event={event} (not Event=3 task-receive delivery)'
    args = row.get('TriggerIntArgs') or []
    triggers = []
    for x in args:
        if isinstance(x, int) and not isinstance(x, bool) and x > 0:
            triggers.append(x)
    if not triggers:
        return None, f'letter {letter_id} Event=3 has no TriggerIntArgs task id'
    return triggers, None


def _triggers_active(triggers, active_tasks):
    return bool({str(x) for x in triggers} & {str(x) for x in active_tasks})


def _resolve_letter_wait_action(aid, ad, letters, replies, active_tasks):
    st = int(ad.get('server_target_type') or 0)
    p1 = (ad.get('server_param1') or '').strip()
    p2 = (ad.get('server_param2') or '').strip()
    if st == 41:
        if not p1.isdigit() or int(p1) == 0:
            return None, f'action {aid} type41 has invalid/missing letter server_param1 {p1!r}'
        letter = int(p1)
        if p2 and not p2.isdigit():
            return None, f'action {aid} type41 has non-numeric server_param2 {p2!r}'
        p2v = int(p2) if p2.isdigit() else 0
        opts, oerr = _letter_reply_options(letters, replies, letter)
        if p2v != 0:
            if oerr:
                return None, f'action {aid} type41 letter {letter} option p2={p2v} cannot be validated: {oerr}'
            if p2v not in opts:
                return None, f'action {aid} type41 option p2={p2v} not in authored ReplyTemp options {opts} for letter {letter}'
            option = p2v
        else:
            if oerr:
                return None, f'action {aid} type41 letter {letter} p2=0 exact option not derivable: {oerr}'
            if len(opts) != 1:
                return None, f'action {aid} type41 letter {letter} p2=0 exact option not derivable: ReplyTemp authors {len(opts)} options {opts}'
            option = opts[0]
        triggers, terr = _letter_event3_triggers(letters, letter)
        if terr:
            return None, f'action {aid} type41 letter {letter} delivery not derivable: {terr}'
        if not _triggers_active(triggers, active_tasks):
            return None, (f'action {aid} type41 letter {letter} not delivered: Event=3 TriggerIntArgs '
                          f'{triggers} matches no active task {sorted(active_tasks)}')
        return {'wait_type': 41, 'letter': letter, 'option': option, 'request': 23005,
                'trigger_int_args': triggers}, None
    if st == 50:
        if not p1.isdigit() or int(p1) == 0:
            return None, f'action {aid} type50 has invalid/missing letter server_param1 {p1!r}'
        letter = int(p1)
        triggers, terr = _letter_event3_triggers(letters, letter)
        if terr:
            return None, f'action {aid} type50 letter {letter} delivery not derivable: {terr}'
        if not _triggers_active(triggers, active_tasks):
            return None, (f'action {aid} type50 letter {letter} not delivered: Event=3 TriggerIntArgs '
                          f'{triggers} matches no active task {sorted(active_tasks)}')
        return {'wait_type': 50, 'letter': letter, 'option': None, 'request': 23003,
                'trigger_int_args': triggers}, None
    return None, f'action {aid} unsupported letter wait type {st}'


def _proved_event3_trigger_task(owner, letter, triggers, tasks, fixture_map=None):
    """Return the explicitly proved trigger task for this letter wait.

    Fails closed (None) unless the (owner task, letter) pair is present in the
    explicit fixture mapping, the mapped task is in the letter's authored
    TriggerIntArgs, its authored row is a playable task (type 1/2 with steps),
    and it is the only playable trigger candidate. Never picks first-of-many.
    """
    if not tasks or not triggers:
        return None
    mapping = PROVED_EVENT3_TRIGGER_FIXTURES if fixture_map is None else fixture_map
    mapped = mapping.get((str(owner), int(letter)))
    if mapped is None:
        return None
    mapped = int(mapped)
    if mapped not in [int(x) for x in triggers]:
        return None
    candidates = []
    for x in triggers:
        row = tasks.get(str(x))
        if not isinstance(row, dict):
            continue
        if int(row.get('task_type', 1)) not in (1, 2):
            continue
        if not row.get('steps'):
            continue
        candidates.append(int(x))
    if candidates != [mapped]:
        return None
    return mapped


def plan_letter_waits(tid, seq, side_specs, letters, replies, tasks=None,
                      activate_event3_triggers=True, event3_fixture_map=None):
    """Resolve every type41/50 wait up front from authored tables.

    Returns (plans, problem). plans maps action_id string to
    {wait_type, letter, option, request, trigger_int_args}. A non-None problem
    means the task must be deferred as not_drivable rather than faking read or
    reply completion.

    When an Event=3 trigger matches no target/type20 active task and
    activate_event3_triggers is true with authored tasks provided, a trigger
    fixture is attached only when the (owner task, letter) pair is in the
    explicit proved mapping (PROVED_EVENT3_TRIGGER_FIXTURES by default), the
    mapped task is authored in TriggerIntArgs, and it is the unique playable
    trigger candidate. The caller must activate it as an explicit
    completion-affecting fixture (`pre_activated_event3_trigger_task`) and
    still require the real 23002. If not proved, the original deferral reason
    is kept.
    """
    base_active = {str(tid)} | {str(p) for p, _, _ in side_specs}
    active_tasks = set(base_active)
    plans = {}
    action_lists = [(str(tid), seq)]
    for p, _, pseq in side_specs:
        action_lists.append((str(p), pseq))
    for owner, actions in action_lists:
        for aid, ad in actions:
            if int(ad.get('server_target_type') or 0) not in LETTER_WAIT_TYPES:
                continue
            plan, problem = _resolve_letter_wait_action(str(aid), ad, letters, replies, base_active)
            if problem and activate_event3_triggers and tasks is not None and 'matches no active task' in problem:
                p1 = (ad.get('server_param1') or '').strip()
                letter = int(p1) if p1.isdigit() else 0
                triggers, _terr = _letter_event3_triggers(letters, letter) if letter else (None, None)
                trigger_task = _proved_event3_trigger_task(
                    owner, letter, triggers, tasks, fixture_map=event3_fixture_map
                )
                if trigger_task is not None:
                    active_tasks.add(str(trigger_task))
                    plan, problem = _resolve_letter_wait_action(str(aid), ad, letters, replies, active_tasks)
                    if plan is not None and not problem:
                        plan['delivery_trigger_task'] = trigger_task
                        plan['delivery_trigger_fixture'] = EVENT3_TRIGGER_FIXTURE_KIND
            if problem:
                return {}, problem
            plans[str(aid)] = plan
    return plans, None


def delivery_trigger_specs(plans, tasks):
    """Exact fixture specs for Event=3 trigger tasks attached by planning."""
    specs = []
    seen = set()
    for aid, plan in sorted(plans.items()):
        trigger = plan.get('delivery_trigger_task')
        if trigger is None:
            continue
        key = (str(trigger), int(plan['letter']), str(aid))
        if key in seen:
            continue
        seen.add(key)
        row = (tasks or {}).get(str(trigger)) or {}
        specs.append({
            'task_id': str(trigger),
            'task_type': int(row.get('task_type', 1)),
            'step_idx': 0,
            'letter_id': int(plan['letter']),
            'action_id': str(aid),
        })
    return specs


def map_requests(rid, mid):
 mid=str(mid).strip()
 if not mid.isdigit(): return []
 m=int(mid)
 # Host city maps use type 0; scene/instance maps use type 2 (tested 212001001001/101001001001).
 city = mid.startswith('100001001') or mid=='101001001001'
 if city:
  return [(10013, fv(1,rid)+fv(2,m)+fv(3,0)), (10015, fv(1,rid)+fv(2,m)+fv(3,0))]
 return [(10013, fv(1,rid)+fv(2,m)+fv(3,2)+fv(6,1)), (10015, fv(1,rid)+fv(2,m)+fv(3,2))]

def task_finished(pr, prg, tid):
 t=pr.get('task')
 if int(tid) in prg.get('completed_tasks',[]): return True
 if t is None: return True
 if isinstance(t.get('finished'),list):
  for x in t['finished']:
   if isinstance(x,list) and x and int(x[0])==int(tid): return True
   if isinstance(x,int) and x==int(tid): return True
 return False

SIDE_AUTO_TYPES = {3, 6, 18, 20, 31, 36, 41, 44, 50, 52, 54}
AUTO_WAIT_TYPES = {3, 6, 18, 20, 41, 50, 52, 54}
CHAIN_41012 = ['11002', '11003', '41005', '41012']
OWNED_BASE = 7_362_406_472_674_000_000
SHOP_GOODS_11003 = {'202': 20100001}


def _chain_seq(tid, tasks, steps, acts):
    seq, problem = chosen_actions(tid, tasks, steps, acts)
    if problem or not seq:
        raise ValueError(f'chain task {tid}: {problem or "no actions"}')
    return seq


def _newcomer_10107_ids(rows):
    ids = []
    for row in rows:
        for b in base.replies_of(row, 10107):
            inner = base.parse_fields(base.get_bytes_from(base.parse_fields(b), 1))
            cid = base.get_var_from(inner, 2)
            if cid is not None:
                ids.append(int(cid))
    return ids


def _letter_23002_ids(rows):
    ids = []
    for row in rows:
        for b in base.replies_of(row, 23002):
            ld = base.get_bytes_from(base.parse_fields(b), 1)
            if ld:
                v = base.get_var_from(base.parse_fields(ld), 1)
                if v is not None:
                    ids.append(int(v))
    return ids


def _side_requests(side_specs, rid, npc_maps):
    reqs = []
    meta = []
    for p, pt, pseq in side_specs:
        smi = 0
        for aid, ad in pseq:
            st = int(ad.get('server_target_type') or 0)
            if st in SIDE_AUTO_TYPES and ((st == 20) or (st == 44 and smi > 0) or (st != 44 and smi > 0)):
                smi += 1
                continue
            if st in MAP_TYPES or st == 31:
                target = (ad.get('server_param1') or '').strip()
                if st == 31 and not (target.isdigit() and int(target) != 0):
                    p2 = (ad.get('server_param2') or '').strip()
                    target = str(npc_maps.get(int(p2), '')) if p2.isdigit() else ''
                if st == 31 and int(ad.get('map_id') or 0) > 100:
                    target = ''
                for req in map_requests(rid, target):
                    reqs.append(req)
                    meta.append(('map', p, aid))
                if st == 31:
                    reqs.append((10303, fv(1, int(aid)) + fv(2, pt) + fv(3, 1)))
                    meta.append(('side', p, aid))
                smi += 1
                continue
            reqs.append((10303, fv(1, int(aid)) + fv(2, pt) + fv(3, 1)))
            meta.append(('side', p, aid))
            smi += 1
    return reqs, meta


def _chain_requests(tid, qtype, seq, rid, npc_maps, shop_goods=None):
    reqs = []
    meta = []
    for mi, (aid, ad) in enumerate(seq):
        st = int(ad.get('server_target_type') or 0)
        if st in AUTO_WAIT_TYPES:
            if st == 52 and shop_goods:
                shop = (ad.get('server_param1') or '').strip()
                good = shop_goods.get(shop)
                if good is not None:
                    reqs.append((10402, fv(1, int(shop)) + fb(2, fv(1, int(good)) + fv(2, 1))))
                    meta.append(('shop', tid, aid))
            continue
        if st == 44 and mi > 0:
            continue
        if st == 26:
            reqs.append((20012, fv(1, int((ad.get('server_param1') or '0').strip() or 0))))
            meta.append(('time', tid, aid))
            continue
        if st in MAP_TYPES or st == 31:
            target = (ad.get('server_param1') or '').strip()
            if st == 31 and not (target.isdigit() and int(target) != 0):
                p2 = (ad.get('server_param2') or '').strip()
                target = str(npc_maps.get(int(p2), '')) if p2.isdigit() else ''
            if st == 31 and int(ad.get('map_id') or 0) > 100:
                target = ''
            for req in map_requests(rid, target):
                reqs.append(req)
                meta.append(('map', tid, aid))
            if st == 31:
                reqs.append((10303, fv(1, int(aid)) + fv(2, qtype) + fv(3, 1)))
                meta.append(('main', tid, aid))
            continue
        reqs.append((10303, fv(1, int(aid)) + fv(2, qtype) + fv(3, 1)))
        meta.append(('main', tid, aid))
    return reqs, meta


def _action_ack_replies(row, action_id):
    """10304 replies whose field-2 acknowledged action matches action_id."""
    if row is None:
        return []
    want = int(action_id)
    return [b for b in base.replies_of(row, 10304) if base.get_var(b, 2) == want]


def _action_ack_result(row, action_id):
    """Result code (field 1) of the action-specific 10304 ack, or None."""
    reps = _action_ack_replies(row, action_id)
    return base.get_var(reps[0], 1) if reps else None


def _check_meta_replies(rows, L, meta, errors, bad_reply):
    for j, (kind, owner, aid) in enumerate(meta):
        row = rows[L + j] if L + j < len(rows) else None
        if row is None:
            errors.append(f'{kind} {owner} action {aid}: no row')
            continue
        if kind == 'map':
            continue
        if kind == 'time':
            if not base.replies_of(row, 20013):
                errors.append(f'time {owner} action {aid}: missing 20013')
            continue
        if kind == 'shop':
            reps = base.replies_of(row, 10403)
            if not reps:
                errors.append(f'shop {owner} action {aid}: missing 10403')
                continue
            res = base.get_var(reps[0], 1)
            if res not in (None, 0):
                bad_reply.append((owner, aid, res))
            continue
        if kind == 'reply':
            reps = base.replies_of(row, 23006)
            if not reps:
                errors.append(f'reply {owner} request {aid}: missing 23006')
                continue
            for b in reps:
                res = base.get_var(b, 1)
                if res not in (None, 0):
                    bad_reply.append((owner, aid, res))
            continue
        if kind == 'tutorial_pull':
            reps = base.replies_of(row, 10721)
            if not reps:
                errors.append(f'tutorial_pull {owner} wait {aid}: missing 10721')
                continue
            for b in reps:
                res = base.get_var(b, 1)
                if res not in (None, 0):
                    bad_reply.append((owner, aid, res))
            continue
        reps = _action_ack_replies(row, aid)
        if not reps:
            errors.append(f'{kind} {owner} action {aid}: missing 10304')
        else:
            for b in reps:
                res = base.get_var(b, 1)
                if res not in (None, 0, 1203):
                    bad_reply.append((owner, aid, res))


def _read_json(path):
    try:
        return json.loads(path.read_text())
    except Exception:
        return None


def _state_snapshot(data_dir, acct, state=None):
    if state is not None:
        return state.snapshot()
    prog = _read_json(Path(data_dir) / f'prog_{acct}.json') or {}
    stable = {k: v for k, v in prog.items() if k not in ('world_time', 'world_time_anchor_ms')}
    return {
        'progress': _read_json(Path(data_dir) / f'progress_{acct}.json'),
        'prog_stable': stable,
        'affinity': _read_json(Path(data_dir) / f'affinity_quest_{acct}.json'),
        'chars': _read_json(Path(data_dir) / f'progress_{acct}_chars.json'),
        'letters': _read_json(Path(data_dir) / f'story_letters_{acct}.json'),
    }


class FileAccountState:
    """File-mode account state reader (legacy default; unchanged behavior)."""

    db_enabled = False

    def __init__(self, data_dir, acct):
        self.data_dir = Path(data_dir)
        self.acct = acct
        self.state_rev = None
        self.marks = {}

    def refresh(self):
        return None

    def progress(self):
        return _read_json(self.data_dir / f'progress_{self.acct}.json') or {}

    def prog(self):
        return _read_json(self.data_dir / f'prog_{self.acct}.json') or {}

    def doc(self, name):
        fn = {
            'affinity_quest': f'affinity_quest_{self.acct}.json',
            'story_letters': f'story_letters_{self.acct}.json',
        }.get(name)
        return (_read_json(self.data_dir / fn) or {}) if fn else {}

    def roster(self):
        return _read_json(self.data_dir / f'progress_{self.acct}_chars.json') or []

    def publish_state(self, progress, prog, provenance):
        (self.data_dir / f'progress_{self.acct}.json').write_text(json.dumps(progress))
        (self.data_dir / f'prog_{self.acct}.json').write_text(json.dumps(prog))

    def run(self, rp, reqs, password=None):
        return rp.run(self.acct, reqs)

    def snapshot(self):
        return _state_snapshot(self.data_dir, self.acct)

    def wait_finish(self, tid, timeout=None):
        ok = task_finished(self.progress(), self.prog(), tid)
        return {'reads': 0, 'waited_ms': 0, 'ok': bool(ok), 'source': 'file'}

    def mark_rev(self, label):
        return None

    def file_envelope(self):
        progress = self.progress()
        prog = self.prog()
        roster = self.roster()
        chars = _read_json(self.data_dir / f'chars_{self.acct}.json') or {}
        ach = _read_json(self.data_dir / f'ach_{self.acct}.json') or {}
        mail = _read_json(self.data_dir / f'mail_{self.acct}.json') or {}
        wallet_raw = _read_json(self.data_dir / f'wallet_{self.acct}.json') or {}
        wallet = wallet_raw.get('money', 0) if isinstance(wallet_raw, dict) else int(wallet_raw or 0)
        docs = {
            'unlock_read': _read_json(self.data_dir / f'unlock_read_{self.acct}.json') or [],
            'collect': _read_json(self.data_dir / f'collect_{self.acct}.json') or {},
            'interact': _read_json(self.data_dir / f'interact_{self.acct}.json') or {},
            'npc_interact': _read_json(self.data_dir / f'npc_interact_{self.acct}.json') or {},
            'guide': _read_json(self.data_dir / f'guide_{self.acct}.json') or {},
            'world': _read_json(self.data_dir / f'world_{self.acct}.json') or {},
            'events': _read_json(self.data_dir / f'events_{self.acct}.json') or 0,
            'newbie': _read_json(self.data_dir / f'newbie_{self.acct}.json') or {},
            'acttask': _read_json(self.data_dir / f'acttask_{self.acct}.json') or {},
            'affinity_quest': self.doc('affinity_quest'),
            'story_letters': self.doc('story_letters'),
        }
        return dbmode.build_fixture_envelope(
            progress, prog,
            achievements=ach or None,
            mail_state=mail or None,
            roster=roster,
            chars=chars,
            wallet=wallet,
            documents=docs,
        )

    def final_state_summary(self):
        return dbmode.persisted_state_summary(self.file_envelope())

    def metadata(self):
        return None


class DbAccountState:
    """PostgreSQL account state reader/writer for explicit DB-mode runs.

    Account creation, fixture seeding (`g3-import-state` envelope import),
    protocol driving (DB-password replay) and persisted-state reads all go
    through PostgreSQL. No account save files are read or written.
    """

    db_enabled = True

    def __init__(self, ctx, acct, account_id, password):
        self.ctx = ctx
        self.acct = acct
        self.account_id = account_id
        self._password = password  # memory only; never serialized or logged
        self.tools_exe = Path(ctx['tools_exe'])
        self.db_exe = Path(ctx['db_exe'])
        self.env = dict(ctx['env'])
        self.tmp_dir = Path(ctx['tmp_dir'])
        self.state_timeout = float(ctx.get('state_timeout', 2.0))
        self._doc = None
        self._env = None
        self.import_info = None
        self.seed_check = None
        self.rev_seed = None
        self.reads_total = 0
        self.last_wait = None
        self.marks = {}

    @property
    def state_rev(self):
        return self._doc.get('state_rev') if isinstance(self._doc, dict) else None

    def _apply(self, doc):
        self._doc = doc
        self._env = doc.get('state') if isinstance(doc.get('state'), dict) else {}
        self.reads_total += 1

    def refresh(self):
        doc = dbmode.fetch_account_state(self.tools_exe, self.account_id, env=self.env)
        self._apply(doc)
        return doc

    def publish_state(self, progress, prog, provenance):
        envelope = dbmode.build_fixture_envelope(progress, prog)
        info = dbmode.import_fixture_state(
            self.db_exe, self.account_id, envelope,
            env=self.env, tmp_dir=self.tmp_dir,
            source_file=f'g4-fixture-{self.acct}.json',
        )
        self.import_info = info
        self.rev_seed = info['revision']
        provenance['isolation'] = {
            'files_written': ['postgres:account_state_import'],
            'merge_behavior': (
                'account state replaced from imported envelope; PostgreSQL '
                'authoritative (no account files)'
            ),
        }
        for write in provenance.get('fixture_writes') or []:
            fname = write.get('file')
            if isinstance(fname, str):
                if fname.startswith('progress_'):
                    write['file'] = 'postgres:game.account_state'
                elif fname.startswith('prog_'):
                    write['file'] = 'postgres:game.account_state+documents'
                else:
                    write['file'] = 'postgres:account_state_import'
        provenance['storage'] = {
            'mode': 'postgres',
            'seed_path': 'tinsley-db g3-import-state',
            'target': 'game.account_state+game.account_documents',
            'account_id': self.account_id,
            **info,
        }
        # Read back the imported authoritative state and verify seed fidelity.
        self.refresh()
        got = dbmode.persisted_state_summary(self._env, self.state_rev)
        exp = dbmode.persisted_state_summary(envelope)
        keys = [
            'active_task', 'completed_tasks', 'task_finish_claimed', 'side_tasks',
            'bag_items', 'world_time', 'team_level', 'team_exp', 'letters_replied',
            'shop_purchases', 'case', 'progress_present', 'progression_present',
        ]
        diffs = []
        for key in keys:
            if got.get(key) != exp.get(key):
                diffs.append({'field': key, 'expected': exp.get(key), 'got': got.get(key)})
        self.seed_check = {
            'ok': not diffs,
            'checked_fields': keys,
            'diffs': diffs[:10],
            'state_rev_after_import': self.state_rev,
        }
        return self.seed_check

    def progress(self):
        if self._env is None:
            self.refresh()
        return (self._env.get('progress') if isinstance(self._env, dict) else None) or {}

    def prog(self):
        if self._env is None:
            self.refresh()
        return (self._env.get('progression') if isinstance(self._env, dict) else None) or {}

    def doc(self, name):
        if self._env is None:
            self.refresh()
        docs = self._env.get('documents') if isinstance(self._env, dict) else None
        if not isinstance(docs, dict):
            return {}
        return docs.get(name) or {}

    def roster(self):
        if self._env is None:
            self.refresh()
        return list(self._env.get('roster') or []) if isinstance(self._env, dict) else []

    def run(self, rp, reqs, password=None):
        rows = rp.run(self.acct, reqs, password=self._password)
        self.refresh()
        return rows

    def snapshot(self):
        prog = self.prog()
        stable = {k: v for k, v in prog.items() if k not in ('world_time', 'world_time_anchor_ms')}
        return {
            'progress': self.progress(),
            'prog_stable': stable,
            'affinity': self.doc('affinity_quest'),
            'chars': self.roster(),
            'letters': self.doc('story_letters'),
        }

    def wait_finish(self, tid, timeout=None):
        timeout = self.state_timeout if timeout is None else timeout
        if self._env is not None and dbmode.envelope_task_finished(self._env, tid):
            self.last_wait = {
                'reads': 0, 'waited_ms': 0, 'ok': True,
                'reused_last_read': True, 'timeout_ms': int(timeout * 1000),
            }
            return self.last_wait
        doc, info = dbmode.wait_for_account_state(
            self.tools_exe, self.account_id,
            lambda d: dbmode.envelope_task_finished(d.get('state') or {}, tid),
            env=self.env, timeout=timeout,
        )
        self._apply(doc)
        info['reused_last_read'] = False
        self.last_wait = info
        return info

    def mark_rev(self, label):
        self.marks[label] = self.state_rev

    def final_state_summary(self):
        return dbmode.persisted_state_summary(self._env or {}, self.state_rev)

    def metadata(self):
        return {
            'storage': 'postgres',
            'storage_mode': 'postgres',
            'account_id': self.account_id,
            'username_norm': self.acct,
            'import': self.import_info,
            'seed_readback': self.seed_check,
            'state_rev_seed': self.rev_seed,
            'state_rev_marks': dict(self.marks),
            'state_rev_current': self.state_rev,
            'reads_total': self.reads_total,
            'last_wait': self.last_wait,
            'persisted': self.final_state_summary(),
        }


def run_affinity_41012_chain(data_dir, rp, acct, tasks, steps, acts, catalog, npc_maps, state=None):
    """Affinity type53/type42 chain for 41012 (11002 -> 11003 -> 41005 -> 41012).

    The chain is fixture-assisted, not fixture-free: 11003's authored type18
    case stage (1002103) is pre-finished in the seed so its case wait passes
    without driving the evidence-board clue/deduction flow, and type20 side
    tasks 91001/91003 are activated as active side tasks. The 1002103 stage is
    treated as completion-affecting unless demonstrated inert. No completed
    tasks, roster, items, letters_replied, shop purchases, world_time or
    affinity are seeded; those are acquired through live protocol actions.
    Task 11002's cost item 21100001 x1 is granted by the authored type1
    reward action 1100205900 through the live 10303/reward path, and character
    1004 is acquired through the real first-Revelation 10720 pool 1001 single
    pull at the type3 ownership wait (no seeded unlock item or roster).
    """
    data_dir = Path(data_dir)
    if state is None:
        state = FileAccountState(data_dir, acct)
    errors = []
    detail = {}
    rid = base.role_id_for(acct)
    progress_file = f'progress_{acct}.json'
    prog_file = f'prog_{acct}.json'
    fixture_writes = []
    seqs = {tid: _chain_seq(tid, tasks, steps, acts) for tid in CHAIN_41012}
    tp_plan, tp_problem = plan_tutorial_pull('11002', seqs['11002'], tasks, steps, acts)
    if tp_problem:
        errors.append(tp_problem)
    side_ids = []
    for aid, ad in seqs['11002']:
        if int(ad.get('server_target_type') or 0) == 20:
            p = (ad.get('server_param1') or '').strip()
            if p not in side_ids:
                side_ids.append(p)
    side_specs = []
    for p in side_ids:
        if p not in tasks:
            errors.append(f'type20 prerequisite task {p} missing')
            continue
        side_specs.append((p, int(tasks[p].get('task_type', 1)), _chain_seq(p, tasks, steps, acts)))

    progress = {
        'role_id': rid, 'gender': 1, 'role_name': 'Tester', 'second_role_name': 'Partner',
        'named': True, 'map_id': 100001001001,
        'task': {'task_id': 11002, 'task_type': 1, 'step_idx': 0, 'progress': [], 'finished': []},
        'items': [],
    }
    case_state = {
        'evidence': {}, 'stages': {}, 'played_videos': [], 'unlocked_cases': [1001, 1002],
        'hidden_cases': [], 'finished_cases': [], 'clue_owned': {}, 'clue_on_slot': {},
        'clue_deduced': [], 'current_stage': {}, 'finished_stages': [], 'published_phases': {},
        'ending_phases': {}, 'reward_claimed': [],
    }
    case_stages_seeded = []
    stages = (catalog or {}).get('server_stages', {})
    acts_11003 = [(str(aid), acts[str(aid)]) for sid in tasks['11003'].get('steps', [])
                  for aid in steps.get(str(sid), {}).get('actions', []) if str(aid) in acts]
    for aid, ad in acts_11003:
        st = int(ad.get('server_target_type') or 0)
        p1 = (ad.get('server_param1') or '').strip()
        if st == 18 and p1.isdigit():
            sc = None
            if p1 in stages:
                sc = int(stages[p1]['case_id'])
                if sc not in case_state['unlocked_cases']:
                    case_state['unlocked_cases'].append(sc)
            if int(p1) not in case_state['finished_stages']:
                case_state['finished_stages'].append(int(p1))
                case_stages_seeded.append(int(p1))
                # Staged case completion: this satisfies 11003's type18 wait
                # without driving case 1002 clues/deduction; treat as
                # completion-affecting unless proven inert.
                fixture_writes.append(_fixture_write(
                    'pre_finished_case_stage_type18', True,
                    {'stage_id': int(p1), 'unlocked_case': sc},
                    action_id=aid, file=prog_file))
    side_tasks_seeded = {}
    for p, pt, _ in side_specs:
        side_tasks_seeded[p] = {'task_id': int(p), 'task_type': pt, 'step_idx': 0, 'progress': [],
                                'finished': [], 'subquest': False}
        fixture_writes.append(_fixture_write(
            'active_side_task_activation', False,
            {'task_id': p, 'task_type': pt, 'step_idx': 0},
            action_id=None, file=prog_file))
    prog = {
        'migrated': 2, 'case': case_state,
        'side_tasks': side_tasks_seeded,
        'completed_tasks': [], 'task_finish_claimed': [], 'team_level': 15, 'team_exp': 0,
        'letters_replied': [], 'shop_purchases': {}, 'world_time': 0, 'accepted_tasks': [],
    }
    baseline = {
        'role_id': rid, 'gender': 1, 'role_name': 'Tester', 'second_role_name': 'Partner', 'named': True,
        'map_id': 100001001001,
        'start_task': 11002, 'start_task_type': 1, 'start_step_idx': 0,
        'items_default': [],
        'migrated': 2,
        'unlocked_cases_default': [1001, 1002],
        'completed_tasks_default': [],
        'task_finish_claimed_default': [],
        'team_level_default': 15, 'team_exp_default': 0,
        'letters_replied_default': [], 'shop_purchases_default': {}, 'world_time_default': 0,
        'accepted_tasks_default': [],
        'side_tasks_activated': sorted(side_tasks_seeded),
    }
    if tp_plan:
        baseline['tutorial_recruitment_seed'] = (
            'absent (items_default [], no roster seed); real 10720 pool 1001 single pull '
            'after authored type1 cost grant'
        )
        baseline['tutorial_recruitment_plan'] = {
            'owner': tp_plan.get('owner'),
            'grant_action': tp_plan.get('grant_action'),
            'wait_action': tp_plan.get('wait_action'),
            'pool_id': tp_plan.get('pool_id'),
            'cost': tp_plan.get('cost'),
            'provenance': tp_plan.get('provenance'),
        }
    provenance = _build_provenance(acct, [progress_file, prog_file], baseline, fixture_writes)
    state.publish_state(progress, prog, provenance)
    detail['seed'] = {
        'start_task': 11002, 'start_step_idx': 0,
        'completed_tasks': [], 'items': [], 'roster_seeded': False,
        'letters_replied': [], 'affinity_seeded': False,
        'side_tasks': side_ids, 'case_stages_seeded': case_stages_seeded,
        'tutorial_recruitment': tp_plan,
        'fixture_writes': fixture_writes,
        'fixture_provenance': provenance,
        'completion_fixture_kinds': provenance['completion_fixture_kinds'],
        'setup_fixture_kinds': provenance['setup_fixture_kinds'],
        'staged_case_completion_affecting': bool(case_stages_seeded),
    }

    all_rows = []
    side_req_total = 0

    # Session A: 11002 with type20 side tasks 91001/91003 and real tutorial pull.
    side_reqs, side_meta = _side_requests(side_specs, rid, npc_maps)
    a_reqs, a_meta = _chain_requests('11002', 1, seqs['11002'], rid, npc_maps)
    a_reqs, a_meta, tp_inserted = _with_tutorial_pull(a_reqs, a_meta, tp_plan, '11002')
    if tp_plan and not tp_inserted:
        errors.append('11002 tutorial pull request was not inserted after cost-grant action')
    a_reqs = side_reqs + a_reqs
    a_meta = side_meta + a_meta
    rows = state.run(rp, base.login(acct) + a_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    bad_reply = []
    _check_meta_replies(rows, L, a_meta, errors, bad_reply)
    if bad_reply:
        errors.append(f'11002 1202/error replies: {bad_reply[:3]}')
    upds = [u for r in rows for u in base.task_updates(r)]
    finish_11002 = any(t == 11002 and u == 2 for t, s, u in upds)
    if not finish_11002:
        errors.append('11002 did not emit 10302 FINISH')
    p_a = state.progress()
    prg_a = state.prog()
    task_a = p_a.get('task') or {}
    traversed_11003 = task_a.get('task_id') == 11003 and task_a.get('step_idx') == 0
    if not traversed_11003:
        errors.append(f'11002 finish did not start 11003 naturally: {task_a}')
    roster_a = state.roster()
    if 1004 not in roster_a:
        errors.append(f'character 1004 was not granted by 11002 tutorial pull: {roster_a}')
    tutorial_ev = None
    if tp_plan:
        tutorial_ev, tp_probs = _tutorial_pull_evidence(tp_plan, rows, L, p_a, prg_a, roster_a, [])
        errors.extend(tp_probs)
        detail['tutorial_pull'] = tutorial_ev
    for p in side_ids:
        if int(p) not in (prg_a.get('completed_tasks') or []):
            errors.append(f'type20 prerequisite {p} did not finish')
    detail['finish_11002'] = finish_11002
    detail['started_11003_naturally'] = traversed_11003
    detail['character_1004_owned'] = 1004 in roster_a
    detail['side_task_completions'] = sorted(int(x) for x in (prg_a.get('completed_tasks') or []))
    side_req_total += len(side_reqs)

    # Session B: 11003 natural (real 10402 shop purchase).
    b_reqs, b_meta = _chain_requests('11003', 1, seqs['11003'], rid, npc_maps, shop_goods=SHOP_GOODS_11003)
    rows = state.run(rp, base.login(acct) + b_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    bad_reply = []
    _check_meta_replies(rows, L, b_meta, errors, bad_reply)
    if bad_reply:
        errors.append(f'11003 1202/error replies: {bad_reply[:3]}')
    upds = [u for r in rows for u in base.task_updates(r)]
    finish_11003 = any(t == 11003 and u == 2 for t, s, u in upds)
    if not finish_11003:
        errors.append('11003 did not emit 10302 FINISH')
    p_b = state.progress()
    prg_b = state.prog()
    task_b = p_b.get('task') or {}
    started_41005 = task_b.get('task_id') == 41005 and task_b.get('step_idx') == 0
    if not started_41005:
        errors.append(f'11003 finish did not start 41005 naturally: {task_b}')
    shop_ok = (prg_b.get('shop_purchases') or {}).get('202') == 1
    if not shop_ok:
        errors.append(f'shop purchase 10402 did not persist shop_purchases[202]: {prg_b.get("shop_purchases")}')
    letters_seen = _letter_23002_ids(rows)
    letter_store = state.doc('story_letters')
    delivered_ids = list(letter_store.get('delivered') or [])
    letter_delivered = 31150007 in letters_seen or 31150007 in delivered_ids
    if not letter_delivered:
        errors.append('story letter 31150007 was not delivered when 41005 activated')
    detail['finish_11003'] = finish_11003
    detail['started_41005_naturally'] = started_41005
    detail['shop_purchase_202'] = shop_ok
    detail['letter_31150007_delivered'] = letter_delivered
    detail['letter_23002_seen'] = letters_seen

    # Session C: 41005 letter reply + authored actions.
    rows = state.run(rp, base.login(acct))
    L = len(base.login(acct))
    all_rows.extend(rows)
    redelivered = _letter_23002_ids(rows)
    if redelivered:
        errors.append(f'story letter re-delivered on reconnect: {redelivered}')
    detail['letter_redelivered_on_login'] = redelivered
    c_reqs, c_meta = [], []
    c_reqs.append((23005, fv(1, 31150007) + fv(2, 5001)))
    c_meta.append(('reply', '41005', 31150007))
    mreqs, mmeta = _chain_requests('41005', 1, seqs['41005'], rid, npc_maps)
    c_reqs += mreqs
    c_meta += mmeta
    rows = state.run(rp, base.login(acct) + c_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    bad_reply = []
    _check_meta_replies(rows, L, c_meta, errors, bad_reply)
    if bad_reply:
        errors.append(f'41005 1202/error replies: {bad_reply[:3]}')
    upds = [u for r in rows for u in base.task_updates(r)]
    finish_41005 = any(t == 41005 and u == 2 for t, s, u in upds)
    if not finish_41005:
        errors.append('41005 did not emit 10302 FINISH')
    p_c = state.progress()
    prg_c = state.prog()
    task_c = p_c.get('task') or {}
    started_41012 = task_c.get('task_id') == 41012 and task_c.get('step_idx') == 0
    if not started_41012:
        errors.append(f'41005 finish did not start 41012 naturally: {task_c}')
    replied = any(list(x) == [31150007, 5001] for x in (prg_c.get('letters_replied') or []))
    if not replied:
        errors.append(f'letter 31150007 reply not persisted: {prg_c.get("letters_replied")}')
    bag_c = {int(i): int(n) for i, n in (p_c.get('items') or [])}
    gift_before = bag_c.get(21900006, 0)
    if gift_before < 1:
        errors.append(f'gift item 21900006 not granted by 41005: {bag_c}')
    detail['finish_41005'] = finish_41005
    detail['started_41012_naturally'] = started_41012
    detail['letter_replied'] = replied
    detail['gift_item_before_gift'] = gift_before

    # Session D1: 41012 steps 1-2 enter 41012003, type53 quota prepared once.
    step_41012_3 = tasks['41012']['steps'].index('41012003')
    step_41012_4 = tasks['41012']['steps'].index('41012004')
    d1_map_reqs = map_requests(rid, '100001001001')
    d1_reqs = d1_map_reqs + [
        (10303, fv(1, 4101200100) + fv(2, 1) + fv(3, 1)),
        (10303, fv(1, 4101200200) + fv(2, 1) + fv(3, 1)),
    ]
    d1_meta = [('map', '41012', f'map{i}') for i in range(len(d1_map_reqs))] + [
        ('main', '41012', 4101200100), ('main', '41012', 4101200200)]
    rows = state.run(rp, base.login(acct) + d1_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    bad_reply = []
    _check_meta_replies(rows, L, d1_meta, errors, bad_reply)
    if bad_reply:
        errors.append(f'41012 step1-2 1202/error replies: {bad_reply[:3]}')
    d1_echoes = []
    for r in rows[L + len(d1_map_reqs):]:
        d1_echoes.extend(base.get_var(b, 2) for b in base.replies_of(r, 10304))
    if 4101200300 not in d1_echoes:
        errors.append(f'server did not mark type53 action 4101200300 prepared on step 41012003 entry: {d1_echoes}')
    p_d1 = state.progress()
    q_d1 = state.doc('affinity_quest')
    task_d1 = p_d1.get('task') or {}
    qe1 = (q_d1.get('quotas') or {}).get('4101200300') or {}
    quota_prepared = (qe1.get('prepared') is True and qe1.get('remaining') == 1
                      and qe1.get('original_count') == 1 and qe1.get('consumed') == 0
                      and qe1.get('recipient') == 1004 and qe1.get('task_id') == 41012
                      and qe1.get('step_idx') == step_41012_3)
    if not quota_prepared:
        errors.append(f'type53 quota not prepared once at step 41012003: {qe1}')
    task_at_41012003 = task_d1.get('task_id') == 41012 and task_d1.get('step_idx') == step_41012_3
    if not task_at_41012003:
        errors.append(f'41012 not parked at step 41012003 after steps 1-2: {task_d1}')
    prog_list = {int(a): int(c) for a, c in (task_d1.get('progress') or [])}
    if prog_list.get(4101200300) != 1:
        errors.append(f'type53 action 4101200300 not marked progress 1: {task_d1.get("progress")}')
    detail['quota_prepared'] = qe1
    detail['task_at_41012003'] = task_at_41012003

    # Session D2: pre-gift type42 report is blocked; duplicate type53 report is inert.
    d2_reqs = [
        (10303, fv(1, 4101200301) + fv(2, 1) + fv(3, 1)),
        (10303, fv(1, 4101200300) + fv(2, 1) + fv(3, 1)),
    ]
    rows = state.run(rp, base.login(acct) + d2_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    pre_row = rows[L] if L < len(rows) else None
    pre_reps = _action_ack_replies(pre_row, 4101200301)
    pregift_result = _action_ack_result(pre_row, 4101200301)
    pregift_blocked = bool(pre_reps) and pregift_result not in (None, 0, 1203)
    if not pregift_blocked:
        errors.append(f'pre-gift type42 report 4101200301 was not blocked: {[b.hex() for b in pre_reps]}')
    dup_row = rows[L + 1] if L + 1 < len(rows) else None
    upds_d2 = [u for r in rows for u in base.task_updates(r)]
    if upds_d2:
        errors.append(f'pre-gift reports emitted task updates: {upds_d2}')
    p_d2 = state.progress()
    q_d2 = state.doc('affinity_quest')
    pregift_task_unchanged = (p_d2.get('task') or {}) == task_d1
    if not pregift_task_unchanged:
        errors.append(f'pre-gift reports changed task state: {task_d1} -> {p_d2.get("task")}')
    if q_d2 != q_d1:
        errors.append('pre-gift reports changed quota store')
    detail['pregift_blocked'] = pregift_blocked
    detail['pregift_result'] = pregift_result
    detail['pregift_duplicate_type53_result'] = _action_ack_result(dup_row, 4101200300)
    detail['pregift_task_unchanged'] = pregift_task_unchanged

    # Session D3: real 22306 gift consumes quota and clears type42.
    before_gift = state.snapshot()
    before_bag = {int(i): int(n) for i, n in ((before_gift.get('progress') or {}).get('items') or [])}
    gift_req = (22306, fv(1, OWNED_BASE + 1004) + fb(2, fv(1, 21900006) + fv(2, 1)))
    rows = state.run(rp, base.login(acct) + [gift_req])
    L = len(base.login(acct))
    all_rows.extend(rows)
    gift_row = rows[L] if L < len(rows) else None
    gift_reps = base.replies_of(gift_row, 22307) if gift_row else []
    gift_result = base.get_var(gift_reps[0], 1) if gift_reps else None
    gift_accepted = bool(gift_reps) and gift_result in (None, 0)
    if not gift_accepted:
        errors.append(f'gift 22306 failed: {[b.hex() for b in gift_reps]}')
    gift_upds = base.task_updates(gift_row) if gift_row else []
    gift_advanced = any(t == 41012 and s == 41012004 for t, s, u in gift_upds)
    if not gift_advanced:
        errors.append(f'gift did not advance 41012 to step 41012004: {gift_upds}')
    p_d3 = state.progress()
    prg_d3 = state.prog()
    q_d3 = state.doc('affinity_quest')
    task_d3 = p_d3.get('task') or {}
    if not (task_d3.get('task_id') == 41012 and task_d3.get('step_idx') == step_41012_4):
        errors.append(f'41012 not persisted at step 41012004 after gift: {task_d3}')
    qe3 = (q_d3.get('quotas') or {}).get('4101200300') or {}
    quota_consumed = (qe3.get('remaining') == 0 and qe3.get('consumed') == 1
                      and qe3.get('prepared') is True and qe3.get('original_count') == 1)
    if not quota_consumed:
        errors.append(f'gift did not consume the prepared quota: {qe3}')
    bag_d3 = {int(i): int(n) for i, n in (p_d3.get('items') or [])}
    gift_consumed = bag_d3.get(21900006, 0) == max(0, before_bag.get(21900006, 0) - 1)
    if not gift_consumed:
        errors.append(f'gift item 21900006 not consumed: before={before_bag.get(21900006)} after={bag_d3.get(21900006)}')
    detail['gift_accepted'] = gift_accepted
    detail['gift_result'] = 0 if gift_result in (None, 0) else gift_result
    detail['gift_advanced_to_41012004'] = gift_advanced
    detail['gift_item_before_gift'] = before_bag.get(21900006, 0)
    detail['gift_item_after_gift'] = bag_d3.get(21900006, 0)
    detail['quota_consumed'] = qe3
    detail['gift_item_consumed'] = gift_consumed
    detail['affinity_gifts_1004'] = ((prg_d3.get('affinity') or {}).get('total_gifts') or {}).get('1004', 0)

    # Session D4: remaining authored 41012 actions finish the task.
    rem = [(aid, ad) for aid, ad in seqs['41012']
           if int(ad.get('server_target_type') or 0) not in (53, 42)
           and int(aid) not in (4101200100, 4101200200)]
    rem_reqs = [(10303, fv(1, int(aid)) + fv(2, 1) + fv(3, 1)) for aid, ad in rem]
    rem_meta = [('main', '41012', aid) for aid, ad in rem]
    rows = state.run(rp, base.login(acct) + rem_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    bad_reply = []
    _check_meta_replies(rows, L, rem_meta, errors, bad_reply)
    if bad_reply:
        errors.append(f'41012 remaining 1202/error replies: {bad_reply[:3]}')
    upds = [u for r in rows for u in base.task_updates(r)]
    finish_41012 = any(t == 41012 and u == 2 for t, s, u in upds)
    if not finish_41012:
        errors.append('41012 did not emit 10302 FINISH')
    p_d4 = state.progress()
    prg_d4 = state.prog()
    done_state = task_finished(p_d4, prg_d4, 41012)
    if not done_state:
        errors.append('41012 not finished in persisted state')
    all_upds = [u for r in all_rows for u in base.task_updates(r)]
    step_updates = sum(1 for t, s, u in all_upds if t == 41012 and u in (0, 3))
    reward_frames = sum(1 for r in all_rows for c, _ in r.get('decoded', []) if c in (10212, 10217, 10404))
    all_newcomers = _newcomer_10107_ids(all_rows)
    detail['finish_41012'] = finish_41012
    detail['persisted_finish'] = done_state
    detail['finish_claimed_41012'] = 41012 in (prg_d4.get('task_finish_claimed') or [])

    # Session D5: reconnect must not duplicate FINISH or mutate persisted state.
    snap_before = state.snapshot()
    rows = state.run(rp, base.login(acct))
    all_rows.extend(rows)
    reconnect_updates = [u for r in rows for u in base.task_updates(r)]
    dup_finish = any(t == 41012 and u == 2 for t, s, u in reconnect_updates)
    if reconnect_updates:
        errors.append(f'reconnect emitted task updates: {reconnect_updates}')
    if dup_finish:
        errors.append('reconnect duplicated 41012 FINISH')
    snap_after = state.snapshot()
    reconnect_unchanged = snap_after == snap_before
    if not reconnect_unchanged:
        changed = [k for k in snap_before if snap_before.get(k) != snap_after.get(k)]
        errors.append(f'reconnect changed persisted state keys: {changed}')
    detail['reconnect_updates'] = reconnect_updates
    detail['reconnect_no_duplicate_finish'] = not dup_finish
    detail['reconnect_state_unchanged'] = reconnect_unchanged

    # Session D6: post-finish duplicate events are inert; absent-item gift rejected.
    snap_before = state.snapshot()
    d6_reqs = [
        (10303, fv(1, 4101200301) + fv(2, 1) + fv(3, 1)),
        (10303, fv(1, 4101200600) + fv(2, 1) + fv(3, 1)),
        (23005, fv(1, 31150007) + fv(2, 5001)),
        (22306, fv(1, OWNED_BASE + 1004) + fb(2, fv(1, 21900001) + fv(2, 1))),
    ]
    rows = state.run(rp, base.login(acct) + d6_reqs)
    L = len(base.login(acct))
    all_rows.extend(rows)
    post_updates = [u for r in rows for u in base.task_updates(r)]
    if post_updates:
        errors.append(f'post-finish duplicate events emitted task updates: {post_updates}')
    snap_after = state.snapshot()
    post_unchanged = snap_after == snap_before
    if not post_unchanged:
        changed = [k for k in snap_before if snap_before.get(k) != snap_after.get(k)]
        errors.append(f'post-finish duplicate events changed persisted state keys: {changed}')
    rej_row = rows[L + 3] if L + 3 < len(rows) else None
    rej_reps = base.replies_of(rej_row, 22307) if rej_row else []
    absent_gift_code = base.get_var(rej_reps[0], 1) if rej_reps else None
    absent_gift_rejected = bool(rej_reps) and absent_gift_code not in (None, 0)
    if not absent_gift_rejected:
        errors.append(f'gift of absent item 21900001 was not rejected: {[b.hex() for b in rej_reps]}')
    detail['post_finish_duplicate_updates'] = post_updates
    detail['post_finish_duplicates_unchanged'] = post_unchanged
    detail['post_finish_absent_gift_rejected'] = absent_gift_rejected
    detail['post_finish_absent_gift_code'] = absent_gift_code

    status = 'passed' if not errors else 'failed'
    classification = _fixture_classification(provenance)
    return {
        'task_id': '41012',
        'task_type': 1,
        'status': status,
        'actions': len(seqs['41012']),
        'side_actions': side_req_total,
        'type20_deps': side_ids,
        'verification_category': classification['verification_category'],
        'pointer_handoff': False,
        'fixture_assisted': classification['fixture_assisted'],
        'chain': list(CHAIN_41012),
        'chain_actions': sum(len(seqs[t]) for t in CHAIN_41012),
        'seeded_prerequisites': classification['seeded_prerequisites'],
        'fixture_writes': list(fixture_writes),
        'fixture_provenance': provenance,
        'completion_fixture_kinds': classification['completion_fixture_kinds'],
        'setup_fixture_kinds': classification['setup_fixture_kinds'],
        'fixture_notes': _fixture_notes(provenance),
        'provisional_compatibility': _provisional_entries(CHAIN_41012),
        'tutorial_pull': detail.get('tutorial_pull'),
        'finish': bool(finish_41012),
        'step_updates': step_updates,
        'persisted_finish': bool(done_state),
        'reward_frames': reward_frames,
        'newcomer_chars': sorted(set(all_newcomers)),
        'newcomer_events': len(all_newcomers),
        'details': detail,
        'errors': errors,
    }


def _world_time_step_position(task_def, steps, acts, aid):
    """Authored (step_id, step_idx) containing action aid, or (None, None)."""
    step_id = str((acts.get(str(aid)) or {}).get('step_id') or '')
    step_list = [str(s) for s in (task_def.get('steps') or [])]
    if step_id in step_list:
        return step_id, step_list.index(step_id)
    for sid in step_list:
        if str(aid) in [str(x) for x in ((steps.get(str(sid)) or {}).get('actions') or [])]:
            return sid, step_list.index(sid)
    return None, None


def _world_time_evidence(plan_info, row, tasks, steps, acts, pr, prg):
    """Validate one ordered 20012 event from its reply row and persisted state.

    Returns (evidence_dict, problems). The row must carry 20013 before any
    10302, the wait action must appear at progress 1 on the wait step in a
    10302 frame, the frame or persisted task must advance past the wait step,
    and the persisted clock must equal the target with an anchor.
    """
    aid = plan_info['action_id']
    owner = plan_info['owner']
    target = plan_info['target_minute']
    tdef = tasks.get(str(owner)) or {}
    step_id, step_idx = _world_time_step_position(tdef, steps, acts, aid)
    ev = {
        'action_id': aid, 'owner': owner, 'role': plan_info['role'],
        'target_minute': target, 'request_cmd': int(plan_info.get('request_cmd', 20012)),
        'wait_step_id': step_id, 'wait_step_idx': step_idx,
    }
    problems = []
    if row is None:
        ev.update({
            'reply_20013': False, 'slip_echo': None,
            'reply_20013_before_10302': False, 'wait_action_progress_1': False,
            'step_advanced_in_row': False, 'persisted_past_wait': False,
            'persisted_clock': None, 'persisted_clock_exact': False,
            'persisted_clock_anchor': False, 'reconnect_checked': False,
        })
        return ev, [f'time {owner} action {aid}: no reply row']
    cmds = [c for c, _ in row.get('decoded', [])]
    reps13 = base.replies_of(row, 20013)
    ev['reply_20013'] = bool(reps13)
    ev['slip_echo'] = base.get_var_from(base.parse_fields(reps13[0]), 2) if reps13 else None
    if not reps13:
        problems.append(f'time {owner} action {aid}: missing 20013')
    elif ev['slip_echo'] != target:
        problems.append(f'time {owner} action {aid}: 20013 slip echo {ev["slip_echo"]} != {target}')
    idx13 = cmds.index(20013) if 20013 in cmds else None
    idx10302 = next((i for i, c in enumerate(cmds) if c == 10302), None)
    ev['reply_20013_before_10302'] = bool(idx13 is not None and (idx10302 is None or idx13 < idx10302))
    if not ev['reply_20013_before_10302']:
        problems.append(f'time {owner} action {aid}: 20013 did not precede 10302 frames {cmds}')
    upds = [u for u in base.task_updates(row) if u[0] is not None and int(u[0]) == int(owner)]
    tact = [t for t in base.task_update_actions(row) if t[0] is not None and int(t[0]) == int(owner)]
    ev['row_task_updates'] = [list(u) for u in upds]
    ev['row_task_update_actions'] = [
        [t[0], t[1], [list(x) for x in t[2]]] for t in tact
    ]
    wait_frame = any(
        str(t[1]) == str(step_id)
        and any(str(a) == str(aid) and int(p or 0) >= 1 for a, p in (t[2] or []))
        for t in tact
    )
    ev['wait_action_progress_1'] = bool(wait_frame)
    if not wait_frame:
        problems.append(f'time {owner} action {aid}: no 10302 progress 1 for wait action on step {step_id}')
    step_list = [str(s) for s in (tdef.get('steps') or [])]
    next_step_id = None
    if step_idx is not None and step_idx + 1 < len(step_list):
        next_step_id = step_list[step_idx + 1]
    ev['next_step_id'] = next_step_id
    advanced = any(int(u[2]) == 2 for u in upds) or (
        next_step_id is not None and any(str(u[1]) == str(next_step_id) for u in upds)
    )
    ev['step_advanced_in_row'] = bool(advanced)
    if not advanced:
        problems.append(f'time {owner} action {aid}: no 10302 step advance/FINISH after 20012 ({upds})')
    finished = task_finished(pr, prg, owner)
    ev['persisted_finished'] = bool(finished)
    if plan_info['role'] == 'side':
        side = (prg.get('side_tasks') or {}).get(str(owner))
        if side:
            sidx = side.get('step_idx')
            persisted_past = bool(finished) or (
                sidx is not None and step_idx is not None and int(sidx) > step_idx
            )
            ev['persisted_step_idx'] = sidx
        else:
            persisted_past = bool(finished)
            ev['persisted_step_idx'] = None
    else:
        task = pr.get('task') or {}
        tid_now = task.get('task_id')
        persisted_past = bool(finished)
        if not persisted_past and tid_now is not None and int(tid_now) != int(owner):
            persisted_past = True
        if not persisted_past and step_idx is not None:
            persisted_past = int(task.get('step_idx', 0)) > step_idx
        ev['persisted_task_id'] = tid_now
        ev['persisted_step_idx'] = task.get('step_idx')
    ev['persisted_past_wait'] = bool(persisted_past)
    if not persisted_past:
        problems.append(f'time {owner} action {aid}: persisted task did not advance past wait step {step_id}')
    wt_val = prg.get('world_time')
    ev['persisted_clock'] = wt_val
    if isinstance(wt_val, int) and not isinstance(wt_val, bool):
        ev['persisted_clock_exact'] = (wt_val % 1440 == target)
        ev['persisted_clock_forward_delta'] = (wt_val - target) % 1440
        if not ev['persisted_clock_exact']:
            problems.append(f'time {owner} action {aid}: persisted clock {wt_val} != target {target}')
    else:
        ev['persisted_clock_exact'] = False
        ev['persisted_clock_forward_delta'] = None
        problems.append(f'time {owner} action {aid}: persisted clock missing/invalid {wt_val!r}')
    anchor = prg.get('world_time_anchor_ms')
    ev['persisted_clock_anchor'] = bool(
        isinstance(anchor, int) and not isinstance(anchor, bool) and anchor > 0
    )
    if not ev['persisted_clock_anchor']:
        problems.append(f'time {owner} action {aid}: persisted clock anchor missing {anchor!r}')
    if prg.get('world_time_locked'):
        problems.append(f'time {owner} action {aid}: clock unexpectedly locked')
    return ev, problems


def _decoded_bag_changes(row):
    out = []
    for c, b in row.get('decoded', []):
        if c != 10212:
            continue
        f = base.parse_fields(b)
        reason = base.get_var_from(f, 1)
        for fn, wt, v in f:
            if fn == 2 and wt == 2:
                inf = base.parse_fields(v)
                iid = base.get_var_from(inf, 1)
                cnt = base.get_var_from(inf, 2)
                out.append({'reason': reason, 'item_id': iid, 'count': 0 if cnt is None else cnt})
    return out


def _decoded_awards(row):
    out = []
    for c, b in row.get('decoded', []):
        if c != 10217:
            continue
        f = base.parse_fields(b)
        show = base.get_var_from(f, 2)
        src = base.get_var_from(f, 3)
        for fn, wt, v in f:
            if fn == 1 and wt == 2:
                inf = base.parse_fields(v)
                out.append({
                    'item_id': base.get_var_from(inf, 1),
                    'count': base.get_var_from(inf, 2),
                    'show_type': show,
                    'source': src,
                })
    return out


def _find_ack_row(rows, L, aid):
    for row in rows[L:]:
        acks = _action_ack_replies(row, aid)
        if acks:
            return row, acks[0]
    return None, None


def _frames_before_ack(row, aid):
    decoded = row.get('decoded', [])
    for i, (c, b) in enumerate(decoded):
        if c == 10304 and base.get_var(b, 2) == int(aid):
            return {'decoded': decoded[:i]}
    return row


def _handin_ack_tail(row, aid):
    decoded = row.get('decoded', [])
    for i, (c, b) in enumerate(decoded):
        if c == 10304 and base.get_var(b, 2) == int(aid):
            tail = []
            for c2, b2 in decoded[i + 1:]:
                if c2 == 10304:
                    break
                tail.append((c2, b2))
            return tail
    return []


def _bag_count_map(items):
    out = {}
    for entry in items or []:
        try:
            iid, cnt = int(entry[0]), int(entry[1])
        except Exception:
            continue
        out[iid] = out.get(iid, 0) + cnt
    return out


def _item_handin_evidence(plan_info, rows, L, tasks, steps, acts, pr, prg, seed_items):
    """Validate ordered real type1 grant -> type2 hand-in events for one row.

    Requires every grant's 10303 ack result 0/progress 1 plus 10212 reason-10
    bag grant and 10217 source-10 award frames, the hand-in 10304 ack result
    0/progress 1 plus 10212 reason-31 zero-count spend frames, a same-row 10302
    step advance/FINISH, persisted task past the wait step, persisted zero cost
    items, and no pre-seeded cost item in the seed bag.
    """
    aid = str(plan_info['action_id'])
    owner = str(plan_info['owner'])
    role = plan_info['role']
    cost = [(int(i), int(c)) for i, c in plan_info['cost']]
    tdef = tasks.get(str(owner)) or {}
    step_id, step_idx = _world_time_step_position(tdef, steps, acts, aid)
    step_list = [str(s) for s in (tdef.get('steps') or [])]
    next_step_id = None
    if step_idx is not None and step_idx + 1 < len(step_list):
        next_step_id = step_list[step_idx + 1]
    ev = {
        'action_id': aid, 'owner': owner, 'role': role,
        'request_cmd': int(plan_info.get('request_cmd', 10303)),
        'cost': [[i, c] for i, c in cost],
        'wait_step_id': step_id, 'wait_step_idx': step_idx,
        'next_step_id': next_step_id, 'grant_events': [],
    }
    problems = []
    seeded = _bag_count_map(seed_items)
    seeded_cost = [[i, seeded.get(i, 0)] for i, _c in cost if seeded.get(i, 0)]
    ev['seeded_cost_items'] = seeded_cost
    ev['cost_items_pre_seeded'] = bool(seeded_cost)
    if seeded_cost:
        problems.append(f'item hand-in {owner} action {aid}: cost item(s) pre-seeded {seeded_cost}')
    for g in plan_info.get('grants', []):
        gaid = str(g['action_id'])
        gitems = [(int(i), int(c)) for i, c in g['items']]
        gstep_id, gstep_idx = _world_time_step_position(tdef, steps, acts, gaid)
        gev = {
            'action_id': gaid, 'items': [[i, c] for i, c in gitems],
            'step_id': gstep_id, 'step_idx': gstep_idx,
            'ack_10304': False, 'ack_result': None, 'ack_progress': None,
            'bag_change_10212': False, 'award_10217': False,
        }
        grow, ack = _find_ack_row(rows, L, gaid)
        if ack is None:
            problems.append(f'item hand-in {owner}: grant action {gaid} missing 10304 ack')
        else:
            res = base.get_var(ack, 1)
            gev['ack_10304'] = True
            gev['ack_result'] = 0 if res is None else res
            gev['ack_progress'] = base.get_var(ack, 4) or 0
            if gev['ack_result'] != 0 or gev['ack_progress'] < 1:
                problems.append(
                    f'item hand-in {owner}: grant action {gaid} ack result={gev["ack_result"]} '
                    f'progress={gev["ack_progress"]}'
                )
            pre = _frames_before_ack(grow, gaid)
            bags = _decoded_bag_changes(pre)
            awards = _decoded_awards(pre)
            bag_ok = all(
                any(x['reason'] == 10 and x['item_id'] == iid and x['count'] >= cnt for x in bags)
                for iid, cnt in gitems
            )
            gev['bag_change_10212'] = bag_ok
            if not bag_ok:
                problems.append(
                    f'item hand-in {owner}: grant action {gaid} missing 10212 reason-10 bag grant '
                    f'{gitems} (saw {bags})'
                )
            award_ok = all(
                any(x['item_id'] == iid and x['source'] == 10 and (x['count'] or 0) >= cnt for x in awards)
                for iid, cnt in gitems
            )
            gev['award_10217'] = award_ok
            if not award_ok:
                problems.append(
                    f'item hand-in {owner}: grant action {gaid} missing 10217 source-10 award '
                    f'{gitems} (saw {awards})'
                )
        ev['grant_events'].append(gev)
    hrow, hack = _find_ack_row(rows, L, aid)
    ev.update({
        'ack_10304': bool(hack), 'ack_result': None, 'ack_progress': None,
        'spend_frame_10212': False, 'spend_observed': [],
        'row_task_updates': [], 'row_task_update_actions': [],
        'step_advanced_in_row': False, 'persisted_finished': False,
        'persisted_past_wait': False, 'persisted_cost_items_zero': False,
    })
    if hack is None:
        problems.append(f'item hand-in {owner} action {aid}: missing 10304 ack')
    else:
        res = base.get_var(hack, 1)
        ev['ack_result'] = 0 if res is None else res
        ev['ack_progress'] = base.get_var(hack, 4) or 0
        if ev['ack_result'] != 0 or ev['ack_progress'] < 1:
            problems.append(
                f'item hand-in {owner} action {aid}: ack result={ev["ack_result"]} '
                f'progress={ev["ack_progress"]}'
            )
        pre = _frames_before_ack(hrow, aid)
        bags = _decoded_bag_changes(pre)
        ev['spend_observed'] = [[x['item_id'], x['count']] for x in bags if x['reason'] == 31]
        spend_ok = all(
            any(x['reason'] == 31 and x['item_id'] == iid and x['count'] == 0 for x in bags)
            for iid, _cnt in cost
        )
        ev['spend_frame_10212'] = spend_ok
        if not spend_ok:
            problems.append(
                f'item hand-in {owner} action {aid}: missing 10212 reason-31 zero-count spend '
                f'for {cost} (saw {bags})'
            )
        tail = _handin_ack_tail(hrow, aid)
        tail_row = {'decoded': tail}
        upds = [u for u in base.task_updates(tail_row) if u[0] is not None and int(u[0]) == int(owner)]
        tact = [t for t in base.task_update_actions(tail_row) if t[0] is not None and int(t[0]) == int(owner)]
        ev['row_task_updates'] = [list(u) for u in upds]
        ev['row_task_update_actions'] = [[t[0], t[1], [list(x) for x in t[2]]] for t in tact]
        advanced = any(int(u[2]) == 2 for u in upds) or (
            next_step_id is not None and any(str(u[1]) == str(next_step_id) for u in upds)
        )
        ev['step_advanced_in_row'] = bool(advanced)
        if not advanced:
            problems.append(f'item hand-in {owner} action {aid}: no 10302 step advance/FINISH ({upds})')
    finished = task_finished(pr, prg, owner)
    ev['persisted_finished'] = bool(finished)
    if role == 'side':
        side = (prg.get('side_tasks') or {}).get(str(owner))
        if side:
            sidx = side.get('step_idx')
            persisted_past = bool(finished) or (
                sidx is not None and step_idx is not None and int(sidx) > step_idx
            )
            ev['persisted_step_idx'] = sidx
        else:
            persisted_past = bool(finished)
            ev['persisted_step_idx'] = None
    else:
        task = pr.get('task') or {}
        tid_now = task.get('task_id')
        persisted_past = bool(finished)
        if not persisted_past and tid_now is not None and int(tid_now) != int(owner):
            persisted_past = True
        if not persisted_past and step_idx is not None:
            persisted_past = int(task.get('step_idx', 0)) > step_idx
        ev['persisted_task_id'] = tid_now
        ev['persisted_step_idx'] = task.get('step_idx')
    ev['persisted_past_wait'] = bool(persisted_past)
    if not persisted_past:
        problems.append(
            f'item hand-in {owner} action {aid}: persisted task did not advance past wait step {step_id}'
        )
    final_bag = _bag_count_map(pr.get('items'))
    cost_counts = [[i, final_bag.get(i, 0)] for i, _c in cost]
    ev['persisted_cost_items'] = cost_counts
    ev['persisted_cost_items_zero'] = all(c == 0 for _i, c in cost_counts)
    if not ev['persisted_cost_items_zero']:
        problems.append(
            f'item hand-in {owner} action {aid}: persisted cost items not consumed {cost_counts}'
        )
    return ev, problems


def _replay_wait_ms_arg(value):
    try:
        ms = int(value)
    except (TypeError, ValueError):
        raise argparse.ArgumentTypeError(f'replay wait must be an integer ms value, got {value!r}')
    if ms < MIN_REPLAY_WAIT_MS or ms > MAX_REPLAY_WAIT_MS:
        raise argparse.ArgumentTypeError(
            f'replay wait {ms} ms out of allowed range '
            f'{MIN_REPLAY_WAIT_MS}..{MAX_REPLAY_WAIT_MS} ms')
    return ms


DB_MODE_ACCOUNT_POLICY='operator_only'
DB_MODE_ACCOUNT_ACTOR='operator:g4-sweep'


def _default_db_tmp_dir():
 for key in ('TINSLEY_DB_TMP_DIR','TMPDIR','TEMP','TMP'):
  value=os.environ.get(key)
  if value:
   return Path(value)
 return Path(tempfile.gettempdir())


def db_mode_preflight(args):
 """Validate explicit DB-mode prerequisites without printing secrets."""
 db_exe=Path(args.db_exe)
 tools=Path(args.tools_exe)
 if not db_exe.is_file():
  raise dbmode.DbModeError(f'--db-exe not found: {db_exe}')
 if not tools.is_file():
  raise dbmode.DbModeError(f'--tools-exe not found: {tools}')
 env={k:v for k,v in os.environ.items()}
 # Both URL env vars must be present (values stay in memory/env only).
 dbmode.db_urls_from_env(env,require_migrator=True)
 tmp_dir=Path(args.db_tmp_dir) if getattr(args,'db_tmp_dir','') else _default_db_tmp_dir()
 tmp_dir.mkdir(parents=True,exist_ok=True)
 schema=dbmode.schema_version_check(db_exe,env=env)
 policy=dbmode.set_registration_policy(tools,DB_MODE_ACCOUNT_POLICY,env=env,actor=DB_MODE_ACCOUNT_ACTOR)
 ctx={
  'db_exe':str(db_exe),'tools_exe':str(tools),'env':env,'tmp_dir':str(tmp_dir),
  'state_timeout':2.0,'policy':policy.get('policy'),'schema':schema,
 }
 summary=dbmode.db_mode_summary(env,require_migrator=True)
 summary['schema_version']=schema.get('schema_version')
 summary['expected_schema_version']=schema.get('expected_schema_version')
 summary['registration_policy']=policy.get('policy')
 return ctx,summary


def create_db_account_state(db_ctx,acct):
 """Register one disposable DB account with a fresh in-memory password."""
 password=dbmode.generate_disposable_password(acct)
 reg=dbmode.register_disposable_account(
  db_ctx['tools_exe'],acct,password,env=db_ctx['env'],
  policy=db_ctx.get('policy') or DB_MODE_ACCOUNT_POLICY,
  actor=DB_MODE_ACCOUNT_ACTOR,
 )
 state=DbAccountState(db_ctx,acct,reg['account_id'],password)
 return state,reg


def _file_final_state_summary(data_dir,acct):
 """Compact persisted-state summary for a file-mode row (--record-final-state)."""
 env=FileAccountState(data_dir,acct).file_envelope()
 return dbmode.persisted_state_summary(env)


def db_seed_summary(state):
 meta=state.metadata() if state is not None else {}
 return {
  'storage':'postgres','account_id':meta.get('account_id'),
  'username_norm':meta.get('username_norm'),'import':meta.get('import'),
  'seed_readback':meta.get('seed_readback'),'state_rev_seed':meta.get('state_rev_seed'),
 }


def attach_row_storage(row,state=None,data_dir=None,acct=None,record_final=False,registered=None):
 """Attach DB state / final-state evidence to one result row."""
 if state is not None and getattr(state,'db_enabled',False):
  meta=state.metadata()
  if registered is not None:
   meta['registration']={'policy':DB_MODE_ACCOUNT_POLICY,'existing_account':bool(registered.get('existing_account')),
    'role_id':registered.get('role_id'),'status':registered.get('status')}
  row['storage_mode']='postgres'
  row['db_state']=meta
  if record_final:
   row['final_state']=copy.deepcopy(meta.get('persisted') or {})
 else:
  row['storage_mode']='file'
  if record_final and data_dir is not None and acct is not None:
   try:
    row['final_state']=_file_final_state_summary(data_dir,acct)
   except Exception as e:
    row['final_state_error']=str(e)
 return row


def row_error_text(exc,env=None):
 if isinstance(exc,SystemExit):
  text=f'SystemExit({exc.code!r})'
 else:
  text=repr(exc)
 return dbmode.sanitize_text(text,env if env is not None else os.environ)


def accumulate_db_summary(summary,state):
 """Fold one task's DB evidence counters into the run-level DB summary."""
 if summary is None or state is None or not getattr(state,'db_enabled',False):
  return
 meta=state.metadata()
 summary['state_reads_total']+=int(meta.get('reads_total') or 0)
 summary['final_state_rows']+=1
 if meta.get('import'):
  summary['seed_imports']+=1
 sc=meta.get('seed_readback') or {}
 if sc:
  if sc.get('ok'):
   summary['seed_checks_ok']+=1
  else:
   summary['seed_checks_failed']+=1
 lw=meta.get('last_wait')
 if isinstance(lw,dict) and lw and not lw.get('ok',True):
  summary['state_wait_timeouts']+=1


def build_arg_parser():
 ap=argparse.ArgumentParser()
 ap.add_argument('--port',type=int,default=41000)
 ap.add_argument('--data-dir',default=str(ROOT/'data'))
 ap.add_argument('--tools-exe',default=str(ROOT/'target/release/tinsley-tools.exe'))
 ap.add_argument('--out-json',default=str(ROOT/'docs/reports/quest-executable-results.json'))
 ap.add_argument('--out-md',default=str(ROOT/'docs/reports/quest-executable-results.md'))
 ap.add_argument('--limit',type=int,default=0)
 ap.add_argument('--task',default='')
 ap.add_argument('--shard-index',type=int,default=0)
 ap.add_argument('--shard-count',type=int,default=1)
 ap.add_argument('--no-letter-trigger-activation',action='store_true',
  help='defer Event=3 letter waits whose trigger task is not already active instead of activating the authored trigger as a completion-affecting fixture (negative-guard testing)')
 ap.add_argument('--replay-wait-ms',type=_replay_wait_ms_arg,default=DEFAULT_REPLAY_WAIT_MS,metavar='MS',
  help=(f'per-request replay read wait in milliseconds (default {DEFAULT_REPLAY_WAIT_MS}; '
        f'isolated retests use 300-350; allowed {MIN_REPLAY_WAIT_MS}-{MAX_REPLAY_WAIT_MS})'))
 ap.add_argument('--db-mode',action='store_true',
  help='explicitly run against a gated PostgreSQL account database (disposable DB accounts; no account state files are read or written)')
 ap.add_argument('--db-exe',default=str(ROOT/'target/debug/tinsley-db.exe'),
  help='tinsley-db executable used for schema checks and g3-import-state fixture imports (DB mode only)')
 ap.add_argument('--db-tmp-dir',default='',
  help='scratch directory for temporary fixture envelopes + DB child output files (DB mode only; default: scratch dir)')
 ap.add_argument('--record-final-state',action='store_true',
  help='record a compact persisted final_state summary on every result row')
 return ap


def main():
 a=build_arg_parser().parse_args()
 db_ctx=None; db_summary=None
 if a.db_mode:
  try:
   db_ctx,db_summary=db_mode_preflight(a)
  except dbmode.DbModeError as e:
   print('DB-MODE PREFLIGHT FAILED: '+dbmode.sanitize_text(str(e),os.environ),file=sys.stderr)
   raise SystemExit(2)
  db_summary.update({'accounts_registered':0,'seed_imports':0,'seed_checks_ok':0,'seed_checks_failed':0,
   'import_errors':0,'state_reads_total':0,'state_wait_timeouts':0,'final_state_rows':0})
 data=Path(a.data_dir); d=json.loads((data/'tasks.json').read_text()); tasks=d['tasks']; steps=d['steps']; acts=d['actions']
 report=json.loads((ROOT/'docs/reports/quest-compatibility-report.json').read_text())
 catalog=json.loads((data/'case_catalog.json').read_text()) if (data/'case_catalog.json').exists() else {}
 npc_maps=load_npc_maps(data)
 letters,reply_rows=load_letter_tables(data)
 qmap={q['task_id']:q for q in report['quests']}
 ids=[a.task] if a.task else sorted(tasks.keys(), key=lambda x:(len(x),x))
 if not a.task and a.shard_count>1: ids=[tid for i,tid in enumerate(ids) if i % a.shard_count == a.shard_index]
 if a.limit: ids=ids[:a.limit]
 rp=Replay(a.port,Path(a.tools_exe),data,wait_ms=a.replay_wait_ms)
 stamp=str(int(time.time()))[-5:]
 results=[]; counts=collections.Counter()
 for idx,tid in enumerate(ids):
  if a.task and tid!=a.task: continue
  q=qmap.get(str(tid)); t=tasks[tid]; qtype=int(t.get('task_type',1))
  unsupported=[]
  if q is not None:
   unsupported=[x for x in (q.get('unsupported_server_target_types') or []) if str(x) not in {str(t) for t in LETTER_WAIT_TYPES}]
  if q is None or unsupported:
   results.append({"task_id":tid,"status":"not_eligible_for_client_driver",
    "reason":("unsupported server target types: "+','.join(str(x) for x in unsupported)) if q is not None else 'not in scanner'})
   counts['not_eligible_for_client_driver']+=1; continue
  if tid=='41012':
   acct=f'qaud{stamp}{os.getpid()%100000}{idx}{uuid.uuid4().hex[:4]}'
   state=None; reg=None; db_reg_err=None
   if a.db_mode:
    try:
     state,reg=create_db_account_state(db_ctx,acct)
     db_summary['accounts_registered']+=1
    except dbmode.DbModeError as e:
     db_reg_err=dbmode.sanitize_text(str(e),db_ctx['env'])
   else:
    cleanup_account(data,acct)
   if db_reg_err:
    res={"task_id":tid,"task_type":qtype,"status":"error","actions":0,"chain":list(CHAIN_41012),
     "verification_category":"seeded_prerequisite","pointer_handoff":False,"fixture_assisted":True,
     "seeded_prerequisites":[],"fixture_writes":[],
     "fixture_provenance":{"schema_version":1,"account":acct,"error":"DB account registration failed before provenance emitted"},
     "fixture_notes":"chain aborted before per-run fixture provenance emission; not classified natural",
     "provisional_compatibility":_provisional_entries(CHAIN_41012),
     "errors":[f"db account registration failed: {db_reg_err}"],"storage_mode":"postgres"}
    results.append(res); counts['error']+=1; continue
   try:
    res=run_affinity_41012_chain(data,rp,acct,tasks,steps,acts,catalog,npc_maps,state=state)
    attach_row_storage(res,state if a.db_mode else None,data_dir=data,acct=acct,record_final=a.record_final_state,registered=reg)
   except (Exception,SystemExit) as e:
    res={"task_id":tid,"task_type":qtype,"status":"error","actions":0,"chain":list(CHAIN_41012),
     "verification_category":"seeded_prerequisite","pointer_handoff":False,"fixture_assisted":True,
     "seeded_prerequisites":[],"fixture_writes":[],
     "fixture_provenance":{"schema_version":1,"account":acct,"error":"chain raised before provenance emitted"},
     "fixture_notes":"chain aborted before per-run fixture provenance emission; not classified natural",
     "provisional_compatibility":_provisional_entries(CHAIN_41012),"errors":[row_error_text(e,db_ctx['env'] if db_ctx else None)]}
    attach_row_storage(res,state if a.db_mode else None,data_dir=data,acct=acct,record_final=a.record_final_state,registered=reg)
   finally:
    accumulate_db_summary(db_summary,state)
    state=None
    cleanup_account(data,acct)
   results.append(res); counts[res.get('status','error')]+=1; continue
  seq,problem=chosen_actions(tid,tasks,steps,acts)
  if problem or not seq:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":problem or 'no actions'})
   counts['not_drivable']+=1; continue
  bad_type=None
  for aid,ad in seq:
   st=int(ad.get('server_target_type') or 0)
   if st not in DRIVER_TYPES|MAP_TYPES:
    bad_type=(aid,st); break
   if st==17 and (ad.get('server_param2') or '').strip()=='2':
    bad_type=(aid,'17_mode2'); break
   if st==54 and (ad.get('server_param3') or '').strip()!='1':
    bad_type=(aid,'54_p3_0'); break
  if bad_type:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":f"action {bad_type[0]} server target {bad_type[1]} needs dedicated driver"})
   counts['not_drivable']+=1; continue
  tp_plan,tp_problem=plan_tutorial_pull(tid,seq,tasks,steps,acts)
  if tp_problem:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":tp_problem})
   counts['not_drivable']+=1; continue
  # type20 prerequisites: resolve each referenced task as an active side task driven by authored actions.
  dep_ids=[]; side_specs=[]; dep_problem=None
  for aid,ad in seq:
   if int(ad.get('server_target_type') or 0)==20:
    p=(ad.get('server_param1') or '').strip()
    if not p.isdigit() or p not in tasks:
     dep_problem=f'action {aid} type20 referenced task {p or "?"} missing'; break
    if p not in dep_ids:
     pseq,pprob=chosen_actions(p,tasks,steps,acts)
     if pprob or not pseq:
      dep_problem=f'type20 prerequisite task {p}: {pprob or "no actions"}'; break
     ptypes=[int(x.get('server_target_type') or 0) for _,x in pseq]
     allowed_p=DRIVER_TYPES|MAP_TYPES
     badp=[x for x in ptypes if x not in allowed_p]
     if badp:
      dep_problem=f'type20 prerequisite task {p} needs server target types {sorted(set(badp))}'; break
     if any(int(x.get('server_target_type') or 0)==17 and (x.get('server_param2') or '').strip()=='2' for _,x in pseq):
      dep_problem=f'type20 prerequisite task {p} uses type17 mode2 (evidence barrier)'; break
     if any(int(x.get('server_target_type') or 0)==54 and (x.get('server_param3') or '').strip()!='1' for _,x in pseq):
      dep_problem=f'type20 prerequisite task {p} uses type54 p3=0 (evidence barrier)'; break
     dep_ids.append(p); side_specs.append((p,int(tasks[p].get('task_type',1)),pseq))
  if dep_problem:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":dep_problem})
   counts['not_drivable']+=1; continue
  # Recursively include type20 prerequisites of prerequisite side tasks so
  # nested chains are driven in dependency order through real side completions.
  if side_specs:
   final=[]; seen_side=set()
   def collect_side(spec):
    p,pt,pseq=spec
    if p in seen_side: return
    for _,ad in pseq:
     if int(ad.get('server_target_type') or 0)==20:
      q=(ad.get('server_param1') or '').strip()
      if q.isdigit() and q in tasks and int(q) not in seen_side:
       qtyp=int(tasks[q].get('task_type',1))
       if qtyp<10:
        qseq=[(aid,acts[str(aid)]) for sid in tasks[q].get('steps',[]) for aid in steps.get(str(sid),{}).get('actions',[]) if str(aid) in acts]
        if q not in dep_ids: dep_ids.append(q)
        collect_side((q,qtyp,qseq))
    seen_side.add(p); final.append(spec)
   for sp in side_specs: collect_side(sp)
   side_specs=final
  as_side_main=any(int(ad.get('server_target_type') or 0)==28 for _,ad in seq)
  if as_side_main and side_specs:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":"type28 dungeon-clear task combined with type20 prerequisites needs combined driver"})
   counts['not_drivable']+=1; continue
  letter_plans,letter_problem=plan_letter_waits(tid,seq,side_specs,letters,reply_rows,tasks=tasks,activate_event3_triggers=not a.no_letter_trigger_activation)
  if letter_problem:
   results.append({"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":letter_problem})
   counts['not_drivable']+=1; continue
  acct=f'qaud{stamp}{os.getpid()%100000}{idx}{uuid.uuid4().hex[:4]}'
  state=None; reg=None; seed_provenance=None
  db_reg_err=None
  if a.db_mode:
   try:
    state,reg=create_db_account_state(db_ctx,acct)
    db_summary['accounts_registered']+=1
   except dbmode.DbModeError as e:
    db_reg_err=dbmode.sanitize_text(str(e),db_ctx['env'])
  else:
   cleanup_account(data,acct)
  if db_reg_err:
   results.append({"task_id":tid,"task_type":qtype,"status":"error","actions":0,
     "provisional_compatibility":_provisional_entries([str(tid)]),
     "errors":[f"db account registration failed: {db_reg_err}"],"storage_mode":"postgres"})
   counts['error']+=1; continue
  try:
   alltask=[(str(aid),acts[str(aid)]) for sid in t.get('steps',[]) for aid in steps.get(str(sid),{}).get('actions',[]) if str(aid) in acts]
   side_seed={p:{"task_id":int(p),"task_type":pt,"step_idx":0,"progress":[],"finished":[],"subquest":False} for p,pt,_ in side_specs}
   seed_actions=list(alltask)
   for p,pt,pseq in side_specs: seed_actions.extend(pseq)
   wt_plan,wt_has_type26,wt_fallback_reason=plan_world_time_events(tid,seq,side_specs,seed_actions,letter_plans)
   drive_world_time=bool(wt_plan)
   item_use_types=load_progression_item_use_types(data)
   ih_plan,ih_has_item,ih_fallback_reason=plan_item_handin_events(tid,seq,side_specs,seed_actions,item_use_types)
   drive_item_handin=bool(ih_plan)
   trigger_specs=delivery_trigger_specs(letter_plans,tasks)
   # Trigger task actions are deliberately NOT added to seed_actions/alltask/reqs:
   # only its step-0 activation is seeded, as a completion-affecting fixture.
   seed_state={} if a.db_mode else None
   conflict,seed_provenance=seed(data,acct,tid,qtype,seed_actions,side_seed,catalog,main_as_side=as_side_main,trigger_tasks=trigger_specs,drive_world_time=drive_world_time,drive_item_handin=drive_item_handin,write_files=not a.db_mode,state_out=seed_state,tutorial_plan=tp_plan)
   if conflict:
    conflict_cls=_fixture_classification(seed_provenance)
    row={"task_id":tid,"task_type":qtype,"status":"not_drivable","reason":conflict,
      "fixture_assisted":conflict_cls['fixture_assisted'],"fixture_writes":seed_provenance['fixture_writes'],
      "fixture_provenance":seed_provenance}
    attach_row_storage(row,state if a.db_mode else None,data_dir=data,acct=acct,record_final=a.record_final_state,registered=reg)
    results.append(row)
    counts['not_drivable']+=1; cleanup_account(data,acct); continue
   if a.db_mode:
    # DB seed envelope import + readback verification (no account state files).
    state.publish_state(seed_state['progress'],seed_state['prog'],seed_provenance)
    if not (state.seed_check or {}).get('ok'):
     raise RuntimeError('DB seed readback verification failed: '+json.dumps((state.seed_check or {}).get('diffs'),sort_keys=True)[:600])
   seeded_items=[]
   if drive_item_handin or tp_plan:
    if a.db_mode:
     seeded_items=list(seed_state['progress'].get('items') or [])
    else:
     try:
      seeded_items=list((json.loads((data/f'progress_{acct}.json').read_text()).get('items') or []))
     except Exception:
      seeded_items=[]
   reqs=[]; meta=[]
   rid=base.role_id_for(acct)
   for p,pt,pseq in side_specs:
    smi=0
    for aid,ad in pseq:
     st=int(ad.get('server_target_type') or 0)
     if st in LETTER_WAIT_TYPES:
      plan=letter_plans[str(aid)]
      if st==41:
       reqs.append((23005,fv(1,plan['letter'])+fv(2,plan['option']))); meta.append(('letter_reply',p,aid))
      else:
       reqs.append((23003,fv(1,plan['letter']))); meta.append(('letter_read',p,aid))
      smi+=1; continue
     if st in SIDE_AUTO_TYPES and ((st==20) or (st==44 and smi>0) or (st!=44 and smi>0)):
      smi+=1; continue
     if st==26 and drive_world_time and str(aid) in wt_plan:
      reqs.append((20012,fv(1,wt_plan[str(aid)]['target_minute']))); meta.append(('time',p,aid)); smi+=1; continue
     if st in MAP_TYPES or st==31:
      target=(ad.get('server_param1') or '').strip()
      if st==31 and not (target.isdigit() and int(target)!=0):
       p2=(ad.get('server_param2') or '').strip(); target=str(npc_maps.get(int(p2),'')) if p2.isdigit() else ''
      if st==31 and int(ad.get('map_id') or 0)>100:
       target=''  # instance-local authored NPC placement; interact in current instance
      for req in map_requests(rid,target):
       reqs.append(req); meta.append(('map',p,aid))
      if st==31:
       reqs.append((10303,fv(1,int(aid))+fv(2,pt)+fv(3,1))); meta.append(('side',p,aid))
      smi+=1
      continue
     reqs.append((10303,fv(1,int(aid))+fv(2,pt)+fv(3,1))); meta.append(('side',p,aid)); smi+=1
   # Server-auto waits complete from persisted state on step entry/after the
   # preceding action; reporting a later one again yields 1202/1203 after the
   # task already finished (see 99988 gate). Keep the first action report when
   # the task starts directly on an auto wait; skip later auto waits and all
   # type20 waits (completed by the side task finish event).
   main_seq=[]
   for mi,(aid,ad) in enumerate(seq):
    st=int(ad.get('server_target_type') or 0)
    if st in AUTO_WAIT_TYPES and st not in LETTER_WAIT_TYPES:
     continue
    if st==44 and mi>0: continue  # auto_complete_step_entry closes exit action when step becomes current
    main_seq.append((aid,ad))
   rid=base.role_id_for(acct); main_req_count=0
   main_kind='side' if as_side_main else 'main'
   for aid,ad in main_seq:
    st=int(ad.get('server_target_type') or 0)
    if as_side_main and st==28:
     did=(ad.get('server_param1') or '').strip()
     reqs.append((20204,fv(1,int(did))+fv(2,1))); meta.append(('dungeon',tid,aid)); main_req_count+=1
    elif st in LETTER_WAIT_TYPES:
     plan=letter_plans[str(aid)]
     if st==41:
      reqs.append((23005,fv(1,plan['letter'])+fv(2,plan['option']))); meta.append(('letter_reply',tid,aid))
     else:
      reqs.append((23003,fv(1,plan['letter']))); meta.append(('letter_read',tid,aid))
     main_req_count+=1
    elif st==26 and drive_world_time and str(aid) in wt_plan:
     reqs.append((20012,fv(1,wt_plan[str(aid)]['target_minute']))); meta.append(('time',tid,aid)); main_req_count+=1
    elif st in MAP_TYPES or st==31:
     target=(ad.get('server_param1') or '').strip()
     if st==31 and not (target.isdigit() and int(target)!=0):
      p2=(ad.get('server_param2') or '').strip(); target=str(npc_maps.get(int(p2),'')) if p2.isdigit() else ''
     if st==31 and int(ad.get('map_id') or 0)>100:
      target=''  # instance-local authored NPC placement
     for req in map_requests(rid,target):
      reqs.append(req); meta.append(('map',tid,aid)); main_req_count+=1
     if st==31:
      reqs.append((10303,fv(1,int(aid))+fv(2,qtype)+fv(3,1))); meta.append((main_kind,tid,aid)); main_req_count+=1
    else:
     reqs.append((10303,fv(1,int(aid))+fv(2,qtype)+fv(3,1))); meta.append((main_kind,tid,aid)); main_req_count+=1
   if tp_plan:
    reqs,meta,tp_inserted=_with_tutorial_pull(reqs,meta,tp_plan,str(tid))
    if not tp_inserted:
     raise RuntimeError('tutorial pull request not inserted after cost-grant action')
   rows=state.run(rp,base.login(acct)+reqs) if a.db_mode else rp.run(acct,base.login(acct)+reqs)
   L=len(base.login(acct))
   delivered_ids=set(_letter_23002_ids(rows[:L]))
   errs=[]; bad_reply=[]; step_adv=0; finish=False; side_finished=set()
   for aid,plan in sorted(letter_plans.items()):
    if plan['letter'] not in delivered_ids:
     errs.append(f"letter {plan['letter']} for action {aid} was not delivered on login (23002)")
   for row in rows:
    for u in base.task_updates(row):
     if u[2]==2 and int(u[0])==int(tid): finish=True
     if u[2]==2 and str(u[0]) in dep_ids: side_finished.add(str(u[0]))
     if int(u[0])==int(tid) and u[2] in (0,3): step_adv+=1
   letter_evidence={}
   time_rows={}
   for j,(kind,owner,aid) in enumerate(meta):
    row=rows[L+j] if L+j<len(rows) else None
    if row is None: errs.append(f'{kind} {owner} action {aid}: no row'); continue
    if kind=='dungeon':
     reps=base.replies_of(row,20205)
     if not reps: errs.append(f'dungeon clear {aid}: missing 20205')
     else:
      for b in reps:
       res=base.get_var(b,1)
       if res not in (None,0): bad_reply.append((owner,aid,res))
    elif kind in ('letter_reply','letter_read'):
     plan=letter_plans[str(aid)]
     rcmd=23006 if kind=='letter_reply' else 23004
     reps=base.replies_of(row,rcmd)
     reply_res=base.get_var(reps[0],1) if reps else None
     reply_letter=base.get_var(reps[0],2) if reps else None
     # Proto3 omits zero result; normalize an observed success to result 0.
     reply_result=0 if (reps and reply_res in (None,0)) else reply_res
     if not reps:
      errs.append(f'{kind} {owner} action {aid}: missing {rcmd}')
     else:
      res=reply_res
      if res not in (None,0): bad_reply.append((owner,aid,res))
      elif reply_letter!=plan['letter']:
       errs.append(f"{kind} {owner} action {aid}: {rcmd} letter {reply_letter} != {plan['letter']}")
     echoes=[b for b in base.replies_of(row,10304) if base.get_var(b,2)==int(aid)]
     echo_ok=any(base.get_var(b,1) in (None,0) and (base.get_var(b,3) or 0)>=1 for b in echoes)
     if not echo_ok:
      errs.append(f'{kind} {owner} action {aid}: missing 10304 echo/progress')
     owner_upds=[(str(t),int(s) if s is not None else None,int(u)) for t,s,u in base.task_updates(row) if str(t)==str(owner)]
     trow=tasks.get(str(owner)) or {}
     step_ids=[str(s) for s in (trow.get('steps') or [])]
     action_step_id=str((acts.get(str(aid)) or {}).get('step_id') or '')
     step_idx=step_ids.index(action_step_id) if action_step_id in step_ids else None
     if step_idx is None:
      for i,sid in enumerate(step_ids):
       if str(aid) in [str(x) for x in ((steps.get(str(sid)) or {}).get('actions') or [])]:
        step_idx=i; action_step_id=str(sid); break
     next_step_id=step_ids[step_idx+1] if step_idx is not None and step_idx+1<len(step_ids) else None
     advanced_ids=[s for t,s,u in owner_upds if u in (0,3)]
     letter_evidence[str(aid)]={
      'owner':str(owner),'reply_cmd':rcmd,'reply_present':bool(reps),
      'reply_result':reply_result,'reply_letter_id':reply_letter,
      'progress_echo_for_action':echo_ok,'row_task_updates':owner_upds,
      'action_step_id':action_step_id or None,'next_step_id':next_step_id,
      'advanced_step_ids':advanced_ids,
      'stepped_to_next':bool(next_step_id is not None and next_step_id in [str(x) for x in advanced_ids]),
     }
    elif kind=='time':
     info=wt_plan.get(str(aid)) or {}
     time_rows[str(aid)]=row
     reps=base.replies_of(row,20013)
     if not reps:
      errs.append(f'time {owner} action {aid}: missing 20013')
     else:
      echo=base.get_var_from(base.parse_fields(reps[0]),2)
      if echo!=info.get('target_minute'):
       errs.append(f"time {owner} action {aid}: 20013 slip echo {echo} != {info.get('target_minute')}")
    elif kind=='tutorial_pull':
     reps=base.replies_of(row,10721)
     if not reps:
      errs.append(f'tutorial_pull {owner} wait {aid}: missing 10721')
     else:
      for b in reps:
       res=base.get_var(b,1)
       if res not in (None,0): bad_reply.append((owner,aid,res))
    elif kind!='map':
     reps=_action_ack_replies(row,aid)
     if not reps: errs.append(f'{kind} {owner} action {aid}: missing 10304')
     else:
      for b in reps:
       res=base.get_var(b,1)
       if res not in (None,0,1203): bad_reply.append((owner,aid,res))
   if bad_reply: errs.append(f'1202/error replies: {bad_reply[:3]}')
   if a.db_mode:
    pr=state.progress()
    prg=state.prog()
    roster=state.roster()
   else:
    pr=json.loads((data/f'progress_{acct}.json').read_text())
    prg=json.loads((data/f'prog_{acct}.json').read_text())
    roster=_read_json(data/f'progress_{acct}_chars.json') or []
   done_state=(int(tid) in prg.get('completed_tasks',[])) if as_side_main else task_finished(pr,prg,tid)
   for p in dep_ids:
    if int(p) not in prg.get('completed_tasks',[]): errs.append(f'type20 prerequisite {p} did not finish')
    if p not in side_finished: errs.append(f'no 10302 FINISH for prerequisite {p}')
   wt_evidence=[]; wt_errors=[]
   for aid,info in sorted(wt_plan.items()):
    ev,probs=_world_time_evidence(info,time_rows.get(aid),tasks,steps,acts,pr,prg)
    wt_evidence.append(ev); wt_errors.extend(probs)
   errs.extend(wt_errors)
   ih_evidence=[]; ih_errors=[]
   for aid,info in sorted(ih_plan.items()):
    ev,probs=_item_handin_evidence(info,rows,L,tasks,steps,acts,pr,prg,seeded_items)
    ih_evidence.append(ev); ih_errors.extend(probs)
   errs.extend(ih_errors)
   tp_evidence=None; tp_errors=[]
   if tp_plan:
    tp_evidence,tp_errors=_tutorial_pull_evidence(tp_plan,rows,L,pr,prg,roster,seeded_items)
    errs.extend(tp_errors)
   re_ok=True; dup_finish=False; reconnect_checked=False
   ordered_driver=drive_world_time or drive_item_handin
   snap_before=_state_snapshot(data,acct,state=state if a.db_mode else None) if ordered_driver else None
   pr2=pr; prg2=prg
   ih_reconnect_acks=0; ih_reconnect_spend=0
   if not errs:
    reconnect_checked=True
    rows2=state.run(rp,base.login(acct)) if a.db_mode else rp.run(acct,base.login(acct))
    for r in rows2:
     for u in base.task_updates(r):
      if int(u[0])==int(tid) and u[2]==2: dup_finish=True
     for c,b in r.get('decoded',[]):
      if c==10304 and any(base.get_var(b,2)==int(a) for a in ih_plan):
       ih_reconnect_acks+=1
      if c==10212 and any(x['reason']==31 for x in _decoded_bag_changes(r)):
       ih_reconnect_spend+=1
    if a.db_mode:
     pr2=state.progress()
     prg2=state.prog()
    else:
     pr2=json.loads((data/f'progress_{acct}.json').read_text())
     prg2=json.loads((data/f'prog_{acct}.json').read_text())
    done2=(int(tid) in prg2.get('completed_tasks',[])) if as_side_main else task_finished(pr2,prg2,tid)
    if done2!=done_state: re_ok=False
    if dup_finish: errs.append('reconnect duplicated FINISH')
   snap_after=_state_snapshot(data,acct,state=state if a.db_mode else None) if (ordered_driver and reconnect_checked) else None
   state_reconnect_unchanged=(snap_before is not None and snap_after==snap_before)
   wt_reconnect_state_unchanged=state_reconnect_unchanged
   if reconnect_checked and drive_world_time and not state_reconnect_unchanged:
    errs.append('reconnect changed persisted state for ordered world-time row')
   if reconnect_checked and drive_item_handin and not state_reconnect_unchanged:
    errs.append('reconnect changed persisted state for ordered item hand-in row')
   for ev in wt_evidence:
    ev['reconnect_checked']=bool(reconnect_checked)
    ev['reconnect_state_unchanged']=bool(wt_reconnect_state_unchanged) if drive_world_time else None
    wt2=prg2.get('world_time')
    ev['reconnect_clock']=wt2
    if isinstance(wt2,int) and not isinstance(wt2,bool):
     d2=(wt2-int(ev['target_minute']))%1440
     ev['reconnect_clock_forward_delta']=d2
     ev['reconnect_clock_safe']=bool(d2<=WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES)
    else:
     ev['reconnect_clock_forward_delta']=None
     ev['reconnect_clock_safe']=False
    if reconnect_checked and not ev['reconnect_clock_safe']:
     errs.append(f"time {ev['owner']} action {ev['action_id']}: reconnect clock {wt2!r} not within {WORLD_TIME_RECONNECT_DRIFT_LIMIT_MINUTES}m forward of target {ev['target_minute']}")
   for ev in ih_evidence:
    ev['reconnect_checked']=bool(reconnect_checked)
    ev['reconnect_state_unchanged']=bool(state_reconnect_unchanged) if drive_item_handin else None
    ev['reconnect_cost_items']=[[i,_bag_count_map(pr2.get('items')).get(i,0)] for i,_c in ev['cost']]
    ev['reconnect_cost_items_zero']=all(c==0 for _i,c in ev['reconnect_cost_items'])
    ev['reconnect_ack_10304_count']=ih_reconnect_acks
    ev['reconnect_spend_frame_10212']=bool(ih_reconnect_spend)
    if reconnect_checked and drive_item_handin:
     if not ev['reconnect_cost_items_zero']:
      errs.append(f"item hand-in {ev['owner']} action {ev['action_id']}: reconnect cost items not empty {ev['reconnect_cost_items']}")
     if ih_reconnect_acks:
      errs.append(f"item hand-in {ev['owner']} action {ev['action_id']}: reconnect re-emitted {ih_reconnect_acks} 10304 ack frame(s)")
     if ih_reconnect_spend:
      errs.append(f"item hand-in {ev['owner']} action {ev['action_id']}: reconnect re-emitted 10212 reason-31 spend frame")
   if not finish: errs.append('no 10302 FINISH observed')
   if not done_state: errs.append('task not finished in persisted state')
   if not re_ok: errs.append('persistence changed on reconnect')
   status='passed' if not errs else 'failed'
   cls=_fixture_classification(seed_provenance)
   letter_waits=[{
     "action_id":aid,"wait_type":plan['wait_type'],"letter_id":plan['letter'],
     "option_id":plan['option'],"request_cmd":plan['request'],
     "delivered_23002":plan['letter'] in delivered_ids,
     "trigger_int_args":plan['trigger_int_args'],
     "delivery_trigger_task":plan.get('delivery_trigger_task'),
     "delivery_trigger_fixture":plan.get('delivery_trigger_fixture'),
     "evidence":letter_evidence.get(str(aid),{}),
   } for aid,plan in sorted(letter_plans.items())]
   row={"task_id":tid,"task_type":qtype,"status":status,"actions":len(main_seq),"side_actions":len(reqs)-main_req_count,
     "type20_deps":dep_ids,"verification_category":cls['verification_category'],"seeded_prerequisites":cls['seeded_prerequisites'],
     "fixture_assisted":cls['fixture_assisted'],"pointer_handoff":False,
     "fixture_writes":seed_provenance['fixture_writes'],"fixture_provenance":seed_provenance,
     "completion_fixture_kinds":cls['completion_fixture_kinds'],"setup_fixture_kinds":cls['setup_fixture_kinds'],
     "fixture_notes":_fixture_notes(seed_provenance),"letter_waits":letter_waits,
     "world_time_driver":"ordered_20012" if drive_world_time else ("legacy_seed_fallback" if wt_has_type26 else None),
     "world_time_fallback_reason":wt_fallback_reason,"world_time_waits":wt_evidence,
     "item_handin_driver":"ordered_type1_type2" if drive_item_handin else ("legacy_seed_fallback" if ih_has_item else None),
     "item_handin_fallback_reason":ih_fallback_reason,"item_handin_waits":ih_evidence,
     "tutorial_pull_driver":"real_10720_pool1001_single" if tp_plan else None,
     "tutorial_pull":tp_evidence,
     "delivery_trigger_tasks":sorted({str(s['task_id']) for s in trigger_specs}),
     "delivery_trigger_fixture_kind":EVENT3_TRIGGER_FIXTURE_KIND if trigger_specs else None,
     "letter_23002_login_ids":sorted(delivered_ids),
     "provisional_compatibility":_provisional_entries([str(tid)]),
     "finish":finish,"step_updates":step_adv,"persisted_finish":bool(done_state),
     "reconnect_checked":reconnect_checked,"reconnect_unchanged":bool(re_ok and reconnect_checked),
     "reconnect_duplicate_finish":bool(dup_finish),
     "reward_frames":sum(1 for r in rows for c,_ in r.get('decoded',[]) if c in (10212,10217,10404)),
     "newcomer_chars":sorted({cid for r in rows for c,b in r.get('decoded',[]) if c==10107 for cid in ([next((v for ff,ww,v in base.parse_fields(next((x for f,wv,x in base.parse_fields(b) if f==1 and wv==2), b'')) if ff==2 and ww==0), None)] if True else []) if cid is not None}),
     "newcomer_events":len([1 for r in rows for c,b in r.get('decoded',[]) if c==10107]),
     "errors":errs}
   attach_row_storage(row,state if a.db_mode else None,data_dir=data,acct=acct,record_final=a.record_final_state,registered=reg)
   results.append(row)
   counts[status]+=1
  except BaseException as e:
   if isinstance(e,KeyboardInterrupt): raise
   if not a.db_mode and not isinstance(e,Exception): raise
   row={"task_id":tid,"task_type":qtype,"status":"error","actions":len(seq),
        "provisional_compatibility":_provisional_entries([str(tid)]),"errors":[row_error_text(e,db_ctx['env'] if db_ctx else None)]}
   if seed_provenance is not None:
    err_cls=_fixture_classification(seed_provenance)
    row.update({"verification_category":err_cls['verification_category'],
      "seeded_prerequisites":err_cls['seeded_prerequisites'],"fixture_assisted":err_cls['fixture_assisted'],
      "pointer_handoff":False,"fixture_writes":seed_provenance['fixture_writes'],
      "fixture_provenance":seed_provenance,"fixture_notes":_fixture_notes(seed_provenance)})
   attach_row_storage(row,state if a.db_mode else None,data_dir=data,acct=acct,record_final=a.record_final_state,registered=reg)
   results.append(row)
   counts['error']+=1
  finally:
   accumulate_db_summary(db_summary,state)
   cleanup_account(data,acct)
  if a.shard_count>1 and (idx % 10 == 0):
   try:
    partial_doc={"partial":True,"counts":dict(counts),"results":results}
    if a.db_mode: partial_doc["storage"]={"mode":"postgres","db":dict(db_summary)}
    Path(a.out_json).write_text(json.dumps(partial_doc,indent=1))
   except Exception: pass
 out=Path(a.out_json); out.parent.mkdir(parents=True,exist_ok=True)
 doc={"generated":time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime()),"counts":dict(counts),"results":results}
 if a.db_mode:
  db_summary['rows_with_db_state']=sum(1 for r in results if isinstance(r.get('db_state'),dict))
  db_summary['rows_with_seed_readback']=sum(1 for r in results if isinstance(r.get('db_state'),dict) and r['db_state'].get('seed_readback'))
  db_summary['rows_with_seed_readback_ok']=sum(1 for r in results if isinstance(r.get('db_state'),dict) and (r['db_state'].get('seed_readback') or {}).get('ok'))
  db_summary['rows_final_state']=sum(1 for r in results if isinstance(r.get('final_state'),dict))
  db_summary['record_final_state']=bool(a.record_final_state)
  doc['storage']={"mode":"postgres","db":db_summary}
 else:
  doc['storage']={"mode":"file","record_final_state":bool(a.record_final_state),
   "rows_final_state":sum(1 for r in results if isinstance(r.get('final_state'),dict))}
 out.write_text(json.dumps(doc,indent=1))
 md=Path(a.out_md)
 by_status=collections.Counter(r['status'] for r in results)
 lines=["# Executable quest progression results","",
  f"Generated {time.strftime('%Y-%m-%d %H:%M:%S UTC',time.gmtime())} against port {a.port} using isolated seeded accounts (protocol-level simulation; not real-client verification).","",
  "Current reusable drivers: client action reports (0), reward/start/case actions (1, 7, 8, 15, 35), referenced-completed-task waits (20) driven by completing the referenced task through its own authored actions as an active side task, real letter reply/read waits (41/50) via 23005/23003 when the authored Event=3 letter is delivered by an active task and the exact option is derivable from authored tables (undelivered or ambiguous rows deferred not_drivable with the exact reason; the only automatic trigger fixture is the explicit proved mapping 21001/31150092/11010: 21001 activates authored predecessor 11010 at step 0 as an explicit completion-affecting fixture `pre_activated_event3_trigger_task`, labeled seeded_prerequisite/fixture-assisted while still requiring the real 23002/23003; no other pair guesses a trigger, unproved rows keep the exact deferral reason), and the fixture-assisted 41012 affinity chain (11002 -> 11003 -> 41005 -> 41012 with a real 10720 pool 1001 single tutorial pull at 11002's type3 ownership wait, whose cost item 21100001 x1 is granted by authored type1 reward action 1100205900 through the live 10303/reward path rather than seeded, plus a real 10402 shop purchase, real 23005 letter reply, type53 quota preparation at 41012003, pre-gift type42 block and real 22306 gift; no pointer handoff to 41005, no seeded completed tasks/rewards, but 11003 case stage 1002103 is staged finished and side tasks are activated; no seeded 11041004 unlock item or roster character). A single-wait type26 row is retired only for the explicitly verified quest 31081 (no letter wait): a real ordered 20012 request at the wait step with no seeded world_time; every other type26 row (including 11017 and rows combining type26 with a letter wait) keeps the legacy seeded fixture. A single type2 hand-in row is retired only for the explicitly verified quest 31015: ordered real type1 reward actions grant its exact cost items and the real type2 10303 report spends them, with no seeded inventory; every other type2/3 row keeps the legacy seeded inventory fixture. Per-run fixture provenance is emitted from actual seed writes. Quests needing map/scene transitions, case stages, timers, ownership, shop/letter, or dungeon-clear hooks are classified not_drivable with the exact reason.","",
  "| Status | Quests |","|---|---:|"]
 for k,v in sorted(by_status.items()): lines.append(f"| {k} | {v} |")
 fails=[r for r in results if r['status'] in ('failed','error')]
 if fails:
  lines+=["","## Failures","","| Task | Type | Actions | Errors |","|---|---:|---:|---|"]
  for r in fails[:200]: lines.append(f"| {r['task_id']} | {r.get('task_type','')} | {r.get('actions','')} | {'; '.join(r.get('errors',[]))} |")
 md.write_text('\n'.join(lines)+'\n')
 print('counts',dict(counts),'wrote',out)
if __name__=='__main__': main()
