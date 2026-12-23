#!/usr/bin/env python3
"""Generate data/gacha_rules.json from client banner tables.

The client tables declare banner identities, item pools and display lists, but
do not expose official draw weights, pity or duplicate conversion. This script
therefore emits a clearly-labelled LOCAL DEFAULT policy (SSR 1%, SR 9%, R 90%,
SSR hard pity per banner, 1/10 ticket costs, duplicate conversion into the
character constellation item or 21100006 for motives). It is not an official
probability table; edit the generated JSON to tune a local server.
"""
import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from gen_progression_tables import Table  # noqa: E402

# Live session banner parameters (observed in official responses).
LIVE = {
    1001: dict(activity=1001, currencies=[21100001], single=1, ten=10, ssr_pity=80,
               featured_pity=0, start=0, end=0, daily_limit=9999, max_draws=0,
               self_select_draws=200, open=True),
    1002: dict(activity=1002, currencies=[21100001], single=1, ten=10, ssr_pity=80,
               featured_pity=0, start=0, end=0, daily_limit=9999, max_draws=0,
               self_select_draws=0, open=False),
    2001: dict(activity=2001, currencies=[21100002], single=1, ten=10, ssr_pity=100,
               featured_pity=100, start=1790395200, end=1799035199, daily_limit=9999,
               max_draws=0, self_select_draws=0, open=True),
    3001: dict(activity=3001, currencies=[21100005], single=1, ten=10, ssr_pity=80,
               featured_pity=80, start=1790395200, end=1799035199, daily_limit=9999,
               max_draws=0, self_select_draws=0, open=True),
    4001: dict(activity=4001, currencies=[21100001], single=1, ten=8, ssr_pity=50,
               featured_pity=0, start=0, end=0, daily_limit=9999, max_draws=50,
               self_select_draws=0, open=True),
    2002: dict(activity=2002, currencies=[21100002], single=1, ten=10, ssr_pity=100,
               featured_pity=100, start=1790395200, end=0, daily_limit=9999,
               max_draws=0, self_select_draws=0, open=False),
    3002: dict(activity=3002, currencies=[21100005], single=1, ten=10, ssr_pity=80,
               featured_pity=80, start=1790395200, end=0, daily_limit=9999,
               max_draws=0, self_select_draws=0, open=False),
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tables", default=os.environ.get("TINSLEY_TABLES_DIR") or os.environ.get("PS_TABLE_DIR"))
    ap.add_argument("--progression", default="data/progression.json")
    ap.add_argument("--out", default="data/gacha_rules.json")
    a = ap.parse_args()
    cg = Table(a.tables, "c_gachatable")
    items = json.load(open(a.progression, encoding="utf-8"))["items"]
    pools = []
    for row in cg.rows:
        pid = int(row["ID"])
        cfg = LIVE.get(pid)
        if not cfg:
            continue
        def tier_items(key, total):
            ids = [int(x) for x in row.get(key, [])]
            ids = [i for i in ids if str(i) in items]
            out = []
            if not ids:
                return out
            each = total // len(ids)
            rem = total - each * len(ids)
            for n, iid in enumerate(ids):
                out.append({"item": iid, "weight": each + (1 if n < rem else 0)})
            return out
        rewards = []
        for tier, key, total in (("ssr", "DetailSSRItems", 100), ("sr", "DetailSRItems", 900), ("r", "DetailRItems", 9000)):
            for n, e in enumerate(tier_items(key, total)):
                e["tier"] = tier
                # Featured pickup: first SSR item on a banner carrying a featured guarantee.
                if tier == "ssr" and n == 0 and cfg["featured_pity"] > 0:
                    e["featured"] = True
                rewards.append(e)
        ssr_ids = [int(x) for x in row.get("DetailSSRItems", [])]
        pools.append({
            "id": pid,
            "sr_pity": 10,
            **{k: v for k, v in cfg.items() if k not in ("single", "ten")},
            "single_cost": cfg["single"],
            "ten_cost": cfg["ten"],

            "rewards": rewards,
            "self_select_items": ssr_ids if cfg["self_select_draws"] else [],
            "featured_item": ssr_ids[0] if cfg["featured_pity"] > 0 and ssr_ids else 0,
            "duplicate": {
                "character": {"item": 21100003, "count": 3, "constellation_base": 11801000},
                "motive": {"item": 21100006, "count": 15},
            },
            "evidence": "client c_gachatable banner lists; live pool costs/pity/schedule observed 2026-12-23; weights are local defaults, not official",
        })
    doc = {
        "scope": "local-default-not-official",
        "note": "Generated local policy. Official draw probabilities and duplicate conversion tables are not present in the client tables.",
        "pools": pools,
    }
    os.makedirs(os.path.dirname(a.out) or ".", exist_ok=True)
    json.dump(doc, open(a.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print("wrote", a.out, len(pools), "pools")


if __name__ == "__main__":
    main()
