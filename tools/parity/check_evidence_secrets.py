#!/usr/bin/env python3
"""Scan G4 parity evidence for any secret-value leakage (safe: prints counts only)."""
from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
DEV = Path.home() / "tinsley-dev"
SECRETS = DEV / "secrets" / "dev-secrets.json"
EVIDENCE = DEV / "g4-evidence" / "parity"

sys.path.insert(0, str(HERE))
import g4_domain_parity as gp  # noqa: E402


def main() -> int:
    sec = gp.load_secrets()
    values = gp.secret_values(sec)
    files = [p for p in EVIDENCE.rglob("*") if p.is_file() and p.suffix.lower() in
             {".json", ".jsonl", ".log", ".txt", ".md"}]
    hits = []
    for p in files:
        try:
            text = p.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for v in values:
            if v and v in text:
                hits.append((str(p.relative_to(EVIDENCE)), len(v)))
                break
    print(json.dumps({"files_scanned": len(files), "secret_files": len(hits),
                      "hits": hits[:20], "secrets_logged": bool(hits)}, indent=1))
    return 1 if hits else 0


if __name__ == "__main__":
    sys.exit(main())
