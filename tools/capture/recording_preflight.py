#!/usr/bin/env python3
"""Recording preflight / live capture verification for the tinsley PS recorder.

Modes
-----
prestart
    Run before launching the client. Verifies there are no stale listeners,
    that the PS server listens on the internal port and the recorder owns the
    client-facing port, that the PS HTTP directory advertises the public
    recorder port (never the internal PS port), that both processes are
    running with the expected roles, and that the PS log loaded a non-zero
    encrypted pak key count (missing data/pak_keys.json logs 0 encrypted paks
    and makes the real client time out on the PakKey step).  Optional
    --data-dir/--manifest/--pak-keys validate the stage manifest/pak_keys
    and compare their expected encrypted pak count with the server log.
live
    Run after the client connects (optionally with --wait-seconds). Verifies
    the actual OS TCP path: client -> recorder public port, recorder ->
    PS internal port, no direct client -> PS connection. Finds the active
    `mitm-*.log`, samples file size/mtime and c2s/s2c application frame counts
    in real time, and requires growth in both directions (and optionally
    login 10001/10002 frames).

Exit code 0 = PASS, 1 = FAIL with reasons printed.
"""
import argparse
import csv
import io
import json
import re
import socket
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

try:
    import acceptance_env  # noqa: E402
except Exception:  # pragma: no cover - defensive
    acceptance_env = None


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True, errors="replace")


def tcp_rows():
    """Parse `netstat -ano` TCP rows into dicts (IPv4/IPv6)."""
    out = run(["netstat", "-ano"]).stdout
    rows = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) < 5 or parts[0].upper() != "TCP":
            continue
        local, foreign, state = parts[1], parts[2], parts[3]
        pid_s = parts[4]
        if not pid_s.isdigit():
            continue
        try:
            li, lp = local.rsplit(":", 1)
            ri, rp = foreign.rsplit(":", 1)
            lp_i, rp_i = int(lp), int(rp)
        except ValueError:
            continue
        rows.append({
            "local_ip": li.strip("[]"),
            "local_port": lp_i,
            "remote_ip": ri.strip("[]"),
            "remote_port": rp_i,
            "state": state.upper(),
            "pid": int(pid_s),
        })
    return rows


def process_map():
    out = run(["tasklist", "/FO", "CSV", "/NH"]).stdout
    procs = {}
    for row in csv.reader(io.StringIO(out)):
        if len(row) >= 2 and row[1].strip().isdigit():
            procs[int(row[1].strip())] = row[0]
    return procs


def client_pids(procs):
    # SilverPalaceClient.exe and SilverPalaceClient-Win64-Shipping.exe; not
    # SilverPalaceLauncherGlobal / SilverPalaceMonitorGlobal.
    return sorted(pid for pid, name in procs.items() if name.lower().startswith("silverpalaceclient"))


def listener_pid(rows, port):
    pids = sorted({r["pid"] for r in rows if r["state"] == "LISTENING" and r["local_port"] == port})
    return pids


def http_json(url):
    with urllib.request.urlopen(url, timeout=5) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def check_advertised(args, failures):
    url = f"http://127.0.0.1:{args.ps_http_port}/server_info"
    try:
        data = http_json(url)
    except Exception as e:
        failures.append(f"cannot query {url}: {e}")
        return None
    recs = data.get("server_info") if isinstance(data, dict) else None
    if not isinstance(recs, list) or not recs:
        failures.append(f"{url} has no server_info records: {str(data)[:200]}")
        return None
    seen = []
    for rec in recs:
        addrs = []
        if isinstance(rec.get("addr"), dict):
            addrs.append(rec["addr"])
        if isinstance(rec.get("addrs"), list):
            addrs.extend([a for a in rec["addrs"] if isinstance(a, dict)])
        for a in addrs:
            port = a.get("port")
            seen.append(port)
            if port != args.recorder_port:
                failures.append(
                    f"server_info advertises port {port} ({a.get('ip')}), expected recorder port {args.recorder_port}"
                )
            if port == args.ps_gate_port:
                failures.append(f"server_info advertises internal PS gate port {port}; fresh client will bypass recorder")
    print(f"advertised gate endpoints: {seen}")
    # Also ensure the HTTP query_client_url base points at the PS HTTP server
    # (not at the recorder auxiliary HTTP port or an external address).
    qurl = f"http://127.0.0.1:{args.ps_http_port}/query_client_url"
    try:
        q = http_json(qurl)
        text = json.dumps(q)
        if f":{args.ps_http_port}" not in text:
            failures.append(f"query_client_url does not reference PS HTTP port {args.ps_http_port}")
    except Exception as e:
        failures.append(f"cannot query {qurl}: {e}")
    return seen


def check_pak_key_health(args, ps_txt, failures):
    """Detect missing/zero/mismatched pak keys from the PS log and optional stage data.

    A stage without data/pak_keys.json logs "pak keys: 0 encrypted paks in
    manifest", sends no SC_PAK_KEY_NTF (10032), and leaves the real client
    timing out on the PakKey step.  Always check the PS log; additionally
    validate the stage manifest/pak_keys when --data-dir/--manifest are given.
    """
    expected = None
    if acceptance_env is not None:
        log_res = acceptance_env.analyze_pak_key_log(ps_txt)
        for f in log_res["failures"]:
            failures.append(f"pak key failure: {f}")
        data_dir = getattr(args, "data_dir", None)
        manifest_arg = getattr(args, "manifest", None)
        pak_keys_arg = getattr(args, "pak_keys", None)
        if data_dir or manifest_arg or pak_keys_arg:
            base = Path(data_dir) if data_dir else REPO / "data"
            manifest = Path(manifest_arg) if manifest_arg else base / "manifest.json"
            pak_keys = Path(pak_keys_arg) if pak_keys_arg else base / "pak_keys.json"
            mres = acceptance_env.analyze_manifest(manifest)
            for f in mres["failures"]:
                failures.append(f"pak key failure: manifest: {f}")
            pres = acceptance_env.analyze_pak_keys(manifest, pak_keys, mres)
            for f in pres["failures"]:
                failures.append(f"pak key failure: {f}")
            expected = pres.get("server_predicted_count")
            if not mres["failures"] and not pres["failures"] and expected:
                log_checked = acceptance_env.analyze_pak_key_log(ps_txt, expected)
                # Avoid duplicating the zero/missing-line reasons already added.
                for f in log_checked["failures"]:
                    msg = f"pak key failure: {f}"
                    if msg not in failures:
                        failures.append(msg)
            elif expected == 0 and not any("0 encrypted paks" in x for x in failures):
                failures.append(
                    "pak key failure: manifest/pak_keys expect 0 encrypted paks"
                )
        return expected
    # Minimal fallback if acceptance_env is unavailable.
    counts = re.findall(r"pak keys:\s*(\d+)\s+encrypted paks in manifest", ps_txt)
    if not counts:
        failures.append(
            "pak key failure: PS server log has no 'pak keys: N encrypted paks in manifest' line"
        )
    elif int(counts[-1]) == 0:
        failures.append(
            "pak key failure: PS server log reports 0 encrypted paks in manifest "
            "(pak_keys.json missing/unreadable; client PakKey step will time out)"
        )
    if "pak keys: cannot read manifest.json" in ps_txt:
        failures.append("pak key failure: PS server could not read manifest.json")
    if "pak keys: manifest parse error" in ps_txt:
        failures.append("pak key failure: PS server manifest parse error")
    return expected


def check_startup_logs(args, failures):
    rec = Path(args.recorder_log)
    ps = Path(args.server_log)
    if not rec.exists():
        failures.append(f"missing recorder log {rec}")
        rec_txt = ""
    else:
        rec_txt = rec.read_text(encoding="utf-8", errors="replace")
        if f"gateway listening on 127.0.0.1:{args.recorder_port}" not in rec_txt:
            failures.append(f"recorder log does not show gateway listening on {args.recorder_port}")
        if "udp channel handled by the recorder" not in rec_txt:
            failures.append("recorder log does not show MITM UDP channel mode")
    if not ps.exists():
        failures.append(f"missing PS server log {ps}")
        ps_txt = ""
    else:
        ps_txt = ps.read_text(encoding="utf-8", errors="replace")
        if f"gateway listening on 127.0.0.1:{args.ps_gate_port}" not in ps_txt:
            failures.append(f"PS log does not show gateway listening on {args.ps_gate_port}")
        if f"gateway advertising public port {args.recorder_port} (listen port {args.ps_gate_port})" not in ps_txt:
            failures.append(
                f"PS log does not show public port {args.recorder_port} advertisement (TINSLEY_PUBLIC_GATE_PORT not applied?)"
            )
    return rec_txt, ps_txt


def active_capture(args):
    rec = Path(args.recorder_log)
    if not rec.exists():
        return None, None
    txt = rec.read_text(encoding="utf-8", errors="replace")
    found = None
    for line in txt.splitlines():
        m = re.search(r"recording\s+\S+\s+<->\s+(\S+)\s+->\s+(.+?)\s*$", line)
        if m:
            target, path = m.group(1), m.group(2)
            p = Path(path)
            if p.exists():
                found = {"target": target, "path": p, "line": line}
    if found is None:
        # Fall back to newest mitm file if the log line was rotated away.
        logs = sorted((REPO / "data" / "logs").glob("mitm-*.log"), key=lambda p: p.stat().st_mtime)
        if logs:
            found = {"target": "", "path": logs[-1], "line": "(newest mitm file)"}
    return (found["path"], found) if found else (None, None)


def capture_counts(path):
    c2s = s2c = 0
    c2s_cmds, s2c_cmds = set(), set()
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            for line in f:
                line = line.strip()
                if not line.startswith("{"):
                    continue
                try:
                    e = json.loads(line)
                except Exception:
                    continue
                if e.get("kind") != "app":
                    continue
                if e.get("dir") == "c2s":
                    c2s += 1
                    c2s_cmds.add(e.get("cmd"))
                elif e.get("dir") == "s2c":
                    s2c += 1
                    s2c_cmds.add(e.get("cmd"))
    except FileNotFoundError:
        pass
    st = path.stat() if path.exists() else None
    return {
        "c2s": c2s, "s2c": s2c,
        "c2s_cmds": c2s_cmds, "s2c_cmds": s2c_cmds,
        "size": st.st_size if st else 0,
        "mtime": st.st_mtime if st else 0,
    }


def server_counts(path):
    try:
        txt = Path(path).read_text(encoding="utf-8", errors="replace")
    except FileNotFoundError:
        return 0, 0
    return txt.count(" app cmd="), txt.count(" sent app cmd=")


def check_prestart(args):
    failures = []
    rows = tcp_rows()
    procs = process_map()
    ps_pids = listener_pid(rows, args.ps_gate_port)
    rec_pids = listener_pid(rows, args.recorder_port)
    http_pids = listener_pid(rows, args.ps_http_port)
    rec_http_pids = listener_pid(rows, args.recorder_http_port)

    print(f"listeners: ps_gate {args.ps_gate_port}={ps_pids} ps_http {args.ps_http_port}={http_pids} "
          f"recorder {args.recorder_port}={rec_pids} recorder_http {args.recorder_http_port}={rec_http_pids}")
    if len(ps_pids) != 1:
        failures.append(f"expected one PS listener on {args.ps_gate_port}, got {ps_pids}")
    if len(rec_pids) != 1:
        failures.append(f"expected one recorder listener on {args.recorder_port}, got {rec_pids}")
    if len(http_pids) != 1:
        failures.append(f"expected one PS HTTP listener on {args.ps_http_port}, got {http_pids}")
    if ps_pids and rec_pids and ps_pids == rec_pids:
        failures.append("PS and recorder listeners have the same PID")
    if ps_pids:
        name = procs.get(ps_pids[0], "?")
        print(f"PS listener PID {ps_pids[0]} ({name})")
        if "tinsley-server" not in name.lower():
            failures.append(f"PS listener PID {ps_pids[0]} is {name}, not tinsley-server")
    if rec_pids:
        name = procs.get(rec_pids[0], "?")
        print(f"recorder listener PID {rec_pids[0]} ({name})")
        if "tinsley-server" not in name.lower():
            failures.append(f"recorder listener PID {rec_pids[0]} is {name}, not tinsley-server")

    check_advertised(args, failures)
    _, ps_txt = check_startup_logs(args, failures)
    check_pak_key_health(args, ps_txt, failures)
    # Before the client launches, no client should be connected directly to
    # the internal PS port or bypassing the recorder.
    cps = client_pids(procs)
    print(f"game client PIDs currently running: {cps}")
    for r in rows:
        if r["state"] == "ESTABLISHED" and r["pid"] in cps:
            if r["remote_port"] == args.ps_gate_port or r["local_port"] == args.ps_gate_port:
                failures.append(f"game client PID {r['pid']} is connected directly to internal PS port {args.ps_gate_port}")
            if r["remote_port"] == args.recorder_port:
                pass
    # No capture connection expected yet (warning only if a live mitm exists).
    cap, meta = active_capture(args)
    if cap and cap.stat().st_size > 0:
        print(f"note: existing capture file {cap} ({cap.stat().st_size} bytes)")

    if failures:
        print("PRESTART FAIL:")
        for x in failures:
            print(" -", x)
        return 1
    print("PRESTART PASS: public gate advertised correctly, listeners ready, no direct client bypass")
    return 0


def check_live(args):
    failures = []
    deadline = time.time() + args.wait_seconds
    rows = tcp_rows()
    procs = process_map()
    cps = client_pids(procs)
    rec_pids = listener_pid(rows, args.recorder_port)
    ps_pids = listener_pid(rows, args.ps_gate_port)

    # Wait for client connection if requested.
    while True:
        rows = tcp_rows()
        procs = process_map()
        cps = client_pids(procs)
        rec_pids = listener_pid(rows, args.recorder_port)
        ps_pids = listener_pid(rows, args.ps_gate_port)
        found = False
        if cps and rec_pids and ps_pids:
            for r in rows:
                if r["state"] == "ESTABLISHED" and r["pid"] in cps and r["remote_port"] == args.recorder_port:
                    found = True
                    break
        if found or time.time() >= deadline:
            break
        time.sleep(0.5)

    print(f"listeners: ps_gate {args.ps_gate_port}={ps_pids} recorder {args.recorder_port}={rec_pids}; client PIDs={cps}")
    if len(rec_pids) != 1:
        failures.append(f"expected one recorder listener on {args.recorder_port}, got {rec_pids}")
    if len(ps_pids) != 1:
        failures.append(f"expected one PS listener on {args.ps_gate_port}, got {ps_pids}")
    if not cps:
        failures.append("game client process is not running")
    if len(cps) > 1:
        print(f"note: multiple game client processes running: {cps}")

    check_advertised(args, failures)
    check_startup_logs(args, failures)

    client_conns = []
    direct = []
    for r in rows:
        if r["state"] != "ESTABLISHED" or r["pid"] not in cps:
            continue
        if r["remote_port"] == args.recorder_port:
            client_conns.append(r)
        if r["remote_port"] == args.ps_gate_port or r["local_port"] == args.ps_gate_port:
            direct.append(r)
    print(f"client -> recorder established: {len(client_conns)}; direct client -> PS: {len(direct)}")
    if direct:
        for r in direct[:3]:
            failures.append(f"DIRECT BYPASS: client PID {r['pid']} connected to internal PS port {args.ps_gate_port}")
    if not client_conns:
        failures.append(f"no established client connection to recorder port {args.recorder_port}")
    else:
        for c in client_conns[:4]:
            # Find recorder client-facing half and recorder upstream -> PS.
            rec_side = [r for r in rows if r["state"] == "ESTABLISHED" and r["pid"] in rec_pids
                        and r["local_port"] == args.recorder_port and r["remote_port"] == c["local_port"]]
            up = [r for r in rows if r["state"] == "ESTABLISHED" and r["pid"] in rec_pids
                  and r["remote_port"] == args.ps_gate_port]
            ps_side = [r for r in rows if r["state"] == "ESTABLISHED" and r["pid"] in ps_pids
                       and r["local_port"] == args.ps_gate_port]
            print(f"client PID {c['pid']} {c['local_ip']}:{c['local_port']} -> recorder:{args.recorder_port}; "
                  f"recorder client-facing rows={len(rec_side)} upstream rows={len(up)} PS-facing rows={len(ps_side)}")
            if not rec_side:
                failures.append(f"recorder half missing for client port {c['local_port']}")
            if not up:
                failures.append("recorder has no established upstream connection to PS internal port")
            if not ps_side:
                failures.append(f"PS server has no established connection on {args.ps_gate_port}")
            # Match recorder upstream ephemeral port with PS-side remote port.
            up_ports = {r["local_port"] for r in up}
            ps_remote_ports = {r["remote_port"] for r in ps_side}
            if up_ports and ps_remote_ports and not (up_ports & ps_remote_ports):
                failures.append(f"recorder upstream ports {up_ports} do not match PS connection ports {ps_remote_ports}")

    cap, meta = active_capture(args)
    if cap is None:
        failures.append("no active mitm-*.log found in recorder log or data/logs")
        print("LIVE FAIL:")
        for x in failures:
            print(" -", x)
        return 1
    print(f"ACTIVE CAPTURE FILE: {cap}")
    if meta and meta.get("target"):
        print(f"recorder upstream target: {meta['target']}")
        if meta["target"] != f"127.0.0.1:{args.ps_gate_port}":
            failures.append(f"recorder upstream target {meta['target']} != 127.0.0.1:{args.ps_gate_port}")

    start = capture_counts(cap)
    server_start = server_counts(args.server_log)
    print(f"t=0 sizes: capture={start['size']}B mtime={start['mtime']:.3f}; frames c2s={start['c2s']} s2c={start['s2c']}; "
          f"server c2s={server_start[0]} s2c={server_start[1]}")
    # Sample for real-time growth.
    end = start
    for i in range(max(1, args.sample_seconds)):
        time.sleep(1)
        end = capture_counts(cap)
        print(f"t={i+1}s capture={end['size']}B frames c2s={end['c2s']} s2c={end['s2c']} "
              f"(+{end['c2s']-start['c2s']}/+{end['s2c']-start['s2c']})")
    server_end = server_counts(args.server_log)
    print(f"server log growth: c2s +{server_end[0]-server_start[0]} s2c +{server_end[1]-server_start[1]} "
          f"({args.server_log})")
    if end["mtime"] <= start["mtime"] or end["size"] <= start["size"]:
        failures.append(f"capture file did not grow during {args.sample_seconds}s sample")
    if end["c2s"] <= start["c2s"]:
        failures.append(f"no new client-to-server app frames captured during sample (total {end['c2s']})")
    if end["s2c"] <= start["s2c"]:
        failures.append(f"no new server-to-client app frames captured during sample (total {end['s2c']})")
    if end["c2s"] == 0 or end["s2c"] == 0:
        failures.append("capture has no application frames in one direction")
    if args.require_login:
        if 10001 not in end["c2s_cmds"]:
            failures.append("capture has no CS_Account_Login (10001) frame")
        if 10002 not in end["s2c_cmds"]:
            failures.append("capture has no SC_Account_Login (10002) frame")
    print(f"captured command sets: c2s={sorted(x for x in end['c2s_cmds'] if x is not None)}")
    print(f"captured command sets: s2c={sorted(x for x in end['s2c_cmds'] if x is not None)}")

    if failures:
        print("LIVE FAIL:")
        for x in failures:
            print(" -", x)
        return 1
    print("LIVE PASS: client -> recorder -> PS path verified; bidirectional app frames growing in real time")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mode", choices=["prestart", "live"], default="prestart")
    ap.add_argument("--ps-http-port", type=int, default=8080)
    ap.add_argument("--ps-gate-port", type=int, default=41000)
    ap.add_argument("--recorder-port", type=int, default=40000)
    ap.add_argument("--recorder-http-port", type=int, default=18080)
    ap.add_argument("--recorder-log", default=str(REPO / "data" / "recorder.log"))
    ap.add_argument("--server-log", default=str(REPO / "recon" / "server_ps.log"))
    ap.add_argument("--data-dir", default=None,
                    help="optional stage data dir for pak-key manifest/pak_keys validation")
    ap.add_argument("--manifest", default=None,
                    help="optional manifest path (defaults to <data-dir>/manifest.json)")
    ap.add_argument("--pak-keys", default=None,
                    help="optional pak_keys path (defaults to <data-dir>/pak_keys.json)")
    ap.add_argument("--sample-seconds", type=int, default=8)
    ap.add_argument("--wait-seconds", type=float, default=0.0)
    ap.add_argument("--require-login", action="store_true")
    args = ap.parse_args()
    return check_prestart(args) if args.mode == "prestart" else check_live(args)


if __name__ == "__main__":
    sys.exit(main())
