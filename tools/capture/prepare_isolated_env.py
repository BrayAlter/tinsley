#!/usr/bin/env python3
"""Prepare an isolated acceptance stage using acceptance_env.prepare_stage."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import acceptance_env  # noqa: E402

if __name__ == "__main__":
    sys.exit(acceptance_env.prepare_main())
