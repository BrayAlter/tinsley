using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace TinsleyRecorder
{
    public enum RecorderState
    {
        Idle,
        Preparing,
        WaitingForGameConnection,
        Recording,
        Paused,
        Reconnecting,
        CaptureStalled,
        Finalizing,
        Completed,
        NoGameplayCaptured,
        PartialCapture,
        Error
    }

    public class EngineSnapshot
    {
        public RecorderState State;
        public string StateText = "Idle";
        public string HealthText = "Not recording";
        public string ConnectionText = "Not started";
        public string SessionId = "";
        public string EnvironmentLabel = "";
        public string SessionDir = "";
        public string ActiveCapturePath = "";
        public string Advanced = "";
        public string LastError = "";
        public string RecorderPid = "";
        public string PsPid = "";
        public long Incoming;
        public long Outgoing;
        public long FileSize;
        public long FreeBytes;
        public TimeSpan ActiveElapsed;
        public TimeSpan TotalElapsed;
        public int PauseMarkers;
        public int SessionsInHistory;
        public string LatestCompletedId = "";
    }

    internal class StartPlan
    {
        public readonly List<string> Errors = new List<string>();
        public readonly List<string> Warnings = new List<string>();
        public readonly List<int> StopPids = new List<int>();
        public readonly List<string> StopNotes = new List<string>();
        public bool ReusePs;
        public bool StartPs;
        public bool NeedsReplaceConfirmation;
        public bool ExistingClientConnected;
    }

    internal class ChildProcess
    {
        public Process Proc;
        public int Pid;
        public string ExePath;
        public bool Owned;
        private FileStream logFs;
        private StreamWriter logSw;
        private readonly object logLock = new object();
        private Thread tOut;
        private Thread tErr;

        public static ChildProcess Start(string exe, string args, Dictionary<string, string> envSet, string[] envRemove, string workDir, string logPath)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(logPath));
            var cp = new ChildProcess();
            cp.ExePath = exe;
            cp.Owned = true;
            cp.logFs = new FileStream(logPath, FileMode.Create, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete);
            cp.logSw = new StreamWriter(cp.logFs, new UTF8Encoding(false));
            cp.logSw.AutoFlush = false;
            var psi = new ProcessStartInfo();
            psi.FileName = exe;
            psi.Arguments = args ?? "";
            psi.WorkingDirectory = workDir;
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            if (envRemove != null)
            {
                foreach (string k in envRemove)
                {
                    try { psi.EnvironmentVariables.Remove(k); } catch { }
                }
            }
            if (envSet != null)
            {
                foreach (var kv in envSet) psi.EnvironmentVariables[kv.Key] = kv.Value;
            }
            cp.Proc = new Process();
            cp.Proc.StartInfo = psi;
            cp.Proc.Start();
            cp.Pid = cp.Proc.Id;
            cp.tOut = new Thread(delegate() { cp.Pump(cp.Proc.StandardOutput); });
            cp.tErr = new Thread(delegate() { cp.Pump(cp.Proc.StandardError); });
            cp.tOut.IsBackground = true;
            cp.tErr.IsBackground = true;
            cp.tOut.Start();
            cp.tErr.Start();
            return cp;
        }

        private void Pump(StreamReader reader)
        {
            var buf = new char[4096];
            try
            {
                while (true)
                {
                    int n = reader.Read(buf, 0, buf.Length);
                    if (n <= 0) break;
                    lock (logLock)
                    {
                        if (logSw == null) break;
                        try
                        {
                            logSw.Write(buf, 0, n);
                            logSw.Flush();
                            logFs.Flush();
                        }
                        catch { break; }
                    }
                }
            }
            catch { }
        }

        public bool HasExited
        {
            get
            {
                try { return Proc == null || Proc.HasExited; } catch { return true; }
            }
        }

        public void Stop(int waitMs)
        {
            try
            {
                if (Proc != null && !Proc.HasExited)
                {
                    try { Proc.Kill(); } catch { }
                    try { Proc.WaitForExit(waitMs); } catch { }
                }
            }
            catch { }
            try { if (tOut != null) tOut.Join(400); } catch { }
            try { if (tErr != null) tErr.Join(400); } catch { }
            lock (logLock)
            {
                try { if (logSw != null) logSw.Flush(); } catch { }
                try { if (logFs != null) logFs.Flush(); } catch { }
                try { if (logSw != null) logSw.Dispose(); } catch { }
                try { if (logFs != null) logFs.Dispose(); } catch { }
                logSw = null;
                logFs = null;
            }
        }
    }

    internal static class NetHelper
    {
        public static List<int> ListeningPids(int port)
        {
            var pids = new List<int>();
            try
            {
                var psi = new ProcessStartInfo("netstat", "-ano");
                psi.UseShellExecute = false;
                psi.CreateNoWindow = true;
                psi.RedirectStandardOutput = true;
                using (var p = Process.Start(psi))
                {
                    string text = p.StandardOutput.ReadToEnd();
                    p.WaitForExit(4000);
                    foreach (string raw in text.Split('\n'))
                    {
                        string line = raw.Trim();
                        if (!line.StartsWith("TCP", StringComparison.OrdinalIgnoreCase)) continue;
                        string[] parts = Regex.Split(line, @"\s+");
                        if (parts.Length < 5) continue;
                        if (!string.Equals(parts[3], "LISTENING", StringComparison.OrdinalIgnoreCase)) continue;
                        string local = parts[1];
                        int idx = local.LastIndexOf(':');
                        if (idx < 0) continue;
                        int pn;
                        if (!int.TryParse(local.Substring(idx + 1), out pn) || pn != port) continue;
                        int pid;
                        if (int.TryParse(parts[4], out pid) && !pids.Contains(pid)) pids.Add(pid);
                    }
                }
            }
            catch { }
            return pids;
        }

        public static bool HasEstablishedToLocalPort(int port)
        {
            if (port <= 0) return false;
            try
            {
                var props = IPGlobalProperties.GetIPGlobalProperties();
                foreach (var c in props.GetActiveTcpConnections())
                {
                    if (c.State == TcpState.Established && c.LocalEndPoint != null && c.LocalEndPoint.Port == port) return true;
                }
            }
            catch { }
            return false;
        }

        public static string ProcessPath(int pid)
        {
            try
            {
                using (var p = Process.GetProcessById(pid))
                {
                    try { return Path.GetFullPath(p.MainModule.FileName); } catch { return ""; }
                }
            }
            catch { return ""; }
        }

        public static string ProcessName(int pid)
        {
            try
            {
                using (var p = Process.GetProcessById(pid)) return p.ProcessName;
            }
            catch { return ""; }
        }

        public static void KillPid(int pid, int waitMs)
        {
            try
            {
                using (var p = Process.GetProcessById(pid))
                {
                    try { p.Kill(); } catch { }
                    try { p.WaitForExit(waitMs); } catch { }
                }
            }
            catch { }
        }

        public static bool PortFree(int port)
        {
            return ListeningPids(port).Count == 0;
        }
    }

    internal class RecorderEngine
    {
        public const string AppVersion = "1.0.0";
        private readonly AppConfig cfg;
        private readonly object sync = new object();
        private readonly Queue<LogEntry> uiLog = new Queue<LogEntry>();
        private readonly object uiLogLock = new object();

        private RecorderState state = RecorderState.Idle;
        private string stateText = "Idle";
        private string healthText = "Not recording";
        private string connectionText = "Not started";
        private string lastError = "";
        private string sessionId = "";
        private string sessionDir = "";
        private string sessionEventsPath = "";
        private string recorderLogPath = "";
        private string psLogPath = "";
        private string controlPath = "";
        private string environmentFolder = "official";
        private string environmentLabel = "Official Server";
        private string recorderTarget = "";
        private DateTime startedUtc = DateTime.MinValue;
        private DateTime endedUtc = DateTime.MinValue;
        private DateTime pausedStartedUtc = DateTime.MinValue;
        private TimeSpan accumulatedPaused = TimeSpan.Zero;
        private bool paused;
        private bool finalizing;
        private ChildProcess recorderProc;
        private ChildProcess psProc;
        private bool psReused;
        private LogMonitor monitor;
        private Thread monitorThread;
        private volatile bool monitorRun;
        private Dictionary<string, object> meta = new Dictionary<string, object>();
        private readonly List<string> baselineLogs = new List<string>();
        private Dictionary<string, object> lastSummary = new Dictionary<string, object>();
        private string latestCompletedId = "";
        private readonly List<string> recoveredSessions = new List<string>();
        private int lastConnStarted;
        private int lastConnClosed;
        private int lastPauseMarkers;
        private DateTime lastMetaSaveUtc = DateTime.MinValue;
        private DateTime lastStallWarnUtc = DateTime.MinValue;
        private bool stallWarned;
        private bool initialCaptureHealthyLogged;
        private bool startupWarned;
        private bool noEventsWarned;
        private int sessionWarnings;
        private bool recorderStarted;
        private bool preflightPassed;
        private bool recorderReadyVerified;
        private List<Dictionary<string, object>> cachedHistory = new List<Dictionary<string, object>>();
        private DateTime lastHistoryScanUtc = DateTime.MinValue;

        public RecorderEngine(AppConfig config)
        {
            cfg = config;
        }

        public AppConfig Config { get { return cfg; } }
        public List<string> RecoveredSessions { get { return recoveredSessions; } }
        public Dictionary<string, object> LastSummary { get { return lastSummary; } }
        public bool IsActive
        {
            get
            {
                return state == RecorderState.Preparing || state == RecorderState.WaitingForGameConnection ||
                       state == RecorderState.Recording || state == RecorderState.Paused ||
                       state == RecorderState.Reconnecting || state == RecorderState.CaptureStalled ||
                       state == RecorderState.Finalizing;
            }
        }
        public string SessionDir { get { return sessionDir; } }
        public string SessionId { get { return sessionId; } }

        public void AddUi(string severity, string dir, string text)
        {
            var e = new LogEntry();
            e.Timestamp = DateTime.Now;
            e.Severity = severity;
            e.Direction = dir ?? "";
            e.Text = text;
            lock (uiLogLock)
            {
                uiLog.Enqueue(e);
                while (uiLog.Count > 12000) uiLog.Dequeue();
            }
        }

        public List<LogEntry> DrainLog()
        {
            lock (uiLogLock)
            {
                var list = uiLog.ToList();
                uiLog.Clear();
                return list;
            }
        }

        public void ClearDisplayedLogSequence()
        {
            // UI clears its own display only; engine queue is not recording data.
        }

        private static string NormalizePath(string p)
        {
            if (string.IsNullOrEmpty(p)) return "";
            try { return Path.GetFullPath(p).TrimEnd('\\', '/'); } catch { return p; }
        }

        internal static string ClientProjectName(string savedDir)
        {
            try
            {
                if (string.IsNullOrEmpty(savedDir)) return "";
                string p = NormalizePath(savedDir).TrimEnd('\\');
                string project = Path.GetDirectoryName(p);
                return string.IsNullOrEmpty(project) ? "" : Path.GetFileName(project);
            }
            catch { return ""; }
        }

        internal static string ClientLogFileName(string savedDir)
        {
            string project = ClientProjectName(savedDir);
            return project.Length > 0 ? project + ".log" : "client.log";
        }

        internal static bool IsClientLogFile(string fileName, string savedDir)
        {
            string lower = (fileName ?? "").ToLowerInvariant();
            string project = ClientProjectName(savedDir).ToLowerInvariant();
            if (lower.EndsWith(".log")) return true;
            if (project.Length > 0 && lower.StartsWith(project + "-backup")) return true;
            return false;
        }

        private static bool PathsEqual(string a, string b)
        {
            if (string.IsNullOrEmpty(a) || string.IsNullOrEmpty(b)) return false;
            return string.Equals(NormalizePath(a), NormalizePath(b), StringComparison.OrdinalIgnoreCase);
        }

        internal static string EffectiveStatus(Dictionary<string, object> s)
        {
            string st = MiniJson.Str(s, "status");
            // Old sessions finalized before capture classification existed were
            // marked completed even with zero traffic. Present them honestly.
            if (st == "completed" && MiniJson.Long(s, "incoming_events") == 0 && MiniJson.Long(s, "outgoing_events") == 0 &&
                MiniJson.AsList(s.ContainsKey("capture_files") ? s["capture_files"] : null).Count == 0)
                return "no_gameplay_captured";
            return st;
        }

        private static Dictionary<string, long> ManifestFiles(Dictionary<string, object> entry)
        {
            var map = new Dictionary<string, long>(StringComparer.OrdinalIgnoreCase);
            foreach (object o in MiniJson.AsList(entry.ContainsKey("fileinfo") ? entry["fileinfo"] : null))
            {
                var e = MiniJson.AsDict(o);
                string name = MiniJson.Str(e, "filename");
                if (name.Length > 0) map[name] = MiniJson.Long(e, "size");
            }
            return map;
        }

        internal static bool ValidateManifest(string manifestPath, string savedDir, bool official, out string error, out int manifestFiles, out int manifestZips)
        {
            error = ""; manifestFiles = 0; manifestZips = 0;
            if (string.IsNullOrEmpty(manifestPath) || !File.Exists(manifestPath))
            {
                error = "manifest file not found: " + (manifestPath ?? "(empty)");
                return false;
            }
            Dictionary<string, object> entry;
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(manifestPath, Encoding.UTF8)));
                var data = MiniJson.AsList(root.ContainsKey("Data") ? root["Data"] : null);
                if (data.Count == 0) { error = "manifest has no Data entry: " + manifestPath; return false; }
                entry = MiniJson.AsDict(data[0]);
            }
            catch (Exception ex) { error = "manifest is not valid JSON: " + ex.Message; return false; }
            var listed = ManifestFiles(entry);
            manifestFiles = listed.Count;
            manifestZips = MiniJson.AsList(entry.ContainsKey("zipinfo") ? entry["zipinfo"] : null).Count;
            if (manifestFiles == 0) { error = "manifest lists no files: " + manifestPath; return false; }
            var zipped = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (object zo in MiniJson.AsList(entry.ContainsKey("zipinfo") ? entry["zipinfo"] : null))
            {
                var z = MiniJson.AsDict(zo);
                if (official)
                {
                    string path = MiniJson.Str(z, "path");
                    if (path.StartsWith("private/", StringComparison.OrdinalIgnoreCase))
                    { error = "official manifest contains private-server download paths (private/...): " + manifestPath; return false; }
                }
                foreach (object p in MiniJson.AsList(z.ContainsKey("paks") ? z["paks"] : null))
                {
                    string name = Convert.ToString(p, CultureInfo.InvariantCulture);
                    if (!string.IsNullOrEmpty(name)) zipped.Add(name);
                }
            }
            foreach (string name in listed.Keys)
            {
                if (!zipped.Contains(name))
                { error = "manifest file is not covered by any zipinfo entry: " + name; return false; }
            }
            if (official)
            {
                var ids = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (object fo in MiniJson.AsList(entry.ContainsKey("fileinfo") ? entry["fileinfo"] : null))
                {
                    var e = MiniJson.AsDict(fo);
                    ids.Add(MiniJson.Long(e, "id").ToString(CultureInfo.InvariantCulture));
                }
                int pakCount = 0;
                foreach (string n in listed.Keys) if (n.EndsWith(".pak", StringComparison.OrdinalIgnoreCase)) pakCount++;
                if (pakCount > 0 && ids.Count == manifestFiles && ids.Count > pakCount)
                {
                    error = "official manifest numbers every file separately (" + ids.Count + " ids for " + pakCount +
                        " paks); rebuild it from the live manifest so .pak/.ucas/.utoc share one id";
                    return false;
                }
            }
            if (string.IsNullOrEmpty(savedDir) || !Directory.Exists(savedDir)) return true;
            string paks = Path.Combine(savedDir, "PersistentDownloadDir", "Paks");
            if (!Directory.Exists(paks))
            {
                if (official) { error = "official Saved folder has no PersistentDownloadDir/Paks directory: " + paks; return false; }
                return true;
            }
            var local = new Dictionary<string, long>(StringComparer.OrdinalIgnoreCase);
            try
            {
                foreach (string file in Directory.GetFiles(paks, "*", SearchOption.AllDirectories))
                {
                    string name = Path.GetFileName(file);
                    local[name] = new FileInfo(file).Length;
                }
            }
            catch (Exception ex) { error = "cannot scan installed packages: " + ex.Message; return false; }
            int missing = 0, extra = 0, sizeMismatch = 0;
            string firstProblem = "";
            foreach (string name in listed.Keys)
            {
                long sz;
                if (!local.TryGetValue(name, out sz))
                {
                    missing++;
                    if (firstProblem.Length == 0) firstProblem = "missing " + name;
                }
                else if (sz != listed[name])
                {
                    sizeMismatch++;
                    if (firstProblem.Length == 0) firstProblem = "size mismatch " + name + " local=" + sz + " manifest=" + listed[name];
                }
            }
            foreach (string name in local.Keys)
            {
                if (!listed.ContainsKey(name))
                {
                    extra++;
                    if (firstProblem.Length == 0) firstProblem = "unlisted local file " + name;
                }
            }
            if (missing > 0 || extra > 0 || sizeMismatch > 0)
            {
                error = "installed packages do not match the recording manifest (" + manifestFiles + " listed, " + local.Count +
                    " local; missing " + missing + ", extra " + extra + ", size mismatch " + sizeMismatch + "; first: " + firstProblem +
                    "). If the official client is healthy, refresh the version-specific recording metadata for its version instead of repairing the client; the recorder will not serve a mismatched manifest.";
                return false;
            }
            return true;
        }

        internal static bool ValidateOfficialPatch(string savedDir, int httpPort, out string error)
        {
            error = "";
            string projectDir = Path.GetDirectoryName(savedDir.TrimEnd('\\', '/'));
            if (string.IsNullOrEmpty(projectDir)) { error = "cannot locate client project folder from Saved folder: " + savedDir; return false; }
            string paks = Path.Combine(projectDir, "Content", "Paks");
            string patch = Path.Combine(paks, "pakchunk0-zzPatch-WindowsClient_999_P.pak");
            if (!File.Exists(patch))
            {
                error = "official client is not prepared for authorized recording: missing recording patch " + patch +
                    ". The application will not modify game files; restore the established keep-auth recording patch before recording official gameplay.";
                return false;
            }
            string text;
            try { text = Encoding.ASCII.GetString(File.ReadAllBytes(patch)); }
            catch (Exception ex) { error = "cannot read official recording patch: " + ex.Message; return false; }
            if (text.IndexOf("IsAuth=False", StringComparison.Ordinal) >= 0)
            {
                error = "official client has the private-server patch installed (IsAuth=False). Restore the keep-auth official recording patch so official authentication remains untouched.";
                return false;
            }
            if (text.IndexOf("IsAuth=True", StringComparison.Ordinal) < 0)
            {
                error = "official recording patch does not keep official authentication (IsAuth=True not found): " + patch;
                return false;
            }
            string endpoint = "127.0.0.1:" + httpPort;
            if (text.IndexOf(endpoint, StringComparison.Ordinal) < 0)
            {
                error = "official recording patch does not point the client URL query at the recorder HTTP port " + httpPort +
                    ". Rebuild the keep-auth recording patch for this HTTP port or align Settings.";
                return false;
            }
            if (text.IndexOf("BlockSavedLogFile=False", StringComparison.Ordinal) < 0)
            {
                // Client logs are useful evidence but not mandatory for capture.
                // Keep as a warning in preflight rather than blocking the session.
            }
            return true;
        }

        internal static bool ValidateOfficialSnapshot(string dataDir, string officialTarget, out string error, out string worldName, out long worldId)
        {
            error = ""; worldName = ""; worldId = 0;
            string info = Path.Combine(dataDir, "server_info_official.json");
            if (!File.Exists(info)) { error = "official directory snapshot missing: " + info; return false; }
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(info, Encoding.UTF8)));
                long code = MiniJson.Long(root, "Code", -1);
                if (code != 200 && code != 0)
                { error = "official directory snapshot has unexpected Code=" + code + " (expected 200): " + info; return false; }
                var list = MiniJson.AsList(root.ContainsKey("server_info") ? root["server_info"] : null);
                if (list.Count == 0) { error = "official directory snapshot has no server_info records: " + info; return false; }
                var rec = MiniJson.AsDict(list[0]);
                worldId = MiniJson.Long(rec, "world_id");
                worldName = MiniJson.Str(rec, "name");
                var addr = MiniJson.AsDict(rec.ContainsKey("addr") ? rec["addr"] : null);
                string ip = MiniJson.Str(addr, "ip");
                long port = MiniJson.Long(addr, "port");
                if (ip.Length == 0 || port <= 0) { error = "official directory snapshot record has no gate address: " + info; return false; }
                string actual = ip + ":" + port;
                if (string.IsNullOrEmpty(officialTarget) || !Regex.IsMatch(officialTarget.Trim(), @"^[^:\s]+:\d+$"))
                { error = "Official gate target is not configured (expected host:port in Settings). Snapshot currently lists " + actual; return false; }
                if (!string.Equals(actual, officialTarget.Trim(), StringComparison.OrdinalIgnoreCase))
                {
                    error = "Official gate target " + officialTarget.Trim() + " does not match the captured directory snapshot address " + actual +
                        ". Set Official gate target to " + actual + " or refresh the captured directory snapshot.";
                    return false;
                }
                if (ip.StartsWith("127.", StringComparison.Ordinal) || ip.Equals("localhost", StringComparison.OrdinalIgnoreCase) ||
                    ip.Equals("0.0.0.0", StringComparison.Ordinal))
                {
                    error = "Official gate target points at a local address (" + actual + "), which looks like private-server configuration.";
                    return false;
                }
                if (port == 40000 || port == 18080 || port == 8080)
                {
                    error = "Official gate target port " + port + " matches a local recording/private port; refusing stale configuration.";
                    return false;
                }
                return true;
            }
            catch (Exception ex) { error = "cannot parse official directory snapshot: " + ex.Message; return false; }
        }

        private bool HttpGetRaw(int port, string path, int timeoutMs, out int status, out string body)
        {
            status = 0; body = "";
            try
            {
                var req = (HttpWebRequest)WebRequest.Create("http://127.0.0.1:" + port + path);
                req.Timeout = timeoutMs;
                req.ReadWriteTimeout = timeoutMs;
                req.Proxy = null;
                req.AllowAutoRedirect = false;
                using (var resp = (HttpWebResponse)req.GetResponse())
                {
                    status = (int)resp.StatusCode;
                    using (var sr = new StreamReader(resp.GetResponseStream(), Encoding.UTF8)) body = sr.ReadToEnd();
                }
                return true;
            }
            catch (WebException ex)
            {
                try
                {
                    var resp = ex.Response as HttpWebResponse;
                    if (resp != null)
                    {
                        status = (int)resp.StatusCode;
                        using (var sr = new StreamReader(resp.GetResponseStream(), Encoding.UTF8)) body = sr.ReadToEnd();
                        return true;
                    }
                }
                catch { }
                return false;
            }
            catch { return false; }
        }

        private bool IsPrivateServerAdvertised()
        {
            int status; string body;
            if (!HttpGetRaw(cfg.PsHttpPort, "/server_info", 1800, out status, out body)) return false;
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(body));
                var list = MiniJson.AsList(root.ContainsKey("server_info") ? root["server_info"] : null);
                if (list.Count == 0) return false;
                foreach (object o in list)
                {
                    var rec = MiniJson.AsDict(o);
                    var addrs = new List<Dictionary<string, object>>();
                    if (rec.ContainsKey("addr")) addrs.Add(MiniJson.AsDict(rec["addr"]));
                    foreach (object a in MiniJson.AsList(rec.ContainsKey("addrs") ? rec["addrs"] : null)) addrs.Add(MiniJson.AsDict(a));
                    foreach (var ad in addrs) if (MiniJson.Long(ad, "port") == cfg.RecorderPort) return true;
                }
            }
            catch { }
            return false;
        }

        private bool IsOurServerPid(int pid)
        {
            string path = NetHelper.ProcessPath(pid);
            string name = NetHelper.ProcessName(pid);
            if (name.IndexOf("tinsley-server", StringComparison.OrdinalIgnoreCase) < 0) return false;
            if (string.IsNullOrEmpty(path)) return false;
            return string.Equals(NormalizePath(path), NormalizePath(cfg.ServerExe), StringComparison.OrdinalIgnoreCase);
        }

        public StartPlan BuildPlan()
        {
            var plan = new StartPlan();
            if (!Directory.Exists(cfg.RepoRoot)) plan.Errors.Add("Repository root not found: " + cfg.RepoRoot);
            if (!File.Exists(cfg.ServerExe)) plan.Errors.Add("Recorder backend binary not found: " + cfg.ServerExe + " (build with cargo build --release)");
            if (!Directory.Exists(cfg.DataDir)) plan.Errors.Add("Data directory not found: " + cfg.DataDir);
            if (!Directory.Exists(cfg.RecordingsRoot))
            {
                try { Directory.CreateDirectory(cfg.RecordingsRoot); }
                catch (Exception ex) { plan.Errors.Add("Cannot create recordings folder: " + ex.Message); }
            }
            try
            {
                string driveRoot = Path.GetPathRoot(Path.GetFullPath(cfg.RecordingsRoot));
                if (!string.IsNullOrEmpty(driveRoot))
                {
                    var di = new DriveInfo(driveRoot);
                    if (di.IsReady)
                    {
                        long free = di.AvailableFreeSpace;
                        long need = (long)cfg.MinFreeMb * 1024L * 1024L;
                        if (free < need)
                            plan.Errors.Add("Low disk space: " + SessionStore.HumanBytes(free) + " available, at least " + cfg.MinFreeMb + " MB required.");
                    }
                }
            }
            catch (Exception ex) { plan.Warnings.Add("Could not verify free disk space: " + ex.Message); }
            bool official = cfg.Environment == "official";
            string saved = cfg.ActiveSavedDir;
            if (official)
            {
                if (string.IsNullOrEmpty(cfg.OfficialSavedDir) || !Directory.Exists(cfg.OfficialSavedDir))
                    plan.Errors.Add("Official Saved folder is not configured or missing: " + (cfg.OfficialSavedDir ?? "(empty)") + ". Set it in Settings to the official client's Saved folder.");
                else if (AppConfig.LooksLikePrivateInstall(cfg.OfficialSavedDir) || PathsEqual(cfg.OfficialSavedDir, cfg.PrivateSavedDir))
                    plan.Errors.Add("Official Server profile is pointing at the Tinsley private client Saved folder (" + cfg.OfficialSavedDir +
                        "). Official and Private profiles must use separate install folders; select the official client's Saved folder in Settings.");
                string infoErr; string worldName; long worldId;
                if (!string.IsNullOrEmpty(cfg.OfficialManifest) && PathsEqual(cfg.OfficialManifest, Path.Combine(cfg.RepoRoot, "data", "manifest.json")))
                    plan.Errors.Add("Official Server profile is configured with the private-server manifest data/manifest.json. Use the official recording manifest derived from the live manifest (default data/manifest_record.json).");
                if (!Directory.Exists(cfg.OfficialSavedDir) || AppConfig.LooksLikePrivateInstall(cfg.OfficialSavedDir) || PathsEqual(cfg.OfficialSavedDir, cfg.PrivateSavedDir))
                {
                    // Profile isolation error already recorded above. Also validate snapshot so stale target problems remain visible.
                    ValidateOfficialSnapshot(cfg.DataDir, cfg.OfficialTarget, out infoErr, out worldName, out worldId);
                    if (infoErr.Length > 0) plan.Errors.Add(infoErr);
                }
                else
                {
                    ClientCompatibilityReport compat = ClientCompatibility.Check(cfg, false);
                    foreach (string e in compat.Errors) plan.Errors.Add(e);
                    foreach (string w in compat.Warnings) plan.Warnings.Add("Compatibility: " + w);
                    if (compat.Status == "verified")
                        plan.Warnings.Add("Client compatibility verified: official client " + compat.InstalledVersion + " matches version-specific recording metadata.");
                    else if (compat.Status == "unverified")
                        plan.Warnings.Add("Client compatibility is unverified for official client " + compat.InstalledVersion +
                            ". Recording prerequisites pass; a successful permitted gameplay recording will mark this version verified.");
                }
                // Official mode is a single recorder process owning HTTP directory + client gate.
                // Also clear any stale listeners from the other profile on private ports.
                CheckPortForReplace(plan, cfg.PsHttpPort, "official HTTP directory");
                CheckPortForReplace(plan, cfg.RecorderPort, "client gate/recorder");
                CheckPortForReplace(plan, cfg.PsGatePort, "private internal gate (stale listener)");
                CheckPortForReplace(plan, cfg.RecorderHttpPort, "private recorder HTTP (stale listener)");
            }
            else
            {
                if (string.IsNullOrEmpty(cfg.PrivateSavedDir) || !Directory.Exists(cfg.PrivateSavedDir))
                    plan.Warnings.Add("Private client Saved folder is not configured or missing; client logs will not be attached to this session.");
                else if (PathsEqual(cfg.PrivateSavedDir, cfg.OfficialSavedDir))
                    plan.Errors.Add("Private Server profile is using the same Saved folder as the Official profile (" + cfg.PrivateSavedDir +
                        "). Set a separate private client Saved folder in Settings.");
                if (!string.IsNullOrEmpty(cfg.PrivateSavedDir) && Directory.Exists(cfg.PrivateSavedDir))
                {
                    // The private server keeps its own manifest serving safeguards;
                    // recorder preflight only validates that profiles are isolated.
                }
                var httpPids = NetHelper.ListeningPids(cfg.PsHttpPort);
                var gatePids = NetHelper.ListeningPids(cfg.PsGatePort);
                foreach (int pid in httpPids.Concat(gatePids).Distinct())
                {
                    if (!IsOurServerPid(pid))
                    {
                        plan.Errors.Add("Port " + (httpPids.Contains(pid) ? cfg.PsHttpPort.ToString() : cfg.PsGatePort.ToString()) +
                            " is already used by another process (PID " + pid + " " + NetHelper.ProcessName(pid) + "). Close it or change ports in Settings.");
                    }
                }
                if (plan.Errors.Count == 0)
                {
                    if (httpPids.Count > 0 && gatePids.Count > 0)
                    {
                        if (IsPrivateServerAdvertised())
                        {
                            plan.ReusePs = true;
                            plan.Warnings.Add("Existing local server detected on HTTP " + cfg.PsHttpPort + " / gate " + cfg.PsGatePort + "; it will be reused.");
                        }
                        else
                        {
                            plan.StartPs = true;
                            foreach (int pid in httpPids.Concat(gatePids).Distinct())
                            {
                                if (!plan.StopPids.Contains(pid))
                                {
                                    plan.StopPids.Add(pid);
                                    plan.StopNotes.Add("Existing Tinsley server PID " + pid + " does not advertise recorder port " + cfg.RecorderPort + " and will be replaced");
                                }
                            }
                            plan.NeedsReplaceConfirmation = true;
                        }
                    }
                    else if (httpPids.Count == 0 && gatePids.Count == 0)
                    {
                        plan.StartPs = true;
                    }
                    else
                    {
                        plan.Errors.Add("Partial existing local server on ports " + cfg.PsHttpPort + "/" + cfg.PsGatePort + ". Close the existing tinsley-server process and retry.");
                    }
                }
                CheckPortForReplace(plan, cfg.RecorderPort, "client gate/recorder");
                CheckPortForReplace(plan, cfg.RecorderHttpPort, "recorder auxiliary HTTP");
                if (plan.StopPids.Count > 0 && NetHelper.HasEstablishedToLocalPort(cfg.RecorderPort))
                    plan.ExistingClientConnected = true;
            }
            return plan;
        }

        private void CheckPortForReplace(StartPlan plan, int port, string label)
        {
            var pids = NetHelper.ListeningPids(port);
            if (pids.Count == 0) return;
            foreach (int pid in pids)
            {
                if (!IsOurServerPid(pid))
                {
                    plan.Errors.Add("Port " + port + " (" + label + ") is already used by another process (PID " + pid + " " + NetHelper.ProcessName(pid) + ").");
                    return;
                }
            }
            foreach (int pid in pids)
            {
                if (!plan.StopPids.Contains(pid))
                {
                    plan.StopPids.Add(pid);
                    plan.StopNotes.Add("Existing Tinsley server/recorder process PID " + pid + " on port " + port);
                }
            }
            plan.NeedsReplaceConfirmation = true;
            if (NetHelper.HasEstablishedToLocalPort(port)) plan.ExistingClientConnected = true;
        }

        private void StopPlannedProcesses(StartPlan plan)
        {
            if (plan.StopPids.Count == 0) return;
            foreach (int pid in plan.StopPids)
            {
                if (IsOurServerPid(pid))
                {
                    AddUi("warning", "SYS", "Stopping existing Tinsley server/recorder process (PID " + pid + ") to free recording ports.");
                    SessionStore.AppendEvent(sessionEventsPath, "Stopped existing Tinsley process PID " + pid);
                    NetHelper.KillPid(pid, 2500);
                }
            }
            DateTime deadline = DateTime.UtcNow.AddSeconds(4);
            while (DateTime.UtcNow < deadline)
            {
                bool busy = false;
                foreach (int pid in plan.StopPids)
                {
                    try { if (Process.GetProcessById(pid) != null) busy = true; } catch { }
                }
                if (!busy) break;
                Thread.Sleep(100);
            }
        }

        private static string HttpGet(int port, string path, int timeoutMs)
        {
            try
            {
                var req = (HttpWebRequest)WebRequest.Create("http://127.0.0.1:" + port + path);
                req.Timeout = timeoutMs;
                req.ReadWriteTimeout = timeoutMs;
                req.Proxy = null;
                using (var resp = (HttpWebResponse)req.GetResponse())
                using (var sr = new StreamReader(resp.GetResponseStream(), Encoding.UTF8))
                    return sr.ReadToEnd();
            }
            catch { return null; }
        }

        private bool VerifyServerInfo(int port, out string reason)
        {
            reason = "";
            string text = HttpGet(port, "/server_info", 2500);
            if (text == null) { reason = "HTTP directory on port " + port + " did not answer /server_info"; return false; }
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(text));
                var list = MiniJson.AsList(root.ContainsKey("server_info") ? root["server_info"] : null);
                if (list.Count == 0) { reason = "/server_info returned no records"; return false; }
                bool foundPort = false;
                foreach (object o in list)
                {
                    var rec = MiniJson.AsDict(o);
                    var addrs = new List<Dictionary<string, object>>();
                    if (rec.ContainsKey("addr")) addrs.Add(MiniJson.AsDict(rec["addr"]));
                    var arr = MiniJson.AsList(rec.ContainsKey("addrs") ? rec["addrs"] : null);
                    foreach (object a in arr) addrs.Add(MiniJson.AsDict(a));
                    foreach (var ad in addrs)
                    {
                        long p = MiniJson.Long(ad, "port");
                        if (p == cfg.PsGatePort && cfg.Environment == "private")
                            reason = "Directory advertises internal server gate port " + p + " instead of recorder port " + cfg.RecorderPort;
                        if (p == cfg.RecorderPort) foundPort = true;
                    }
                }
                if (!foundPort)
                {
                    if (reason.Length == 0) reason = "Directory does not advertise recorder gate port " + cfg.RecorderPort;
                    return false;
                }
                return true;
            }
            catch (Exception ex) { reason = "Invalid /server_info response: " + ex.Message; return false; }
        }

        private bool FileContains(string path, string needle)
        {
            try
            {
                if (!File.Exists(path)) return false;
                using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var sr = new StreamReader(fs, Encoding.UTF8))
                {
                    string text = sr.ReadToEnd();
                    return text.IndexOf(needle, StringComparison.Ordinal) >= 0;
                }
            }
            catch { return false; }
        }

        private bool VerifyOfficialHttpReady(int port, out string reason)
        {
            reason = "";
            string infoErr, worldName; long worldId;
            ValidateOfficialSnapshot(cfg.DataDir, cfg.OfficialTarget, out infoErr, out worldName, out worldId);
            string infoText = HttpGet(port, "/server_info", 2500);
            if (infoText == null) { reason = "Official HTTP directory did not answer /server_info"; return false; }
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(infoText));
                long code = MiniJson.Long(root, "Code", -1);
                if (code != 200) { reason = "Official /server_info returned Code=" + code + " (expected 200 from captured live directory)"; return false; }
                var list = MiniJson.AsList(root.ContainsKey("server_info") ? root["server_info"] : null);
                if (list.Count == 0) { reason = "Official /server_info returned no records"; return false; }
                var rec = MiniJson.AsDict(list[0]);
                if (worldId != 0 && MiniJson.Long(rec, "world_id") != worldId)
                { reason = "Official /server_info world_id=" + MiniJson.Long(rec, "world_id") + " does not match snapshot " + worldId; return false; }
                if (worldName.Length > 0 && !string.Equals(MiniJson.Str(rec, "name"), worldName, StringComparison.Ordinal))
                { reason = "Official /server_info name=" + MiniJson.Str(rec, "name") + " does not match snapshot " + worldName; return false; }
            }
            catch (Exception ex) { reason = "Invalid official /server_info response: " + ex.Message; return false; }
            string manErr; int expFiles, expZips;
            string manifestPath = cfg.OfficialManifest;
            if (!ValidateManifest(manifestPath, cfg.OfficialSavedDir, true, out manErr, out expFiles, out expZips))
            { reason = "Official recording manifest invalid: " + manErr; return false; }
            string expectedVer = "";
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(manifestPath, Encoding.UTF8)));
                var data = MiniJson.AsList(root.ContainsKey("Data") ? root["Data"] : null);
                if (data.Count > 0) expectedVer = MiniJson.Str(MiniJson.AsDict(data[0]), "ver");
            }
            catch { }
            string q = "/1.0/Release/queryversionres?ver=1.0.1.0&env=Release&plat=Win64&region=glb_release&platform=windows_oversea_release&uuid=HotUpdate_User";
            string mresp = HttpGet(port, q, 3000);
            if (mresp == null) { reason = "Official HTTP directory did not answer /1.0/Release/queryversionres"; return false; }
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(mresp));
                var data = MiniJson.AsList(root.ContainsKey("Data") ? root["Data"] : null);
                if (data.Count == 0)
                {
                    reason = "Official /queryversionres returned empty Data; manifest safety check or manifest configuration failed";
                    return false;
                }
                var entry = MiniJson.AsDict(data[0]);
                int gotFiles = MiniJson.AsList(entry.ContainsKey("fileinfo") ? entry["fileinfo"] : null).Count;
                if (gotFiles != expFiles) { reason = "Official /queryversionres serves " + gotFiles + " files, expected " + expFiles + " from " + manifestPath; return false; }
                if (expectedVer.Length > 0 && MiniJson.Str(entry, "ver") != expectedVer)
                { reason = "Official /queryversionres ver=" + MiniJson.Str(entry, "ver") + " does not match manifest ver=" + expectedVer; return false; }
                foreach (object zo in MiniJson.AsList(entry.ContainsKey("zipinfo") ? entry["zipinfo"] : null))
                {
                    string zp = MiniJson.Str(MiniJson.AsDict(zo), "path");
                    if (zp.StartsWith("private/", StringComparison.OrdinalIgnoreCase))
                    { reason = "Official /queryversionres served private-server download paths; wrong manifest active"; return false; }
                }
            }
            catch (Exception ex) { reason = "Invalid official /queryversionres response: " + ex.Message; return false; }
            if (!FileContains(recorderLogPath, "serving manifest") || !FileContains(recorderLogPath, Path.GetFileName(manifestPath)))
            { reason = "Recorder log does not confirm serving manifest " + Path.GetFileName(manifestPath); return false; }
            int status; string body;
            HttpGetRaw(port, "/private/Normal-1.0.0.10-001/Normal-1.0.0.10-001.zip", 2000, out status, out body);
            if (status == 200)
            { reason = "Local HTTP directory returned 200 for an unsupported patch download path instead of a real 404"; return false; }
            return true;
        }

        private bool WaitForBackendReady(out string reason)
        {
            reason = "";
            DateTime deadline = DateTime.UtcNow.AddSeconds(12);
            string lastReason = "Backend did not publish readiness logs";
            while (DateTime.UtcNow < deadline)
            {
                if (recorderProc == null || recorderProc.HasExited)
                {
                    reason = "Recorder process exited during startup." ;
                    return false;
                }
                if (psProc != null && psProc.HasExited)
                {
                    reason = "Private server process exited during startup.";
                    return false;
                }
                string siReason;
                bool httpOk = VerifyServerInfo(cfg.PsHttpPort, out siReason);
                bool recLogOk = FileContains(recorderLogPath, "gateway listening on 127.0.0.1:" + cfg.RecorderPort) ||
                                FileContains(recorderLogPath, "gateway listening on 0.0.0.0:" + cfg.RecorderPort);
                bool udpOk = FileContains(recorderLogPath, "udp channel handled by the recorder");
                bool psLogOk = true;
                if (cfg.Environment == "private" && psProc != null)
                    psLogOk = FileContains(psLogPath, "gateway listening on 127.0.0.1:" + cfg.PsGatePort);
                bool officialOk = true;
                string officialReason = "";
                if (httpOk && recLogOk && udpOk && psLogOk && cfg.Environment == "official")
                    officialOk = VerifyOfficialHttpReady(cfg.PsHttpPort, out officialReason);
                if (httpOk && recLogOk && udpOk && psLogOk && officialOk)
                {
                    reason = "";
                    return true;
                }
                if (!httpOk) lastReason = siReason;
                else if (!recLogOk) lastReason = "Recorder log does not show gateway listening on port " + cfg.RecorderPort;
                else if (!udpOk) lastReason = "Recorder log does not show MITM UDP channel mode";
                else if (!psLogOk) lastReason = "Private server log does not show gateway listening on internal port " + cfg.PsGatePort;
                else if (!officialOk) lastReason = officialReason;
                Thread.Sleep(250);
            }
            reason = lastReason;
            return false;
        }

        private string[] BaseEnvRemove()
        {
            return new string[]
            {
                "TINSLEY_GATE_FORWARD", "TINSLEY_UDP_FORWARD", "TINSLEY_PROBE_FILE", "TINSLEY_MANIFEST",
                "TINSLEY_RECORDER_CONTROL", "TINSLEY_PUBLIC_GATE_PORT", "TINSLEY_UDP_RELAY_PORT",
                "TINSLEY_PUBLIC_HOST", "TINSLEY_GATE_HOST", "TINSLEY_HTTP_HOST",
                "TINSLEY_RECORD_PROFILE", "TINSLEY_SAVED_DIR", "TINSLEY_DATA_DIR"
            };
        }

        private Dictionary<string, string> CommonEnv()
        {
            var env = new Dictionary<string, string>();
            env["TINSLEY_DATA_DIR"] = cfg.DataDir;
            if (!string.IsNullOrEmpty(cfg.ActiveSavedDir)) env["TINSLEY_SAVED_DIR"] = cfg.ActiveSavedDir;
            env["TINSLEY_RECORD_PROFILE"] = cfg.Environment;
            return env;
        }

        public bool StartSession(bool allowReplace, out string error)
        {
            error = "";
            lock (sync)
            {
                if (state == RecorderState.Preparing || state == RecorderState.WaitingForGameConnection ||
                    state == RecorderState.Recording || state == RecorderState.Paused ||
                    state == RecorderState.Reconnecting || state == RecorderState.CaptureStalled ||
                    state == RecorderState.Finalizing)
                {
                    error = "A recording session is already active.";
                    return false;
                }
                state = RecorderState.Preparing;
                stateText = "Preparing";
                healthText = "Running preflight checks";
                connectionText = "Starting backend";
                lastError = "";
                paused = false;
                finalizing = false;
                accumulatedPaused = TimeSpan.Zero;
                pausedStartedUtc = DateTime.MinValue;
                stallWarned = false;
                initialCaptureHealthyLogged = false;
                startupWarned = false;
                noEventsWarned = false;
                sessionWarnings = 0;
                recorderStarted = false;
                preflightPassed = false;
                recorderReadyVerified = false;
                lastConnStarted = 0;
                lastConnClosed = 0;
                lastPauseMarkers = 0;
                psReused = false;
                psProc = null;
                recorderProc = null;
                AddUi("info", "SYS", "Preparing recording session...");
                foreach (string lw in cfg.LoadWarnings) AddUi("warning", "SYS", lw);
                StartPlan plan = BuildPlan();
                foreach (string w in plan.Warnings) AddUi("warning", "SYS", w);
                if (plan.Errors.Count > 0)
                {
                    error = string.Join(" | ", plan.Errors.ToArray());
                    lastError = error;
                    state = RecorderState.Error;
                    stateText = "Error";
                    healthText = "Preflight failed";
                    foreach (string e in plan.Errors) AddUi("error", "SYS", e);
                    return false;
                }
                if (plan.NeedsReplaceConfirmation && !allowReplace)
                {
                    error = "REPLACE_CONFIRMATION_REQUIRED";
                    state = RecorderState.Idle;
                    stateText = "Idle";
                    healthText = "Not recording";
                    foreach (string n in plan.StopNotes) AddUi("warning", "SYS", n);
                    return false;
                }
                environmentFolder = cfg.EnvFolder;
                environmentLabel = cfg.EnvLabel;
                recorderTarget = cfg.Environment == "official" ? cfg.OfficialTarget : ("127.0.0.1:" + cfg.PsGatePort);
                string envRoot = Path.Combine(cfg.RecordingsRoot, environmentFolder);
                Directory.CreateDirectory(envRoot);
                sessionId = SessionStore.GenerateSessionId(envRoot, environmentFolder);
                sessionDir = Path.Combine(envRoot, sessionId);
                Directory.CreateDirectory(sessionDir);
                Directory.CreateDirectory(Path.Combine(sessionDir, "server"));
                Directory.CreateDirectory(Path.Combine(sessionDir, "client"));
                Directory.CreateDirectory(Path.Combine(sessionDir, "decoded"));
                sessionEventsPath = Path.Combine(sessionDir, "session-events.log");
                recorderLogPath = Path.Combine(sessionDir, "server", "recorder.log");
                psLogPath = Path.Combine(sessionDir, "server", "server_ps.log");
                controlPath = Path.Combine(sessionDir, "control.txt");
                startedUtc = DateTime.UtcNow;
                endedUtc = DateTime.MinValue;
                baselineLogs.Clear();
                try
                {
                    if (Directory.Exists(Path.Combine(cfg.DataDir, "logs")))
                        baselineLogs.AddRange(Directory.GetFiles(Path.Combine(cfg.DataDir, "logs")).Select(Path.GetFileName));
                }
                catch { }
                SessionStore.AtomicWrite(controlPath, "RUN\n");
                SessionStore.AppendEvent(sessionEventsPath, "Session created: " + sessionId + " environment=" + cfg.Environment + " target=" + recorderTarget);
                meta = BuildMeta("Preparing", false, "");
                try
                {
                    ClientCompatibilityReport compatAtStart = ClientCompatibility.Check(cfg, false);
                    meta["compatibility_status"] = compatAtStart.Status;
                    meta["compatibility_installed_version"] = compatAtStart.InstalledVersion;
                    meta["compatibility_metadata_version"] = compatAtStart.ManifestVersion;
                }
                catch { }
                SaveMeta();
                try
                {
                    StopPlannedProcesses(plan);
                    if (cfg.Environment == "private")
                    {
                        if (plan.ReusePs)
                        {
                            psReused = true;
                        }
                        else
                        {
                            psReused = false;
                            var envPs = CommonEnv();
                            envPs["TINSLEY_GATE_PORT"] = cfg.PsGatePort.ToString();
                            envPs["TINSLEY_HTTP_PORT"] = cfg.PsHttpPort.ToString();
                            envPs["TINSLEY_PUBLIC_GATE_PORT"] = cfg.RecorderPort.ToString();
                            psProc = ChildProcess.Start(cfg.ServerExe, "", envPs, BaseEnvRemove(), cfg.RepoRoot, psLogPath);
                            AddUi("info", "SYS", "Started local game server (PID " + psProc.Pid + ") on HTTP " + cfg.PsHttpPort + " / gate " + cfg.PsGatePort + ".");
                            SessionStore.AppendEvent(sessionEventsPath, "Started private server PID " + psProc.Pid);
                        }
                    }
                    else
                    {
                        psProc = null;
                        psReused = false;
                    }
                    var envRec = CommonEnv();
                    envRec["TINSLEY_GATE_PORT"] = cfg.RecorderPort.ToString();
                    envRec["TINSLEY_HTTP_PORT"] = (cfg.Environment == "official" ? cfg.PsHttpPort : cfg.RecorderHttpPort).ToString();
                    envRec["TINSLEY_PUBLIC_GATE_PORT"] = cfg.RecorderPort.ToString();
                    envRec["TINSLEY_RECORDER_CONTROL"] = controlPath;
                    if (cfg.Environment == "official")
                    {
                        envRec["TINSLEY_GATE_FORWARD"] = cfg.OfficialTarget.Trim();
                        envRec["TINSLEY_MANIFEST"] = Path.GetFullPath(cfg.OfficialManifest);
                    }
                    else
                    {
                        envRec["TINSLEY_GATE_FORWARD"] = "127.0.0.1:" + cfg.PsGatePort;
                    }
                    recorderProc = ChildProcess.Start(cfg.ServerExe, "", envRec, BaseEnvRemove(), cfg.RepoRoot, recorderLogPath);
                    recorderStarted = true;
                    meta["recorder_started"] = true;
                    meta["recorder_pid"] = recorderProc.Pid;
                    meta["ps_server_pid"] = psProc != null ? (object)psProc.Pid : (psReused ? (object)"reused" : (object)0);
                    meta["ps_reused"] = psReused;
                    meta["recorder_target"] = recorderTarget;
                    SaveMeta();
                    AddUi("info", "SYS", "Started recording backend (PID " + recorderProc.Pid + ") target " + recorderTarget +
                        (cfg.Environment == "official" ? " manifest " + Path.GetFileName(cfg.OfficialManifest) + " saved " + cfg.OfficialSavedDir : "") + ".");
                    SessionStore.AppendEvent(sessionEventsPath, "Started recorder PID " + recorderProc.Pid + " target=" + recorderTarget +
                        (cfg.Environment == "official" ? " manifest=" + cfg.OfficialManifest + " saved=" + cfg.OfficialSavedDir : ""));
                }
                catch (Exception ex)
                {
                    error = "Failed to start backend: " + ex.Message;
                    lastError = error;
                    AddUi("error", "SYS", error);
                    state = RecorderState.Error;
                    stateText = "Error";
                    healthText = "Backend start failed";
                    FinalizeStartFailure(error);
                    return false;
                }
                string readyReason;
                if (!WaitForBackendReady(out readyReason))
                {
                    error = "Preflight failed: " + readyReason;
                    lastError = error;
                    AddUi("error", "SYS", error);
                    state = RecorderState.Error;
                    stateText = "Error";
                    healthText = "Preflight failed";
                    FinalizeStartFailure(error);
                    return false;
                }
                preflightPassed = true;
                recorderReadyVerified = true;
                meta["preflight_passed"] = true;
                meta["recorder_ready_verified"] = true;
                AddUi("success", "SYS", "Preflight passed. Recorder listening on port " + cfg.RecorderPort + " (" + environmentLabel + ").");
                AddUi("info", "SYS", "Waiting for game connection. Launch or continue the game and log in. If the game is already open before this recording, restart it so it reconnects through the recorder.");
                SessionStore.AppendEvent(sessionEventsPath, "Preflight passed; waiting for game connection");
                monitor = new LogMonitor(recorderLogPath, Path.Combine(cfg.DataDir, "logs"), startedUtc, baselineLogs);
                monitor.RecorderPort = cfg.RecorderPort;
                state = RecorderState.WaitingForGameConnection;
                stateText = "Waiting for game connection";
                healthText = "Recorder ready; no game traffic yet";
                connectionText = "Recorder listening on port " + cfg.RecorderPort + "; waiting for client";
                SaveMetaStatus("waiting_for_game_connection", false, "");
                monitorRun = true;
                monitorThread = new Thread(MonitorLoop);
                monitorThread.IsBackground = true;
                monitorThread.Start();
                return true;
            }
        }

        private void FinalizeStartFailure(string reason)
        {
            try
            {
                CleanupChildProcesses();
                if (sessionDir.Length == 0) { state = RecorderState.Error; return; }
                endedUtc = DateTime.UtcNow;
                TimeSpan total = endedUtc - startedUtc;
                meta["status"] = "error";
                meta["finalization_status"] = "failed";
                meta["capture_status"] = "not_started";
                meta["gameplay_captured"] = false;
                meta["capture_complete"] = false;
                meta["recorder_started"] = recorderStarted;
                meta["preflight_passed"] = preflightPassed;
                meta["recorder_ready_verified"] = recorderReadyVerified;
                meta["game_connection_established"] = false;
                meta["interrupted"] = false;
                meta["interruption_reason"] = "";
                meta["ended_at"] = SessionStore.Iso(endedUtc);
                meta["duration_ms"] = (long)total.TotalMilliseconds;
                meta["active_duration_ms"] = (long)total.TotalMilliseconds;
                meta["incoming_events"] = monitor != null ? monitor.Incoming : 0;
                meta["outgoing_events"] = monitor != null ? monitor.Outgoing : 0;
                meta["capture_bytes"] = monitor != null ? monitor.TotalCaptureSize : 0;
                meta["capture_files"] = CaptureFileList();
                meta["pause_markers"] = PauseMarkerList();
                meta["diagnosis"] = "Recording could not start: " + (reason ?? "preflight failed");
                meta["error"] = reason ?? "";
                meta["warnings"] = sessionWarnings;
                SessionStore.AppendEvent(sessionEventsPath, "Startup failed: " + (reason ?? ""));
                int expected = 0;
                try
                {
                    expected = Directory.GetFiles(sessionDir, "*", SearchOption.AllDirectories).Count(delegate(string f)
                    {
                        string n = Path.GetFileName(f);
                        return !string.Equals(n, "MANIFEST.sha256", StringComparison.OrdinalIgnoreCase) &&
                               !string.Equals(n, "README.txt", StringComparison.OrdinalIgnoreCase);
                    }) + 1;
                }
                catch { expected = 1; }
                meta["manifest_entries"] = expected;
                SessionStore.WriteReadme(sessionDir, meta);
                SessionStore.AtomicWrite(Path.Combine(sessionDir, "session.json"), MiniJson.Serialize(meta));
                SessionStore.WriteManifest(sessionDir);
                lastSummary = new Dictionary<string, object>(meta);
            }
            catch { }
        }

        private void CleanupChildProcesses()
        {
            try { if (recorderProc != null) recorderProc.Stop(1500); } catch { }
            try { if (psProc != null) psProc.Stop(1500); } catch { }
            recorderProc = null;
            psProc = null;
        }

        private void MonitorLoop()
        {
            while (monitorRun)
            {
                try { PollOnce(); } catch { }
                try { Thread.Sleep(200); } catch { break; }
            }
        }

        private void PollOnce()
        {
            lock (sync)
            {
                if (monitor == null) return;
                DateTime nowUtc = DateTime.UtcNow;
                monitor.Poll(nowUtc);
                foreach (LogEntry e in monitor.DrainPending()) EnqueueEntry(e);
                if (monitor.ConnectionsStarted > lastConnStarted)
                {
                    for (int i = lastConnStarted + 1; i <= monitor.ConnectionsStarted; i++)
                    {
                        SessionStore.AppendEvent(sessionEventsPath, "Connection #" + i + " established target=" + monitor.LastConnectionTarget + " peer=" + monitor.LastConnectionPeer);
                        if (meta.ContainsKey("connection_boundaries"))
                        {
                            var list = meta["connection_boundaries"] as List<object>;
                            if (list != null)
                            {
                                var ev = new Dictionary<string, object>();
                                ev["time"] = SessionStore.Iso(nowUtc);
                                ev["event"] = "client_connected";
                                ev["connection"] = i;
                                ev["target"] = monitor.LastConnectionTarget;
                                ev["peer"] = monitor.LastConnectionPeer;
                                list.Add(ev);
                            }
                        }
                    }
                    lastConnStarted = monitor.ConnectionsStarted;
                }
                if (monitor.ConnectionsClosed > lastConnClosed)
                {
                    for (int i = lastConnClosed + 1; i <= monitor.ConnectionsClosed; i++)
                    {
                        SessionStore.AppendEvent(sessionEventsPath, "Connection boundary: client disconnected (#" + i + ")");
                        if (meta.ContainsKey("connection_boundaries"))
                        {
                            var list = meta["connection_boundaries"] as List<object>;
                            if (list != null)
                            {
                                var ev = new Dictionary<string, object>();
                                ev["time"] = SessionStore.Iso(nowUtc);
                                ev["event"] = "client_disconnected";
                                ev["connection"] = i;
                                list.Add(ev);
                            }
                        }
                    }
                    lastConnClosed = monitor.ConnectionsClosed;
                }
                if (monitor.PauseMarkers.Count > lastPauseMarkers)
                {
                    for (int i = lastPauseMarkers; i < monitor.PauseMarkers.Count; i++)
                    {
                        PauseMarker pm = monitor.PauseMarkers[i];
                        SessionStore.AppendEvent(sessionEventsPath, "Capture marker " + (pm.Kind == "paused" ? "recorder_paused" : "recorder_resumed") + " t_ms=" + pm.Tms);
                    }
                    lastPauseMarkers = monitor.PauseMarkers.Count;
                }
                if (sessionDir.Length > 0 && !finalizing)
                {
                    if (state == RecorderState.Error || state == RecorderState.Completed || state == RecorderState.NoGameplayCaptured ||
                        state == RecorderState.PartialCapture || state == RecorderState.Idle) { }
                    else if (recorderProc != null && recorderProc.HasExited)
                    {
                        AddUi("error", "SYS", "Recorder process exited unexpectedly. Existing capture data will be preserved and finalized as interrupted.");
                        SessionStore.AppendEvent(sessionEventsPath, "Recorder process exited unexpectedly");
                        StartInterruptedFinalize("Recorder process exited unexpectedly");
                        return;
                    }
                    else if (psProc != null && psProc.HasExited)
                    {
                        AddUi("error", "SYS", "Local private server process exited unexpectedly. Recording will be finalized as interrupted.");
                        SessionStore.AppendEvent(sessionEventsPath, "Private server process exited unexpectedly");
                        StartInterruptedFinalize("Private server process exited unexpectedly");
                        return;
                    }
                    else
                    {
                        UpdateLiveState(nowUtc);
                        double elapsed = (nowUtc - startedUtc).TotalSeconds;
                        if (!startupWarned && elapsed >= cfg.StartupWarnSeconds && state == RecorderState.WaitingForGameConnection)
                        {
                            startupWarned = true;
                            sessionWarnings++;
                            string msg = "Still waiting for game connection after " + (int)elapsed +
                                " seconds. Recorder and local HTTP directory started successfully, but no game traffic has arrived. Start the game after clicking Record; if it was already running, restart or log in again so it connects through the recorder.";
                            AddUi("warning", "SYS", msg);
                            SessionStore.AppendEvent(sessionEventsPath, "Startup timeout warning: no game connection yet");
                        }
                        if (!noEventsWarned && elapsed >= cfg.StartupWarnSeconds && monitor.HasEstablishedClientToPort(cfg.RecorderPort) &&
                            monitor.Outgoing == 0 && monitor.Incoming == 0)
                        {
                            noEventsWarned = true;
                            sessionWarnings++;
                            string msg = "A game client is connected, but no application events have been captured after " + (int)elapsed +
                                " seconds. Verify the client is using the recording patch and that login completed; otherwise stop and inspect logs.";
                            AddUi("warning", "SYS", msg);
                            SessionStore.AppendEvent(sessionEventsPath, "Startup warning: client connected but no application events");
                        }
                        if ((nowUtc - lastMetaSaveUtc).TotalSeconds >= 2)
                        {
                            lastMetaSaveUtc = nowUtc;
                            SaveMetaStatus(StateToJson(state), false, lastError);
                        }
                    }
                }
            }
        }

        private void EnqueueEntry(LogEntry e)
        {
            lock (uiLogLock)
            {
                uiLog.Enqueue(e);
                while (uiLog.Count > 12000) uiLog.Dequeue();
            }
        }

        private void UpdateLiveState(DateTime nowUtc)
        {
            bool connected = monitor.HasEstablishedClientToPort(cfg.RecorderPort);
            if (paused)
            {
                state = RecorderState.Paused;
                stateText = "Paused";
                healthText = monitor.PauseMarkers.Count > 0 ? "Paused: persistence stopped, forwarding active" : "Pausing: flushing capture";
                connectionText = connected ? "Game client connected (forwarding continues while paused)" : "Recorder listening; game client not connected";
                return;
            }
            if (connected)
            {
                double idle = (nowUtc - monitor.LastGrowthUtc).TotalSeconds;
                bool hasCapture = monitor.Captures.Count > 0;
                if (!hasCapture)
                {
                    state = RecorderState.Recording;
                    stateText = "Recording";
                    healthText = "Verifying capture";
                    connectionText = "Game client connected; waiting for capture file";
                }
                else if (monitor.Outgoing > 0 && monitor.Incoming > 0)
                {
                    if (idle > cfg.StallSeconds)
                    {
                        state = RecorderState.CaptureStalled;
                        stateText = "Capture stalled";
                        healthText = "No capture growth for " + (int)idle + "s";
                        connectionText = "Game client connected; capture stalled";
                        if (!stallWarned)
                        {
                            stallWarned = true;
                            AddUi("warning", "SYS", "Capture stalled: no new capture data for " + (int)idle + " seconds while the client connection is active.");
                            SessionStore.AppendEvent(sessionEventsPath, "Capture stalled warning");
                        }
                    }
                    else
                    {
                        state = RecorderState.Recording;
                        stateText = "Recording";
                        healthText = "Capture healthy";
                        connectionText = "Game client connected; capturing";
                        if (!initialCaptureHealthyLogged)
                        {
                            initialCaptureHealthyLogged = true;
                            stallWarned = false;
                            AddUi("success", "SYS", "Recording healthy: bidirectional application events verified (" + monitor.Outgoing + " outgoing, " + monitor.Incoming + " incoming).");
                            SessionStore.AppendEvent(sessionEventsPath, "Capture healthy verified");
                        }
                    }
                }
                else
                {
                    state = RecorderState.Recording;
                    stateText = "Recording";
                    healthText = "Waiting for first events";
                    connectionText = "Game client connected; capture file open";
                }
            }
            else if (!monitor.HasSeenConnection)
            {
                state = RecorderState.WaitingForGameConnection;
                stateText = "Waiting for game connection";
                healthText = "Recorder ready; no game traffic yet";
                connectionText = "Recorder listening on port " + cfg.RecorderPort + "; waiting for client";
            }
            else
            {
                state = RecorderState.Reconnecting;
                stateText = "Reconnecting";
                healthText = "Client disconnected; recording preserved";
                connectionText = "Recorder listening on port " + cfg.RecorderPort + "; waiting for reconnect or client restart";
            }
        }

        private static string StateToJson(RecorderState s)
        {
            switch (s)
            {
                case RecorderState.Preparing: return "preparing";
                case RecorderState.WaitingForGameConnection: return "waiting_for_game_connection";
                case RecorderState.Recording: return "recording";
                case RecorderState.Paused: return "paused";
                case RecorderState.Reconnecting: return "reconnecting";
                case RecorderState.CaptureStalled: return "capture_stalled";
                case RecorderState.Finalizing: return "finalizing";
                case RecorderState.Completed: return "completed";
                case RecorderState.NoGameplayCaptured: return "no_gameplay_captured";
                case RecorderState.PartialCapture: return "partial_capture";
                case RecorderState.Error: return "error";
                default: return "idle";
            }
        }

        public bool PauseSession(out string error)
        {
            error = "";
            lock (sync)
            {
                if (state != RecorderState.Recording && state != RecorderState.CaptureStalled && state != RecorderState.Reconnecting && state != RecorderState.WaitingForGameConnection)
                {
                    error = "Recording is not active.";
                    return false;
                }
                if (paused) return true;
                try { SessionStore.AtomicWrite(controlPath, "PAUSE\n"); }
                catch (Exception ex) { error = "Could not write pause control: " + ex.Message; AddUi("error", "SYS", error); return false; }
                paused = true;
                pausedStartedUtc = DateTime.UtcNow;
                state = RecorderState.Paused;
                stateText = "Paused";
                healthText = "Pausing: flushing capture";
                meta["paused_at_stop"] = false;
                AddUi("warning", "SYS", "Pause requested. The recorder flushes pending capture data and stops persisting capture events while network forwarding and the game connection continue. Gameplay during this pause may not be available in the final recording.");
                SessionStore.AppendEvent(sessionEventsPath, "User requested pause");
                return true;
            }
        }

        public bool ResumeSession(out string error)
        {
            error = "";
            lock (sync)
            {
                if (state != RecorderState.Paused)
                {
                    error = "Recording is not paused.";
                    return false;
                }
                try { SessionStore.AtomicWrite(controlPath, "RUN\n"); }
                catch (Exception ex) { error = "Could not write resume control: " + ex.Message; AddUi("error", "SYS", error); return false; }
                if (pausedStartedUtc != DateTime.MinValue)
                {
                    accumulatedPaused += DateTime.UtcNow - pausedStartedUtc;
                    pausedStartedUtc = DateTime.MinValue;
                }
                paused = false;
                state = RecorderState.Recording;
                stateText = "Recording";
                healthText = "Resumed; restoring capture health";
                AddUi("success", "SYS", "Resume requested. Recording continues in the same session; chronological ordering resumes after the recorded pause gap.");
                SessionStore.AppendEvent(sessionEventsPath, "User requested resume");
                return true;
            }
        }

        private void StartInterruptedFinalize(string reason)
        {
            if (finalizing) return;
            finalizing = true;
            state = RecorderState.Finalizing;
            stateText = "Finalizing";
            healthText = "Recording interrupted; preserving captured data";
            monitorRun = false;
            try { ThreadPool.QueueUserWorkItem(delegate { FinalizeSessionInternal("interrupted", true, reason); }); }
            catch { }
        }

        public Dictionary<string, object> StopSession()
        {
            lock (sync)
            {
                if (sessionDir.Length == 0 || state == RecorderState.Idle || !IsActive)
                {
                    return lastSummary;
                }
                if (finalizing)
                {
                    return lastSummary;
                }
                finalizing = true;
                state = RecorderState.Finalizing;
                stateText = "Finalizing";
                healthText = "Finalizing recording session";
                bool wasPaused = paused;
                if (wasPaused)
                {
                    if (pausedStartedUtc != DateTime.MinValue)
                    {
                        accumulatedPaused += DateTime.UtcNow - pausedStartedUtc;
                        pausedStartedUtc = DateTime.MinValue;
                    }
                    meta["paused_at_stop"] = true;
                }
                AddUi("info", "SYS", "Finalizing recording session...");
                SessionStore.AppendEvent(sessionEventsPath, "User requested stop");
                monitorRun = false;
                FinalizeSessionInternal("completed", true, "");
                return lastSummary;
            }
        }

        private void FinalizeSessionInternal(string finalKind, bool stopProcesses, string interruptionReason)
        {
            try
            {
                if (monitor == null && sessionDir.Length == 0) { state = RecorderState.Idle; finalizing = false; return; }
                // Stop recorder first so no more capture or connection writes occur.
                try { if (recorderProc != null) { if (!recorderProc.HasExited) AddUi("info", "SYS", "Stopping recorder backend (this closes the local gate and may disconnect the game client)."); recorderProc.Stop(2000); } } catch { }
                try { if (psProc != null) psProc.Stop(1500); } catch { }
                DateTime nowUtc = DateTime.UtcNow;
                endedUtc = nowUtc;
                if (monitor != null)
                {
                    try { monitor.Poll(nowUtc); } catch { }
                    foreach (LogEntry e in monitor.DrainPending()) EnqueueEntry(e);
                }
                // Copy server/recorder logs and any new/changed raw logs created during this session.
                CopySessionOutputs();
                // Try optional decoder to preserve observed decoded events alongside raw logs.
                List<string> decoded = RunDecoder();
                bool interrupted = finalKind != "completed";
                long outCount = monitor != null ? monitor.Outgoing : 0;
                long inCount = monitor != null ? monitor.Incoming : 0;
                long captureBytes = monitor != null ? monitor.TotalCaptureSize : 0;
                bool connected = monitor != null && monitor.HasSeenConnection;
                bool anyTraffic = outCount > 0 || inCount > 0;
                bool hasBoth = outCount > 0 && inCount > 0 && captureBytes > 0;
                string captureStatus = hasBoth ? "verified" : (anyTraffic ? "partial" : "empty");
                string statusJson;
                string finalizationStatus;
                if (interrupted)
                {
                    statusJson = "interrupted";
                    finalizationStatus = finalKind == "error" ? "failed" : "interrupted";
                }
                else if (hasBoth)
                {
                    statusJson = "completed";
                    finalizationStatus = "finalized";
                }
                else if (!anyTraffic)
                {
                    statusJson = "no_gameplay_captured";
                    finalizationStatus = "finalized";
                }
                else
                {
                    statusJson = "partial_capture";
                    finalizationStatus = "finalized";
                }
                bool gameplayCaptured = hasBoth;
                bool complete = hasBoth && !interrupted;
                string diagnosis = "";
                if (!hasBoth && !interrupted)
                {
                    if (!connected)
                        diagnosis = "No gameplay captured: no game client connected to the recorder during this session. Start the game after clicking Record; if it was already running, restart or log in again so it connects through the recorder.";
                    else if (!anyTraffic)
                        diagnosis = "No gameplay captured: a game client connected, but no application events were recorded. Check the client recording patch, client version and login step. Raw logs were preserved for diagnostics.";
                    else
                        diagnosis = "Partial capture: only one direction of application traffic was observed (outgoing " + outCount + ", incoming " + inCount + "). Session files were finalized, but gameplay recording is not verified as complete.";
                }
                else if (interrupted)
                {
                    diagnosis = "Recording interrupted: " + (string.IsNullOrEmpty(interruptionReason) ? "backend process or application stopped unexpectedly." : interruptionReason);
                }
                TimeSpan total = endedUtc - startedUtc;
                TimeSpan active = total - accumulatedPaused;
                if (active < TimeSpan.Zero) active = TimeSpan.Zero;
                meta["status"] = statusJson;
                meta["finalization_status"] = finalizationStatus;
                meta["capture_status"] = captureStatus;
                meta["gameplay_captured"] = gameplayCaptured;
                meta["game_connection_established"] = connected;
                meta["recorder_started"] = recorderStarted;
                meta["preflight_passed"] = preflightPassed;
                meta["recorder_ready_verified"] = recorderReadyVerified;
                meta["capture_bytes"] = captureBytes;
                meta["diagnosis"] = diagnosis;
                meta["warnings"] = sessionWarnings;
                meta["interrupted"] = interrupted;
                meta["interruption_reason"] = interruptionReason ?? "";
                meta["ended_at"] = SessionStore.Iso(endedUtc);
                meta["duration_ms"] = (long)total.TotalMilliseconds;
                meta["active_duration_ms"] = (long)active.TotalMilliseconds;
                meta["pause_markers"] = PauseMarkerList();
                meta["pause_count"] = monitor != null ? monitor.PauseMarkers.Count : 0;
                meta["incoming_events"] = inCount;
                meta["outgoing_events"] = outCount;
                meta["connection_boundaries"] = meta.ContainsKey("connection_boundaries") ? meta["connection_boundaries"] : new List<object>();
                meta["capture_files"] = CaptureFileList();
                meta["decoded_files"] = decoded;
                meta["capture_complete"] = complete;
                meta["requested_stop"] = stopProcesses;
                meta["ended_cleanly"] = finalKind == "completed";
                SessionStore.AppendEvent(sessionEventsPath, "Finalized status=" + statusJson + " finalization=" + finalizationStatus +
                    " capture=" + captureStatus + " gameplay_captured=" + gameplayCaptured + " connected=" + connected);
                bool markedVerified = false;
                string markedVersion = "";
                if (finalKind == "completed" && statusJson == "completed" && hasBoth && cfg.Environment == "official")
                {
                    try
                    {
                        markedVersion = DetectClientVersion();
                        if (markedVersion.Length > 0 && markedVersion != "unknown")
                            markedVerified = ClientCompatibility.MarkRecordingVerified(cfg, markedVersion, sessionId);
                    }
                    catch { }
                }
                meta["compatibility_version_marked_verified"] = markedVerified ? markedVersion : "";
                int expectedEntries = 0;
                try
                {
                    expectedEntries = Directory.GetFiles(sessionDir, "*", SearchOption.AllDirectories)
                        .Count(delegate(string f)
                        {
                            string n = Path.GetFileName(f);
                            return !string.Equals(n, "MANIFEST.sha256", StringComparison.OrdinalIgnoreCase) &&
                                   !string.Equals(n, "README.txt", StringComparison.OrdinalIgnoreCase);
                        }) + 1;
                }
                catch { expectedEntries = 1; }
                meta["manifest_entries"] = expectedEntries;
                SessionStore.WriteReadme(sessionDir, meta);
                SessionStore.AtomicWrite(Path.Combine(sessionDir, "session.json"), MiniJson.Serialize(meta));
                List<string> manifest = SessionStore.WriteManifest(sessionDir);
                meta["manifest_entries"] = manifest.Count;
                latestCompletedId = statusJson == "completed" ? sessionId : latestCompletedId;
                lastSummary = new Dictionary<string, object>(meta);
                lastSummary["zip_path"] = "";
                lastSummary["session_dir"] = sessionDir;
                if (finalKind == "completed")
                {
                    string counts = SessionStore.HumanDuration(total) + ", " + SessionStore.HumanBytes(captureBytes) + ", outgoing " + outCount + ", incoming " + inCount;
                    if (hasBoth)
                    {
                        state = RecorderState.Completed;
                        stateText = "Completed";
                        healthText = "Recording completed and verified";
                        connectionText = "Recorder stopped";
                        AddUi("success", "SYS", "Recording finalized and verified: " + sessionId + " (" + counts + "). Files and manifest saved in " + sessionDir);
                        if (markedVerified)
                            AddUi("success", "SYS", "Official client version " + markedVersion + " marked verified for recording in version-specific compatibility metadata based on this captured session.");
                    }
                    else if (!anyTraffic)
                    {
                        state = RecorderState.NoGameplayCaptured;
                        stateText = "No gameplay captured";
                        healthText = "Session finalized; no gameplay captured";
                        connectionText = connected ? "Client connected, no application events captured" : "No game client connected";
                        AddUi("warning", "SYS", "Session finalized, but NO gameplay was captured. " + diagnosis + " Empty session logs were preserved in " + sessionDir);
                    }
                    else
                    {
                        state = RecorderState.PartialCapture;
                        stateText = "Partial capture";
                        healthText = "Session finalized; partial traffic captured";
                        connectionText = "Recorder stopped";
                        AddUi("warning", "SYS", "Session finalized as partial capture. " + diagnosis + " Logs were preserved in " + sessionDir);
                    }
                }
                else
                {
                    state = RecorderState.Error;
                    stateText = "Error";
                    lastError = string.IsNullOrEmpty(interruptionReason) ? "Recording interrupted" : interruptionReason;
                    healthText = "Recording interrupted; data preserved";
                    connectionText = "Recorder stopped";
                    AddUi("error", "SYS", "Recording interrupted: " + lastError + ". Existing data was preserved and finalized in " + sessionDir);
                }
                foreach (string s in decoded) AddUi("info", "SYS", "Decoded timeline saved: " + s);
            }
            catch (Exception ex)
            {
                lastError = "Finalization error: " + ex.Message;
                AddUi("error", "SYS", lastError);
                state = RecorderState.Error;
                stateText = "Error";
            }
            finally
            {
                finalizing = false;
                monitor = null;
                recorderProc = null;
                psProc = null;
                monitorRun = false;
            }
        }

        private List<object> PauseMarkerList()
        {
            var list = new List<object>();
            if (monitor != null)
            {
                foreach (PauseMarker pm in monitor.PauseMarkers)
                {
                    var d = new Dictionary<string, object>();
                    d["kind"] = pm.Kind;
                    d["wall_time_utc"] = SessionStore.Iso(pm.WallTimeUtc);
                    d["t_ms"] = pm.Tms;
                    d["file"] = Path.GetFileName(pm.File);
                    list.Add(d);
                }
            }
            return list;
        }

        private List<object> CaptureFileList()
        {
            var list = new List<object>();
            if (monitor != null)
            {
                foreach (var kv in monitor.Captures)
                {
                    var c = kv.Value;
                    var d = new Dictionary<string, object>();
                    d["path"] = c.Path;
                    d["name"] = Path.GetFileName(c.Path);
                    d["c2s"] = c.C2S;
                    d["s2c"] = c.S2C;
                    d["size"] = c.Size;
                    list.Add(d);
                }
            }
            return list;
        }

        private void CopySessionOutputs()
        {
            try
            {
                string dataLogs = Path.Combine(cfg.DataDir, "logs");
                if (Directory.Exists(dataLogs))
                {
                    var baseline = new HashSet<string>(baselineLogs, StringComparer.OrdinalIgnoreCase);
                    string destDir = Path.Combine(sessionDir, "server");
                    foreach (string src in Directory.GetFiles(dataLogs))
                    {
                        string name = Path.GetFileName(src);
                        bool interesting = name.StartsWith("mitm-", StringComparison.OrdinalIgnoreCase) ||
                                           name.StartsWith("udp-", StringComparison.OrdinalIgnoreCase) ||
                                           name.StartsWith("gate-", StringComparison.OrdinalIgnoreCase) ||
                                           name.StartsWith("hs-", StringComparison.OrdinalIgnoreCase) ||
                                           string.Equals(name, "data.log", StringComparison.OrdinalIgnoreCase) ||
                                           string.Equals(name, "app.log", StringComparison.OrdinalIgnoreCase);
                        if (!interesting) continue;
                        bool isNew = !baseline.Contains(name);
                        bool modified = false;
                        try { modified = File.GetLastWriteTimeUtc(src) >= startedUtc.AddSeconds(-2); } catch { }
                        if (!isNew && !modified) continue;
                        SessionStore.CopyShared(src, Path.Combine(destDir, name));
                    }
                }
                if (!string.IsNullOrEmpty(cfg.ActiveSavedDir) && Directory.Exists(cfg.ActiveSavedDir))
                {
                    string logs = Path.Combine(cfg.ActiveSavedDir, "Logs");
                    if (Directory.Exists(logs))
                    {
                        string destLogs = Path.Combine(sessionDir, "client");
                        foreach (string src in Directory.GetFiles(logs))
                        {
                            string name = Path.GetFileName(src);
                            if (IsClientLogFile(name, cfg.ActiveSavedDir))
                            {
                                SessionStore.CopyShared(src, Path.Combine(destLogs, name));
                            }
                        }
                    }
                }
            }
            catch (Exception ex)
            {
                AddUi("warning", "SYS", "Could not copy all session logs: " + ex.Message);
            }
        }

        private string DetectClientVersion()
        {
            try
            {
                string source;
                string detected = ClientCompatibility.DetectInstalledVersion(cfg.SavedDir, out source);
                if (detected.Length > 0) return detected;
                if (!string.IsNullOrEmpty(cfg.SavedDir))
                {
                    string log = Path.Combine(cfg.SavedDir, "Logs", ClientLogFileName(cfg.SavedDir));
                    if (File.Exists(log))
                    {
                        try
                        {
                            using (var fs = new FileStream(log, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                            using (var sr = new StreamReader(fs, Encoding.UTF8))
                            {
                                for (int i = 0; i < 80 && !sr.EndOfStream; i++)
                                {
                                    string line = sr.ReadLine() ?? "";
                                    var m = Regex.Match(line, @"(?:version|Version|Build)[^0-9]*(\d+\.\d+\.\d+(?:\.\d+)?)");
                                    if (m.Success) return m.Groups[1].Value;
                                }
                            }
                        }
                        catch { }
                    }
                }
            }
            catch { }
            return "unknown";
        }

        private string DetectServerCommit()
        {
            try
            {
                var psi = new ProcessStartInfo("git", "-C \"" + cfg.RepoRoot + "\" rev-parse --short HEAD");
                psi.UseShellExecute = false;
                psi.CreateNoWindow = true;
                psi.WorkingDirectory = cfg.RepoRoot;
                psi.RedirectStandardOutput = true;
                psi.RedirectStandardError = true;
                using (var p = Process.Start(psi))
                {
                    string o = p.StandardOutput.ReadToEnd().Trim();
                    p.WaitForExit(3000);
                    if (o.Length > 0 && !o.Contains(" ")) return o;
                }
            }
            catch { }
            return "unknown";
        }

        private List<string> RunDecoder()
        {
            var outputs = new List<string>();
            if (!cfg.RunDecoder) return outputs;
            try
            {
                string analyzer = Path.Combine(cfg.RepoRoot, "tools", "capture", "analyze_capture.py");
                if (!File.Exists(analyzer)) return outputs;
                string destServer = Path.Combine(sessionDir, "server");
                var logs = new List<string>();
                if (Directory.Exists(destServer))
                {
                    foreach (string f in Directory.GetFiles(destServer, "mitm-*.log").OrderBy(x => x)) logs.Add(f);
                }
                if (logs.Count == 0) return outputs;
                string decodedDir = Path.Combine(sessionDir, "decoded");
                Directory.CreateDirectory(decodedDir);
                var psi = new ProcessStartInfo(cfg.PythonExe, "\"" + analyzer + "\" " + string.Join(" ", logs.Select(x => "\"" + x + "\"").ToArray()));
                psi.WorkingDirectory = cfg.RepoRoot;
                psi.UseShellExecute = false;
                psi.CreateNoWindow = true;
                psi.RedirectStandardOutput = true;
                psi.RedirectStandardError = true;
                psi.EnvironmentVariables["TINSLEY_CAPTURES_DIR"] = decodedDir;
                string projectName = ClientProjectName(cfg.ActiveSavedDir);
                string protos = projectName.Length > 0
                    ? Path.Combine(cfg.RepoRoot, "recon", "project_extract", projectName, "Content", "Proto")
                    : "";
                string msgid = Path.Combine(cfg.RepoRoot, "recon", "scripts_src", "ProtoMsgId.lua");
                if (Directory.Exists(protos)) psi.EnvironmentVariables["TINSLEY_PROTOS_DIR"] = protos;
                if (File.Exists(msgid)) psi.EnvironmentVariables["TINSLEY_MSGID_FILE"] = msgid;
                using (var p = Process.Start(psi))
                {
                    var outSb = new StringBuilder();
                    var errSb = new StringBuilder();
                    Thread t1 = new Thread(delegate() { try { outSb.Append(p.StandardOutput.ReadToEnd()); } catch { } });
                    Thread t2 = new Thread(delegate() { try { errSb.Append(p.StandardError.ReadToEnd()); } catch { } });
                    t1.IsBackground = true; t2.IsBackground = true; t1.Start(); t2.Start();
                    if (!p.WaitForExit(60000))
                    {
                        try { p.Kill(); } catch { }
                        AddUi("warning", "SYS", "Decoder timed out; raw capture is preserved.");
                        return outputs;
                    }
                    t1.Join(1000); t2.Join(1000);
                    try
                    {
                        File.WriteAllText(Path.Combine(decodedDir, "decoder.log"),
                            "Command: " + psi.FileName + " " + psi.Arguments + "\r\n" + outSb + "\r\n" + errSb, new UTF8Encoding(false));
                    }
                    catch { }
                    if (p.ExitCode == 0)
                    {
                        foreach (string f in Directory.GetFiles(decodedDir, "*.timeline.*").OrderBy(x => x))
                            outputs.Add(Path.GetFileName(f));
                    }
                    else
                    {
                        AddUi("warning", "SYS", "Decoder did not complete successfully; raw capture is preserved (see decoded/decoder.log).");
                    }
                }
            }
            catch (Exception ex)
            {
                AddUi("warning", "SYS", "Optional decoder unavailable: " + ex.Message);
            }
            return outputs;
        }

        private Dictionary<string, object> BuildMeta(string status, bool interrupted, string reason)
        {
            var d = new Dictionary<string, object>();
            d["id"] = sessionId;
            d["environment"] = cfg.Environment;
            d["environment_label"] = environmentLabel;
            d["status"] = status;
            d["finalization_status"] = "pending";
            d["capture_status"] = "not_started";
            d["gameplay_captured"] = false;
            d["game_connection_established"] = false;
            d["recorder_started"] = false;
            d["preflight_passed"] = false;
            d["recorder_ready_verified"] = false;
            d["capture_bytes"] = 0;
            d["diagnosis"] = "";
            d["error"] = "";
            d["profile_environment"] = cfg.Environment;
            d["saved_dir"] = cfg.ActiveSavedDir;
            d["official_manifest"] = cfg.Environment == "official" ? cfg.OfficialManifest : "";
            d["interrupted"] = interrupted;
            d["interruption_reason"] = reason ?? "";
            d["started_at"] = SessionStore.Iso(startedUtc);
            d["started_at_local"] = startedUtc.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture);
            d["ended_at"] = endedUtc == DateTime.MinValue ? "" : SessionStore.Iso(endedUtc);
            d["duration_ms"] = endedUtc == DateTime.MinValue ? 0 : (long)(endedUtc - startedUtc).TotalMilliseconds;
            d["active_duration_ms"] = 0;
            d["incoming_events"] = 0;
            d["outgoing_events"] = 0;
            d["capture_complete"] = false;
            d["recorder_target"] = recorderTarget;
            d["repo_root"] = cfg.RepoRoot;
            d["session_dir"] = sessionDir;
            d["server_exe"] = cfg.ServerExe;
            d["recorder_pid"] = 0;
            d["ps_server_pid"] = 0;
            d["ps_reused"] = false;
            d["ports"] = PortDict();
            d["app_version"] = AppVersion;
            d["client_version"] = DetectClientVersion();
            d["server_commit"] = DetectServerCommit();
            d["baseline_logs"] = new List<object>(baselineLogs.Cast<object>());
            d["connection_boundaries"] = new List<object>();
            d["connection_target"] = recorderTarget;
            d["pause_markers"] = new List<object>();
            d["pause_count"] = 0;
            d["warnings"] = 0;
            d["errors"] = 0;
            d["decoded_files"] = new List<object>();
            d["manifest_entries"] = 0;
            d["paused_at_stop"] = false;
            return d;
        }

        private Dictionary<string, object> PortDict()
        {
            var p = new Dictionary<string, object>();
            p["http"] = cfg.PsHttpPort;
            p["internal_gate"] = cfg.Environment == "private" ? (object)cfg.PsGatePort : 0;
            p["recorder_gate"] = cfg.RecorderPort;
            p["recorder_http"] = cfg.Environment == "private" ? (object)cfg.RecorderHttpPort : 0;
            return p;
        }

        private void SaveMeta()
        {
            if (sessionDir.Length == 0) return;
            try { SessionStore.AtomicWrite(Path.Combine(sessionDir, "session.json"), MiniJson.Serialize(meta)); } catch { }
        }

        private void SaveMetaStatus(string status, bool interrupted, string reason)
        {
            if (sessionDir.Length == 0) return;
            try
            {
                meta["status"] = status;
                meta["interrupted"] = interrupted;
                meta["interruption_reason"] = reason ?? "";
                meta["incoming_events"] = monitor != null ? monitor.Incoming : 0;
                meta["outgoing_events"] = monitor != null ? monitor.Outgoing : 0;
                meta["active_duration_ms"] = monitor != null && monitor.ActiveSpanMs > 0 ? monitor.ActiveSpanMs : MiniJson.Long(meta, "active_duration_ms");
                meta["last_app_event_t_ms"] = monitor != null ? monitor.LastFrameEpochMs : MiniJson.Long(meta, "last_app_event_t_ms");
                meta["last_meta_save_utc"] = SessionStore.Iso(DateTime.UtcNow);
                meta["capture_bytes"] = monitor != null ? monitor.TotalCaptureSize : 0;
                meta["recorder_started"] = recorderStarted;
                meta["preflight_passed"] = preflightPassed;
                meta["recorder_ready_verified"] = recorderReadyVerified;
                meta["game_connection_established"] = monitor != null && monitor.HasSeenConnection;
                meta["gameplay_captured"] = monitor != null && monitor.Outgoing > 0 && monitor.Incoming > 0;
                meta["started_at"] = SessionStore.Iso(startedUtc);
                meta["started_at_local"] = startedUtc.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture);
                meta["recorder_target"] = recorderTarget;
                meta["session_dir"] = sessionDir;
                meta["recorder_pid"] = recorderProc != null ? (object)recorderProc.Pid : meta.ContainsKey("recorder_pid") ? meta["recorder_pid"] : 0;
                meta["ps_server_pid"] = psProc != null ? (object)psProc.Pid : meta.ContainsKey("ps_server_pid") ? meta["ps_server_pid"] : 0;
                SaveMeta();
            }
            catch { }
        }

        public void RecoverInterruptedSessions()
        {
            recoveredSessions.Clear();
            try
            {
                if (!Directory.Exists(cfg.RecordingsRoot)) return;
                foreach (string envDir in Directory.GetDirectories(cfg.RecordingsRoot))
                {
                    string env = Path.GetFileName(envDir);
                    if (env != "official" && env != "private") continue;
                    foreach (string sdir in Directory.GetDirectories(envDir))
                    {
                        string metaPath = Path.Combine(sdir, "session.json");
                        if (!File.Exists(metaPath)) continue;
                        Dictionary<string, object> d;
                        try { d = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(metaPath, Encoding.UTF8))); }
                        catch { continue; }
                        string status = MiniJson.Str(d, "status");
                        bool finished = status == "completed" || status == "interrupted" || status == "no_gameplay_captured" ||
                                        status == "partial_capture" || status == "error";
                        if (finished) continue;
                        // A previous app run did not finalize this session.
                        long recPid = MiniJson.Long(d, "recorder_pid");
                        long psPid = MiniJson.Long(d, "ps_server_pid");
                        StopOwnedPid(recPid, d);
                        StopOwnedPid(psPid, d);
                        // Copy new logs using the baseline stored in metadata.
                        var baseline = new List<string>();
                        var bl = MiniJson.AsList(d.ContainsKey("baseline_logs") ? d["baseline_logs"] : null);
                        foreach (object o in bl) baseline.Add(Convert.ToString(o, CultureInfo.InvariantCulture));
                        string savedForSession = MiniJson.Str(d, "saved_dir");
                        if (string.IsNullOrEmpty(savedForSession)) savedForSession = cfg.ActiveSavedDir;
                        CopyRecoveryOutputs(d, sdir, baseline, savedForSession);
                        DateTime started = SessionStore.ParseIso(MiniJson.Str(d, "started_at"));
                        DateTime ended = DateTime.UtcNow;
                        if (started == DateTime.MinValue) started = ended;
                        long outCount = MiniJson.Long(d, "outgoing_events");
                        long inCount = MiniJson.Long(d, "incoming_events");
                        long recFirst, recLast, recMaxGap, recApps, recC2S, recS2C;
                        RecoverCaptureStats(sdir, out recFirst, out recLast, out recMaxGap, out recApps, out recC2S, out recS2C);
                        if (recApps > 0)
                        {
                            outCount = recC2S;
                            inCount = recS2C;
                            d["incoming_events"] = inCount;
                            d["outgoing_events"] = outCount;
                            d["recovered_app_events_from_raw"] = recApps;
                            d["recovered_first_app_event_ms"] = recFirst;
                            d["recovered_last_app_event_ms"] = recLast;
                            d["recovered_max_inter_event_gap_ms"] = recMaxGap;
                            d["recovered_capture_span_ms"] = recLast >= recFirst ? recLast - recFirst : 0;
                        }
                        bool anyTraffic = outCount > 0 || inCount > 0;
                        bool both = outCount > 0 && inCount > 0;
                        var bounds = MiniJson.AsList(d.ContainsKey("connection_boundaries") ? d["connection_boundaries"] : null);
                        d["status"] = "interrupted";
                        d["finalization_status"] = "interrupted";
                        d["capture_status"] = both ? "verified" : (anyTraffic ? "partial" : "empty");
                        d["gameplay_captured"] = both;
                        d["game_connection_established"] = bounds.Count > 0 || recApps > 0;
                        d["recorder_started"] = MiniJson.Long(d, "recorder_pid") > 0;
                        d["diagnosis"] = "Recording interrupted: application closed before the recording session was finalized";
                        d["interrupted"] = true;
                        d["interruption_reason"] = "Application closed before the recording session was finalized";
                        d["ended_at"] = SessionStore.Iso(ended);
                        d["duration_ms"] = Math.Max(0, (long)(ended - started).TotalMilliseconds);
                        long activeFromEvents = recApps > 0 && recLast >= recFirst ? recLast - recFirst : 0;
                        long existingActive = MiniJson.Long(d, "active_duration_ms");
                        d["active_duration_ms"] = Math.Max(existingActive, activeFromEvents);
                        d["capture_complete"] = false;
                        d["session_dir"] = sdir;
                        var metaObj = new Dictionary<string, object>(d);
                        int expected = 0;
                        try
                        {
                            expected = Directory.GetFiles(sdir, "*", SearchOption.AllDirectories)
                                .Count(delegate(string f)
                                {
                                    string n = Path.GetFileName(f);
                                    return !string.Equals(n, "MANIFEST.sha256", StringComparison.OrdinalIgnoreCase) &&
                                           !string.Equals(n, "README.txt", StringComparison.OrdinalIgnoreCase);
                                }) + 1;
                        }
                        catch { expected = 1; }
                        metaObj["manifest_entries"] = expected;
                        SessionStore.WriteReadme(sdir, metaObj);
                        SessionStore.AtomicWrite(metaPath, MiniJson.Serialize(metaObj));
                        List<string> manifest = SessionStore.WriteManifest(sdir);
                        recoveredSessions.Add(MiniJson.Str(metaObj, "id"));
                        AddUi("warning", "SYS", "Recovered interrupted session " + MiniJson.Str(metaObj, "id") + ": preserved captured files and wrote manifest.");
                    }
                }
            }
            catch (Exception ex)
            {
                AddUi("warning", "SYS", "Interrupted session recovery warning: " + ex.Message);
            }
        }

        private void StopOwnedPid(long pid, Dictionary<string, object> d)
        {
            if (pid <= 0) return;
            string exe = MiniJson.Str(d, "server_exe");
            try
            {
                using (var p = Process.GetProcessById((int)pid))
                {
                    string path = "";
                    try { path = Path.GetFullPath(p.MainModule.FileName); } catch { }
                    string expected = !string.IsNullOrEmpty(exe) ? Path.GetFullPath(exe) : Path.GetFullPath(cfg.ServerExe);
                    if (string.Equals(NormalizePath(path), NormalizePath(expected), StringComparison.OrdinalIgnoreCase) &&
                        p.ProcessName.IndexOf("tinsley-server", StringComparison.OrdinalIgnoreCase) >= 0)
                    {
                        try { p.Kill(); } catch { }
                        try { p.WaitForExit(2000); } catch { }
                    }
                }
            }
            catch { }
        }

        private static void RecoverCaptureStats(string sdir, out long firstMs, out long lastMs, out long maxGap, out long appEvents, out long c2s, out long s2c)
        {
            firstMs = -1; lastMs = -1; maxGap = 0; appEvents = 0; c2s = 0; s2c = 0;
            try
            {
                string serverDir = Path.Combine(sdir, "server");
                if (!Directory.Exists(serverDir)) return;
                foreach (string path in Directory.GetFiles(serverDir, "mitm-*.log"))
                {
                    long prev = -1;
                    try
                    {
                        using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                        using (var sr = new StreamReader(fs, Encoding.UTF8, true, 65536))
                        {
                            string line;
                            while ((line = sr.ReadLine()) != null)
                            {
                                if (line.Length == 0 || line[0] != '{') continue;
                                if (line.IndexOf("\"kind\":\"app\"", StringComparison.Ordinal) < 0) continue;
                                int ti = line.IndexOf("\"t_ms\":", StringComparison.Ordinal);
                                if (ti < 0) continue;
                                ti += 7;
                                int tj = ti;
                                while (tj < line.Length && (char.IsDigit(line[tj]) || line[tj] == '-')) tj++;
                                long tms;
                                if (!long.TryParse(line.Substring(ti, tj - ti), NumberStyles.Integer, CultureInfo.InvariantCulture, out tms)) continue;
                                appEvents++;
                                if (firstMs < 0 || tms < firstMs) firstMs = tms;
                                if (lastMs < 0 || tms > lastMs) lastMs = tms;
                                if (prev >= 0 && tms >= prev && tms - prev > maxGap) maxGap = tms - prev;
                                prev = tms;
                                if (line.IndexOf("\"dir\":\"c2s\"", StringComparison.OrdinalIgnoreCase) >= 0) c2s++;
                                else if (line.IndexOf("\"dir\":\"s2c\"", StringComparison.OrdinalIgnoreCase) >= 0) s2c++;
                            }
                        }
                    }
                    catch { }
                }
            }
            catch { }
        }

        private void CopyRecoveryOutputs(Dictionary<string, object> d, string sdir, List<string> baseline, string savedForSession)
        {
            try
            {
                string dataLogs = Path.Combine(cfg.DataDir, "logs");
                if (Directory.Exists(dataLogs))
                {
                    var baseSet = new HashSet<string>(baseline, StringComparer.OrdinalIgnoreCase);
                    string dest = Path.Combine(sdir, "server");
                    DateTime started = SessionStore.ParseIso(MiniJson.Str(d, "started_at"));
                    foreach (string src in Directory.GetFiles(dataLogs))
                    {
                        string name = Path.GetFileName(src);
                        bool interesting = name.StartsWith("mitm-", StringComparison.OrdinalIgnoreCase) ||
                                           name.StartsWith("udp-", StringComparison.OrdinalIgnoreCase) ||
                                           name.StartsWith("gate-", StringComparison.OrdinalIgnoreCase) ||
                                           name.StartsWith("hs-", StringComparison.OrdinalIgnoreCase) ||
                                           string.Equals(name, "data.log", StringComparison.OrdinalIgnoreCase) ||
                                           string.Equals(name, "app.log", StringComparison.OrdinalIgnoreCase);
                        if (!interesting) continue;
                        bool isNew = !baseSet.Contains(name);
                        bool modified = false;
                        try { modified = started != DateTime.MinValue && File.GetLastWriteTimeUtc(src) >= started.AddSeconds(-2); } catch { }
                        if (isNew || modified) SessionStore.CopyShared(src, Path.Combine(dest, name));
                    }
                }
                if (!string.IsNullOrEmpty(savedForSession) && Directory.Exists(savedForSession))
                {
                    string logs = Path.Combine(savedForSession, "Logs");
                    if (Directory.Exists(logs))
                    {
                        foreach (string src in Directory.GetFiles(logs))
                        {
                            string name = Path.GetFileName(src);
                            if (IsClientLogFile(name, savedForSession))
                                SessionStore.CopyShared(src, Path.Combine(sdir, "client", name));
                        }
                    }
                }
            }
            catch { }
        }

        public List<Dictionary<string, object>> GetHistory(bool refresh = false)
        {
            if (refresh || (DateTime.UtcNow - lastHistoryScanUtc).TotalSeconds > 2)
            {
                lastHistoryScanUtc = DateTime.UtcNow;
                cachedHistory = SessionStore.ListSessions(cfg.RecordingsRoot);
                latestCompletedId = "";
                foreach (var s in cachedHistory)
                {
                    if (EffectiveStatus(s) == "completed")
                    {
                        latestCompletedId = MiniJson.Str(s, "id");
                        break;
                    }
                }
            }
            return cachedHistory;
        }

        public EngineSnapshot GetSnapshot()
        {
            lock (sync)
            {
                var snap = new EngineSnapshot();
                snap.State = state;
                snap.StateText = stateText;
                snap.HealthText = healthText;
                snap.ConnectionText = connectionText;
                snap.SessionId = sessionId;
                snap.EnvironmentLabel = environmentLabel;
                snap.SessionDir = sessionDir;
                snap.ActiveCapturePath = monitor != null ? monitor.ActiveCapturePath : "";
                snap.LastError = lastError;
                snap.RecorderPid = meta.ContainsKey("recorder_pid") ? Convert.ToString(meta["recorder_pid"], CultureInfo.InvariantCulture) : "";
                snap.PsPid = meta.ContainsKey("ps_server_pid") ? Convert.ToString(meta["ps_server_pid"], CultureInfo.InvariantCulture) : "";
                snap.Incoming = monitor != null ? monitor.Incoming : 0;
                snap.Outgoing = monitor != null ? monitor.Outgoing : 0;
                snap.FileSize = monitor != null ? monitor.TotalCaptureSize : 0;
                snap.PauseMarkers = monitor != null ? monitor.PauseMarkers.Count : 0;
                DateTime now = DateTime.UtcNow;
                if (startedUtc != DateTime.MinValue)
                {
                    DateTime end = endedUtc != DateTime.MinValue ? endedUtc : now;
                    TimeSpan total = end - startedUtc;
                    snap.TotalElapsed = total < TimeSpan.Zero ? TimeSpan.Zero : total;
                    TimeSpan pausedSoFar = accumulatedPaused;
                    if (paused && pausedStartedUtc != DateTime.MinValue) pausedSoFar += now - pausedStartedUtc;
                    TimeSpan active = total - pausedSoFar;
                    snap.ActiveElapsed = active < TimeSpan.Zero ? TimeSpan.Zero : active;
                }
                try
                {
                    string root = Path.GetPathRoot(Path.GetFullPath(cfg.RecordingsRoot));
                    if (!string.IsNullOrEmpty(root))
                    {
                        var di = new DriveInfo(root);
                        if (di.IsReady) snap.FreeBytes = di.AvailableFreeSpace;
                    }
                }
                catch { }
                var hist = GetHistory(false);
                snap.SessionsInHistory = hist.Count;
                snap.LatestCompletedId = latestCompletedId;
                var adv = new StringBuilder();
                adv.AppendLine("Environment: " + cfg.EnvLabel + "  Target: " + recorderTarget);
                adv.AppendLine("Repo: " + cfg.RepoRoot);
                adv.AppendLine("Binary: " + cfg.ServerExe);
                adv.AppendLine("Ports: HTTP " + cfg.PsHttpPort + " / PS gate " + cfg.PsGatePort + " / recorder gate " + cfg.RecorderPort + " / recorder HTTP " + cfg.RecorderHttpPort);
                adv.AppendLine("Recorder PID: " + snap.RecorderPid + "  PS PID: " + snap.PsPid + "  Reused PS: " + (meta.ContainsKey("ps_reused") ? meta["ps_reused"] : false));
                adv.AppendLine("Session dir: " + sessionDir);
                adv.AppendLine("Recorder log: " + recorderLogPath);
                adv.AppendLine("Active capture: " + snap.ActiveCapturePath);
                adv.AppendLine("Pause markers: " + snap.PauseMarkers + "  Capture files: " + (monitor != null ? monitor.Captures.Count : 0));
                if (monitor != null)
                {
                    foreach (var diag in monitor.RecentDiagnostics) adv.AppendLine("  " + diag);
                }
                snap.Advanced = adv.ToString();
                return snap;
            }
        }

        public string PackageSession(string sdir)
        {
            string exports = Path.Combine(cfg.RecordingsRoot, "exports");
            string zip = SessionStore.PackageSession(sdir, exports);
            try
            {
                var metaPath = Path.Combine(sdir, "session.json");
                if (File.Exists(metaPath))
                {
                    var d = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(metaPath, Encoding.UTF8)));
                    d["exported_zip"] = zip;
                    SessionStore.AtomicWrite(metaPath, MiniJson.Serialize(d));
                }
            }
            catch { }
            return zip;
        }
    }

    internal static class ConfigExtensions
    {
        public static string RecorderLogPathDir(this AppConfig cfg)
        {
            return cfg.DataDir;
        }
    }
}
