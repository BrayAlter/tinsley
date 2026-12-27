#!/usr/bin/env python3
"""Extract real UE5.4 icon textures from unpacked Zen packages into PNGs.

Reads *unpacked* ``.uasset`` dumps (read-only, never the installed game client)
and writes PNGs to ``data/blueprint/assets/``:

    <stem>.png                 item icons referenced by C_ItemUITable.Icon
                               (collision-safe: folder prefix added only if two
                               different source assets share a stem)
    character_<cid>.png        character portraits for ids in
                               data/progression.json -> characters

Method (see docs/blueprint/ASSET-PROVENANCE.md for the full write-up):

1. Parse the UE5 Zen package summary: name map, export map, bulk-data map.
2. Decode the Texture2D export's FPropertyTag stream (starts at
   ``header_size + 1``; the export serialized data starts at ``header_size``)
   to read ``ImportedSize`` (IntPoint) and confirm the mip0 SizeX/SizeY kept
   right after the bulk payload.
3. Locate the inline bulk-data payload (``header_size + serial_offset``,
   ``serial_size`` bytes, flags 0x48) and verify it is ``PF_DXT5`` (BC3) with
   exactly ``ceil(w/4)*ceil(h/4)*16`` bytes.
4. Build a DDS header in memory around the payload and decode it to RGBA with
   Pillow (DDS/BC3 decoder), then validate the pixels (correct dimensions, not
   flat) before writing the PNG.

No network, no game client, no invented images.  Anything that cannot be
matched to a real unpacked asset, or fails validation, is skipped and reported.

Requires Pillow + numpy. Build the visual-reference raster dump separately, then run:
    python tools/blueprint/extract_icons.py [--source-dir DIR] [--out-dir DIR]

The source dir defaults to $BLUEPRINT_ICON_SOURCE or the unpacked dump location
described above. Re-runs are deterministic; files recorded in the previous
manifest.json that are no longer produced are removed.
"""
from __future__ import annotations

import argparse
import io
import json
import os
import re
import struct
import sys
import time
from collections import Counter
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))

import extract_catalog as ec  # noqa: E402  (reuses the ItemUI table reader)

DATA = ROOT / "data"
ASSETS = DATA / "blueprint" / "assets"
PROGRESSION_PATH = DATA / "progression.json"

# Unpacked icon dump (produced earlier from the private client's paks; the
# extractor only reads it).  Overridable with --source-dir / env var.
DEFAULT_SOURCE_DIR = Path(
    os.environ.get(
        "BLUEPRINT_ICON_SOURCE",
        str(
            Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData" / "Local"))
            / "hermes" / "cache" / "scratch" / "uicon_unpack_1"
        ),
    )
)

ICON_OBJECT_PREFIX = "/Game/UI/Common/Atlas/Icon/"
SAFE_NAME_RE = re.compile(r"^[A-Za-z0-9_-]{1,64}$")
PF_NAME_RE = re.compile(rb"PF_[A-Za-z0-9_]+")

# Character portrait candidates, in priority order (filename carries the
# character id explicitly; internal FName confirms it).  Skin variants
# (``_skin_N``) and unrelated bust/illustration art are NOT used.
CHAR_PORTRAIT_PATTERNS = (
    "Team/CharacterHead/icon_character_card_{cid}",
    "Team/CharacterHead/icon_character_card_large_{cid}",
    "Character/CharacterHead/icon_character_head_{cid}",
)

# DDS constants
DDSD_FLAGS = 0x00081007  # CAPS | HEIGHT | WIDTH | PIXELFORMAT | LINEARSIZE
DDPF_FOURCC = 0x4
DDSCAPS_TEXTURE = 0x1000
FOURCC_BY_PF = {"PF_DXT5": b"DXT5", "PF_BC3": b"DXT5", "PF_DXT1": b"DXT1", "PF_BC1": b"DXT1"}
BLOCK_BYTES_BY_PF = {"PF_DXT5": 16, "PF_BC3": 16, "PF_DXT1": 8, "PF_BC1": 8}


class ZenError(ValueError):
    """Raised when an unpacked asset does not parse as expected."""


# --------------------------------------------------------------------- Zen pkg
def _u32(d, o):
    return struct.unpack_from("<I", d, o)[0]


def _i32(d, o):
    return struct.unpack_from("<i", d, o)[0]


def _u64(d, o):
    return struct.unpack_from("<Q", d, o)[0]


def _i64(d, o):
    return struct.unpack_from("<q", d, o)[0]


def parse_zen_package(d):
    """Parse the UE5 Zen package summary (header, names, exports, bulk data)."""
    if len(d) < 64:
        raise ZenError("file too small")
    pk = {}
    pk["has_ver"] = _u32(d, 0)
    pk["hdr_size"] = _u32(d, 4)
    pk["name_idx"] = _u32(d, 8) & 0x3FFFFFFF
    pk["name_num"] = _u32(d, 12)
    pk["flags"] = _u32(d, 16)
    pk["cooked_hdr_size"] = _u32(d, 20)
    pk["imp_map_off"] = _i32(d, 28)
    pk["exp_map_off"] = _i32(d, 32)
    pk["ebe_off"] = _i32(d, 36)
    if not (52 <= pk["hdr_size"] < len(d)):
        raise ZenError(f"bad header_size {pk['hdr_size']}")
    for k in ("imp_map_off", "exp_map_off", "ebe_off"):
        if not (52 <= pk[k] <= len(d)):
            raise ZenError(f"bad {k} {pk[k]}")
    o = 52
    pk["zen_ver"], pk["ue4"], pk["ue5"], pk["lic"] = (_i32(d, o + 4 * i) for i in range(4))
    ncv = _u32(d, o + 16)
    o += 20
    if ncv > 64:
        raise ZenError(f"implausible custom version count {ncv}")
    o += 20 * ncv
    # name batch
    num = _u32(d, o)
    nbytes = _u32(d, o + 4)
    o += 16 + num * 8
    if num > 100000 or nbytes > len(d):
        raise ZenError(f"implausible name batch num={num} bytes={nbytes}")
    lens = []
    for _ in range(num):
        ln = struct.unpack_from(">h", d, o)[0]
        o += 2
        lens.append(ln)
    names = []
    for ln in lens:
        if ln < 0:
            ln = 0x8000 - ln  # i16::MIN - ln
            raw = d[o:o + ln * 2]
            o += ln * 2
            names.append(raw.decode("utf-16-le", "replace"))
        else:
            raw = d[o:o + ln]
            o += ln
            names.append(raw.decode("utf-8", "replace"))
    pk["names"] = names
    # bulk data map
    pad = _u64(d, o)
    o += 8 + pad
    bd_size = _i64(d, o)
    o += 8
    if bd_size < 0 or bd_size % 32 or bd_size > len(d):
        raise ZenError(f"bad bulk data map size {bd_size}")
    bds = []
    for _ in range(bd_size // 32):
        bds.append(
            dict(
                serial_offset=_i64(d, o),
                dup_serial_offset=_i64(d, o + 8),
                serial_size=_i64(d, o + 16),
                flags=_u32(d, o + 24),
                cooked_index=d[o + 28],
            )
        )
        o += 32
    pk["bulk_data"] = bds
    # export map
    n_exp = (pk["ebe_off"] - pk["exp_map_off"]) // 72
    if n_exp <= 0:
        raise ZenError("no exports")
    exps = []
    for i in range(n_exp):
        b = pk["exp_map_off"] + 72 * i
        exps.append(
            dict(
                serial_offset=_u64(d, b),
                serial_size=_u64(d, b + 8),
                obj_name=(_u32(d, b + 16) & 0x3FFFFFFF, _u32(d, b + 20)),
                outer=_u64(d, b + 24),
                cls=_u64(d, b + 32),
            )
        )
    pk["exports"] = exps
    return pk


def fname(names, idx, num):
    """Format an FName (index, number): number N renders as '<name>_<N-1>'."""
    base = names[idx] if 0 <= idx < len(names) else ""
    return f"{base}_{num - 1}" if num else base


def parse_texture_tags(d, pk, start, end):
    """Walk the FPropertyTag stream (UE5.4 complete type names).

    Returns (dims, tags) where dims is the ImportedSize (w, h) or None.
    Stops at the 'None' terminator tag.
    """
    names = pk["names"]
    o = start
    imported = None
    tags = []
    while o + 8 <= end:
        ni, nn = struct.unpack_from("<II", d, o)
        o += 8
        nidx = ni & 0x3FFFFFFF
        if nidx >= len(names):
            raise ZenError(f"bad tag name index {nidx} at {o - 8:#x}")
        nm = fname(names, nidx, nn)
        if nm == "None":
            break
        nodes = []
        remaining = 1
        while True:
            if o + 12 > end:
                raise ZenError("truncated property type")
            ti, tn = struct.unpack_from("<II", d, o)
            o += 8
            ic = _i32(d, o)
            o += 4
            nodes.append((names[ti & 0x3FFFFFFF], ic))
            remaining += ic - 1
            if remaining <= 0:
                break
            if len(nodes) > 16:
                raise ZenError("runaway property type")
        if o + 5 > end:
            raise ZenError("truncated property header")
        size = _i32(d, o)
        o += 4
        flags = d[o]
        o += 1
        if flags & 0x01:
            o += 4
        if flags & 0x02:
            o += 16
        if flags & 0x04:
            ext = d[o]
            o += 1
            if ext & 0x02:
                o += 2
        if size < 0 or o + size > end:
            raise ZenError(f"bad property size {size} for {nm}")
        data = d[o:o + size]
        o += size
        tags.append(nm)
        if nm == "ImportedSize" and size == 8:
            imported = struct.unpack("<ii", data)
    return imported, tags


def export_span(d, pk, export):
    """Byte range [start, end) of an export's serialized data."""
    start = pk["hdr_size"] + export["serial_offset"]
    end = start + export["serial_size"]
    if start < pk["hdr_size"] or end > len(d):
        raise ZenError("export span out of file bounds")
    return start, end


# ------------------------------------------------------------------ DXT5 -> PNG
def dds_header(w, h, fourcc, block_bytes, mipcount=1):
    """Build a 128-byte DDS header for a single-mip block-compressed texture."""
    linear = max(1, ((w + 3) // 4) * ((h + 3) // 4)) * block_bytes
    hdr = bytearray()
    hdr += b"DDS " + struct.pack("<I", 124) + struct.pack("<I", DDSD_FLAGS)
    hdr += struct.pack("<II", h, w) + struct.pack("<I", linear) + struct.pack("<I", 0)
    hdr += struct.pack("<I", mipcount) + b"\x00" * 44
    hdr += struct.pack("<I", 32) + struct.pack("<I", DDPF_FOURCC) + fourcc + b"\x00" * 20
    hdr += struct.pack("<I", DDSCAPS_TEXTURE) + b"\x00" * 16
    if len(hdr) != 128:
        raise AssertionError(len(hdr))
    return bytes(hdr)


def decode_texture(path, expected_stem=None):
    """Decode one unpacked Zen Texture2D asset.

    Returns dict(w, h, image, pixel_format, export_name, payload_len, tags).
    Raises ZenError when the asset is not a supported, consistent DXT texture.
    """
    d = Path(path).read_bytes()
    pk = parse_zen_package(d)
    exports = pk["exports"]
    export = exports[0]
    if expected_stem:
        for e in exports:
            if fname(pk["names"], e["obj_name"][0], e["obj_name"][1]) == expected_stem:
                export = e
                break
    start, end = export_span(d, pk, export)
    # Property tag stream starts one byte after the export serialized data
    # (the leading byte is part of the export header, not a tag).
    imported, tags = parse_texture_tags(d, pk, start + 1, end)
    if imported is None:
        raise ZenError("no ImportedSize tag")
    w, h = imported
    if not (1 <= w <= 8192 and 1 <= h <= 8192):
        raise ZenError(f"implausible ImportedSize {w}x{h}")
    # The post-property region of the export (before the bulk payload) names
    # the pixel format as ASCII.  Bound the scan at the earliest inline payload
    # start so compressed pixel bytes are never scanned for format names.
    inline = [e for e in pk["bulk_data"] if e["serial_offset"] >= 0 and e["serial_size"] > 0]
    if not inline:
        raise ZenError("no inline bulk-data payload")
    head_end = min(end, pk["hdr_size"] + min(e["serial_offset"] for e in inline))
    head = d[start + 1:head_end]
    pf_names = sorted(set(m.decode("ascii", "replace") for m in PF_NAME_RE.findall(head)))
    pf = next((p for p in pf_names if p in BLOCK_BYTES_BY_PF), None)
    if not pf:
        raise ZenError(f"unsupported or missing pixel format {pf_names}")
    block_bytes = BLOCK_BYTES_BY_PF[pf]
    expected_len = ((w + 3) // 4) * ((h + 3) // 4) * block_bytes
    bd = None
    for entry in inline:
        if entry["serial_size"] == expected_len:
            bd = entry
            break
    if bd is None:
        raise ZenError(
            f"no bulk-data entry of {expected_len} bytes (entries: "
            f"{[(e['serial_size'], e['flags']) for e in pk['bulk_data']]})"
        )
    p0 = pk["hdr_size"] + bd["serial_offset"]
    p1 = p0 + bd["serial_size"]
    if p0 < start or p1 > len(d):
        raise ZenError("bulk payload out of bounds")
    payload = d[p0:p1]
    # Mip0 SizeX/SizeY/SizeZ are kept right after the payload; they must agree
    # with ImportedSize (cross-check, not a guess).
    if p1 + 12 <= len(d):
        mx, my, mz = struct.unpack_from("<iii", d, p1)
        if (mx, my) != (w, h):
            raise ZenError(f"mip0 dims {mx}x{my} disagree with ImportedSize {w}x{h}")
    dds = dds_header(w, h, FOURCC_BY_PF[pf], block_bytes) + payload
    try:
        im = Image.open(io.BytesIO(dds))
        im.load()
    except Exception as exc:  # pragma: no cover - decoder failure path
        raise ZenError(f"DDS decode failed: {exc}") from exc
    if im.size != (w, h):
        raise ZenError(f"decoded size {im.size} != {w}x{h}")
    im = im.convert("RGBA")
    return dict(
        w=w,
        h=h,
        image=im,
        pixel_format=pf,
        export_name=fname(pk["names"], export["obj_name"][0], export["obj_name"][1]),
        payload_len=len(payload),
        bulk_flags=bd["flags"],
        tags=tags,
    )


def pixel_stats(im):
    """Validation stats for a decoded RGBA image.

    ``std_rgb`` is the largest RGB channel std; ``std_alpha`` the alpha std.
    White-on-transparent glyph masks (constant RGB, varying alpha) are real
    textures and are kept, so a flat RGB is not by itself a reject.
    """
    arr = np.asarray(im)
    flat = arr.reshape(-1, 4)
    std = flat.std(axis=0)
    colors = len(np.unique(flat, axis=0))
    return dict(
        std_rgb=float(max(std[:3])),
        std_alpha=float(std[3]),
        std_max=float(std.max()),
        alpha_frac=float((arr[..., 3] > 0).mean()),
        distinct_colors=int(colors),
    )


def is_usable(stats):
    """Reject flat / degenerate decodes (a real icon has real variation)."""
    return stats["distinct_colors"] >= 4 and stats["std_max"] >= 1.0


# ------------------------------------------------------------------ mapping
def build_source_index(source_dir):
    """relative posix path (no suffix) -> Path for every unpacked .uasset."""
    return {
        p.relative_to(source_dir).with_suffix("").as_posix(): p
        for p in sorted(source_dir.rglob("*.uasset"))
    }


def icon_path_variants(index):
    """Map every suffix of each indexed path to the full paths having it.

    Used to resolve an icon object path to an unpacked file by its path under
    ``/Game/UI/Common/Atlas/Icon/`` even when the dump nests it under an extra
    folder; a candidate is accepted only when exactly one file matches.
    """
    by_suffix = {}
    for rel in index:
        parts = rel.split("/")
        for i in range(len(parts)):
            by_suffix.setdefault("/".join(parts[i:]), []).append(rel)
    return by_suffix


def decode_icon_path(raw):
    """Return (relative-to-Atlas/Icon path or None, leaf stem) for an ItemUI Icon."""
    if raw is None:
        return None, None
    try:
        s = raw.decode("utf-8") if isinstance(raw, (bytes, bytearray)) else str(raw)
    except UnicodeDecodeError:
        return None, None
    s = s.replace("\\", "/")
    leaf = s.rsplit("/", 1)[-1].split(".", 1)[0]
    if not SAFE_NAME_RE.match(leaf):
        return None, None
    obj = s.split(".", 1)[0]
    rel = obj[len(ICON_OBJECT_PREFIX):] if obj.startswith(ICON_OBJECT_PREFIX) else None
    return rel, leaf


def resolve_item_icon(raw, index, by_suffix):
    """Resolve an ItemUI Icon object path to one unpacked relative path.

    Returns (rel, None) on success, (None, reason) otherwise.  Exact
    path-under-Atlas/Icon match wins; otherwise a unique suffix match is used.
    Ambiguous or missing assets are skipped (never guessed).
    """
    rel, leaf = decode_icon_path(raw)
    if leaf is None:
        return None, "unsafe_or_empty_stem"
    if rel and rel in index:
        return rel, None
    cands = by_suffix.get(rel, []) if rel else []
    if len(cands) == 1:
        return cands[0], None
    if len(cands) > 1:
        return None, "ambiguous_path"
    return None, "missing_asset"


def safe_png_name(rel, taken):
    """Collision-safe PNG file name for a source asset (usually '<stem>.png')."""
    stem = rel.rsplit("/", 1)[-1]
    if not SAFE_NAME_RE.match(stem):
        stem = re.sub(r"[^A-Za-z0-9_-]", "_", stem)[:64] or "icon"
    name = f"{stem}.png"
    if name in taken:
        parent = rel.rsplit("/", 1)[0].rsplit("/", 1)[-1] if "/" in rel else ""
        parent = re.sub(r"[^A-Za-z0-9_-]", "_", parent)[:32]
        name = f"{parent}_{stem}.png" if parent else f"{stem}_{abs(hash(rel)) % 100000}.png"
    return name


def render_png(index, rel, name, out_dir, max_size=0):
    """Decode one source asset, validate it, optionally downscale, save PNG.

    Returns a manifest record dict (without kind/item_ids/character_id), or
    raises (ZenError / struct.error / OSError) when the asset is unusable.
    """
    tex = decode_texture(index[rel], expected_stem=rel.rsplit("/", 1)[-1])
    st = pixel_stats(tex["image"])
    if not is_usable(st):
        raise ZenError(
            f"flat/degenerate decode (distinct={st['distinct_colors']}, std_max={st['std_max']:.2f})"
        )
    im = tex["image"]
    src_w, src_h = tex["w"], tex["h"]
    if max_size and max(src_w, src_h) > max_size:
        scale = max_size / max(src_w, src_h)
        im = im.resize(
            (max(1, round(src_w * scale)), max(1, round(src_h * scale))), Image.LANCZOS
        )
    im.save(out_dir / name, format="PNG")
    return {
        "file": name,
        "source": rel + ".uasset",
        "width": im.size[0],
        "height": im.size[1],
        "source_width": src_w,
        "source_height": src_h,
        "pixel_format": tex["pixel_format"],
        "bytes": (out_dir / name).stat().st_size,
        "distinct_colors": st["distinct_colors"],
        "alpha_fraction": round(st["alpha_frac"], 3),
    }


# ------------------------------------------------------------------ main
def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    ap.add_argument("--source-dir", type=Path, default=DEFAULT_SOURCE_DIR,
                    help="directory with unpacked .uasset dumps (default: %(default)s)")
    ap.add_argument("--out-dir", type=Path, default=ASSETS,
                    help="output directory for PNGs (default: data/blueprint/assets)")
    ap.add_argument("--max-size", type=int, default=0, metavar="PX",
                    help="downscale so the longest side is at most PX (0 = keep native size; default)")
    args = ap.parse_args(argv)

    source_dir = args.source_dir
    out_dir = args.out_dir
    if not source_dir.is_dir():
        print(f"ERROR: source dir not found: {source_dir}", file=sys.stderr)
        return 2
    out_dir.mkdir(parents=True, exist_ok=True)

    progression = json.loads(PROGRESSION_PATH.read_text(encoding="utf-8"))
    character_ids = sorted(int(k) for k in (progression.get("characters") or {}))
    item_ui, _ui_counts = ec.load_item_ui()

    index = build_source_index(source_dir)
    by_suffix = icon_path_variants(index)

    stats = Counter()
    dims_counter = Counter()
    pf_counter = Counter()
    failures = []          # (output_or_source, reason)
    skipped_missing = []   # (item_id, icon path) for unmatched ItemUI rows
    produced = {}          # output filename -> manifest record

    # ---- 1. item icons: resolve each ItemUI.Icon row to an unpacked asset
    asset_to_items = {}
    for iid, row in sorted(item_ui.items()):
        raw = row.get(ec.UI_ICON)
        if not raw:
            continue
        stats["itemui_rows_with_icon"] += 1
        rel, reason = resolve_item_icon(raw, index, by_suffix)
        if rel is None:
            stats[f"itemui_unresolved_{reason}"] += 1
            skipped_missing.append((iid, raw.decode("utf-8", "replace") if isinstance(raw, (bytes, bytearray)) else str(raw)))
            continue
        asset_to_items.setdefault(rel, []).append(iid)

    taken = set()
    for rel in sorted(asset_to_items):
        name = safe_png_name(rel, taken)
        try:
            rec = render_png(index, rel, name, out_dir, args.max_size)
        except Exception as exc:  # ZenError, struct.error, OSError: skip and report
            failures.append((rel, str(exc)))
            stats["item_assets_failed"] += 1
            continue
        taken.add(name)
        rec["kind"] = "item_icon"
        rec["item_ids"] = asset_to_items[rel]
        produced[name] = rec
        dims_counter[f"{rec['width']}x{rec['height']}"] += 1
        pf_counter[rec["pixel_format"]] += 1
        stats["item_assets_extracted"] += 1
        stats["item_rows_covered"] += len(asset_to_items[rel])

    # ---- 2. character portraits, identified by explicit cid in the asset name
    char_produced = {}
    for cid in character_ids:
        rel = None
        for pat in CHAR_PORTRAIT_PATTERNS:
            cand = pat.format(cid=cid)
            if cand in index:
                rel = cand
                break
        if rel is None:
            stats["character_portraits_missing"] += 1
            continue
        name = f"character_{cid}.png"
        if name in taken:
            failures.append((rel, f"output name collision on {name}"))
            continue
        try:
            rec = render_png(index, rel, name, out_dir, args.max_size)
        except Exception as exc:  # ZenError, struct.error, OSError: skip and report
            failures.append((rel, str(exc)))
            stats["character_portraits_failed"] += 1
            continue
        taken.add(name)
        rec["kind"] = "character_portrait"
        rec["character_id"] = cid
        produced[name] = rec
        char_produced[cid] = name
        dims_counter[f"{rec['width']}x{rec['height']}"] += 1
        pf_counter[rec["pixel_format"]] += 1
        stats["character_portraits_extracted"] += 1

    # ---- 3. manifest + stale cleanup (only files this script wrote earlier)
    manifest_path = out_dir / "manifest.json"
    previous = set()
    if manifest_path.is_file():
        try:
            prev = json.loads(manifest_path.read_text(encoding="utf-8"))
            previous = {rec["file"] for rec in (prev.get("files") or {}).values() if isinstance(rec, dict) and "file" in rec}
        except Exception:
            previous = set()
    removed = 0
    for old in sorted(previous - set(produced)):
        p = out_dir / old
        if p.is_file() and p.resolve().parent == out_dir.resolve():
            p.unlink()
            removed += 1

    total_bytes = sum(rec["bytes"] for rec in produced.values())
    manifest = {
        "generated_at_ms": int(time.time() * 1000),
        "source_dir": str(source_dir),
        "max_size": args.max_size,
        "source_note": "Read-only unpacked UE5.4 Zen .uasset dumps from the private client's paks; "
                       "no client was launched or modified and no network was used.",
        "method": "tools/blueprint/extract_icons.py: Zen header/name/export/bulk-data parse -> "
                  "Texture2D property tags -> DXT5 payload -> in-memory DDS (BC3) -> Pillow decode -> PNG (RGBA).",
        "counts": {
            "png_files": len(produced),
            "item_icon_pngs": stats["item_assets_extracted"],
            "character_portrait_pngs": stats["character_portraits_extracted"],
            "itemui_rows_with_icon": stats["itemui_rows_with_icon"],
            "itemui_rows_covered": stats["item_rows_covered"],
            "itemui_rows_unresolved": stats["itemui_rows_with_icon"] - stats["item_rows_covered"],
            "characters_total": len(character_ids),
            "characters_with_portrait": len(char_produced),
            "total_bytes": total_bytes,
        },
        "dimensions": dict(sorted(dims_counter.items())),
        "pixel_formats": dict(pf_counter),
        "unresolved_icon_paths": sorted({p for _iid, p in skipped_missing}),
        "failures": [{"source": s, "reason": r} for s, r in failures],
        "files": produced,
    }
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

    # ---- report
    print(f"source dir: {source_dir}  ({len(index)} unpacked .uasset files)")
    print(f"out dir: {out_dir}")
    print(f"ItemUI rows with an icon path: {stats['itemui_rows_with_icon']}")
    print(f"  resolved to a real unpacked asset: {stats['item_assets_extracted']} assets / "
          f"{stats['item_rows_covered']} rows")
    print(f"  unresolved: {stats['itemui_rows_with_icon'] - stats['item_rows_covered']} rows "
          f"(missing_asset={stats['itemui_unresolved_missing_asset']}, "
          f"ambiguous_path={stats['itemui_unresolved_ambiguous_path']}, "
          f"unsafe_stem={stats['itemui_unresolved_unsafe_or_empty_stem']})")
    print(f"  asset failures: {stats['item_assets_failed']}")
    print(f"character portraits: {stats['character_portraits_extracted']} of {len(character_ids)} character ids "
          f"(missing source asset: {stats['character_portraits_missing']}, failed: {stats['character_portraits_failed']})")
    print(f"PNG files written: {len(produced)}  total {total_bytes} bytes ({total_bytes / (1024 * 1024):.1f} MiB)  "
          f"stale removed: {removed}")
    print(f"dimensions: {dict(sorted(dims_counter.items()))}")
    print(f"pixel formats: {dict(pf_counter)}")
    if failures:
        print(f"failures ({len(failures)}):")
        for src, reason in failures[:40]:
            print(f"  {src}: {reason}")
    for iid in (21501037, 21501022, 21501028, 1, 72205015):
        recs = [r for r in produced.values() if iid in (r.get("item_ids") or [])]
        if recs:
            r = recs[0]
            print(f"  item {iid}: {r['file']} ({r['width']}x{r['height']}, {r['bytes']} bytes) <- {r['source']}")
        else:
            print(f"  item {iid}: no PNG (source asset not in unpack or icon path missing)")
    for cid in character_ids[:12]:
        if cid in char_produced:
            r = produced[char_produced[cid]]
            print(f"  character {cid}: {r['file']} ({r['width']}x{r['height']}, {r['bytes']} bytes) <- {r['source']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
