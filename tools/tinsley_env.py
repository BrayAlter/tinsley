"""Environment-driven paths for the client tooling.

Nothing machine-specific or game-specific lives in the repository; every script
reads its locations from environment variables:

    TINSLEY_PROJECT_DIR   folder that contains Content/, Binaries/ and Saved/
                          of the installed client (the project folder)
    TINSLEY_SAVED_DIR     optional override for the Saved folder
                          (default: <TINSLEY_PROJECT_DIR>/Saved)
    TINSLEY_PAK_PREFIX    prefix of the project's entries inside the paks
                          (the project folder name, used as "<prefix>/Content/...")
    TINSLEY_PAK_KEY       AES key (hex) of the main project pak
    TINSLEY_CDN_ADDR      CDN base URL written into the generated hot-update manifest
"""
from __future__ import annotations

import os

PROJECT_DIR = os.environ.get("TINSLEY_PROJECT_DIR", "").rstrip("/\\")
SAVED_DIR = os.environ.get("TINSLEY_SAVED_DIR", "") or (os.path.join(PROJECT_DIR, "Saved") if PROJECT_DIR else "")
PAKS_DIR = os.path.join(SAVED_DIR, "PersistentDownloadDir", "Paks") if SAVED_DIR else ""
BASE_RESOURCE_DIR = os.path.join(SAVED_DIR, "Paks", "BaseResource") if SAVED_DIR else ""
FAST_CACHE = os.path.join(SAVED_DIR, "FastCheckCache", "fast_check_cache.json") if SAVED_DIR else ""
CONTENT_DIR = os.path.join(PROJECT_DIR, "Content") if PROJECT_DIR else ""
PAK_PREFIX = os.environ.get("TINSLEY_PAK_PREFIX", "").strip("/\\")
PAK_KEY = os.environ.get("TINSLEY_PAK_KEY", "")
CDN_ADDR = os.environ.get("TINSLEY_CDN_ADDR", "http://127.0.0.1:8080/")


def pak_entry(rel: str) -> str:
    """Path of a file inside the project pak (e.g. 'Config/BaseVersion.ini')."""
    rel = rel.lstrip("/\\")
    return f"{PAK_PREFIX}/{rel}" if PAK_PREFIX else rel
