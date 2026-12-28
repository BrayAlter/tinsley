# ACCEPTANCE ENVIRONMENT HARDENING

Date: 2026-12-28
Branch: `feature/phase-ii-blueprint`
Scope: isolated acceptance environment preparation, preflight validation,
recording preflight hardening, and failed-login root-cause record.

No server, Blueprint, frontend, or existing protected runtime file was changed
by this work. The running acceptance services were not stopped or restarted.
No key material, passwords, credentials, or captured commercial data are
reproduced in this document.

## 1. Failed-login root cause

### 1.1 Incident

A real-client login attempt against the isolated acceptance stage failed at the
PakKey loading step with a resource loading popup and a client timeout after
about 10 seconds. The evidence snapshot was preserved unmodified at:

```
C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-real-client-acceptance-20261228\failed-login-evidence-20261228-024100
```

The snapshot contains `SHA256SUMS.txt`, service logs (`ps.log`, `recorder.log`,
`blueprint.log`), client logs, captures, account state, and Blueprint state.

### 1.2 Root cause chain

1. The isolated acceptance stage copied the authored gameplay datasets and
   `manifest.json` but omitted `data/pak_keys.json` from the stage data
   directory. The sweep-style staging allowlist intentionally excluded
   resource and credential files, and the acceptance stage inherited that
   omission.
2. At startup the game server `load_pak_keys` reads
   `<data_dir>/manifest.json` and `<data_dir>/pak_keys.json`. With
   `pak_keys.json` absent, the server logged:

   ```
   pak keys: 0 encrypted paks in manifest
   ```

   The same zero count appeared in the server and recorder logs in the
   preserved evidence snapshot.
3. `CS_PAK_KEY_QUERY` (10031) is answered from the in-memory table loaded at
   startup. With an empty table the server sent no `SC_PAK_KEY_NTF` (10032)
   frames, so the real client waited on the PakKey step until its 10 second
   timeout and displayed the resource loading popup. Login never completed.

### 1.3 Emergency fix and why the hardlink is now forbidden

The immediate fix evidence is preserved in:

```
C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-real-client-acceptance-20261228\pak-key-fix-report.json
C:\Users\brian\AppData\Local\hermes\cache\scratch\tinsley-real-client-acceptance-20261228\pak-key-response-check.json
```

The emergency repair installed the stage `pak_keys.json` as a hardlink to the
repository `data/pak_keys.json` (`pak_keys_install_mode: hardlink`, identical
SHA-256 on source and stage). Afterward the server logged
`pak keys: 463 encrypted paks in manifest`, a real 10031 probe received 8
10032 frames with 463 key entries (last frame complete), and the login path
recovered.

That hardlink is no longer acceptable. A writable hardlink shares the same
inode with the protected repository runtime file, so writes to either path
mutate both, read-only isolation is impossible, and an isolated stage can
silently alter the repository dependency. Acceptance environment hardening now
requires independent verified read-only copies and rejects any protected
runtime dependency whose link count is not 1 or whose inode matches the
source.

### 1.4 Preventive controls

- `tools/capture/prepare_isolated_env.py` stages a new isolated directory with
  independent copies only. Every protected data file and binary is copied,
  SHA-256 verified against the source, marked read-only, checked for link
  count 1 and distinct inode, and recorded in `provenance.json`.
- `tools/capture/preflight_isolated_env.py` fails loudly on missing
  `pak_keys.json`, zero encrypted paks, encrypted count mismatch, invalid key
  format, manifest/zipinfo mismatch, version mismatch, writable or hardlinked
  dependencies, missing bootstrap/version responses, recorder misrouting,
  inconsistent Blueprint persistence paths, service health failure, binary
  hash/embedded commit mismatch, and wrong or incomplete 10031 to 10032
  responses.
- `tools/capture/recording_preflight.py --mode prestart` now inspects the PS
  server log for the pak key load count and fails on zero or missing counts,
  plus manifest/parse warnings. Optional `--data-dir`, `--manifest`, and
  `--pak-keys` arguments validate the stage manifest and `pak_keys.json` and
  cross-check their expected encrypted pak count against the server log. The
  existing prestart and live mode arguments remain compatible.

## 2. Preparation tooling

Script: `tools/capture/prepare_isolated_env.py`
Library: `tools/capture/acceptance_env.py`

Usage:

```bash
python tools/capture/prepare_isolated_env.py \
  --source-data data \
  --stage-dir <new-empty-stage-dir> \
  --source-bin-dir target/release \
  --expect-commit <pinned-commit>
```

Optional `--copy-blueprint-assets` also copies `data/blueprint/assets` (large
UI artwork). By default the stage copies:

- all required and optional authored gameplay datasets from the isolated quest
  sweep allowlist;
- `manifest.json`, `pak_keys.json`, `.content_generation`, every
  `manifest_live_*.json`, and `server_info_official.json` when present;
- Blueprint seed files (`metadata.json`, `catalog_enrichment.json`,
  `entities.json`, `external_sources.local.json`) and the small `brand/`
  directory;
- release binaries `tinsley-server.exe`, `tinsley-blueprint.exe`, and
  `tinsley-tools.exe` into `<stage>/bin`.

The stage deliberately does not copy account saves, credentials,
`admins.json`, `bootstrap-owner-password.txt`, `audit.jsonl`, `sessions.json`,
or other Blueprint runtime state. The stage data directory remains writable
for runtime saves and logs; protected dependency files and binaries are
read-only. The script validates the source manifest, pak keys, and version
markers before copying and prints `PREPARE PASS` or `PREPARE FAIL` with exit
code 0 or 1.

`provenance.json` records the copy method (`independent_copy_readonly`), source
and destination SHA-256 values, sizes, link counts, manifest counts, pak key
count, content generation, client version, and binary hashes.

## 3. Preflight tooling

Script: `tools/capture/preflight_isolated_env.py`
Library: `tools/capture/acceptance_env.py`

Usage (live isolated stage):

```bash
python tools/capture/preflight_isolated_env.py \
  --stage-dir <stage-dir> \
  --ps-gate-port 41000 --ps-http-port 8080 \
  --recorder-port 40000 --recorder-http-port 18080 \
  --blueprint-port 18798 \
  --expect-commit <pinned-commit> \
  --expect-encrypted-paks 463 \
  --expect-client-version 1.0.1.16 \
  [--saved-dir "<private-client-Saved-dir>"] \
  [--source-data data] \
  [--expect-server-sha <sha256>] \
  [--expect-blueprint-sha <sha256>] \
  [--json-out <report.json>]
```

Static-only mode (`--no-live`) runs dependency, manifest, version, stage file
hardening, optional saved package, and binary identity checks without opening
HTTP connections or starting the probe. `--skip-pak-key-probe` skips only the
real 10031 probe; `--skip-blueprint` disables Blueprint-specific live checks.
All checks print `PASS <name>` or `FAIL <name>` with reasons. Exit code 0 means
all checks passed, 1 means validation failed, and 2 is a usage error.

### 3.1 Check matrix

| Check | Requirement covered | Failure examples |
|---|---|---|
| `required_runtime_files` | Required runtime dependencies | Missing any authored dataset, manifest, pak_keys, or content generation marker |
| `manifest_integrity` | Manifest package/zipinfo integrity | Missing Data[0], duplicate filename, invalid size, zipinfo references unknown file, zipinfo missing coverage, zipinfo version mismatch |
| `pak_keys_present_format_count` | pak_keys presence/format/count matching manifest encrypted paks | Missing pak_keys.json, invalid JSON, non-array, 0 entries, invalid key length, duplicate filename, key not in manifest, manifest encrypted count 0 or mismatch, provenance/reference count mismatch, missing manifest pak id |
| `client_manifest_version_compat` | Client/manifest version compatibility | `.content_generation` missing or different from manifest ver, `manifest_live_*.json` filename/ver mismatch, installed Saved package generation mismatch, expected client version mismatch |
| `isolated_readonly_no_hardlink` | Isolated verified read-only copies | Missing provenance, link count > 1, same inode as source, writable protected file, hash differs from provenance or source |
| `saved_package_manifest_zipinfo` | Resource package/zipinfo integrity against Saved packages | Local file missing/extra/size mismatch/not covered by zipinfo |
| `ps_server_log_pak_keys_and_ports` | Server pak key load and public port advertisement | Missing pak key log line, 0 encrypted paks, manifest read/parse warning, mismatch vs expected count, missing listening or advertised port |
| `recorder_log_routing` | Recorder routing | Missing recorder listening port line or MITM UDP channel line |
| `blueprint_persistence_path` | Blueprint bp dir matches data/blueprint | Missing startup path line, data_dir mismatch, bp_dir different from `<data_dir>/blueprint` |
| `service_health_listeners` | Service health | Missing/duplicate listeners, wrong process names, shared PS/recorder PID, missing Blueprint listener |
| `bootstrap_endpoints` | Bootstrap HTTP endpoints | `query_client_url` wrong base URL, `server_info` wrong/non-recorder port, HTTP errors, empty or mismatched `queryversionres` Data |
| `blueprint_service_health` | Blueprint health and isolation guard | Blueprint HTTP failure, environment not `isolated`, live environment reported |
| `game_server_blueprint_sessions_path` | Shared persistence path | Missing/invalid `data/blueprint/sessions.json`, gateway PID not a live tinsley-server listener |
| `binary_sha_commit_identity` | Running binary SHA and embedded commit identity | Missing binary, hash differs from provenance/expectation, running process executable differs from stage binary, Blueprint binary does not embed expected commit |
| `pak_key_10031_10032_probe` | Real expected response behavior | No 10031 sent, no 10032 frames, zero entries, count mismatch, no complete frame, server log missing sent count, recorder log missing 10031/10032, probe account cleanup failure |

### 3.2 Real 10031 to 10032 probe

The probe uses the stage `tinsley-tools.exe replay` harness over the public
probe port (the recorder port by default, so recorder routing is also
exercised). It logs in with a unique temporary `preflightpk...` account,
sends a real `CS_PAK_KEY_QUERY` (10031) frame with the observed 64-byte body
shape, and expects:

- at least one `SC_PAK_KEY_NTF` (10032) reply;
- total decoded key entries equal to the expected encrypted pak count;
- a complete frame with `is_finished=true`;
- a new server log line `sent <N> pak keys in packets` with the matching
  nonzero count and the 10031 command line;
- when probing through the recorder, recorder log evidence for client 10031
  and server 10032;
- complete deletion of every account-named file created in the stage data
  directory (`progress_`, `prog_`, request/response JSONL, and similar).

The probe prints only frame lengths, counts, and cleanup status. It never
prints key bytes.

## 4. Verification performed

All commands below were executed after implementation. Existing services on
ports 41000, 8080, and 18798 were not stopped or restarted; the live
verification used a separate prepared stage on free loopback ports
(41150/8150, 40150/18150, 18799) and stopped only its own processes.

- `python3 -m unittest tools/capture/test_acceptance_env.py`
  Result: **28 tests passed, 0 failed**. Coverage includes missing pak_keys,
  zero entries, encrypted count mismatch, invalid key format, extra keys,
  manifest zipinfo/duplicate/version mismatch, hardlink rejection, writable
  and hash-tampered dependencies, version compatibility, log checks,
  endpoint validators with a local HTTP fixture, 10031/10032 frame decoding,
  probe account cleanup, and binary SHA/embedded commit checks.
- Prepared real stage from repository `data` and `target/release` with commit
  2869f19: `PREPARE PASS`, 36 files and 3 binaries copied read-only with link
  count 1, manifest ver `1.0.1.16`, 1,881 fileinfo and 117 zipinfo entries,
  463 encrypted paks, 463 pak keys, content generation `1.0.1.16`, client
  version `1.0.1.21`.
- Static preflight on the prepared stage with source comparison and expected
  counts: all 6 static checks passed.
- Live isolated end-to-end preflight with PS gateway, recorder, and Blueprint
  processes started from the prepared stage: **14 checks passed, 0 failed**.
  The real 10031 probe returned 8 frames with 463 entries, a complete final
  frame, server and recorder log evidence, and `cleanup_ok=true`; no
  `preflightpk*` files remained in the stage data directory.
- Hardened preflight against the existing accepted stage reports the
  emergency hardlink (`pak_keys.json` link count 2), writable protected files,
  missing provenance, and missing optional authored datasets. This is the
  intended rejection of the old layout; the new prepared stage is the
  replacement.
- Observed binary identity for the release binaries:
  server SHA-256 `9c98da937f066432b9cb370d427883afd4ef79a4eb1415a38942d1dec6065603`,
  Blueprint SHA-256 `8f92c2a47975b1498244741a43531908cf10e49377b330e9c13ab9e669c423a6`,
  tools SHA-256 `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`;
  Blueprint embedded commit matched `2869f1909c5f0d6b0558b66bc5907086c4324cda`.

## 5. Operator procedure

1. Prepare a new empty stage with `prepare_isolated_env.py`. Never reuse a
   non-empty stage and never hardlink protected runtime files.
2. Start the PS server, recorder, and Blueprint against the stage data and
   stage binaries, using distinct loopback ports and the stage data/blueprint
   path for both services.
3. Run `preflight_isolated_env.py` before launching the real client. Treat any
   `FAIL` or nonzero exit as blocking. For the private-client Saved directory,
   pass `--saved-dir` to include local package manifest/zipinfo checks.
4. Optionally run `recording_preflight.py --mode prestart --data-dir
   <stage>/data --manifest <stage>/data/manifest.json --pak-keys
   <stage>/data/pak_keys.json` as an additional prestart gate.
5. Preserve failed evidence snapshots separately; do not overwrite them when
   retrying acceptance. Use a new timestamped evidence directory for each
   attempt.

## 6. Limits and explicit notes

- Read-only copies use file attributes and mode bits. They prevent accidental
  writes by the server, Blueprint, or an operator tool, but are not a
  replacement for OS-level ACL isolation. The stage data directory must stay
  writable for runtime saves and logs.
- The manifest has no field marking which `.pak` entries are encrypted; the
  expected encrypted count is derived from manifest `.pak` names present in
  `pak_keys.json` and cross-checked against stage provenance or the explicit
  `--expect-encrypted-paks` argument. Count drift therefore fails against the
  pinned provenance/reference even when a truncated `pak_keys.json` is
  internally self-consistent.
- `pak_keys.json` entry `id` values are not required to equal manifest
  `fileinfo` ids; the real data uses a different key-side id sequence, while
  the server sends the manifest id in 10032 packets. Format, uniqueness,
  filename match, and manifest id presence are validated instead.
- The 10031 probe creates and removes a temporary account save in the stage
  data directory. On a live shared environment this is why the probe must only
  run against an isolated acceptance stage, and why cleanup verification is
  part of the check result.
- The embedded commit check searches the Blueprint binary for the resolved
  expected commit string compiled by `crates/tinsley-blueprint/build.rs`.
  Server and tools binaries have no embedded commit and are verified by
  SHA-256 against stage provenance and optional expected hashes.

## 7. Final stage usage (`env3`, 2026-12-28)

The final claim-state acceptance stage `env3` was prepared from implementation
commit `8a7bf93` with the hardened tooling:

- Independent read-only copies, no hardlinks; `PREPARE PASS` (1,088 files,
  3 binaries; manifest `1.0.1.16`, 1,881 fileinfo, 117 zipinfo, 463 encrypted
  paks, 463 pak keys).
- Live preflight 15 of 15 checks passed including the real 10031 to 10032 probe;
  resource check passed 1,881 of 1,881 files with missing probe HTTP 404;
  recording prestart passed with public gate advertised on 40000 and recorder
  listening there; readiness exited 0 with isolated environment, active Welcome
  Mail revision by owner, clean delivery ledger and no probe leftovers.
- Accepted binaries: server SHA-256
  `6d97f4f63d811d8c29123a05a6e852701a84e417271e544e5260e064f500005e`,
  Blueprint `9be67ccd2b8d03bc7fd962f28134844b883baff0b7eca3defb378f5c1064d4ed`,
  tools `1bbe11826cc23a438d21cacae5f8ea08105d7b154a84317a9979d804668fc04e`.
- Preflight/readiness probe captures were archived under
  `env3/preflight-captures-20261228` with a manifest before the owner session.
  After the owner accepted Phase II, services were stopped and the complete final
  evidence was preserved at
  `data/checkpoints/phase2-final-acceptance-20261228/` (1,734 manifest entries,
  0 failures). See `FINAL-ACCEPTANCE-RECORD.md` and `PHASE-II-CLOSURE.md`.
