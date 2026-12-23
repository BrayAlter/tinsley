#!/usr/bin/env python3
"""Tinsley live recording monitor (read-only dashboard).

Reads data/recorder.log and the active data/logs/mitm-*.log capture file
without modifying them. Never prints payload bodies, credentials, tokens,
keys, or login fields; the traffic feed shows metadata only.

Run inside a Windows CMD console:
    python tools/capture/recording_monitor.py
or via scripts\\recording-monitor.cmd.
"""
import argparse
import collections
import ctypes
import json
import os
import re
import struct
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DATA = REPO / "data"
LOGS = DATA / "logs"

# ANSI color palette (Windows 10+ CMD with VT processing enabled).
RESET = "\x1b[0m"
BOLD = "\x1b[1m"
DIM = "\x1b[90m"
CYAN = "\x1b[36m"
GREEN = "\x1b[32m"
YELLOW = "\x1b[33m"
RED = "\x1b[31m"
GRAY = "\x1b[90m"
WHITE = "\x1b[97m"
ANSI_RE = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")

# Commands whose payload is sensitive/auth related: never show anything from
# the body, and mark rows as payload-hidden in the feed.
SENSITIVE_CMDS = {10001, 10003, 10004, 10005, 10009, 10010, 10011, 10012,
                  10013, 10024, 10025, 10026, 10027, 10028, 10029, 10031,
                  10032, 10136, 10140}


def enable_windows_console():
    if os.name != "nt":
        return
    try:
        k32 = ctypes.windll.kernel32
        h = k32.GetStdHandle(-11)  # STD_OUTPUT_HANDLE
        mode = ctypes.c_uint32()
        if k32.GetConsoleMode(h, ctypes.byref(mode)):
            k32.SetConsoleMode(h, mode.value | 0x0004)  # ENABLE_VIRTUAL_TERMINAL_PROCESSING
        try:
            ctypes.windll.kernel32.SetConsoleTitleW("Tinsley - Live Recording Monitor")
        except Exception:
            pass
    except Exception:
        pass


def set_title(title):
    if os.name == "nt":
        try:
            ctypes.windll.kernel32.SetConsoleTitleW(title)
        except Exception:
            pass


def process_alive(pid):
    if not pid:
        return False
    if os.name != "nt":
        try:
            os.kill(pid, 0)
            return True
        except OSError:
            return False
    try:
        k32 = ctypes.windll.kernel32
        h = k32.OpenProcess(0x1000, False, int(pid))  # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            return False
        code = ctypes.c_ulong()
        ok = k32.GetExitCodeProcess(h, ctypes.byref(code))
        k32.CloseHandle(h)
        return bool(ok) and code.value == 259  # STILL_ACTIVE
    except Exception:
        return False


def read_pid(path):
    try:
        return int(Path(path).read_text().strip())
    except Exception:
        return 0


def human(n):
    n = float(n)
    for unit in ("B", "KB", "MB", "GB"):
        if abs(n) < 1024 or unit == "GB":
            return f"{n:.1f} {unit}" if unit != "B" else f"{int(n)} B"
        n /= 1024.0
    return f"{n:.1f} GB"


def load_cmd_names():
    names = {}
    for rel in (REPO / "recon" / "scripts_src" / "ProtoMsgId.lua",
                REPO / "recon" / "key" / "ProtoMsgId.lua"):
        p = rel
        if not p.exists():
            continue
        try:
            text = p.read_text(encoding="utf-8", errors="replace")
        except Exception:
            continue
        for block in re.finditer(r"(\w+)\s*=\s*\{([^}]*)\}", text):
            const, body = block.group(1), block.group(2)
            cmd_m = re.search(r"cmd\s*=\s*(\d+)", body)
            msg_m = re.search(r'message\s*=\s*"([^"]+)"', body)
            if cmd_m and msg_m:
                msg = msg_m.group(1).split(".")[-1]
                names[int(cmd_m.group(1))] = msg or const
        if names:
            break
    return names


def parse_log_ts(line):
    m = re.match(r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z)", line)
    if not m:
        return None
    s = m.group(1)
    try:
        if "." in s:
            dt = datetime.strptime(s, "%Y-%m-%dT%H:%M:%S.%fZ").replace(tzinfo=timezone.utc)
        else:
            dt = datetime.strptime(s, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)
        return dt.timestamp()
    except Exception:
        return None


def sanitize_note(text, limit=42):
    t = text.strip()
    t = re.sub(r"\b(body|pt|payload)=([0-9a-fA-F]+)", r"\1=<suppressed>", t)
    t = re.sub(r"[0-9a-fA-F]{24,}", "<redacted>", t)
    if re.search(r"token|userid|account|password|secret|session.?key|c2s_tcp|s2c_tcp|k_c2s|k_s2c", t, re.I):
        t = "details suppressed"
    if len(t) > limit:
        t = t[: limit - 3] + "..."
    return t


class RecorderLogState:
    """Incremental read of data/recorder.log, lifecycle + warning/error state."""
    def __init__(self, path):
        self.path = Path(path)
        self.offset = 0
        self.partial = ""
        self.reset_state()
        self.warn_count = 0
        self.err_count = 0
        self.feed_warnings = collections.deque(maxlen=100)

    def reset_state(self):
        self.recorder_port = 0
        self.listening = False
        self.recording = None  # dict n, peer, target, path, start_epoch, started_wall
        self.closed = True
        self.sessions_seen = 0

    def poll(self):
        """Read new bytes, return (new_recording_path_or_None, session_switched, new_notes)."""
        if not self.path.exists():
            if self.recording is not None:
                self.reset_state()
            self.offset = 0
            self.partial = ""
            return None, False, []
        st = self.path.stat()
        if st.st_size < self.offset:
            # Recorder restarted / log truncated: rebuild from scratch.
            self.offset = 0
            self.partial = ""
            self.reset_state()
            self.warn_count = 0
            self.err_count = 0
            self.feed_warnings.clear()
        try:
            with open(self.path, "rb") as f:
                f.seek(self.offset)
                chunk = f.read()
                self.offset += len(chunk)
        except Exception:
            return None, False, []
        if not chunk:
            return None, False, []
        text = self.partial + chunk.decode("utf-8", errors="replace")
        lines = text.splitlines(True)
        if lines and not lines[-1].endswith(("\n", "\r")):
            self.partial = lines.pop()
        else:
            self.partial = ""
        new_path = None
        switched = False
        notes = []
        for raw in lines:
            line = raw.rstrip("\r\n")
            if not line:
                continue
            # Recorder startup port.
            m = re.search(r"gateway listening on 127\.0\.0\.1:(\d+)", line)
            if m and self.recording is None:
                self.recorder_port = int(m.group(1))
            if "udp channel handled by the recorder" in line:
                self.listening = True
            # New client session / reconnection.
            m = re.search(r"mitm:\s*#(\d+)\s+recording\s+(\S+)\s+<->\s+(\S+)\s+->\s+(.+?)\s*$", line)
            if m:
                n = int(m.group(1))
                peer, target, pth = m.group(2), m.group(3), m.group(4).strip()
                start_epoch = parse_log_ts(line) or time.time()
                new = {
                    "n": n, "peer": peer, "target": target, "path": Path(pth),
                    "start_epoch": start_epoch,
                }
                if self.recording is None or self.recording.get("path") != new["path"] or self.recording.get("n") != n:
                    switched = True
                    new_path = new["path"]
                self.recording = new
                self.closed = False
                self.sessions_seen += 1
                continue
            # Session closed markers.
            m = re.search(r"mitm:\s*#(\d+)\s+(client side closed|gate side closed|mitm closed)", line)
            if m:
                if self.recording is not None and int(m.group(1)) == self.recording.get("n"):
                    self.closed = True
                continue
            # Warnings / errors from recorder logs (sanitized; never bodies).
            is_warn = bool(re.search(r"\bWARN\b", line))
            is_err = bool(re.search(r"\bERROR\b", line))
            if is_warn or is_err:
                if is_warn:
                    self.warn_count += 1
                if is_err:
                    self.err_count += 1
                note = sanitize_note(line)
                ts = parse_log_ts(line) or time.time()
                self.feed_warnings.append({
                    "kind": "log_warn" if is_warn else "log_error",
                    "ts": ts,
                    "text": note,
                })
                notes.append(note)
        return new_path, switched, notes


class CaptureStats:
    """Incremental read of one capture file. Metadata only; body ignored."""
    def __init__(self, path, cmd_names):
        self.path = Path(path)
        self.cmd_names = cmd_names
        self.offset = 0
        self.partial = ""
        self.reset()

    def reset(self):
        self.offset = 0
        self.partial = ""
        self.c2s = 0
        self.s2c = 0
        self.c2s_cmds = set()
        self.s2c_cmds = set()
        self.payload_bytes = 0
        self.frames = collections.deque(maxlen=4000)
        self.frame_times = collections.deque()  # epochs for FPS
        self.last_frame_epoch = None
        self.last_t_ms = 0
        self.warn_count = 0
        self.err_count = 0

    def poll(self, session_start_epoch):
        """Read new capture bytes; returns list of new feed entries."""
        if not self.path.exists():
            return []
        try:
            st = self.path.stat()
        except Exception:
            return []
        if st.st_size < self.offset:
            # Truncated/rotated/replaced (should not normally happen mid-session).
            self.offset = 0
            self.partial = ""
            # Keep stats? A new file/session resets via new CaptureStats.
        try:
            with open(self.path, "rb") as f:
                f.seek(self.offset)
                chunk = f.read()
                self.offset += len(chunk)
        except Exception:
            return []
        if not chunk:
            return []
        text = self.partial + chunk.decode("utf-8", errors="replace")
        lines = text.splitlines(True)
        if lines and not lines[-1].endswith(("\n", "\r")):
            self.partial = lines.pop()
        else:
            self.partial = ""
        new_entries = []
        for raw in lines:
            line = raw.strip()
            if not line:
                continue
            if line.startswith("{"):
                try:
                    e = json.loads(line)
                except Exception:
                    continue
                kind = e.get("kind")
                if kind != "app":
                    continue
                direction = str(e.get("dir", "")).upper()
                cmd = e.get("cmd")
                try:
                    cmd = int(cmd)
                except Exception:
                    continue
                try:
                    plen = int(e.get("len", 0))
                except Exception:
                    plen = 0
                try:
                    t_ms = int(e.get("t_ms", 0))
                except Exception:
                    t_ms = 0
                epoch = session_start_epoch + t_ms / 1000.0 if session_start_epoch else time.time()
                self.last_t_ms = max(self.last_t_ms, t_ms)
                self.last_frame_epoch = epoch
                self.payload_bytes += plen
                self.frame_times.append(epoch)
                if direction == "C2S":
                    self.c2s += 1
                    self.c2s_cmds.add(cmd)
                elif direction == "S2C":
                    self.s2c += 1
                    self.s2c_cmds.add(cmd)
                else:
                    continue
                entry = {
                    "kind": "app",
                    "dir": direction,
                    "cmd": cmd,
                    "name": self.cmd_names.get(cmd, ""),
                    "len": plen,
                    "epoch": epoch,
                    "note": "payload hidden" if cmd in SENSITIVE_CMDS else "",
                }
                self.frames.append(entry)
                new_entries.append(entry)
            else:
                # Non-JSON recorder lines in the capture: surface failures only.
                lower = line.lower()
                if "undecryptable" in lower or "decrypt failed" in lower or "failed" in lower:
                    self.warn_count += 1
                    t = session_start_epoch + self.last_t_ms / 1000.0 if session_start_epoch else time.time()
                    entry = {
                        "kind": "cap_warn", "dir": "SYS", "cmd": None, "name": "",
                        "len": 0, "epoch": t, "note": sanitize_note(line, 36),
                    }
                    new_entries.append(entry)
        return new_entries

    def recent_fps(self, window=5.0):
        if not self.frame_times:
            return 0.0
        now = self.frame_times[-1]
        cutoff = now - window
        n = 0
        for t in reversed(self.frame_times):
            if t < cutoff:
                break
            n += 1
        # Average over observed window up to 5 seconds.
        span = max(0.5, min(window, max(0.5, now - (self.frame_times[0] if self.frame_times else now))))
        if len(self.frame_times) >= 2:
            span = min(window, max(0.5, now - self.frame_times[0]))
        return n / span if n else 0.0


class LiveModel:
    def __init__(self, args):
        self.args = args
        self.cmd_names = load_cmd_names()
        self.rec_state = RecorderLogState(args.recorder_log)
        self.capture = None
        self.path = None
        self.last_new_entries = []

    def poll(self):
        new_path, switched, notes = self.rec_state.poll()
        rec = self.rec_state.recording
        if switched or (rec and self.path != rec["path"]):
            self.path = rec["path"]
            self.capture = CaptureStats(self.path, self.cmd_names)
            self.last_new_entries = []
        if rec and self.capture is not None and self.path == rec["path"]:
            entries = self.capture.poll(rec["start_epoch"])
            if entries:
                self.last_new_entries.extend(entries)
                if len(self.last_new_entries) > 200:
                    self.last_new_entries = self.last_new_entries[-200:]
        return notes

    def status(self):
        rec = self.rec_state.recording
        rec_pid = read_pid(DATA / "recorder.pid")
        ps_pid = read_pid(DATA / "ps_server.pid")
        rec_port = self.rec_state.recorder_port or 40000
        ps_port = 41000
        if rec:
            try:
                ps_port = int(rec["target"].rsplit(":", 1)[1])
            except Exception:
                pass
        if not self.rec_state.path.exists():
            return "error", "ERROR: recorder log missing", rec_port, ps_port, rec_pid, ps_pid
        if rec_pid and not process_alive(rec_pid):
            return "error", "ERROR: recorder process not running", rec_port, ps_port, rec_pid, ps_pid
        if ps_pid and not process_alive(ps_pid):
            return "error", "ERROR: PS server process not running", rec_port, ps_port, rec_pid, ps_pid
        if rec is None:
            return "waiting", "WAITING FOR CONNECTION", rec_port, ps_port, rec_pid, ps_pid
        if self.rec_state.closed:
            return "disconnected", "DISCONNECTED", rec_port, ps_port, rec_pid, ps_pid
        if not self.path or not self.path.exists():
            return "waiting", "WAITING FOR CAPTURE FILE", rec_port, ps_port, rec_pid, ps_pid
        return "active", "ACTIVE", rec_port, ps_port, rec_pid, ps_pid


def fmt_time(epoch):
    if not epoch:
        return "--:--:--.---"
    return datetime.fromtimestamp(epoch).strftime("%H:%M:%S.") + f"{int((epoch % 1) * 1000):03d}"


def fmt_duration(seconds):
    seconds = max(0, int(seconds))
    h, rem = divmod(seconds, 3600)
    m, s = divmod(rem, 60)
    return f"{h:02d}:{m:02d}:{s:02d}"


def render_plain(model, status_code, status_text, rec_port, ps_port, rec_pid, ps_pid,
                 show_feed=12, width=140):
    rec = model.rec_state.recording
    cap = model.capture
    now = time.time()
    start_epoch = rec["start_epoch"] if rec else 0
    elapsed = (now - start_epoch) if start_epoch else 0
    if rec and model.rec_state.closed and cap and cap.last_frame_epoch:
        elapsed = max(0, cap.last_frame_epoch - start_epoch)
    duration = fmt_duration(elapsed)
    path_txt = str(model.path) if model.path else "(no active capture yet)"
    file_size = model.path.stat().st_size if model.path and model.path.exists() else 0
    c2s = cap.c2s if cap else 0
    s2c = cap.s2c if cap else 0
    payload = cap.payload_bytes if cap else 0
    unique = len(cap.c2s_cmds | cap.s2c_cmds) if cap else 0
    fps_avg = (c2s + s2c) / elapsed if elapsed > 0.5 else 0.0
    fps_recent = cap.recent_fps() if cap else 0.0
    last_age = (now - cap.last_frame_epoch) if (cap and cap.last_frame_epoch) else None
    last_txt = "--" if last_age is None else (f"{max(0,last_age):.1f}s ago" if last_age >= 0 else f"in {-last_age:.1f}s")
    warns = model.rec_state.warn_count + (cap.warn_count if cap else 0)
    errs = model.rec_state.err_count + (cap.err_count if cap else 0)
    target = rec["target"] if rec else f"127.0.0.1:{ps_port}"
    peer = rec["peer"] if rec else "waiting"
    path_line = f"Client ({peer}) -> Recorder 127.0.0.1:{rec_port}"
    if rec_pid:
        path_line += f" [PID {rec_pid}]"
    path_line += f" -> PS {target}"
    if ps_pid:
        path_line += f" [PID {ps_pid}]"
    date_line = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [
        f"TINSLEY - LIVE RECORDING MONITOR   {date_line}   (read-only)",
        "-" * min(width, 132),
        f"STATUS: {status_text}   Duration: {duration}",
        f"PATH:   {path_line}",
        f"CAPTURE: {path_txt}   ({human(file_size)})",
        f"STATS:  C2S {c2s}   S2C {s2c}   FPS {fps_avg:.1f} avg / {fps_recent:.1f} recent   "
        f"DATA {human(file_size)} file / {human(payload)} payload",
        f"CMDS:   unique {unique} (C2S {len(cap.c2s_cmds) if cap else 0} / S2C {len(cap.s2c_cmds) if cap else 0})   "
        f"WARN {warns}   ERR {errs}   LAST FRAME {last_txt}",
        "-" * min(width, 132),
        f"{'TIME':<13} {'DIR':<4} {'CMD':<7} {'COMMAND':<32} {'SIZE':>8}  {'NOTE':<28}",
        "-" * min(width, 132),
    ]
    feed = []
    if model.rec_state.feed_warnings:
        for w in model.rec_state.feed_warnings:
            prefix = "ERROR " if w["kind"] == "log_error" else "WARN "
            feed.append((w["ts"], "SYS", "-", "", 0, prefix + w["text"], w["kind"]))
    if cap:
        for e in list(cap.frames):
            feed.append((e["epoch"], e["dir"], str(e["cmd"]) if e["cmd"] is not None else "-",
                         e["name"], e["len"], e["note"], e["kind"]))
    feed.sort(key=lambda x: x[0])
    feed = feed[-show_feed:]
    for ts, direction, cmd_s, name, plen, note, kind in feed:
        lines.append(f"{fmt_time(ts):<13} {direction:<4} {cmd_s:<7} {name[:32]:<32} "
                     f"{plen:>8}  {note[:28]:<28}")
    if not feed:
        lines.append("Waiting for captured application frames...")
    return lines


def colorize(lines, status_code):
    out = []
    for i, line in enumerate(lines):
        if i == 0:
            out.append(BOLD + WHITE + line + RESET)
        elif line.startswith("STATUS:"):
            col = {"active": GREEN, "waiting": YELLOW, "disconnected": YELLOW, "error": RED}.get(status_code, GRAY)
            out.append(col + BOLD + line + RESET)
        elif line.startswith(("PATH:", "CAPTURE:")):
            out.append(WHITE + line + RESET)
        elif line.startswith(("STATS:", "CMDS:")):
            out.append(GRAY + line + RESET)
        elif set(line) <= {"-"}:
            out.append(DIM + line + RESET)
        elif line.startswith(("TIME", "Waiting")):
            out.append(GRAY + line + RESET)
        else:
            # Traffic feed row: color direction C2S cyan, S2C green; warnings
            # yellow, errors red.
            if "WARN" in line or "failed" in line or "undecryptable" in line:
                out.append(YELLOW + line + RESET)
            elif "ERROR" in line or "ERR" in line:
                out.append(RED + line + RESET)
            elif re.match(r"^\d{2}:\d{2}:\d{2}\.\d{3}\s+C2S", line):
                out.append(CYAN + line + RESET)
            elif re.match(r"^\d{2}:\d{2}:\d{2}\.\d{3}\s+S2C", line):
                out.append(GREEN + line + RESET)
            else:
                out.append(line)
    return out


def pad_line(line, width):
    visible = ANSI_RE.sub("", line)
    if len(visible) > width:
        # Truncate visible plain content safely (columns are ASCII after color).
        # Strip colors if a line is too wide so we never cut an escape sequence.
        plain = visible[:width]
        return plain + RESET
    return line + " " * (width - len(visible))


def run_dashboard(args):
    enable_windows_console()
    set_title("Tinsley - Live Recording Monitor")
    model = LiveModel(args)
    model.poll()
    try:
        size = os.get_terminal_size()
        width, rows = size.columns, size.lines
    except Exception:
        width, rows = 140, 40
    fixed_lines = 10  # header through separator/column header; feed starts at line 10
    feed_rows = max(5, rows - fixed_lines - 1)
    out = sys.stdout.buffer
    out.write(b"\x1b[?25l\x1b[2J\x1b[H")
    out.flush()
    try:
        while True:
            t0 = time.time()
            model.poll()
            status_code, status_text, rec_port, ps_port, rec_pid, ps_pid = model.status()
            lines = render_plain(model, status_code, status_text, rec_port, ps_port,
                                 rec_pid, ps_pid, show_feed=feed_rows, width=width)
            # Keep exactly rows lines so the frame never scrolls.
            if len(lines) < rows:
                lines += [""] * (rows - len(lines))
            else:
                lines = lines[:rows]
            colored = colorize(lines, status_code)
            # Never end the frame with a newline on the last console row: doing
            # so scrolls CMD up one line every refresh. Pad to width-1 to avoid
            # auto-wrap at the right edge as well.
            draw_w = max(20, width - 1)
            padded = [pad_line(line, draw_w) for line in colored]
            out.write(("\x1b[H" + "\r\n".join(padded) + "\x1b[J").encode("utf-8", errors="replace"))
            out.flush()
            time.sleep(max(0.05, args.refresh - (time.time() - t0)))
    except KeyboardInterrupt:
        pass
    finally:
        try:
            out.write(b"\x1b[?25h\x1b[0m\r\n")
            out.flush()
        except Exception:
            pass


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--recorder-log", default=str(DATA / "recorder.log"))
    ap.add_argument("--refresh", type=float, default=0.35)
    ap.add_argument("--once", action="store_true", help="print one plain snapshot and exit")
    ap.add_argument("--file", default="", help="with --once: read a specific capture file (read-only)")
    ap.add_argument("--feed-lines", type=int, default=14)
    args = ap.parse_args()
    if args.once:
        cmd_names = load_cmd_names()
        if args.file:
            p = Path(args.file)
            try:
                start = p.stat().st_ctime
            except Exception:
                start = time.time()
            cap = CaptureStats(p, cmd_names)
            cap.poll(start)
            model = LiveModel(args)
            model.path = p
            model.capture = cap
            model.rec_state.recording = {"n": 1, "peer": "replay-file", "target": "127.0.0.1:41000",
                                         "path": p, "start_epoch": start}
            model.rec_state.closed = False
        else:
            model = LiveModel(args)
            model.poll()
        status_code, status_text, rec_port, ps_port, rec_pid, ps_pid = model.status()
        for line in render_plain(model, status_code, status_text, rec_port, ps_port,
                                 rec_pid, ps_pid, show_feed=args.feed_lines):
            print(line)
        return 0
    run_dashboard(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
