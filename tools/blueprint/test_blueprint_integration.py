#!/usr/bin/env python3
"""Cross-process Blueprint + tinsley-server integration check.

Runs entirely against an isolated staged copy of authored datasets under a
scratch directory. Never touches live saves, live services or ports.

Checks performed:
  1. Synthetic account login persists an isolated save.
  2. Blueprint serves the built SPA and API on an isolated port.
  3. Blueprint mail preview/send writes blueprint/mail.json.
  4. The real gateway delivers the mail on 20601 and claims it once on 20610,
     persisting the attachment once (repeat claim does not duplicate).
  5. The gateway writes blueprint/sessions.json while a session is open and
     Blueprint /api/overview reports online_players == 1, then clears on close.
  6. Blueprint saves a reward policy file with the shared PolicyStore schema.

Usage:
  python tools/blueprint/test_blueprint_integration.py \
      --target-dir target/release \
      --scratch C:/temp/blueprint-e2e
"""
import argparse
import http.cookiejar
import json
import os
import secrets
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TOOLS_DIR = ROOT / "tools" / "capture"
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))
import run_isolated_quest_sweep as sweep  # noqa: E402
import test_integrated_gameplay as base  # noqa: E402

PASSWORD = secrets.token_urlsafe(18)
MAIL_SUBJECT = "E2E Supply Dispatch"
MAIL_BODY = "Cross-process delivery check from Blueprint to the in-game Sparrow Post mailbox."
ATTACH_ITEM = "21501028"


class Harness:
    def __init__(self, args):
        ext = ".exe" if os.name == "nt" else ""
        target = Path(args.target_dir).resolve()
        self.server_exe = Path(args.server_exe).resolve() if args.server_exe else target / f"tinsley-server{ext}"
        self.tools_exe = Path(args.tools_exe).resolve() if args.tools_exe else target / f"tinsley-tools{ext}"
        self.bp_exe = Path(args.blueprint_exe).resolve() if args.blueprint_exe else target / f"tinsley-blueprint{ext}"
        self.web_dist = Path(args.web_dist).resolve() if args.web_dist else ROOT / "crates" / "tinsley-blueprint" / "web" / "dist"
        self.source_data = Path(args.source_data).resolve() if args.source_data else ROOT / "data"
        self.scratch = Path(args.scratch).resolve()
        self.gate_port = args.gate_port
        self.http_port = args.http_port
        self.bp_port = args.bp_port
        self.account = args.account
        self.stage = self.scratch / f"bp-e2e-{int(time.time())}"
        self.checks = {}
        self.bp_opener = None

    def log(self, name, value):
        self.checks[name] = value
        print(f"[{name}] {json.dumps(value, ensure_ascii=False)[:300]}")

    def bp_request(self, method, path, body=None, csrf=None):
        data = json.dumps(body).encode() if body is not None else None
        req = urllib.request.Request(f"http://127.0.0.1:{self.bp_port}{path}", data=data, method=method)
        if data is not None:
            req.add_header("Content-Type", "application/json")
        if csrf:
            req.add_header("X-CSRF-Token", csrf)
        try:
            with self.bp_opener.open(req, timeout=30) as resp:
                raw = resp.read()
                if not raw:
                    return resp.status, None
                try:
                    return resp.status, json.loads(raw)
                except Exception:
                    return resp.status, raw.decode("utf-8", "replace")
        except urllib.error.HTTPError as e:
            raw = e.read()
            try:
                return e.code, json.loads(raw)
            except Exception:
                return e.code, raw.decode("utf-8", "replace")

    def replay_once(self, rows, wait_ms=150):
        req = self.stage / f"e2e_{self.account}.jsonl"
        out = self.stage / f"e2e_{self.account}_out.jsonl"
        with open(req, "w") as f:
            for cmd, body in rows:
                f.write(json.dumps({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()}) + "\n")
        proc = subprocess.run(
            [str(self.tools_exe), "replay", "--capture", str(req), "--out", str(out),
             "--account", self.account, "--host", "127.0.0.1", "--port", str(self.gate_port),
             "--wait-ms", str(wait_ms)],
            cwd=str(ROOT), capture_output=True, text=True, timeout=60,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"replay failed: {proc.stdout}\n{proc.stderr}")
        parsed = []
        for line in open(out, encoding="utf-8"):
            r = json.loads(line)
            r["decoded"] = [(x["cmd"], bytes.fromhex(x["body"])) for x in r.get("replies", [])]
            parsed.append(r)
        return parsed

    def item_count(self, item_id):
        total = 0
        for p in self.stage.glob(f"*{self.account}*.json"):
            try:
                obj = json.loads(p.read_text(encoding="utf-8"))
            except Exception:
                continue

            def walk(x):
                nonlocal total
                if isinstance(x, dict):
                    for k, v in x.items():
                        if str(k) == item_id and isinstance(v, (int, float)):
                            total += int(v)
                        else:
                            walk(v)
                elif isinstance(x, list):
                    if len(x) == 2 and str(x[0]) == item_id and isinstance(x[1], (int, float)):
                        total += int(x[1])
                    for it in x:
                        walk(it)

            walk(obj)
        return total

    def wait_port(self, port, timeout=25.0):
        end = time.time() + timeout
        while time.time() < end:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=0.4):
                    return
            except OSError:
                time.sleep(0.2)
        raise RuntimeError(f"port {port} did not open")

    def run(self):
        self.scratch.mkdir(parents=True, exist_ok=True)
        self.log("stage_digest", sweep.stage_isolated_data(self.source_data, self.stage)["dataset_set_sha256"])
        env = sweep.build_server_env(self.stage, self.gate_port, self.http_port)
        server_log = open(self.stage / "server.log", "w", encoding="utf-8")
        server_proc = subprocess.Popen([str(self.server_exe)], cwd=str(ROOT), env=env, stdout=server_log, stderr=subprocess.STDOUT)
        bp_proc = None
        try:
            self.wait_port(self.gate_port)
            self.wait_port(self.http_port)
            self.log("server_started", True)

            first = self.replay_once(base.login(self.account))
            self.log("login_reply_cmds", sorted({c for r in first for c, _ in r["decoded"]}))
            if not ((self.stage / f"progress_{self.account}.json").is_file() or (self.stage / f"prog_{self.account}.json").is_file()):
                raise RuntimeError("synthetic account save was not created")

            bp_env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TINSLEY_")}
            bp_env.update({
                "TINSLEY_DATA_DIR": str(self.stage),
                "TINSLEY_BLUEPRINT_DATA_DIR": str(self.stage / "blueprint"),
                "TINSLEY_BLUEPRINT_REPO_ROOT": str(ROOT),
                "TINSLEY_BLUEPRINT_WEB_DIR": str(self.web_dist),
                "TINSLEY_BLUEPRINT_HOST": "127.0.0.1",
                "TINSLEY_BLUEPRINT_PORT": str(self.bp_port),
                "TINSLEY_BLUEPRINT_GATE_PORT": str(self.gate_port),
                "TINSLEY_BLUEPRINT_HTTP_PORT": str(self.http_port),
                "TINSLEY_BLUEPRINT_RECORDER_GATE_PORT": "40991",
                "TINSLEY_BLUEPRINT_RECORDER_HTTP_PORT": "18091",
                "TINSLEY_BLUEPRINT_OWNER_PASSWORD": PASSWORD,
                "TINSLEY_BLUEPRINT_DISABLE_SYS_PROBE": "1",
                "RUST_LOG": "info",
            })
            bp_log = open(self.stage / "blueprint.log", "w", encoding="utf-8")
            bp_proc = subprocess.Popen([str(self.bp_exe)], cwd=str(ROOT), env=bp_env, stdout=bp_log, stderr=subprocess.STDOUT)
            self.wait_port(self.bp_port)
            self.bp_opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
            st, index = self.bp_request("GET", "/")
            self.log("spa_index", {"status": st, "html": isinstance(index, str) and "<div id=\"root\">" in index})
            st, login = self.bp_request("POST", "/api/auth/login", {"username": "owner", "password": PASSWORD})
            if st != 200:
                raise RuntimeError(f"Blueprint login failed {st}: {login}")
            csrf = login["csrf_token"]
            self.log("blueprint_login", st)
            st, plist = self.bp_request("GET", "/api/players?limit=500")
            self.log("player_discovered", any(p.get("account") == self.account for p in (plist.get("players") or [])) if isinstance(plist, dict) else False)

            st, prev = self.bp_request("POST", "/api/mail/preview", {
                "recipients": [self.account], "subject": MAIL_SUBJECT, "body": MAIL_BODY,
                "attachments": [{"item_id": ATTACH_ITEM, "count": 1}],
            }, csrf)
            self.log("mail_preview", {"status": st, "errors": prev.get("errors") if isinstance(prev, dict) else prev})
            st, sent = self.bp_request("POST", "/api/mail/send", {
                "recipients": [self.account], "subject": MAIL_SUBJECT, "body": MAIL_BODY,
                "attachments": [{"item_id": ATTACH_ITEM, "count": 1}],
                "confirm": "SEND", "reason": "isolated e2e verification",
            }, csrf)
            self.log("mail_send", {"status": st, "response": sent if isinstance(sent, dict) else str(sent)[:200]})
            mail_obj = json.loads((self.stage / "blueprint" / "mail.json").read_text(encoding="utf-8"))
            entry = next((m for m in mail_obj.get("mails", []) if m.get("account") == self.account and m.get("subject") == MAIL_SUBJECT), None)
            if not entry:
                raise RuntimeError("admin mail entry missing from blueprint/mail.json")

            before = self.item_count(ATTACH_ITEM)
            rows = self.replay_once(base.login(self.account) + [(20600, b""), (20610, b"")])
            list_reply = [b for r in rows for c, b in r["decoded"] if c == 20601]
            recv_reply = [b for r in rows for c, b in r["decoded"] if c == 20611]
            self.log("mail_list_has_subject", any(MAIL_SUBJECT.encode() in b for b in list_reply))
            self.log("recv_all_reply_hex", [b.hex() for b in recv_reply])
            state_raw = (self.stage / f"mail_{self.account}.json").read_text(encoding="utf-8")
            self.log("mail_claimed_in_state", entry["mail_id"] in json.loads(state_raw).get("claimed", []))
            after = self.item_count(ATTACH_ITEM)
            self.log("attachment_granted_once", after - before == 1)
            self.replay_once(base.login(self.account) + [(20610, b"")])
            self.log("attachment_not_duplicated", self.item_count(ATTACH_ITEM) == after)

            req = self.stage / f"e2e_{self.account}_hold.jsonl"
            out = self.stage / f"e2e_{self.account}_hold_out.jsonl"
            with open(req, "w") as f:
                for cmd, body in base.login(self.account):
                    f.write(json.dumps({"kind": "app", "dir": "c2s", "cmd": cmd, "body": body.hex()}) + "\n")
            hold = subprocess.Popen(
                [str(self.tools_exe), "replay", "--capture", str(req), "--out", str(out),
                 "--account", self.account, "--host", "127.0.0.1", "--port", str(self.gate_port),
                 "--wait-ms", "6000"],
                cwd=str(ROOT), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            )
            sessions_path = self.stage / "blueprint" / "sessions.json"
            seen = None
            for _ in range(60):
                time.sleep(0.25)
                if sessions_path.is_file():
                    try:
                        sobj = json.loads(sessions_path.read_text(encoding="utf-8"))
                        if any(s.get("account") == self.account for s in sobj.get("sessions", [])):
                            seen = sobj
                            break
                    except Exception:
                        pass
            self.log("session_registry_seen", seen is not None)
            if seen is not None:
                st, ov = self.bp_request("GET", "/api/overview")
                self.log("overview_online_players", ov.get("online_players") if isinstance(ov, dict) else None)
            hold.wait(timeout=30)
            time.sleep(0.6)
            try:
                sobj = json.loads(sessions_path.read_text(encoding="utf-8"))
                self.log("session_registry_cleared", not any(s.get("account") == self.account for s in sobj.get("sessions", [])))
            except Exception as e:
                self.log("session_registry_cleared", f"unreadable: {e}")

            st, pol = self.bp_request("GET", "/api/rewards/policy")
            policy = {k: pol[k] for k in ("version", "global", "categories", "sources", "protected_item_ids", "limits") if k in pol}
            policy["global"] = dict(policy.get("global") or {}, item_multiplier=2.0)
            st2, saved = self.bp_request("PUT", "/api/rewards/policy", {
                "policy": policy, "reason": "isolated e2e policy check", "confirm": "APPLY POLICY",
            }, csrf)
            self.log("policy_put", {"status": st2, "version": saved.get("version") if isinstance(saved, dict) else None})
            pj = json.loads((self.stage / "blueprint" / "reward_policy.json").read_text(encoding="utf-8"))
            self.log("policy_schema", {"schema": pj.get("schema"), "current_version": (pj.get("current") or {}).get("version"),
                                       "global": ((pj.get("current") or {}).get("policy") or {}).get("global")})
        finally:
            for p in (bp_proc, server_proc):
                if p is not None and p.poll() is None:
                    try:
                        p.terminate()
                        p.wait(timeout=8)
                    except Exception:
                        try:
                            p.kill()
                        except Exception:
                            pass

        ok = (
            self.checks.get("player_discovered") is True
            and self.checks.get("mail_list_has_subject") is True
            and self.checks.get("mail_claimed_in_state") is True
            and self.checks.get("attachment_granted_once") is True
            and self.checks.get("attachment_not_duplicated") is True
            and self.checks.get("session_registry_seen") is True
            and self.checks.get("overview_online_players") == 1
            and self.checks.get("session_registry_cleared") is True
            and self.checks.get("policy_put", {}).get("status") == 200
            and self.checks.get("policy_schema", {}).get("schema") == 1
        )
        result = {"ok": ok, "stage_dir": str(self.stage), "checks": self.checks}
        (self.stage / "result.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
        print(json.dumps(result, indent=2))
        return 0 if ok else 1


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--target-dir", default=str(ROOT / "target" / "release"))
    ap.add_argument("--server-exe")
    ap.add_argument("--tools-exe")
    ap.add_argument("--blueprint-exe")
    ap.add_argument("--web-dist")
    ap.add_argument("--source-data")
    ap.add_argument("--scratch", default=os.path.join(os.environ.get("TEMP", "."), "tinsley-blueprint-e2e"))
    ap.add_argument("--gate-port", type=int, default=41991)
    ap.add_argument("--http-port", type=int, default=8191)
    ap.add_argument("--bp-port", type=int, default=18795)
    ap.add_argument("--account", default="bpe2email01")
    args = ap.parse_args()
    return Harness(args).run()


if __name__ == "__main__":
    sys.exit(main())
