#!/usr/bin/env python3
"""Before/after catalog description audit for Blueprint metadata resolver.

Compares two entities.json artifacts and reports malformed units, unresolved
placeholders, raw localization expressions, variant inconsistencies and the
remaining explicitly unresolved records. Deterministic output (no timestamps).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
from collections import Counter, defaultdict
from typing import Any

MALFORMED_PATTERNS = {
    "double_percent": re.compile(r"%%"),
    "percent_seconds": re.compile(r"\d%s(?!\w)"),
    "literal_plural": re.compile(r"\|plural\("),
    "residual_placeholder": re.compile(r"\{\d+\}"),
    "unresolved_localization_syntax": re.compile(r"\{[0-9]+\}\|"),
}


def sha(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def norm_effect(text: str | None) -> str | None:
    if not text:
        return None
    first, sep, rest = text.partition("\n")
    out = (rest if sep and rest.strip() else first).strip()
    if out.startswith("Set of 4:"):
        out = out[len("Set of 4:"):].strip()
    return re.sub(r"\s+", " ", out)


def collect(data: dict[str, Any]) -> dict[str, Any]:
    raw = data.get("raw_records") or {}
    entities = data.get("entities") or []
    raw_descs = [r for r in raw.values() if r.get("description")]
    variant_descs = [v for e in entities for v in (e.get("variants") or []) if v.get("description")]

    malformed_raw = Counter()
    malformed_examples: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for iid, r in sorted(raw.items(), key=lambda kv: (len(kv[0]), kv[0])):
        text = r.get("description_resolved") or ""
        if not text:
            continue
        found = [k for k, pat in MALFORMED_PATTERNS.items() if pat.search(text)]
        for k in found:
            malformed_raw[k] += 1
            if len(malformed_examples[k]) < 8:
                malformed_examples[k].append({
                    "item_id": iid,
                    "name": r.get("name"),
                    "source": r.get("description_params_source"),
                    "resolved": text[:240],
                })

    malformed_variant = Counter()
    for v in variant_descs:
        text = v.get("description_resolved") or ""
        if not text:
            continue
        for k, pat in MALFORMED_PATTERNS.items():
            if pat.search(text):
                malformed_variant[k] += 1

    status_raw = Counter(r.get("description_status") or "missing" for r in raw.values())
    status_variants = Counter(v.get("description_status") or "missing" for v in (v for e in entities for v in (e.get("variants") or [])))

    # Variant inconsistencies: same canonical entity, same template group, different resolved effect text.
    inconsistent_entities: list[dict[str, Any]] = []
    for e in entities:
        groups: dict[str, dict[str, list[str]]] = defaultdict(lambda: defaultdict(list))
        for v in e.get("variants") or []:
            text = norm_effect(v.get("description_resolved"))
            if not text:
                continue
            dl = ((raw.get(str(v.get("item_id"))) or {}).get("desc_loc_id")) or (v.get("description") or "")[:1]
            groups[str(dl)][text].append(str(v.get("item_id")))
        for dl, texts in groups.items():
            if len(texts) > 1:
                inconsistent_entities.append({
                    "entity_id": e.get("id"),
                    "entity_name": e.get("display_name") or e.get("name"),
                    "desc_loc_id": dl,
                    "distinct_resolved_texts": [
                        {"text": txt[:220], "item_ids": ids[:8], "count": len(ids)}
                        for txt, ids in sorted(texts.items())
                    ],
                })

    # Set effect conflicts explicitly retained.
    set_effect_conflicts = []
    set_sources = []
    for e in entities:
        if e.get("kind") != "implement_set":
            continue
        se = e.get("set_effect") or {}
        set_sources.append({
            "set_entity_id": e.get("id"),
            "set_name": e.get("display_name") or e.get("name"),
            "effect": se.get("resolved"),
            "params": se.get("params"),
            "source": se.get("source"),
            "conflicts": [
                {"item_id": c.get("item_id"), "params": c.get("params"), "resolved": c.get("resolved")}
                for c in (se.get("conflicts") or [])
            ],
        })
        for c in se.get("conflicts") or []:
            set_effect_conflicts.append({"entity_id": e.get("id"), "set_name": e.get("display_name"), **c})

    remaining = []
    for iid, r in sorted(raw.items(), key=lambda kv: (len(kv[0]), kv[0])):
        if r.get("description_status") in ("invalid_params", "unresolved_params"):
            remaining.append({
                "item_id": iid,
                "name": r.get("name"),
                "status": r.get("description_status"),
                "params": r.get("description_params"),
                "source": r.get("description_params_source"),
                "issues": r.get("description_issues") or [],
                "fallback_rejected": r.get("description_fallback_rejected"),
                "raw_template": r.get("description"),
            })

    sibling = []
    for iid, r in sorted(raw.items(), key=lambda kv: (len(kv[0]), kv[0])):
        if r.get("description_params_source") == "sibling_consensus":
            res = r.get("description_resolution") or {}
            sibling.append({
                "item_id": iid,
                "name": r.get("name"),
                "consensus_params": res.get("consensus_params"),
                "agreeing_variant_ids": res.get("agreeing_variant_ids"),
                "own_params": res.get("own_params"),
                "fallback_rejected": res.get("fallback_rejected"),
                "resolved": r.get("description_resolved"),
            })

    art_corrections = data.get("set_artwork_corrections") or []
    return {
        "source_sha256": None,
        "counts": {
            "raw_records": len(raw),
            "raw_with_description": len(raw_descs),
            "variants_with_description": len(variant_descs),
            "canonical_entities": len(entities),
        },
        "status_raw": dict(sorted(status_raw.items())),
        "status_variants": dict(sorted(status_variants.items())),
        "malformed_resolved_raw": dict(sorted(malformed_raw.items())),
        "malformed_resolved_variants": dict(sorted(malformed_variant.items())),
        "raw_localization_plural_expressions": sum(1 for r in raw.values() if "plural(" in (r.get("description") or "")),
        "malformed_examples": {k: v for k, v in malformed_examples.items()},
        "variant_inconsistent_entities": inconsistent_entities,
        "set_effect_conflicts": set_effect_conflicts,
        "set_effect_sources": set_sources,
        "remaining_unresolved_descriptions": remaining,
        "sibling_consensus_resolved": sibling,
        "set_artwork_corrections": art_corrections,
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--before", required=True)
    ap.add_argument("--after", required=True)
    ap.add_argument("--out-json", required=True)
    ap.add_argument("--out-md")
    args = ap.parse_args()
    before_path = pathlib.Path(args.before)
    after_path = pathlib.Path(args.after)
    before_data = json.loads(before_path.read_text(encoding="utf-8"))
    after_data = json.loads(after_path.read_text(encoding="utf-8"))
    before = collect(before_data)
    after = collect(after_data)
    before["source_sha256"] = sha(before_path)
    after["source_sha256"] = sha(after_path)
    report = {
        "schema": 1,
        "generated_by": "tools/blueprint/audit_descriptions.py",
        "before": before,
        "after": after,
        "summary": {
            "descriptions_inspected_before": before["counts"]["raw_with_description"],
            "descriptions_inspected_after": after["counts"]["raw_with_description"],
            "malformed_resolved_before": sum(before["malformed_resolved_raw"].values()),
            "malformed_resolved_after": sum(after["malformed_resolved_raw"].values()),
            "plural_literal_before": before["malformed_resolved_raw"].get("literal_plural", 0),
            "plural_literal_after": after["malformed_resolved_raw"].get("literal_plural", 0),
            "unresolved_before": before["status_raw"].get("unresolved_params", 0),
            "invalid_after": after["status_raw"].get("invalid_params", 0),
            "unresolved_after": after["status_raw"].get("unresolved_params", 0),
            "inconsistent_entities_before": len(before["variant_inconsistent_entities"]),
            "inconsistent_entities_after": len(after["variant_inconsistent_entities"]),
            "sibling_consensus_corrected": len(after["sibling_consensus_resolved"]),
            "set_effect_conflicts_retained": len(after["set_effect_conflicts"]),
            "set_artwork_corrections": len(after["set_artwork_corrections"]),
        },
        "regression_cases": {},
    }
    # Explicit regression cases
    for label, iid in (("cinderella_lv1", "72500017"), ("cinderella_lv60", "72805175")):
        rb = before_data["raw_records"].get(iid) or {}
        ra = after_data["raw_records"].get(iid) or {}
        report["regression_cases"][label] = {
            "item_id": iid,
            "before_status": rb.get("description_status"),
            "before_params": rb.get("description_params"),
            "before_resolved": rb.get("description_resolved"),
            "after_status": ra.get("description_status"),
            "after_params": ra.get("description_params"),
            "after_params_source": ra.get("description_params_source"),
            "after_resolved": ra.get("description_resolved"),
            "after_resolution": ra.get("description_resolution"),
        }
    for iid in ("72000012", "72040012", "71705124"):
        rb = before_data["raw_records"].get(iid) or {}
        ra = after_data["raw_records"].get(iid) or {}
        report["regression_cases"][f"seance_{iid}"] = {
            "item_id": iid,
            "before_resolved": rb.get("description_resolved"),
            "after_resolved": ra.get("description_resolved"),
        }
    se12b = next((e for e in before_data["entities"] if e.get("id") == "implement-set:12"), {})
    se12a = next((e for e in after_data["entities"] if e.get("id") == "implement-set:12"), {})
    report["regression_cases"]["seance_set_12"] = {
        "before_summary": se12b.get("summary"),
        "after_summary": se12a.get("summary"),
        "after_set_effect": se12a.get("set_effect"),
        "after_member_artwork": se12a.get("member_artwork"),
    }
    out_path = pathlib.Path(args.out_json)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps(report["summary"], ensure_ascii=False, indent=2))
    print("audit_json=", out_path, "sha256=", sha(out_path))
    if args.out_md:
        md = [
            "# Catalog description audit (before / after)",
            "",
            f"Before artifact: `{before['source_sha256']}`",
            f"After artifact: `{after['source_sha256']}`",
            "",
            "| Metric | Before | After |",
            "|---|---:|---:|",
            f"| Descriptions inspected (raw) | {report['summary']['descriptions_inspected_before']} | {report['summary']['descriptions_inspected_after']} |",
            f"| Malformed resolved units/placeholders | {report['summary']['malformed_resolved_before']} | {report['summary']['malformed_resolved_after']} |",
            f"| Literal `\\|plural(...)` in resolved text | {report['summary']['plural_literal_before']} | {report['summary']['plural_literal_after']} |",
            f"| Unresolved params status (raw) | {report['summary']['unresolved_before']} | {report['summary']['unresolved_after']} |",
            f"| Invalid params status (raw) | {before['status_raw'].get('invalid_params', 0)} | {report['summary']['invalid_after']} |",
            f"| Variant-inconsistent entities | {report['summary']['inconsistent_entities_before']} | {report['summary']['inconsistent_entities_after']} |",
            f"| Sibling consensus resolved records | 0 | {report['summary']['sibling_consensus_corrected']} |",
            f"| Set effect conflicts explicitly retained | 0 | {report['summary']['set_effect_conflicts_retained']} |",
            f"| Set artwork corrections (showcase -> member) | 0 | {report['summary']['set_artwork_corrections']} |",
        ]
        md += [
            "",
            "Raw localized templates containing `plural(...)` constructs: "
            f"{before['raw_localization_plural_expressions']} before / {after['raw_localization_plural_expressions']} after (source templates retained).",
            "",
            "Malformed resolved-text breakdown:",
            "",
            "| Category | Before | After |",
            "|---|---:|---:|",
        ]
        for key in ("double_percent", "percent_seconds", "literal_plural", "residual_placeholder", "unresolved_localization_syntax"):
            md.append(f"| {key} | {before['malformed_resolved_raw'].get(key, 0)} | {after['malformed_resolved_raw'].get(key, 0)} |")
        md += [
            "",
            "Remaining explicitly unresolved descriptions:",
            "",
        ]
        for r in after["remaining_unresolved_descriptions"]:
            md.append(f"- `{r['item_id']}` {r['name']}: {r['status']} — {'; '.join(r['issues'])}")
        if not after["remaining_unresolved_descriptions"]:
            md.append("- none")
        md += [
            "",
            "Explicit regression cases:",
            "",
            "| Case | Before | After |",
            "|---|---|---|",
            f"| Cinderella Lv 60 (`72805175`) | `{report['regression_cases']['cinderella_lv60']['before_resolved']}` | `{report['regression_cases']['cinderella_lv60']['after_resolved']}` |",
            f"| Cinderella Lv 1 (`72500017`) | `{report['regression_cases']['cinderella_lv1']['before_resolved']}` | `{report['regression_cases']['cinderella_lv1']['after_resolved']}` |",
            f"| Séance Whispers set (`implement-set:12`) | `{report['regression_cases']['seance_set_12']['before_summary']}` | `{report['regression_cases']['seance_set_12']['after_summary']}` |",
            f"| Forgive Me... (`71705124`) | `{str(report['regression_cases']['seance_71705124']['before_resolved']).replace(chr(10), ' ')}` | `{str(report['regression_cases']['seance_71705124']['after_resolved']).replace(chr(10), ' ')}` |",
            "",
            "Corrected parameter provenance: see `after.sibling_consensus_resolved`, `after.set_effect_sources`, `after.set_artwork_corrections` and `regression_cases.cinderella_lv60.after_resolution` in the JSON report.",
        ]
        pathlib.Path(args.out_md).write_text("\n".join(md) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
