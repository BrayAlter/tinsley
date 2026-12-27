#!/usr/bin/env python3
"""Offline import of missing catalog icons from approved external atlas mirrors.

Design constraints:
- The source configuration lives outside tracked files (data/blueprint/*.local.json)
  because this repository's public docs/code must not name the client or third-party sites.
- Only local ItemUI icon paths are matched, exactly, never by fuzzy item names.
- Every downloaded file is decoded and verified before it is used.
- Outputs stay in the gitignored local data directory and are never redistributed.
- A provenance manifest records source, canonical path, mapped item IDs, hash and usage terms.

Usage:
  python tools/blueprint/import_external_icons.py \
      --config data/blueprint/external_sources.local.json [--dry-run] [--limit N]
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import pathlib
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone

from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools' / 'blueprint'))
import extract_catalog as ec  # type: ignore  # noqa: E402

ATLAS_ICON_PREFIX = '/Game/UI/Common/Atlas/Icon/'
USER_AGENT = 'BlueprintAssetImport/1.0 (private local cache)'


def decode_cell(value) -> str:
    if value is None:
        return ''
    if isinstance(value, (bytes, bytearray)):
        try:
            return value.decode('utf-8')
        except Exception:
            return value.decode('utf-8', 'replace')
    return str(value)


def unresolved_catalog_rows(root: pathlib.Path):
    en = ec.load_localization()
    item_ui, _ = ec.load_item_ui()
    prog = json.loads((root / 'data' / 'progression.json').read_text(encoding='utf-8'))
    items_json = json.loads((root / 'data' / 'items.json').read_text(encoding='utf-8'))
    enrich = json.loads((root / 'data' / 'blueprint' / 'catalog_enrichment.json').read_text(encoding='utf-8'))
    prog_items = prog.get('items') or {}
    union_ids = sorted({int(k) for k in prog_items} | {int(k) for k in items_json})
    show_fallback = ec.load_item_table_show_types()
    rows = []
    for iid in union_ids:
        row = item_ui.get(iid)
        if row is None or not row.get(ec.UI_ICON):
            continue
        entry = enrich['items'].get(str(iid), {})
        if entry.get('icon'):
            continue
        raw = decode_cell(row.get(ec.UI_ICON))
        leaf = raw.replace('\\', '/').rstrip('/').rsplit('/', 1)[-1]
        asset_path = raw.split('.', 1)[0] if '.' in leaf else raw
        if asset_path.endswith('.' + leaf.split('.', 1)[-1]):
            asset_path = asset_path[: -(len(leaf.split('.', 1)[-1]) + 1)]
        rec = prog_items.get(str(iid)) if isinstance(prog_items.get(str(iid)), dict) else {}
        fb = items_json.get(str(iid)) if isinstance(items_json.get(str(iid)), dict) else {}
        show_type = rec.get('show_type') if isinstance(rec.get('show_type'), int) else fb.get('show_type')
        if not isinstance(show_type, int):
            show_type = show_fallback.get(iid)
        cat = ec.CATEGORY_BY_SHOW_TYPE.get(show_type, ec.DEFAULT_CATEGORY)
        if iid in ec.CHARACTER_COLLISION_IDS:
            cat = 'characters'
        name = None
        nloc = row.get(ec.UI_NAME)
        if nloc is not None:
            name = ec.clean_text(en.get(nloc))
        rows.append({'id': str(iid), 'name': name or entry.get('name'), 'category': cat, 'asset_path': asset_path})
    return rows, enrich


def build_url(template: str, asset_path: str):
    if not asset_path.startswith(ATLAS_ICON_PREFIX):
        return None
    rest = asset_path[len(ATLAS_ICON_PREFIX):]
    if not rest or '..' in rest or rest.startswith('/'):
        return None
    return template.format(rest=rest)


def fetch_image(url: str, timeout: int = 30):
    req = urllib.request.Request(url, headers={'User-Agent': USER_AGENT})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        data = resp.read()
        ct = (resp.headers.get('content-type') or '').split(';')[0].strip().lower()
        status = resp.status
    if status != 200:
        raise ValueError(f'HTTP {status}')
    if ct not in ('image/webp', 'image/png', 'image/jpeg'):
        raise ValueError(f'unexpected content-type {ct!r}')
    im = Image.open(io.BytesIO(data))
    im.load()
    width, height = im.size
    if width < 16 or height < 16 or width > 4096 or height > 4096:
        raise ValueError(f'implausible dimensions {width}x{height}')
    if im.format not in ('WEBP', 'PNG', 'JPEG'):
        raise ValueError(f'unexpected decoded format {im.format}')
    return data, ct, im.format, width, height


def safe_stem(path: str) -> str:
    stem = path.rstrip('/').rsplit('/', 1)[-1]
    keep = ''.join(c if (c.isascii() and (c.isalnum() or c in '_-')) else '_' for c in stem)
    return (keep or 'asset')[:80]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument('--config', default=str(ROOT / 'data' / 'blueprint' / 'external_sources.local.json'))
    ap.add_argument('--dry-run', action='store_true')
    ap.add_argument('--limit', type=int, default=0)
    ap.add_argument('--skip-brand', action='store_true')
    args = ap.parse_args()

    cfg = json.loads(pathlib.Path(args.config).read_text(encoding='utf-8'))
    sources = [s for s in cfg.get('sources', []) if s.get('private_local_use_approved') and s.get('url_template')]
    if not sources:
        print('No approved sources configured; nothing to do.')
        return 0
    rows, enrich = unresolved_catalog_rows(ROOT)
    assets = ROOT / 'data' / 'blueprint' / 'assets'
    assets.mkdir(parents=True, exist_ok=True)
    prov_path = assets / 'external_provenance.json'
    if prov_path.exists():
        prov = json.loads(prov_path.read_text(encoding='utf-8'))
    else:
        prov = {'schema': 1, 'generated_at': None, 'sources': [], 'records': {}, 'unmatched': []}
    prov['sources'] = [{k: s.get(k) for k in ('id', 'label', 'robots_checked', 'robots_note', 'terms_note', 'private_local_use_approved')} for s in sources]
    records = prov.setdefault('records', {})
    paths = sorted({r['asset_path'] for r in rows})
    if args.limit:
        paths = paths[: args.limit]
    done = skipped = failed = 0
    for path in paths:
        if path in records and (assets / records[path]['local_file']).is_file():
            skipped += 1
            continue
        dest = None
        last_err = None
        for src in sources:
            url = build_url(src['url_template'], path)
            if not url:
                last_err = 'path outside the atlas icon prefix'
                continue
            if args.dry_run:
                print('DRY', path, '->', src['id'])
                dest = 'dry-run'
                break
            try:
                data, ct, fmt, w, h = fetch_image(url)
                ext = 'webp' if fmt == 'WEBP' else ('png' if fmt == 'PNG' else 'jpg')
                digest = hashlib.sha256(data).hexdigest()
                local_name = f'ext_{hashlib.sha1(path.encode("utf-8")).hexdigest()[:10]}_{safe_stem(path)}.{ext}'
                (assets / local_name).write_bytes(data)
                dest = local_name
                records[path] = {
                    'canonical_game_path': path,
                    'local_file': local_name,
                    'sha256': digest,
                    'bytes': len(data),
                    'width': w,
                    'height': h,
                    'format': fmt,
                    'content_type': ct,
                    'source_id': src['id'],
                    'source_url': url,
                    'retrieved_at': datetime.now(timezone.utc).isoformat(timespec='seconds'),
                    'verification': 'verified_exact_atlas_path',
                    'verification_method': 'Local ItemUI icon path matched exactly to the mirrored atlas path; file downloaded with HTTP 200, content-type checked, Pillow decoded.',
                    'usage': {
                        'private_local_only': True,
                        'redistributable': False,
                        'terms_note': src.get('terms_note', ''),
                    },
                }
                done += 1
                print('OK', path, '->', local_name, f'{w}x{h}', f'{len(data)}B')
                break
            except (urllib.error.URLError, urllib.error.HTTPError, ValueError, OSError) as exc:
                last_err = f'{src["id"]}: {type(exc).__name__}: {str(exc)[:120]}'
                time.sleep(0.05)
                continue
        if dest is None and not args.dry_run:
            failed += 1
            print('MISS', path, last_err)
    # Brand asset (private local login hero) and local fallback
    if not args.skip_brand and not args.dry_run:
        brand_dir = ROOT / 'data' / 'blueprint' / 'brand'
        brand_dir.mkdir(parents=True, exist_ok=True)
        prov.setdefault('brand_assets', {})
        for item in cfg.get('brand_assets', []):
            if not item.get('private_local_use_approved'):
                continue
            out = ROOT / item['output']
            out.parent.mkdir(parents=True, exist_ok=True)
            if not out.exists():
                try:
                    data, ct, fmt, w, h = fetch_image(item['source_url'])
                    out.write_bytes(data)
                    prov['brand_assets'][item['id']] = {
                        'character': item.get('expected_character'),
                        'local_file': str(out.relative_to(ROOT)).replace('\\', '/'),
                        'sha256': hashlib.sha256(data).hexdigest(),
                        'bytes': len(data),
                        'width': w,
                        'height': h,
                        'format': fmt,
                        'source_id': item.get('source_id'),
                        'source_url': item['source_url'],
                        'source_page': item.get('source_page'),
                        'verified_identity_basis': item.get('verified_identity_basis'),
                        'retrieved_at': datetime.now(timezone.utc).isoformat(timespec='seconds'),
                        'verification': 'verified_character_artwork',
                        'usage': {'private_local_only': True, 'redistributable': False, 'terms_note': item.get('terms_note', '')},
                    }
                    print('BRAND_OK', item['id'], f'{w}x{h}', f'{len(data)}B')
                except Exception as exc:
                    print('BRAND_MISS', item['id'], type(exc).__name__, str(exc)[:120])
        fb = cfg.get('brand_fallback')
        if fb:
            src_file = ROOT / fb['source']
            out = ROOT / fb['output']
            if src_file.is_file() and not out.exists():
                out.parent.mkdir(parents=True, exist_ok=True)
                data = src_file.read_bytes()
                out.write_bytes(data)
                im = Image.open(io.BytesIO(data)); im.load()
                prov['brand_assets'][fb['id']] = {
                    'character': 'Tinsley', 'local_file': str(out.relative_to(ROOT)).replace('\\', '/'),
                    'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data),
                    'width': im.size[0], 'height': im.size[1], 'format': im.format,
                    'source_id': 'local_extraction', 'source_url': fb['source'],
                    'retrieved_at': datetime.now(timezone.utc).isoformat(timespec='seconds'),
                    'verification': 'verified_character_artwork',
                    'usage': {'private_local_only': True, 'redistributable': False, 'terms_note': fb.get('note', '')},
                }
                print('BRAND_FALLBACK_OK', fb['id'], im.size)
    if not args.dry_run:
        # Apply exact-path matches to the enrichment used by the Blueprint API.
        matched = 0
        for row in rows:
            rec = records.get(row['asset_path'])
            if rec and (assets / rec['local_file']).is_file():
                entry = enrich['items'].setdefault(row['id'], {})
                if not entry.get('icon'):
                    entry['icon'] = rec['local_file']
                    entry.setdefault('icon_origin', 'external_exact_path')
                    matched += 1
        # Character-only catalog entries whose local portrait was not extracted:
        # fill them from their exact CharacterBust atlas path and store as the
        # existing local character_<id>.png convention. Never guess a portrait.
        portrait_ids = ('1001', '1505')
        portraits = prov.setdefault('character_portraits', {})
        for cid in portrait_ids:
            suffix = f'/CharacterBust/T_Character_Bust_{cid}'
            source_path = next((p for p in sorted(records) if p.endswith(suffix)), None)
            rec = records.get(source_path) if source_path else None
            if not rec:
                continue
            src_file = assets / rec['local_file']
            if not src_file.is_file():
                continue
            out_name = f'character_{cid}.png'
            out_path = assets / out_name
            if not out_path.exists():
                im = Image.open(src_file).convert('RGBA')
                im.save(out_path, format='PNG', optimize=True)
            else:
                im = Image.open(out_path)
                im.load()
            data = out_path.read_bytes()
            entry = enrich['items'].setdefault(cid, {})
            if not entry.get('icon'):
                entry['icon'] = out_name
                entry.setdefault('icon_origin', 'external_exact_path_character')
            portraits[cid] = {
                'character_id': cid,
                'local_file': out_name,
                'sha256': hashlib.sha256(data).hexdigest(),
                'bytes': len(data),
                'width': im.width,
                'height': im.height,
                'format': 'PNG',
                'source_record': source_path,
                'source_id': rec['source_id'],
                'source_url': rec['source_url'],
                'verification': 'verified_exact_atlas_path_character_bust',
                'verification_method': 'Local missing character portrait filled from the exact CharacterBust atlas path for this character ID; WebP decoded and re-encoded to PNG for the existing local portrait naming convention.',
                'usage': rec['usage'],
            }
            print('PORTRAIT_OK', cid, f'{im.width}x{im.height}', f'{len(data)}B')
        prov['generated_at'] = datetime.now(timezone.utc).isoformat(timespec='seconds')
        prov['counts'] = {
            'records': len(records),
            'rows_matched': matched,
            'character_portraits': len(portraits),
            'total_catalog_entries': len(enrich['items']),
            'entries_with_icon': sum(1 for e in enrich['items'].values() if e.get('icon')),
        }
        prov['unmatched'] = [
            {'item_id': r['id'], 'name': r['name'], 'category': r['category'], 'asset_path': r['asset_path']}
            for r in rows if r['asset_path'] not in records
        ]
        prov_path.write_text(json.dumps(prov, indent=1, ensure_ascii=False), encoding='utf-8')
        (ROOT / 'data' / 'blueprint' / 'catalog_enrichment.json').write_text(json.dumps(enrich, indent=1, ensure_ascii=False), encoding='utf-8')
        print('SUMMARY', json.dumps({'downloaded': done, 'already_present': skipped, 'failed': failed, 'records': len(records), 'matched_rows': matched, 'character_portraits': len(prov.get('character_portraits', {})), 'entries_with_icon': prov['counts']['entries_with_icon'], 'total': len(enrich['items'])}))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
