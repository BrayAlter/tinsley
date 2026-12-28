#!/usr/bin/env python3
"""Focused fixture-assisted type53/type42 affinity chain test for quest 41012.

Runs the framework's 41012 driver against the running local server:
  11002 (authored type1 reward action 1100205900 grants cost item 21100001 x1
  through the live 10303/reward path; the driver sends a real 10720 pool 1001
  single tutorial pull at the 1100206101 type3 ownership wait, which grants
  character 1004 and emits 11002 FINISH/11003 start; type20 side tasks
  91001/91003 are driven through their authored actions)
  -> 11003 (real 10402 shop purchase for step 11003040)
  -> 41005 (real 23005 reply to letter 31150007; action 4100500400 grants
             gift item 21900006)
  -> 41012 (steps 1-2 enter 41012003 on map region 100; type53 quota prepared
            once; pre-gift type42 report 4101200301 is rejected; real 22306
            gift to owned character 1004 with 21900006 consumes the quota,
            advances to 41012004 and finishes the task; reconnect persists the
            FINISH without duplicates; post-finish duplicates are inert).

No completed tasks, roster, items, letters, shop purchases, world_time or
affinity are seeded, and there is no pointer handoff. The chain is still NOT
fixture-free: the start cursor (11002 step 0), the two type20 referenced side
tasks 91001/91003 active as side tasks, and 11003's authored case stage 1002103
are seeded. Stage 1002103 is treated as completion-affecting (it satisfies
11003's type18 case wait without driving evidence-board clues), so the result
must be fixture-assisted/seeded_prerequisite rather than natural_driver.
Character 1004 comes from the real 10720 tutorial pull, not a seeded unlock
item or roster entry.

Usage:
  python tools/capture/test_type53_natural.py [--port 41000] [--data-dir data]
"""
import argparse
import json
import os
import sys
import time
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import test_integrated_gameplay as base  # noqa: E402
from test_server_waits import Replay, cleanup_account  # noqa: E402
import quest_progression_framework as fw  # noqa: E402
import quest_verification_audit as audit  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--port', type=int, default=41000)
    ap.add_argument('--data-dir', default=str(ROOT / 'data'))
    ap.add_argument('--tools-exe', default=str(ROOT / 'target' / 'release' / 'tinsley-tools.exe'))
    args = ap.parse_args()
    data = Path(args.data_dir)
    tasks_doc = json.loads((data / 'tasks.json').read_text())
    tasks, steps, acts = tasks_doc['tasks'], tasks_doc['steps'], tasks_doc['actions']
    catalog_path = data / 'case_catalog.json'
    catalog = json.loads(catalog_path.read_text()) if catalog_path.exists() else {}
    npc_maps = fw.load_npc_maps(data)
    rp = Replay(args.port, Path(args.tools_exe), data)
    stamp = str(int(time.time() * 1000))[-9:]
    acct = f'itest53nat{stamp}{os.getpid() % 100000}{uuid.uuid4().hex[:6]}'
    cleanup_account(data, acct)
    failures = []
    result = None
    try:
        # Prove the seed starts clean: no roster/letter/affinity item files exist.
        for name in (f'progress_{acct}_chars.json', f'story_letters_{acct}.json',
                     f'affinity_quest_{acct}.json'):
            if (data / name).exists():
                failures.append(f'precondition: {name} unexpectedly exists before run')
        result = fw.run_affinity_41012_chain(data, rp, acct, tasks, steps, acts, catalog, npc_maps)
    except Exception as e:
        failures.append(f'chain raised: {e!r}')
    finally:
        cleanup_account(data, acct)

    def check(cond, msg):
        if not cond:
            failures.append(msg)

    if result is not None:
        d = result.get('details') or {}
        seed = d.get('seed') or {}
        check(result.get('status') == 'passed',
              f"chain status {result.get('status')}: {result.get('errors')}")
        check(result.get('task_id') == '41012' and result.get('task_type') == 1,
              f"unexpected target identity: {result.get('task_id')}/{result.get('task_type')}")
        check(result.get('chain') == ['11002', '11003', '41005', '41012'],
              f"unexpected chain: {result.get('chain')}")
        check(result.get('verification_category') == 'seeded_prerequisite',
              f"verification_category must be fixture-assisted seeded_prerequisite, got {result.get('verification_category')}")
        check(result.get('pointer_handoff') is False,
              f"pointer_handoff should stay False (no pointer handoff): {result.get('pointer_handoff')}")
        check(result.get('fixture_assisted') is True,
              f"fixture_assisted must be True: staged case 1002103 is completion-affecting (got {result.get('fixture_assisted')})")
        seeded = result.get('seeded_prerequisites') or []
        check(isinstance(seeded, list) and 'case_stage:1002103' in seeded,
              f"seeded_prerequisites must declare staged case 1002103: {seeded}")
        check(result.get('type20_deps') == ['91001', '91003'],
              f"type20 deps {result.get('type20_deps')}")
        check(result.get('finish') is True and result.get('persisted_finish') is True,
              f"finish={result.get('finish')} persisted_finish={result.get('persisted_finish')}")
        check(1004 in (result.get('newcomer_chars') or []),
              f"newcomer 1004 not observed in 10107 frames: {result.get('newcomer_chars')}")
        # Actual per-run fixture provenance recorded at seed write sites.
        writes = result.get('fixture_writes') or []
        stage_writes = [w for w in writes if isinstance(w, dict)
                        and w.get('kind') == 'pre_finished_case_stage_type18']
        check(any(w.get('action_id') == '1100322000'
                  and w.get('completion_affecting') is True
                  and (w.get('detail') or {}).get('stage_id') == 1002103
                  and (w.get('detail') or {}).get('unlocked_case') == 1002
                  for w in stage_writes),
              f"staged case 1002103 provenance missing/wrong: {stage_writes}")
        side_writes = [w for w in writes if isinstance(w, dict)
                       and w.get('kind') == 'active_side_task_activation']
        check({str((w.get('detail') or {}).get('task_id')) for w in side_writes} == {'91001', '91003'}
              and all(w.get('completion_affecting') is False for w in side_writes),
              f"active side task provenance missing/wrong: {side_writes}")
        prov = result.get('fixture_provenance') or {}
        check(prov.get('completion_fixture_kinds') == ['pre_finished_case_stage_type18'],
              f"completion fixture kinds {prov.get('completion_fixture_kinds')}")
        check(prov.get('setup_fixture_kinds') == ['active_side_task_activation'],
              f"setup fixture kinds {prov.get('setup_fixture_kinds')}")
        base_defaults = prov.get('baseline_defaults') or {}
        check(base_defaults.get('start_task') == 11002 and base_defaults.get('start_step_idx') == 0,
              f"baseline start cursor provenance wrong: {base_defaults}")
        # Seed honesty: no completed tasks, roster, items, letters or affinity.
        check(seed.get('completed_tasks') == [] and seed.get('items') == []
              and seed.get('roster_seeded') is False and seed.get('letters_replied') == []
              and seed.get('affinity_seeded') is False,
              f"forbidden seed detected: {seed}")
        check(seed.get('start_task') == 11002 and seed.get('start_step_idx') == 0,
              f"start cursor seed changed: {seed}")
        check(seed.get('case_stages_seeded') == [1002103]
              and seed.get('staged_case_completion_affecting') is True,
              f"staged case seed metadata wrong: {seed.get('case_stages_seeded')} / {seed.get('staged_case_completion_affecting')}")
        check(seed.get('fixture_writes') == writes,
              'result fixture_writes diverged from detail.seed.fixture_writes')
        # Real tutorial pull replaces the retired provisional step-entry unlock.
        provisional = result.get('provisional_compatibility') or []
        check(provisional == [],
              f"provisional Lorin compatibility must no longer be claimed: {provisional}")
        tpl = result.get('tutorial_pull') or {}
        check(tpl.get('driver') == 'real_10720_pool1001_single'
              and tpl.get('grant_action') == '1100205900'
              and tpl.get('wait_action') == '1100206101'
              and tpl.get('pool_id') == 1001
              and tpl.get('cost') == [21100001, 1],
              f"tutorial pull plan/evidence wrong: {tpl}")
        pe = tpl.get('pull_event') or {}
        check(pe.get('reply_10721') is True and pe.get('result') == 0
              and pe.get('cost_reply') == [21100001, 1]
              and pe.get('newcomer_1004') is True
              and pe.get('award_11041004') is True
              and pe.get('cost_bag_change_10212_reason46') is True
              and pe.get('finish_owner') is True,
              f"tutorial pull event evidence wrong: {pe}")
        ge = tpl.get('grant_event') or {}
        check(ge.get('ack_10304') is True and ge.get('bag_change_10212') is True
              and ge.get('award_10217') is True,
              f"tutorial cost-grant evidence wrong: {ge}")
        check(tpl.get('persisted_roster_1004_count') == 1
              and tpl.get('persisted_cost_item_count') == 0
              and tpl.get('persisted_unlock_item_in_bag') == 0
              and tpl.get('persisted_finished') is True,
              f"tutorial persisted evidence wrong: {tpl}")
        check(seed.get('tutorial_recruitment', {}).get('grant_action') == '1100205900'
              and seed.get('tutorial_recruitment', {}).get('wait_action') == '1100206101',
              f"tutorial plan not recorded in seed detail: {seed.get('tutorial_recruitment')}")
        # Audit contract: emitted metadata must classify as fixture-assisted, not natural/unknown.
        audit_report = audit.verify_report(
            {'generated': '2026-12-27T00:00:00Z', 'tested_commit': 'test',
             'counts': {'passed': 1}, 'results': [result]},
            compat_doc=None, tasks_doc=None, catalog_doc=None, npcs_doc=None)
        aq = next((q for q in audit_report.get('quests', []) if q.get('task_id') == '41012'), {})
        aq_ok = (aq.get('category') == 'protocol_fixture_assisted'
                 and aq.get('subcategory') in ('explicit_fixture_declaration', 'declared_fixture'))
        if 'disposition' in aq:
            aq_ok = aq_ok and aq.get('disposition') == 'declared_fixture'
        check(aq_ok,
              f"audit classification wrong: {aq.get('category')}/{aq.get('subcategory')}/{aq.get('disposition')}")
        check(audit_report.get('integrity', {}).get('ok') is True,
              f"audit integrity errors: {audit_report.get('integrity', {}).get('errors')}")
        # Natural traversal of every intervening step; no pointer handoff to 41005.
        check(d.get('finish_11002') is True, '11002 FINISH not observed')
        check(d.get('started_11003_naturally') is True,
              '11002 finish did not start 11003 naturally')
        check(d.get('finish_11003') is True, '11003 FINISH not observed')
        check(d.get('started_41005_naturally') is True,
              '11003 finish did not start 41005 naturally')
        check(d.get('shop_purchase_202') is True, 'real 10402 shop purchase 202 not persisted')
        check(d.get('character_1004_owned') is True, 'character 1004 not owned after 11002')
        check(d.get('letter_31150007_delivered') is True,
              'letter 31150007 was not delivered when 41005 activated')
        check(d.get('letter_redelivered_on_login') == [],
              f"letter re-delivered at login: {d.get('letter_redelivered_on_login')}")
        check(d.get('letter_replied') is True, 'letter 31150007 reply not persisted')
        check(d.get('finish_41005') is True, '41005 FINISH not observed')
        check(d.get('started_41012_naturally') is True,
              '41005 finish did not start 41012 naturally')
        check(d.get('gift_item_before_gift', 0) >= 1,
              f"gift item 21900006 not available before gift: {d.get('gift_item_before_gift')}")
        # Type53 quota prepared once at step 41012003, task parked before gift.
        q1 = d.get('quota_prepared') or {}
        check(q1.get('prepared') is True and q1.get('remaining') == 1
              and q1.get('original_count') == 1 and q1.get('consumed') == 0
              and q1.get('recipient') == 1004 and q1.get('task_id') == 41012
              and q1.get('step_idx') == 2,
              f"type53 quota not prepared once at step 41012003: {q1}")
        check(d.get('task_at_41012003') is True,
              '41012 not parked at step 41012003 before gift')
        # Pre-gift block.
        check(d.get('pregift_blocked') is True,
              f"pre-gift type42 report not blocked: result={d.get('pregift_result')}")
        check(d.get('pregift_result') not in (None, 0, 1203),
              f"pre-gift result {d.get('pregift_result')}")
        check(d.get('pregift_task_unchanged') is True,
              'pre-gift reports mutated task state')
        # Gift consumes quota, item, and clears type42 into step 41012004.
        check(d.get('gift_accepted') is True, f"gift rejected: {d.get('gift_result')}")
        check(d.get('gift_result') == 0, f"gift result {d.get('gift_result')}")
        check(d.get('gift_advanced_to_41012004') is True,
              'gift did not advance 41012 to 41012004')
        q2 = d.get('quota_consumed') or {}
        check(q2.get('remaining') == 0 and q2.get('consumed') == 1
              and q2.get('prepared') is True and q2.get('original_count') == 1,
              f"quota not consumed by gift: {q2}")
        check(d.get('gift_item_consumed') is True,
              f"gift item not consumed: before={d.get('gift_item_before_gift')} after={d.get('gift_item_after_gift')}")
        check(d.get('affinity_gifts_1004', 0) >= 1,
              f"affinity gift not recorded for 1004: {d.get('affinity_gifts_1004')}")
        # Finish, persistence, reconnect, post-finish negatives.
        check(d.get('finish_41012') is True, '41012 FINISH not observed')
        check(d.get('persisted_finish') is True, '41012 finish not persisted')
        check(d.get('finish_claimed_41012') is True, '41012 not in task_finish_claimed')
        check(d.get('reconnect_updates') == [], f"reconnect updates: {d.get('reconnect_updates')}")
        check(d.get('reconnect_no_duplicate_finish') is True,
              'reconnect duplicated 41012 FINISH')
        check(d.get('reconnect_state_unchanged') is True,
              'reconnect mutated persisted state')
        check(d.get('post_finish_duplicates_unchanged') is True,
              'post-finish duplicate events mutated persisted state')
        check(d.get('post_finish_absent_gift_rejected') is True,
              f"absent-item gift not rejected: code={d.get('post_finish_absent_gift_code')}")

    if failures:
        print('FAILURES:')
        for f in failures:
            print(' -', f)
        if result is not None:
            print('errors:', result.get('errors'))
        return 1
    print('PASS: fixture-assisted type53/type42 chain 41012 finished 11002 -> 11003 -> 41005 -> 41012 '
          '(quota prepared once, pre-gift blocked, gift consumed quota, finish persisted, '
          'reconnect/post-finish duplicates inert; staged case 1002103 declared completion-affecting, '
          'per-run fixture provenance emitted, real 10720 tutorial pull/cost-grant evidence recorded)')
    return 0


if __name__ == '__main__':
    sys.exit(main())
