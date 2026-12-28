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
RECORDER_PID_OVERRIDE = None
PS_PID_OVERRIDE = None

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
        k32.GetStdHandle.restype = ctypes.c_void_p
        h = k32.GetStdHandle(-11)  # STD_OUTPUT_HANDLE
        mode = ctypes.c_uint32()
        k32.GetConsoleMode.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint32)]
        k32.SetConsoleMode.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        if h and k32.GetConsoleMode(ctypes.c_void_p(h), ctypes.byref(mode)):
            k32.SetConsoleMode(ctypes.c_void_p(h), mode.value | 0x0004)  # ENABLE_VIRTUAL_TERMINAL_PROCESSING
        set_title("Tinsley - Live Recording Monitor")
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
            # recorder.log may contain ANSI colour escapes depending on the
            # process stdout configuration; strip them before parsing/display.
            line = ANSI_RE.sub("", raw.rstrip("\r\n"))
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
        now = time.time()
        cutoff = now - window
        n = 0
        for t in reversed(self.frame_times):
            if t < cutoff:
                break
            n += 1
        return n / window if window > 0 else 0.0


class LiveModel:
    def __init__(self, args):
        self.args = args
        self.cmd_names = load_cmd_names()
        self.rec_state = RecorderLogState(args.recorder_log)
        self.capture = None
        self.path = None
        self.start_epoch = 0
        self.capture_source = ""
        self.last_new_entries = []

    def _choose_capture(self):
        """Pick the current capture path from recorder.log, with a recent-file
        fallback for when recorder stdout is buffered or rotated."""
        rec = self.rec_state.recording
        chosen_path = rec["path"] if rec else None
        chosen_start = rec["start_epoch"] if rec else 0
        source = "log" if rec else ""
        try:
            files = sorted(LOGS.glob("mitm-*.log"), key=lambda p: p.stat().st_mtime)
            if files:
                newest = files[-1]
                st = newest.stat()
                recent = (time.time() - st.st_mtime) <= 30.0
                if recent:
                    current_mtime = 0.0
                    if chosen_path is not None and chosen_path.exists():
                        current_mtime = chosen_path.stat().st_mtime
                    if chosen_path is None or (newest != chosen_path and st.st_mtime > current_mtime + 0.5):
                        chosen_path = newest
                        chosen_start = st.st_ctime
                        source = "file"
        except Exception:
            pass
        return chosen_path, chosen_start, source

    def poll(self):
        _, _, _ = self.rec_state.poll()
        rec = self.rec_state.recording
        chosen_path, chosen_start, source = self._choose_capture()
        if chosen_path != self.path:
            self.path = chosen_path
            self.start_epoch = chosen_start
            self.capture_source = source
            self.capture = CaptureStats(chosen_path, self.cmd_names) if chosen_path else None
            self.last_new_entries = []
        else:
            # Prefer the precise recorder.log start time once available.
            if source == "log" and chosen_start:
                self.start_epoch = chosen_start
            self.capture_source = source or self.capture_source
        if self.capture is not None and self.path is not None:
            entries = self.capture.poll(self.start_epoch)
            if entries:
                self.last_new_entries.extend(entries)
                if len(self.last_new_entries) > 200:
                    self.last_new_entries = self.last_new_entries[-200:]

    def status(self):
        rec = self.rec_state.recording
        rec_pid = RECORDER_PID_OVERRIDE or read_pid(DATA / "recorder.pid")
        ps_pid = PS_PID_OVERRIDE or read_pid(DATA / "ps_server.pid")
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

        path_ok = bool(self.path and self.path.exists())
        recent_file = False
        if path_ok:
            try:
                recent_file = (time.time() - self.path.stat().st_mtime) <= 30.0
            except Exception:
                recent_file = False
        # Active from recorder.log lifecycle.
        if rec is not None and not self.rec_state.closed:
            if path_ok:
                return "active", "ACTIVE", rec_port, ps_port, rec_pid, ps_pid
            return "waiting", "WAITING FOR CAPTURE FILE", rec_port, ps_port, rec_pid, ps_pid
        # Active from recent-file fallback (buffered recorder.log / reconnection).
        if path_ok and recent_file and (rec is None or self.path != rec["path"]):
            return "active", "ACTIVE", rec_port, ps_port, rec_pid, ps_pid
        if rec is None:
            if path_ok and recent_file:
                return "active", "ACTIVE", rec_port, ps_port, rec_pid, ps_pid
            return "waiting", "WAITING FOR CONNECTION", rec_port, ps_port, rec_pid, ps_pid
        if self.rec_state.closed:
            return "disconnected", "DISCONNECTED", rec_port, ps_port, rec_pid, ps_pid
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
    active_path = model.path if model.path and model.path.exists() else None
    start_epoch = model.start_epoch if model.start_epoch else (rec["start_epoch"] if rec else 0)
    elapsed = (now - start_epoch) if start_epoch else 0
    if rec and model.rec_state.closed and cap and cap.last_frame_epoch and model.path == rec.get("path"):
        elapsed = max(0, cap.last_frame_epoch - start_epoch)
    duration = fmt_duration(elapsed)
    path_txt = str(model.path) if model.path else "(no active capture yet)"
    file_size = active_path.stat().st_size if active_path else 0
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
    peer = rec["peer"] if rec else ("connected" if status_code == "active" else "waiting")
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
        elif line and set(line) <= {"-"}:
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


def get_console_size(fallback=(140, 40)):
    if os.name != "nt":
        try:
            s = os.get_terminal_size()
            return s.columns, s.lines
        except Exception:
            return fallback
    try:
        k32 = ctypes.windll.kernel32
        k32.GetConsoleWindow.restype = ctypes.c_void_p
        hwnd = k32.GetConsoleWindow()
        h = ctypes.c_void_p()
        # If stdout is redirected (e.g. launched from a script harness), ask
        # the process console window directly.
        if hwnd:
            # CONOUT$ handle obtained through CreateFileW.
            CreateFileW = k32.CreateFileW
            CreateFileW.argtypes = [ctypes.c_wchar_p, ctypes.c_uint32, ctypes.c_uint32,
                                    ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32,
                                    ctypes.c_void_p]
            CreateFileW.restype = ctypes.c_void_p
            h2 = CreateFileW("CONOUT$", 0x80000000 | 0x40000000, 0x00000003, None, 3, 0, None)
            if h2 and h2 != ctypes.c_void_p(-1).value:
                h = ctypes.c_void_p(h2)
        if not h.value:
            k32.GetStdHandle.restype = ctypes.c_void_p
            h = ctypes.c_void_p(k32.GetStdHandle(-11))
        class COORD(ctypes.Structure):
            _fields_ = [("X", ctypes.c_short), ("Y", ctypes.c_short)]
        class SMALL_RECT(ctypes.Structure):
            _fields_ = [("Left", ctypes.c_short), ("Top", ctypes.c_short),
                        ("Right", ctypes.c_short), ("Bottom", ctypes.c_short)]
        class CSBI(ctypes.Structure):
            _fields_ = [("dwSize", COORD), ("dwCursorPosition", COORD),
                        ("wAttributes", ctypes.c_ushort), ("srWindow", SMALL_RECT),
                        ("dwMaximumWindowSize", COORD)]
        info = CSBI()
        k32.GetConsoleScreenBufferInfo.argtypes = [ctypes.c_void_p, ctypes.POINTER(CSBI)]
        if k32.GetConsoleScreenBufferInfo(h, ctypes.byref(info)):
            cols = info.srWindow.Right - info.srWindow.Left + 1
            rows = info.srWindow.Bottom - info.srWindow.Top + 1
            if cols > 20 and rows > 10:
                return cols, rows
    except Exception:
        pass
    try:
        s = os.get_terminal_size()
        return s.columns, s.lines
    except Exception:
        return fallback


def open_console_output():
    """Return a binary output object attached to the real Windows console.

    A child created with CREATE_NEW_CONSOLE can still inherit redirected
    stdout/stderr handles from a script harness (or be started with stdout as
    a pipe). In that case sys.stdout.buffer points at the dead pipe and the
    new console window stays black. Opening CONOUT$ writes directly to the
    console that owns the window.
    """
    if os.name == "nt":
        try:
            k32 = ctypes.windll.kernel32
            k32.GetConsoleWindow.restype = ctypes.c_void_p
            if not k32.GetConsoleWindow():
                k32.AllocConsole()
            # Enable VT processing and UTF-8 on the console output handle.
            try:
                CreateFileW = k32.CreateFileW
                CreateFileW.argtypes = [ctypes.c_wchar_p, ctypes.c_uint32, ctypes.c_uint32,
                                        ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32,
                                        ctypes.c_void_p]
                CreateFileW.restype = ctypes.c_void_p
                h = CreateFileW("CONOUT$", 0x40000000, 0x00000003, None, 3, 0, None)
                if h and h != ctypes.c_void_p(-1).value:
                    k32.GetConsoleMode.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint32)]
                    k32.SetConsoleMode.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
                    mode = ctypes.c_uint32()
                    if k32.GetConsoleMode(ctypes.c_void_p(h), ctypes.byref(mode)):
                        k32.SetConsoleMode(ctypes.c_void_p(h), mode.value | 0x0004)
            except Exception:
                pass
            f = open("CONOUT$", "wb", buffering=0)
            return f, True
        except Exception:
            pass
    return sys.stdout.buffer, False


def maximize_console_window(title):
    """Maximize the visible console/terminal window hosting this monitor.

    In Windows Terminal GetConsoleWindow() is the hidden pseudoconsole window,
    not the visible top-level CASCADIA window, so locate the visible window by
    its unique title. Also maximize the classic console window when present.
    """
    if os.name != "nt":
        return
    try:
        user32 = ctypes.windll.user32
        EnumProc = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
        user32.GetWindowTextW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
        user32.GetClassNameW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
        user32.IsWindowVisible.argtypes = [ctypes.c_void_p]
        user32.ShowWindow.argtypes = [ctypes.c_void_p, ctypes.c_int]
        user32.SetForegroundWindow.argtypes = [ctypes.c_void_p]
        found = []

        def cb(hwnd, _lparam):
            if not user32.IsWindowVisible(hwnd):
                return True
            tb = ctypes.create_unicode_buffer(512)
            user32.GetWindowTextW(hwnd, tb, 512)
            if tb.value == title:
                cb_buf = ctypes.create_unicode_buffer(256)
                user32.GetClassNameW(hwnd, cb_buf, 256)
                cls = cb_buf.value
                if "CASCADIA" in cls or cls == "ConsoleWindowClass":
                    found.append(hwnd)
                    return False
            return True

        for _ in range(30):
            found.clear()
            user32.EnumWindows(EnumProc(cb), 0)
            if found:
                user32.ShowWindow(found[0], 3)  # SW_MAXIMIZE
                user32.SetForegroundWindow(found[0])
                return
            time.sleep(0.05)
        k32 = ctypes.windll.kernel32
        k32.GetConsoleWindow.restype = ctypes.c_void_p
        h = k32.GetConsoleWindow()
        if h:
            user32.ShowWindow(h, 3)
    except Exception:
        pass


def run_dashboard(args):
    enable_windows_console()
    title = "Tinsley - Live Recording Monitor"
    # Use a unique temporary title to identify THIS console window even if
    # another monitor window is already open, maximize it, then restore the
    # user-facing title.
    unique = f"{title} [{os.getpid()}]"
    set_title(unique)
    time.sleep(0.15)
    maximize_console_window(unique)
    time.sleep(0.25)
    set_title(title)
    model = LiveModel(args)
    model.poll()
    width, rows = get_console_size((140, 40))
    fixed_lines = 10  # header through separator/column header; feed starts at line 10
    feed_rows = max(5, rows - fixed_lines - 2)
    out, is_console = open_console_output()
    dbg = os.environ.get("TINSLEY_MONITOR_DEBUG", "")
    def _dbg(msg):
        if dbg:
            try:
                with open(dbg, "a", encoding="utf-8") as fh:
                    fh.write(msg + "\n")
            except Exception:
                pass
    _dbg(f"start console={is_console} width={width} rows={rows} feed_rows={feed_rows} out={out!r}")
    out.write(b"\x1b[?25l\x1b[2J\x1b[3J\x1b[H")
    out.flush()
    _dbg("initial clear written")
    try:
        iter_n = 0
        while True:
            t0 = time.time()
            width, rows = get_console_size((width, rows))
            feed_rows = max(5, rows - fixed_lines - 2)
            max_lines = max(10, rows - 1)
            model.poll()
            status_code, status_text, rec_port, ps_port, rec_pid, ps_pid = model.status()
            lines = render_plain(model, status_code, status_text, rec_port, ps_port,
                                 rec_pid, ps_pid, show_feed=feed_rows, width=width)
            if len(lines) > max_lines:
                lines = lines[:max_lines]
            colored = colorize(lines, status_code)
            # Use one clear-to-EOL per line and avoid padding to the full
            # terminal width/height (which could wrap or scroll a small CMD
            # window and push the whole dashboard into scrollback/black).
            draw_w = max(20, width - 2)
            padded = [pad_line(line, draw_w) for line in colored]
            payload = "\x1b[H" + "\r\n".join(padded) + "\x1b[J"
            out.write(payload.encode("utf-8", errors="replace"))
            out.flush()
            if iter_n < 3:
                _dbg(f"frame {iter_n} lines={len(lines)} bytes={len(payload)} width={width} rows={rows} first={padded[0][:40]!r}")
            iter_n += 1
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
    global DATA, LOGS, RECORDER_PID_OVERRIDE, PS_PID_OVERRIDE
    ap = argparse.ArgumentParser()
    ap.add_argument("--data-dir", default="", help="stage data dir containing logs/ (default repo data/)")
    ap.add_argument("--recorder-log", default="", help="recorder log path (default <data-dir>/recorder.log)")
    ap.add_argument("--recorder-pid", type=int, default=0, help="override recorder PID")
    ap.add_argument("--ps-pid", type=int, default=0, help="override PS server PID")
    ap.add_argument("--refresh", type=float, default=0.35)
    ap.add_argument("--once", action="store_true", help="print one plain snapshot and exit")
    ap.add_argument("--file", default="", help="with --once: read a specific capture file (read-only)")
    ap.add_argument("--feed-lines", type=int, default=14)
    args = ap.parse_args()
    if args.data_dir:
        DATA = Path(args.data_dir)
        LOGS = DATA / "logs"
    if not args.recorder_log:
        args.recorder_log = str(DATA / "recorder.log")
    RECORDER_PID_OVERRIDE = args.recorder_pid or None
    PS_PID_OVERRIDE = args.ps_pid or None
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
