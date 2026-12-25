using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net.NetworkInformation;
using System.Text;
using System.Text.RegularExpressions;

namespace TinsleyRecorder
{
    internal class LogEntry
    {
        public DateTime Timestamp;
        public string Severity; // info, success, warning, error, incoming, outgoing, system
        public string Direction; // C2S, S2C, SYS or ""
        public string Text;
    }

    internal class PauseMarker
    {
        public string Kind; // paused or resumed
        public DateTime WallTimeUtc;
        public long Tms;
        public string File;
    }

    internal class CaptureFileParser
    {
        public string Path;
        public long Offset;
        public string Partial = "";
        public long C2S;
        public long S2C;
        public long Size;
        public DateTime LastGrowthUtc = DateTime.UtcNow;
        public bool SawPaused;
        public bool SawResumed;
        public long LastCmd;
        public string LastCmdName = "";
    }

    internal class LogMonitor
    {
        public readonly string RecorderLogPath;
        public readonly string DataLogsDir;
        public readonly DateTime SessionStartUtc;
        public readonly HashSet<string> BaselineLogs;
        public readonly HashSet<string> KnownCapturePaths = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        public readonly Dictionary<string, CaptureFileParser> Captures = new Dictionary<string, CaptureFileParser>(StringComparer.OrdinalIgnoreCase);
        public readonly List<PauseMarker> PauseMarkers = new List<PauseMarker>();
        public readonly Queue<LogEntry> Pending = new Queue<LogEntry>();
        public readonly List<string> RecentDiagnostics = new List<string>();

        public int RecorderPort;
        public bool RecorderUdpStarted;
        public bool RecorderListening;
        public int ConnectionsStarted;
        public int ConnectionsClosed;
        public bool HasSeenConnection;
        public bool LastConnectionClosed;
        public string ActiveCapturePath = "";
        public string LastConnectionTarget = "";
        public string LastConnectionPeer = "";
        public long TotalCaptureSize;
        public DateTime LastGrowthUtc = DateTime.UtcNow;
        public long Incoming;
        public long Outgoing;
        public long FirstFrameEpochMs = -1;
        public long LastFrameEpochMs;
        public long ActiveSpanMs
        {
            get { return FirstFrameEpochMs >= 0 && LastFrameEpochMs >= FirstFrameEpochMs ? LastFrameEpochMs - FirstFrameEpochMs : 0; }
        }
        public bool SawAnyAppFrame;
        public long LastCmd = -1;
        // LastNotableAt removed: no longer tracked separately.
        public readonly Dictionary<long, string> FrameLabels = new Dictionary<long, string>();

        private long recLogOffset;
        private string recLogPartial = "";
        private readonly HashSet<int> closedNotified = new HashSet<int>();
        private readonly HashSet<string> warnedUnparsed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        private DateTime lastDirScanUtc = DateTime.MinValue;
        private readonly Regex ansiRe = new Regex(@"\x1b\[[0-9;?]*[A-Za-z]", RegexOptions.Compiled);
        private readonly Regex recordingRe = new Regex(@"#(\d+) recording (\S+) <-> (\S+) -> (.+?)\s*$", RegexOptions.Compiled);
        private readonly Regex closedRe = new Regex(@"#(\d+) (client side closed|gate side closed|mitm closed)", RegexOptions.Compiled);
        private readonly Regex listenRe = new Regex(@"gateway listening on 127\.0\.0\.1:(\d+)", RegexOptions.Compiled);

        public LogMonitor(string recorderLogPath, string dataLogsDir, DateTime sessionStartUtc, IEnumerable<string> baselineLogs)
        {
            RecorderLogPath = recorderLogPath;
            DataLogsDir = dataLogsDir;
            SessionStartUtc = sessionStartUtc;
            BaselineLogs = new HashSet<string>(baselineLogs ?? new string[0], StringComparer.OrdinalIgnoreCase);
            LastGrowthUtc = sessionStartUtc;
            InitLabels();
        }

        private void InitLabels()
        {
            FrameLabels[10001] = "login request";
            FrameLabels[10002] = "login response";
            FrameLabels[10013] = "enter map request";
            FrameLabels[10014] = "enter map response";
            FrameLabels[10015] = "map enter finalized";
            FrameLabels[10016] = "map snapshot";
            FrameLabels[10017] = "map ready";
            FrameLabels[10101] = "character list request";
            FrameLabels[10204] = "revelation pull request";
            FrameLabels[10205] = "revelation pull result";
            FrameLabels[10212] = "item bag update";
            FrameLabels[10217] = "item awarded";
            FrameLabels[10302] = "task progress update";
            FrameLabels[10303] = "task action report";
            FrameLabels[10304] = "task action echo";
            FrameLabels[10402] = "shop purchase request";
            FrameLabels[10403] = "shop purchase result";
            FrameLabels[10404] = "currency update";
            FrameLabels[10701] = "case data";
            FrameLabels[10702] = "evidence clue placement";
            FrameLabels[10703] = "evidence clue placement result";
            FrameLabels[10709] = "evidence board update";
            FrameLabels[10772] = "evidence deduction";
            FrameLabels[20101] = "collection state";
            FrameLabels[20102] = "collection interaction";
            FrameLabels[20103] = "collection interaction result";
            FrameLabels[20104] = "collection change";
            FrameLabels[20202] = "dungeon enter request";
            FrameLabels[20203] = "dungeon enter result";
            FrameLabels[20204] = "dungeon finish report";
            FrameLabels[20205] = "dungeon finish result";
            FrameLabels[20806] = "character attributes request";
            FrameLabels[20807] = "character attributes";
            FrameLabels[20908] = "battle data request";
            FrameLabels[20909] = "battle data response";
            FrameLabels[21503] = "monster positions request";
            FrameLabels[21504] = "monster positions";
            FrameLabels[21700] = "activity list request";
            FrameLabels[21701] = "activity list";
            FrameLabels[22308] = "trust reward claim";
            FrameLabels[22309] = "trust reward result";
            FrameLabels[22503] = "puzzle state response";
            FrameLabels[22504] = "puzzle state update";
            FrameLabels[22505] = "puzzle state update result";
            FrameLabels[23200] = "activity data request";
            FrameLabels[23201] = "activity data";
            FrameLabels[23202] = "activity reward claim";
            FrameLabels[23203] = "activity reward result";
            FrameLabels[23800] = "battle log report";
            FrameLabels[24461] = "npc positions";
            FrameLabels[24500] = "npc interaction started";
            FrameLabels[24501] = "npc interaction update";
            FrameLabels[20151] = "motive equip result";
        }

        public void Emit(string severity, string dir, string text, DateTime? when = null)
        {
            var e = new LogEntry();
            e.Timestamp = when ?? DateTime.Now;
            e.Severity = severity;
            e.Direction = dir ?? "";
            e.Text = text;
            lock (Pending)
            {
                Pending.Enqueue(e);
            }
        }

        public List<LogEntry> DrainPending()
        {
            lock (Pending)
            {
                var list = Pending.ToList();
                Pending.Clear();
                return list;
            }
        }

        private void Diag(string s)
        {
            lock (RecentDiagnostics)
            {
                RecentDiagnostics.Add(DateTime.Now.ToString("HH:mm:ss") + "  " + s);
                if (RecentDiagnostics.Count > 80) RecentDiagnostics.RemoveAt(0);
            }
        }

        private static string ExtractString(string line, string key)
        {
            string pat = "\"" + key + "\":\"";
            int i = line.IndexOf(pat, StringComparison.Ordinal);
            if (i < 0) return "";
            i += pat.Length;
            int j = line.IndexOf('"', i);
            return j < 0 ? "" : line.Substring(i, j - i);
        }

        private static long ExtractLong(string line, string key, long fallback = 0)
        {
            string pat = "\"" + key + "\":";
            int i = line.IndexOf(pat, StringComparison.Ordinal);
            if (i < 0) return fallback;
            i += pat.Length;
            int j = i;
            if (j < line.Length && line[j] == '-') j++;
            while (j < line.Length && char.IsDigit(line[j])) j++;
            long v;
            return long.TryParse(line.Substring(i, j - i), NumberStyles.Integer, CultureInfo.InvariantCulture, out v) ? v : fallback;
        }

        public void Poll(DateTime nowUtc)
        {
            PollRecorderLog(nowUtc);
            if ((nowUtc - lastDirScanUtc).TotalMilliseconds > 700)
            {
                lastDirScanUtc = nowUtc;
                ScanLogsDir(nowUtc);
            }
            // Poll all known captures often; the active one is normally the newest.
            foreach (var kv in Captures)
            {
                PollCapture(kv.Value, nowUtc);
            }
            long total = 0;
            foreach (var kv in Captures) total += kv.Value.Size;
            TotalCaptureSize = total;
        }

        private void PollRecorderLog(DateTime nowUtc)
        {
            if (!File.Exists(RecorderLogPath)) return;
            try
            {
                long len = new FileInfo(RecorderLogPath).Length;
                if (len < recLogOffset)
                {
                    recLogOffset = 0;
                    recLogPartial = "";
                }
                if (len == recLogOffset) return;
                string chunk;
                using (var fs = new FileStream(RecorderLogPath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    fs.Seek(recLogOffset, SeekOrigin.Begin);
                    var buf = new byte[(int)Math.Min(262144L, len - recLogOffset)];
                    int n = fs.Read(buf, 0, buf.Length);
                    recLogOffset += n;
                    chunk = Encoding.UTF8.GetString(buf, 0, n);
                }
                string text = recLogPartial + chunk;
                var lines = text.Split(new[] { '\n' }, StringSplitOptions.None);
                if (lines.Length > 0)
                {
                    recLogPartial = lines[lines.Length - 1].TrimEnd('\r');
                    for (int i = 0; i < lines.Length - 1; i++) HandleRecorderLine(ansiRe.Replace(lines[i].TrimEnd('\r'), ""), nowUtc);
                }
            }
            catch { }
        }

        private void HandleRecorderLine(string line, DateTime nowUtc)
        {
            if (string.IsNullOrWhiteSpace(line)) return;
            if (line.Contains("[rec]"))
            {
                Diag(line);
                return;
            }
            var lm = listenRe.Match(line);
            if (lm.Success)
            {
                int p;
                if (int.TryParse(lm.Groups[1].Value, out p)) RecorderPort = p;
                Diag(line);
                return;
            }
            if (line.Contains("udp channel handled by the recorder"))
            {
                RecorderUdpStarted = true;
                RecorderListening = true;
                Diag(line);
                return;
            }
            var rm = recordingRe.Match(line);
            if (rm.Success)
            {
                int n;
                int.TryParse(rm.Groups[1].Value, out n);
                string peer = rm.Groups[2].Value;
                string target = rm.Groups[3].Value;
                string path = rm.Groups[4].Value.Trim().Replace('/', Path.DirectorySeparatorChar);
                ConnectionsStarted++;
                HasSeenConnection = true;
                LastConnectionClosed = false;
                LastConnectionPeer = peer;
                LastConnectionTarget = target;
                ActiveCapturePath = path;
                AddCapture(path, nowUtc);
                Emit("success", "SYS", "Game client connected (connection #" + n + "); recording capture file created.");
                Diag(line);
                return;
            }
            var cm = closedRe.Match(line);
            if (cm.Success)
            {
                int n;
                int.TryParse(cm.Groups[1].Value, out n);
                if (closedNotified.Add(n))
                {
                    ConnectionsClosed++;
                    LastConnectionClosed = true;
                    Emit("warning", "SYS", "Game client connection #" + n + " closed (" + cm.Groups[2].Value + "). Existing recorded data is preserved.");
                }
                Diag(line);
                return;
            }
            bool isWarn = line.IndexOf(" WARN ", StringComparison.Ordinal) >= 0;
            bool isErr = line.IndexOf(" ERROR ", StringComparison.Ordinal) >= 0;
            if (isWarn || isErr)
            {
                string note = Sanitize(line);
                Emit(isErr ? "error" : "warning", "SYS", (isErr ? "Recorder error: " : "Recorder warning: ") + note);
            }
            else if (line.IndexOf("gateway advertising", StringComparison.Ordinal) >= 0 || line.IndexOf("gateway listening", StringComparison.Ordinal) >= 0)
            {
                Diag(line);
            }
            else
            {
                Diag(line);
            }
        }

        public static string Sanitize(string line)
        {
            string t = line.Trim();
            t = Regex.Replace(t, @"\b(body|pt|payload)=([0-9a-fA-F]+)", "$1=<suppressed>");
            t = Regex.Replace(t, @"[0-9a-fA-F]{24,}", "<redacted>");
            if (Regex.IsMatch(t, @"token|userid|account|password|secret|session.?key|c2s_tcp|s2c_tcp|k_c2s|k_s2c", RegexOptions.IgnoreCase))
                t = "details suppressed";
            if (t.Length > 180) t = t.Substring(0, 177) + "...";
            return t;
        }

        private void ScanLogsDir(DateTime nowUtc)
        {
            try
            {
                if (!Directory.Exists(DataLogsDir)) return;
                foreach (string f in Directory.GetFiles(DataLogsDir, "mitm-*.log"))
                {
                    string full = Path.GetFullPath(f);
                    if (KnownCapturePaths.Contains(full)) continue;
                    string name = Path.GetFileName(full);
                    if (BaselineLogs.Contains(name)) continue;
                    try
                    {
                        if (File.GetLastWriteTimeUtc(full) >= SessionStartUtc.AddSeconds(-2))
                            AddCapture(full, nowUtc);
                    }
                    catch { }
                }
            }
            catch { }
        }

        private void AddCapture(string path, DateTime nowUtc)
        {
            if (string.IsNullOrEmpty(path)) return;
            path = Path.GetFullPath(path);
            if (Captures.ContainsKey(path)) return;
            var c = new CaptureFileParser();
            c.Path = path;
            c.LastGrowthUtc = nowUtc;
            Captures[path] = c;
            KnownCapturePaths.Add(path);
            Diag("capture file: " + path);
        }

        private void PollCapture(CaptureFileParser c, DateTime nowUtc)
        {
            try
            {
                if (!File.Exists(c.Path)) return;
                var fi = new FileInfo(c.Path);
                long len = fi.Length;
                if (len < c.Offset)
                {
                    c.Offset = 0;
                    c.Partial = "";
                    Emit("warning", "SYS", "Capture file changed unexpectedly; continuing from the new beginning: " + Path.GetFileName(c.Path));
                }
                c.Size = len;
                if (len == c.Offset) return;
                string chunk;
                using (var fs = new FileStream(c.Path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                {
                    fs.Seek(c.Offset, SeekOrigin.Begin);
                    var buf = new byte[(int)Math.Min(524288L, len - c.Offset)];
                    int n = fs.Read(buf, 0, buf.Length);
                    c.Offset += n;
                    chunk = Encoding.UTF8.GetString(buf, 0, n);
                }
                if (c.Offset > 0)
                {
                    c.LastGrowthUtc = nowUtc;
                    LastGrowthUtc = nowUtc;
                }
                string text = c.Partial + chunk;
                var lines = text.Split(new[] { '\n' }, StringSplitOptions.None);
                if (lines.Length > 0)
                {
                    c.Partial = lines[lines.Length - 1].TrimEnd('\r');
                    for (int i = 0; i < lines.Length - 1; i++) HandleCaptureLine(c, lines[i].TrimEnd('\r'), nowUtc);
                }
            }
            catch { }
        }

        private void HandleCaptureLine(CaptureFileParser c, string line, DateTime nowUtc)
        {
            if (line.Length == 0) return;
            if (line[0] != '{')
            {
                if (line.StartsWith("mitm #", StringComparison.Ordinal)) Diag(line);
                else if (line.IndexOf("decrypt failed", StringComparison.OrdinalIgnoreCase) >= 0 ||
                         line.IndexOf("undecryptable", StringComparison.OrdinalIgnoreCase) >= 0)
                {
                    Emit("warning", "SYS", "Capture warning: " + Sanitize(line));
                }
                return;
            }
            string kind = ExtractString(line, "kind");
            if (kind == "recorder_paused" || kind == "recorder_resumed")
            {
                long markerTms = ExtractLong(line, "t_ms");
                var m = new PauseMarker();
                m.Kind = kind == "recorder_paused" ? "paused" : "resumed";
                m.WallTimeUtc = nowUtc;
                m.Tms = markerTms;
                m.File = c.Path;
                lock (PauseMarkers) PauseMarkers.Add(m);
                if (m.Kind == "paused") c.SawPaused = true; else c.SawResumed = true;
                Emit(m.Kind == "paused" ? "warning" : "success", "SYS",
                    m.Kind == "paused"
                        ? "Recording paused at capture marker (t=" + markerTms + " ms); forwarding continues but events during pause are not persisted."
                        : "Recording resumed at capture marker (t=" + markerTms + " ms); chronology continues with a recorded gap.");
                return;
            }
            if (kind == "client_handshake_ok")
            {
                Emit("info", "SYS", "Client handshake completed with recorder.");
                return;
            }
            if (kind == "upstream_handshake_ok")
            {
                Emit("info", "SYS", "Recorder authenticated with upstream gate.");
                return;
            }
            if (kind == "app_unparsed")
            {
                if (warnedUnparsed.Add(c.Path))
                    Emit("warning", "SYS", "Unparsed application frame observed; it is preserved in the raw capture.");
                return;
            }
            if (kind != "app") return;
            string dir = ExtractString(line, "dir").ToUpperInvariant();
            long cmd = ExtractLong(line, "cmd", 0);
            long tms = ExtractLong(line, "t_ms", 0);
            long len = ExtractLong(line, "len", 0);
            LastCmd = cmd;
            LastFrameEpochMs = tms;
            if (FirstFrameEpochMs < 0) FirstFrameEpochMs = tms;
            if (!SawAnyAppFrame) SawAnyAppFrame = true;
            if (dir == "C2S")
            {
                Outgoing++;
                c.C2S++;
            }
            else if (dir == "S2C")
            {
                Incoming++;
                c.S2C++;
            }
            else return;
            string label;
            if (cmd == c.LastCmd) { /* repeated command still counted */ }
            if (FrameLabels.TryGetValue(cmd, out label))
            {
                c.LastCmd = cmd;
                c.LastCmdName = label;
                string text = "Observed " + (dir == "C2S" ? "client request" : "server message") + ": " + label + " (cmd " + cmd + ", " + len + " bytes)";
                Emit(dir == "C2S" ? "outgoing" : "incoming", dir, text);
            }
            else
            {
                Diag("frame " + dir + " cmd=" + cmd + " len=" + len + " t=" + tms);
            }
        }

        public bool HasEstablishedClientToPort(int port)
        {
            if (port <= 0) return false;
            try
            {
                var props = IPGlobalProperties.GetIPGlobalProperties();
                foreach (var c in props.GetActiveTcpConnections())
                {
                    if (c.State == TcpState.Established && c.LocalEndPoint != null && c.LocalEndPoint.Port == port)
                        return true;
                }
            }
            catch { }
            return false;
        }
    }
}
