using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace TinsleyRecorder
{
    internal static class Tests
    {
        private static readonly List<string> results = new List<string>();
        private static int failures;
        private static string repoRoot;
        private static string tempRoot;
        private static string toolsExe;
        private static string serverExe;

        private static string ResolveServerExe()
        {
            string defaultExe = Path.Combine(repoRoot, "target", "release", "tinsley-server.exe");
            string envExe = Environment.GetEnvironmentVariable("TINSLEY_RECORDER_TEST_BACKEND");
            if (!string.IsNullOrEmpty(envExe) && File.Exists(envExe)) return envExe;
            string verifyExe = Path.GetFullPath(Path.Combine(repoRoot, "..", "AppData", "Local", "hermes", "cache", "scratch", "tinsley-verify-target", "release", "tinsley-server.exe"));
            if (File.Exists(verifyExe) && (!File.Exists(defaultExe) || File.GetLastWriteTimeUtc(verifyExe) > File.GetLastWriteTimeUtc(defaultExe)))
                return verifyExe;
            return defaultExe;
        }

        private static void Check(bool cond, string label)
        {
            if (cond)
            {
                results.Add("PASS: " + label);
                Console.WriteLine("PASS: " + label);
            }
            else
            {
                failures++;
                results.Add("FAIL: " + label);
                Console.WriteLine("FAIL: " + label);
            }
        }

        private static byte[] Varint(ulong v)
        {
            var l = new List<byte>();
            while (true)
            {
                byte b = (byte)(v & 0x7F);
                v >>= 7;
                if (v != 0) l.Add((byte)(b | 0x80));
                else { l.Add(b); break; }
            }
            return l.ToArray();
        }

        private static byte[] Fv(int field, ulong val)
        {
            var b = new List<byte>();
            b.AddRange(Varint((ulong)((field << 3))));
            b.AddRange(Varint(val));
            return b.ToArray();
        }

        private static byte[] Fb(int field, byte[] data)
        {
            var b = new List<byte>();
            b.AddRange(Varint((ulong)((field << 3) | 2)));
            b.AddRange(Varint((ulong)data.Length));
            b.AddRange(data);
            return b.ToArray();
        }

        private static List<KeyValuePair<uint, byte[]>> LoginReqs(string account, int extraLoops, int loopCmd)
        {
            var reqs = new List<KeyValuePair<uint, byte[]>>();
            reqs.Add(new KeyValuePair<uint, byte[]>(10001, Fb(1, Encoding.UTF8.GetBytes(account))));
            reqs.Add(new KeyValuePair<uint, byte[]>(10007, Fv(1, 1234500000UL + (ulong)(account.GetHashCode() & 0xFFFF))));
            reqs.Add(new KeyValuePair<uint, byte[]>(10101, new byte[0]));
            reqs.Add(new KeyValuePair<uint, byte[]>(10300, new byte[0]));
            reqs.Add(new KeyValuePair<uint, byte[]>(10910, new byte[0]));
            for (int i = 0; i < extraLoops; i++) reqs.Add(new KeyValuePair<uint, byte[]>((uint)loopCmd, new byte[0]));
            return reqs;
        }

        private static string WriteReplayInput(string account, List<KeyValuePair<uint, byte[]>> reqs)
        {
            string path = Path.Combine(tempRoot, "replay_" + account + ".jsonl");
            var sb = new StringBuilder();
            foreach (var kv in reqs)
            {
                sb.Append("{\"kind\":\"app\",\"dir\":\"c2s\",\"cmd\":").Append(kv.Key)
                  .Append(",\"body\":\"").Append(BitConverter.ToString(kv.Value).Replace("-", "").ToLowerInvariant()).Append("\"}\n");
            }
            File.WriteAllText(path, sb.ToString(), new UTF8Encoding(false));
            return path;
        }

        private static Process StartReplay(int port, string account, List<KeyValuePair<uint, byte[]>> reqs, int waitMs)
        {
            string input = WriteReplayInput(account, reqs);
            string output = Path.ChangeExtension(input, ".out.jsonl");
            var psi = new ProcessStartInfo(toolsExe, "replay --capture \"" + input + "\" --out \"" + output + "\" --account " + account + " --host 127.0.0.1 --port " + port + " --wait-ms " + waitMs);
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            psi.WorkingDirectory = repoRoot;
            return Process.Start(psi);
        }

        private static bool ReplaySync(int port, string account, List<KeyValuePair<uint, byte[]>> reqs, int waitMs, out string outputPath)
        {
            string input = WriteReplayInput(account, reqs);
            outputPath = Path.ChangeExtension(input, ".out.jsonl");
            var psi = new ProcessStartInfo(toolsExe, "replay --capture \"" + input + "\" --out \"" + outputPath + "\" --account " + account + " --host 127.0.0.1 --port " + port + " --wait-ms " + waitMs);
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            psi.WorkingDirectory = repoRoot;
            using (var p = Process.Start(psi))
            {
                p.StandardOutput.ReadToEnd();
                p.StandardError.ReadToEnd();
                if (!p.WaitForExit(15000))
                {
                    try { p.Kill(); } catch { }
                    return false;
                }
                return p.ExitCode == 0 && File.Exists(outputPath);
            }
        }

        private static void Pump(int ms)
        {
            DateTime end = DateTime.UtcNow.AddMilliseconds(ms);
            while (DateTime.UtcNow < end)
            {
                try { Application.DoEvents(); } catch { }
                Thread.Sleep(50);
            }
        }

        private static bool WaitFor(Func<bool> cond, int timeoutMs)
        {
            DateTime end = DateTime.UtcNow.AddMilliseconds(timeoutMs);
            while (DateTime.UtcNow < end)
            {
                if (cond()) return true;
                try { Application.DoEvents(); } catch { }
                Thread.Sleep(100);
            }
            return cond();
        }

        private static AppConfig BaseConfig(string recRoot, string savedDir)
        {
            return BaseConfig(recRoot, savedDir, 43180, 43110, 43100, 43181);
        }

        private static string officialSavedDir;
        private static string officialProjectDir;
        private static string officialManifestPath;

        private static string SnapshotGateTarget()
        {
            try
            {
                string info = Path.Combine(repoRoot, "data", "server_info_official.json");
                var root = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(info, Encoding.UTF8)));
                var rec = MiniJson.AsDict(MiniJson.AsList(root["server_info"])[0]);
                var addr = MiniJson.AsDict(rec["addr"]);
                return MiniJson.Str(addr, "ip") + ":" + MiniJson.Long(addr, "port");
            }
            catch { return "official.invalid:30042"; }
        }

        private static void WriteOfficialPatch(int httpPort)
        {
            string paks = Path.Combine(officialProjectDir, "Content", "Paks");
            Directory.CreateDirectory(paks);
            string patch = Path.Combine(paks, "pakchunk0-zzPatch-WindowsClient_999_P.pak");
            string text = "IsAuth=True\nClientUrlQueryUrlRelease=\"http://127.0.0.1:" + httpPort + "/query_client_url\"\nBlockSavedLogFile=False\n";
            File.WriteAllText(patch, text, Encoding.ASCII);
        }

        private static AppConfig BaseConfig(string recRoot, string savedDir, int http, int psGate, int recGate, int recHttp)
        {
            var cfg = new AppConfig();
            cfg.RepoRoot = repoRoot;
            cfg.RecordingsRoot = recRoot;
            cfg.Environment = "private";
            cfg.PrivateSavedDir = savedDir;
            cfg.OfficialSavedDir = officialSavedDir;
            cfg.OfficialManifest = officialManifestPath;
            cfg.OfficialTarget = SnapshotGateTarget();
            if (officialProjectDir != null) WriteOfficialPatch(http);
            cfg.PsHttpPort = http;
            cfg.PsGatePort = psGate;
            cfg.RecorderPort = recGate;
            cfg.RecorderHttpPort = recHttp;
            cfg.MinFreeMb = 100;
            cfg.StallSeconds = 45;
            cfg.StartupWarnSeconds = 30;
            cfg.AutoScroll = true;
            cfg.RunDecoder = true;
            cfg.PythonExe = "python";
            cfg.ServerExeOverride = serverExe;
            cfg.ConfigPath = Path.Combine(tempRoot, "config.json");
            cfg.CompatibilityRoot = Path.Combine(tempRoot, "compatibility");
            return cfg;
        }

        private static void WriteCompatManifest(string path, string ver, Dictionary<string, long> files)
        {
            var fi = new List<object>();
            var ids = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            int nextId = 2000;
            var names = files.Keys.OrderBy(delegate(string x) { return x; }, StringComparer.OrdinalIgnoreCase).ToList();
            foreach (string name in names)
            {
                string stem = name;
                int dot = stem.LastIndexOf('.');
                if (dot > 0) stem = stem.Substring(0, dot);
                string id;
                if (!ids.TryGetValue(stem, out id))
                {
                    nextId++;
                    id = nextId.ToString(CultureInfo.InvariantCulture);
                    ids[stem] = id;
                }
                var e = new Dictionary<string, object>();
                e["id"] = id;
                e["filename"] = name;
                e["size"] = files[name];
                fi.Add(e);
            }
            var entry = new Dictionary<string, object>();
            entry["ver"] = ver;
            entry["fileinfo"] = fi;
            var ze = new Dictionary<string, object>();
            ze["path"] = "Normal/" + ver + "-001/";
            ze["paks"] = names.Cast<object>().ToList();
            entry["zipinfo"] = new List<object> { ze };
            var root = new Dictionary<string, object>();
            root["ReqResult"] = "OK";
            root["ErrorCode"] = "";
            root["Data"] = new List<object> { entry };
            File.WriteAllText(path, MiniJson.Serialize(root), new UTF8Encoding(false));
        }

        private static string SnapshotTree(string root)
        {
            var sb = new StringBuilder();
            if (!Directory.Exists(root)) return "";
            foreach (string f in Directory.GetFiles(root, "*", SearchOption.AllDirectories).OrderBy(delegate(string x) { return x; }, StringComparer.OrdinalIgnoreCase))
            {
                sb.Append(f.Substring(root.Length)).Append('|').Append(new FileInfo(f).Length).Append('|').Append(SessionStore.Sha256File(f)).Append('\n');
            }
            return sb.ToString();
        }

        private static bool ManifestValid(string sessionDir, out int entries)
        {
            entries = 0;
            string man = Path.Combine(sessionDir, "MANIFEST.sha256");
            if (!File.Exists(man)) return false;
            foreach (string line in File.ReadAllLines(man))
            {
                if (line.Trim().Length == 0) continue;
                int idx = line.IndexOf("  ");
                if (idx < 2) return false;
                string hash = line.Substring(0, idx);
                string rel = line.Substring(idx + 2);
                string file = Path.Combine(sessionDir, rel.Replace('/', Path.DirectorySeparatorChar));
                if (!File.Exists(file)) return false;
                if (!string.Equals(hash, SessionStore.Sha256File(file), StringComparison.OrdinalIgnoreCase)) return false;
                entries++;
            }
            return entries > 0;
        }

        private static void CleanupTestAccounts()
        {
            try
            {
                string data = Path.Combine(repoRoot, "data");
                foreach (string f in Directory.GetFiles(data))
                {
                    string name = Path.GetFileName(f);
                    if (name.IndexOf("recselftest", StringComparison.OrdinalIgnoreCase) >= 0) File.Delete(f);
                }
            }
            catch { }
        }

        public static int RunChildRecord(string recRoot, string savedDir)
        {
            repoRoot = AppConfig.DiscoverRepoRoot();
            serverExe = ResolveServerExe();
            tempRoot = Path.GetDirectoryName(recRoot.TrimEnd('\\', '/'));
            AppConfig cfg = BaseConfig(recRoot, savedDir, 43280, 43210, 43200, 43281);
            var engine = new RecorderEngine(cfg);
            string err;
            if (!engine.StartSession(true, out err)) return 2;
            while (true) Thread.Sleep(500);
        }

        public static int RunAll()
        {
            repoRoot = AppConfig.DiscoverRepoRoot();
            toolsExe = Path.Combine(repoRoot, "target", "release", "tinsley-tools.exe");
            serverExe = ResolveServerExe();
            tempRoot = Path.Combine(Path.GetTempPath(), "tinsley-recorder-selftest-" + DateTime.Now.ToString("yyyyMMdd-HHmmss"));
            Directory.CreateDirectory(tempRoot);
            string saved = Path.Combine(tempRoot, "private-home", "Tinsley Private PS", "GameClient", "Saved");
            Directory.CreateDirectory(Path.Combine(saved, "Logs"));
            Directory.CreateDirectory(Path.Combine(saved, "PersistentDownloadDir", "Paks", "BaseSpecial-1.0.0.99-Test"));
            File.WriteAllText(Path.Combine(saved, "Logs", "GameClient.log"), "Self-test client log\n", Encoding.UTF8);
            // Official fixture: separate install, keep-auth patch, official manifest matching local packages.
            officialProjectDir = Path.Combine(tempRoot, "official-home", "Official Client", "GameOfficial");
            officialSavedDir = Path.Combine(officialProjectDir, "Saved");
            Directory.CreateDirectory(Path.Combine(officialSavedDir, "Logs"));
            string offPaks = Path.Combine(officialSavedDir, "PersistentDownloadDir", "Paks", "BaseSpecial-1.0.1.16-Test");
            Directory.CreateDirectory(offPaks);
            File.WriteAllText(Path.Combine(officialSavedDir, "Logs", "GameOfficial.log"), "Self-test official client log\n", Encoding.UTF8);
            File.WriteAllText(Path.Combine(offPaks, "pakchunk0-WindowsClient.pak"), "official-pak", Encoding.ASCII);
            File.WriteAllText(Path.Combine(offPaks, "pakchunk0-WindowsClient.ucas"), "ucas", Encoding.ASCII);
            WriteOfficialPatch(43180);
            officialManifestPath = Path.Combine(tempRoot, "official-manifest.json");
            var om = new Dictionary<string, object>();
            om["ver"] = "1.0.1.16";
            var fi = new List<object>();
            foreach (string name in new[] { "pakchunk0-WindowsClient.pak", "pakchunk0-WindowsClient.ucas" })
            {
                var e = new Dictionary<string, object>();
                e["id"] = "1001";
                e["filename"] = name;
                e["size"] = new FileInfo(Path.Combine(offPaks, name)).Length;
                fi.Add(e);
            }
            om["fileinfo"] = fi;
            var zi = new List<object>();
            var ze = new Dictionary<string, object>();
            ze["path"] = "Normal/1.0.1.16-001/";
            ze["paks"] = new List<object> { "pakchunk0-WindowsClient.pak", "pakchunk0-WindowsClient.ucas" };
            zi.Add(ze);
            om["zipinfo"] = zi;
            var od = new List<object> { om };
            var or = new Dictionary<string, object>();
            or["ReqResult"] = "OK";
            or["ErrorCode"] = "";
            or["Data"] = od;
            File.WriteAllText(officialManifestPath, MiniJson.Serialize(or), new UTF8Encoding(false));
            string recRoot = Path.Combine(tempRoot, "recordings");
            string logsDir = Path.Combine(repoRoot, "data", "logs");
            var baselineLogs = new HashSet<string>(Directory.Exists(logsDir) ? Directory.GetFiles(logsDir).Select(Path.GetFileName) : new string[0], StringComparer.OrdinalIgnoreCase);
            Console.WriteLine("Tinsley Gameplay Recorder self-test");
            Console.WriteLine("Repo: " + repoRoot);
            Console.WriteLine("Backend: " + serverExe);
            Console.WriteLine("Temp: " + tempRoot);
            try
            {
                if (!File.Exists(toolsExe)) Check(false, "tinsley-tools replay binary exists: " + toolsExe);
                if (!File.Exists(serverExe)) { Check(false, "backend binary exists: " + serverExe); return 1; }
                AppConfig cfg = BaseConfig(recRoot, saved);
                var engine = new RecorderEngine(cfg);
                engine.RecoverInterruptedSessions();
                engine.DrainLog();

                // 0. Preflight rejects low disk space before touching backend/services.
                AppConfig lowCfg = BaseConfig(Path.Combine(tempRoot, "recordings-low"), saved, 43180, 43110, 43100, 43181);
                lowCfg.MinFreeMb = 999999999;
                StartPlan lowPlan = new RecorderEngine(lowCfg).BuildPlan();
                Check(lowPlan.Errors.Any(delegate(string e) { return e.IndexOf("Low disk space", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "preflight rejects insufficient disk space with actionable error");

                // 1. Private session: preflight, waiting, live capture, pause/resume, finalize.
                string err;
                bool started = engine.StartSession(true, out err);
                Check(started, "private session starts after automatic preflight: " + err);
                if (!started) return 1;
                EngineSnapshot snap = engine.GetSnapshot();
                Check(snap.State == RecorderState.WaitingForGameConnection, "waiting for game connection before client traffic");
                Check(File.Exists(Path.Combine(engine.SessionDir, "session.json")), "session.json created at start");
                Check(engine.SessionDir.IndexOf("recordings" + Path.DirectorySeparatorChar + "private", StringComparison.OrdinalIgnoreCase) >= 0, "private profile uses separate output directory");
                Check(snap.HealthText.IndexOf("healthy", StringComparison.OrdinalIgnoreCase) < 0,
                    "capture health is not reported healthy before any gameplay traffic: " + snap.HealthText);
                var longReplay = StartReplay(cfg.RecorderPort, "recselftest1", LoginReqs("recselftest1", 70, 10910), 180);
                bool healthy = WaitFor(delegate
                {
                    snap = engine.GetSnapshot();
                    return snap.State == RecorderState.Recording && snap.HealthText.IndexOf("healthy", StringComparison.OrdinalIgnoreCase) >= 0;
                }, 12000);
                snap = engine.GetSnapshot();
                Check(healthy, "live capture becomes Recording / Capture healthy (state=" + snap.StateText + " health=" + snap.HealthText + ")");
                Check(snap.Outgoing > 0 && snap.Incoming > 0, "incoming/outgoing counters populate: " + snap.Outgoing + "/" + snap.Incoming);
                Check(snap.FileSize > 0, "recording file size counter populates");
                Check(snap.FreeBytes > 0, "available disk space reported");

                Check(engine.PauseSession(out err), "pause request accepted");
                bool pausedMarker = WaitFor(delegate { return engine.GetSnapshot().PauseMarkers >= 1 && engine.GetSnapshot().State == RecorderState.Paused; }, 3000);
                Check(pausedMarker, "pause marker written to capture; state Paused");
                Pump(500);
                EngineSnapshot beforePauseTraffic = engine.GetSnapshot();
                string outPaused;
                bool forwardWhilePaused = ReplaySync(cfg.RecorderPort, "recselftest2", LoginReqs("recselftest2", 0, 10910), 120, out outPaused);
                Pump(700);
                EngineSnapshot afterPauseTraffic = engine.GetSnapshot();
                Check(forwardWhilePaused, "network forwarding continues while paused (replay login succeeds through recorder)");
                Check(afterPauseTraffic.Outgoing == beforePauseTraffic.Outgoing && afterPauseTraffic.Incoming == beforePauseTraffic.Incoming,
                    "capture persistence stops while paused (counters unchanged: " + beforePauseTraffic.Outgoing + "/" + beforePauseTraffic.Incoming + " -> " + afterPauseTraffic.Outgoing + "/" + afterPauseTraffic.Incoming + ")");
                Check(engine.ResumeSession(out err), "resume request accepted");
                bool resumedMarker = WaitFor(delegate { return engine.GetSnapshot().PauseMarkers >= 2; }, 3000);
                Check(resumedMarker, "resume marker written to capture");
                Pump(300);
                EngineSnapshot beforeResumeTraffic = engine.GetSnapshot();
                string outResumed;
                Check(ReplaySync(cfg.RecorderPort, "recselftest3", LoginReqs("recselftest3", 0, 10910), 120, out outResumed), "replay works after resume");
                bool grew = WaitFor(delegate { var s = engine.GetSnapshot(); return s.Outgoing > beforeResumeTraffic.Outgoing && s.Incoming > beforeResumeTraffic.Incoming; }, 3000);
                Check(grew, "capture counters resume growing after resume");
                try { if (!longReplay.HasExited) longReplay.Kill(); } catch { }
                try { longReplay.WaitForExit(2000); } catch { }
                string session1Dir = engine.SessionDir;
                Dictionary<string, object> meta1 = engine.StopSession();
                Check(MiniJson.Str(meta1, "status") == "completed", "session finalization status completed");
                Check(MiniJson.Bool(meta1, "capture_complete"), "capture completeness true for healthy session");
                Check(MiniJson.Long(meta1, "pause_count") >= 2, "pause markers recorded in session metadata");
                Check(File.Exists(Path.Combine(session1Dir, "README.txt")), "session README written");
                Check(File.Exists(Path.Combine(session1Dir, "session-events.log")), "session lifecycle events written");
                Check(Directory.GetFiles(Path.Combine(session1Dir, "server"), "mitm-*.log").Length > 0, "raw mitm capture copied into session folder");
                Check(File.Exists(Path.Combine(session1Dir, "server", "recorder.log")), "recorder log stored in session");
                Check(File.Exists(Path.Combine(session1Dir, "client", "GameClient.log")), "client log associated when available");
                Check(MiniJson.Str(meta1, "client_version") == "1.0.0.99", "client version recorded: " + MiniJson.Str(meta1, "client_version"));
                Check(MiniJson.Long(meta1, "ps_server_pid") > 0 && MiniJson.Long(meta1, "ps_server_pid") != MiniJson.Long(meta1, "recorder_pid"),
                    "private session owns separate game server and recorder processes");
                Check(File.Exists(Path.Combine(session1Dir, "decoded", "decoder.log")), "optional decoder ran and wrote decoder log");
                int manEntries;
                Check(ManifestValid(session1Dir, out manEntries), "session SHA-256 manifest valid (" + manEntries + " entries)");
                string capText = "";
                foreach (string f in Directory.GetFiles(Path.Combine(session1Dir, "server"), "mitm-*.log"))
                    capText += File.ReadAllText(f, Encoding.UTF8);
                Check(capText.IndexOf("recorder_paused", StringComparison.Ordinal) >= 0 && capText.IndexOf("recorder_resumed", StringComparison.Ordinal) >= 0,
                    "capture contains explicit pause and resume markers");
                Check(!Directory.Exists(Path.Combine(session1Dir, "account-state")), "no private account-state files copied into recording session");
                string firstHash = SessionStore.Sha256File(Path.Combine(session1Dir, "session.json"));

                // 2. Second consecutive session: reconnect boundaries, session preservation, packaging.
                Check(engine.StartSession(true, out err), "second consecutive private session starts: " + err);
                var replayA = StartReplay(cfg.RecorderPort, "recselftest4", LoginReqs("recselftest4", 5, 10910), 150);
                replayA.WaitForExit(8000);
                bool reconnecting = WaitFor(delegate { return engine.GetSnapshot().State == RecorderState.Reconnecting; }, 4000);
                Check(reconnecting, "connection loss/reconnect state (Reconnecting) observed");
                var replayB = StartReplay(cfg.RecorderPort, "recselftest5", LoginReqs("recselftest5", 20, 10910), 180);
                bool healthy2 = WaitFor(delegate { var s = engine.GetSnapshot(); return s.State == RecorderState.Recording && s.Outgoing > 0 && s.Incoming > 0; }, 8000);
                Check(healthy2, "reconnect starts a new capture connection and returns to Recording");
                try { if (!replayB.HasExited) replayB.Kill(); } catch { }
                try { replayB.WaitForExit(2000); } catch { }
                string session2Dir = engine.SessionDir;
                Dictionary<string, object> meta2 = engine.StopSession();
                Check(MiniJson.Str(meta2, "status") == "completed", "second session finalized completed");
                var boundaries = MiniJson.AsList(meta2.ContainsKey("connection_boundaries") ? meta2["connection_boundaries"] : null);
                Check(boundaries.Count >= 2, "connection and reconnection boundaries recorded (" + boundaries.Count + ")");
                var captures2 = MiniJson.AsList(meta2.ContainsKey("capture_files") ? meta2["capture_files"] : null);
                Check(captures2.Count >= 2, "both capture connections preserved (" + captures2.Count + " files)");
                Check(Directory.Exists(session1Dir) && SessionStore.Sha256File(Path.Combine(session1Dir, "session.json")) == firstHash,
                    "previous session preserved unchanged after new session");
                Check(engine.GetHistory(true).Count >= 2, "history lists multiple sessions");
                Check(engine.GetHistory(false).Exists(delegate(Dictionary<string, object> s) { return MiniJson.Str(s, "id") == MiniJson.Str(meta2, "id"); }),
                    "latest session appears in history");
                string zip = engine.PackageSession(session2Dir);
                Check(File.Exists(zip), "session packaged as zip: " + zip);
                using (var za = ZipFile.OpenRead(zip))
                {
                    Check(za.Entries.Count > 0 && za.Entries.Any(delegate(ZipArchiveEntry e) { return e.FullName.Replace('\\', '/') == "session.json"; }),
                        "zip contains original session files");
                }
                Check(File.Exists(Path.Combine(session2Dir, "session.json")) && File.Exists(Path.Combine(session2Dir, "MANIFEST.sha256")),
                    "packaging preserved original session files");

                // 3. Official environment profile (no external gate connection is opened without a client).
                cfg.Environment = "official";
                cfg.OfficialTarget = SnapshotGateTarget();
                Dictionary<string, object> metaOff = null;
                string offSessionDir = "";
                bool startedOfficial = engine.StartSession(true, out err);
                Check(startedOfficial, "official profile starts in dedicated single-process mode: " + err);
                if (startedOfficial)
                {
                    EngineSnapshot osnap = engine.GetSnapshot();
                    Check(osnap.State == RecorderState.WaitingForGameConnection, "official recording waits for game connection");
                    Check(engine.SessionDir.IndexOf("recordings" + Path.DirectorySeparatorChar + "official", StringComparison.OrdinalIgnoreCase) >= 0,
                        "official profile uses separate output directory");
                    Check(NetHelper.ListeningPids(cfg.PsGatePort).Count == 0,
                        "official profile does not start the private game server on its internal gate port");
                    metaOff = engine.StopSession();
                    offSessionDir = engine.SessionDir;
                    Check(MiniJson.Str(metaOff, "status") == "no_gameplay_captured",
                        "official no-traffic session finalizes as No gameplay captured: " + MiniJson.Str(metaOff, "status"));
                    Check(MiniJson.Str(metaOff, "capture_status") == "empty", "official no-traffic session marks capture empty");
                    Check(MiniJson.Str(metaOff, "finalization_status") == "finalized", "empty session files still finalized");
                    Check(MiniJson.Bool(metaOff, "recorder_started") && MiniJson.Bool(metaOff, "preflight_passed") && MiniJson.Bool(metaOff, "recorder_ready_verified"),
                        "official session records recorder started and preflight verified");
                    Check(!MiniJson.Bool(metaOff, "gameplay_captured"), "official no-traffic session marks no gameplay captured");
                    Check(!MiniJson.Bool(metaOff, "capture_complete"), "official no-traffic session marks capture incomplete");
                    Check(!MiniJson.Bool(metaOff, "game_connection_established"), "failed gameplay connection recorded as not established");
                    Check(MiniJson.Str(metaOff, "diagnosis").IndexOf("no game client connected", StringComparison.OrdinalIgnoreCase) >= 0,
                        "empty session diagnosis explains no game connection: " + MiniJson.Str(metaOff, "diagnosis"));
                    Check(MiniJson.Long(metaOff, "ps_server_pid") == 0 && !MiniJson.Bool(metaOff, "ps_reused"),
                        "official session process ownership has no private server PID");
                    Check(engine.GetSnapshot().State == RecorderState.NoGameplayCaptured, "official empty session UI state is No gameplay captured");
                    Check(engine.GetSnapshot().HealthText.IndexOf("no gameplay", StringComparison.OrdinalIgnoreCase) >= 0,
                        "empty session capture health reports no gameplay captured: " + engine.GetSnapshot().HealthText);
                    int offManifestCount;
                    Check(ManifestValid(offSessionDir, out offManifestCount), "empty session manifest remains valid (" + offManifestCount + " entries)");
                    string offReadme = File.ReadAllText(Path.Combine(offSessionDir, "README.txt"), Encoding.UTF8);
                    Check(offReadme.IndexOf("Status: no_gameplay_captured", StringComparison.Ordinal) >= 0 &&
                          offReadme.IndexOf("Finalization: finalized", StringComparison.Ordinal) >= 0 &&
                          offReadme.IndexOf("Capture status: empty", StringComparison.Ordinal) >= 0,
                        "empty session README clearly distinguishes finalization from capture");
                    Check(File.Exists(Path.Combine(offSessionDir, "server", "recorder.log")), "empty session preserves recorder log for diagnostics");
                    var legacyMeta = new Dictionary<string, object>();
                    legacyMeta["status"] = "completed";
                    legacyMeta["incoming_events"] = 0;
                    legacyMeta["outgoing_events"] = 0;
                    legacyMeta["capture_files"] = new List<object>();
                    Check(RecorderEngine.EffectiveStatus(legacyMeta) == "no_gameplay_captured",
                        "historical zero-traffic completed session is presented as No gameplay captured");
                }
                Check(NetHelper.ListeningPids(cfg.PsGatePort).Count == 0 && NetHelper.ListeningPids(cfg.RecorderPort).Count == 0,
                    "official session stop leaves no recorder or private server listeners");
                cfg.Environment = "private";

                // 3b. Profile isolation, stale configuration detection, and switching environments.
                string legacyPrivateSaved = saved;
                AppConfig isoCfg = BaseConfig(Path.Combine(tempRoot, "recordings-iso"), saved);
                isoCfg.Environment = "official";
                isoCfg.OfficialSavedDir = legacyPrivateSaved;
                isoCfg.OfficialManifest = officialManifestPath;
                isoCfg.OfficialTarget = SnapshotGateTarget();
                StartPlan isoPrivateSavedPlan = new RecorderEngine(isoCfg).BuildPlan();
                Check(isoPrivateSavedPlan.Errors.Any(delegate(string e) { return e.IndexOf("pointing at the Tinsley private client Saved folder", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "official profile rejects a private client Saved folder");
                isoCfg.OfficialSavedDir = officialSavedDir;
                isoCfg.OfficialManifest = Path.Combine(repoRoot, "data", "manifest.json");
                StartPlan isoPrivateManifestPlan = new RecorderEngine(isoCfg).BuildPlan();
                Check(isoPrivateManifestPlan.Errors.Any(delegate(string e) { return e.IndexOf("private-server manifest", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "official profile rejects the private-server manifest");
                isoCfg.OfficialManifest = officialManifestPath;
                isoCfg.OfficialTarget = "127.0.0.1:30042";
                StartPlan isoStaleTargetPlan = new RecorderEngine(isoCfg).BuildPlan();
                Check(isoStaleTargetPlan.Errors.Any(delegate(string e) { return e.IndexOf("does not match the captured directory snapshot", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "official profile rejects a stale gate target that disagrees with the captured directory");
                isoCfg.OfficialTarget = SnapshotGateTarget();
                isoCfg.Environment = "private";
                Check(isoCfg.OfficialSavedDir != isoCfg.PrivateSavedDir && isoCfg.ActiveSavedDir == isoCfg.PrivateSavedDir &&
                      isoCfg.ActiveManifestPath == Path.Combine(repoRoot, "data", "manifest.json"),
                    "private profile uses private Saved folder and private manifest");
                isoCfg.Environment = "official";
                Check(isoCfg.ActiveSavedDir == officialSavedDir && isoCfg.ActiveManifestPath == officialManifestPath,
                    "official profile uses official Saved folder and official recording manifest");
                // A private (IsAuth=False) patch must be rejected in Official mode.
                string offPatchPath = Path.Combine(officialProjectDir, "Content", "Paks", "pakchunk0-zzPatch-WindowsClient_999_P.pak");
                File.WriteAllText(offPatchPath, "IsAuth=False\n127.0.0.1:43180\n", Encoding.ASCII);
                StartPlan isoPrivatePatchPlan = new RecorderEngine(isoCfg).BuildPlan();
                Check(isoPrivatePatchPlan.Errors.Any(delegate(string e) { return e.IndexOf("IsAuth=False", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "official profile rejects the private-server client patch");
                WriteOfficialPatch(43180);
                isoCfg.Environment = "private";
                isoCfg.PrivateSavedDir = officialSavedDir;
                isoCfg.OfficialSavedDir = officialSavedDir;
                StartPlan isoSharedSavedPlan = new RecorderEngine(isoCfg).BuildPlan();
                Check(isoSharedSavedPlan.Errors.Any(delegate(string e) { return e.IndexOf("same Saved folder", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "private profile rejects sharing the Official Saved folder");

                // Legacy single saved_dir config (private path + environment official) migrates safely.
                string legacyPath = Path.Combine(tempRoot, "legacy-config.json");
                var legacyDoc = new Dictionary<string, object>();
                legacyDoc["repo_root"] = repoRoot;
                legacyDoc["saved_dir"] = legacyPrivateSaved;
                legacyDoc["environment"] = "official";
                File.WriteAllText(legacyPath, MiniJson.Serialize(legacyDoc), new UTF8Encoding(false));
                AppConfig migratedCfg = AppConfig.LoadFrom(legacyPath, repoRoot);
                Check(migratedCfg.Migrated, "stale single-saved_dir configuration detected for migration");
                Check(migratedCfg.PrivateSavedDir == legacyPrivateSaved, "legacy private saved_dir migrated to Private Saved folder");
                Check(migratedCfg.OfficialSavedDir != legacyPrivateSaved && !AppConfig.LooksLikePrivateInstall(migratedCfg.OfficialSavedDir),
                    "legacy private saved_dir not carried into Official Saved folder: " + migratedCfg.OfficialSavedDir);
                Check(migratedCfg.LoadWarnings.Any(delegate(string w) { return w.IndexOf("Migrated legacy saved_dir", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "migration warning available to the UI");
                string writtenLegacy = File.ReadAllText(legacyPath, Encoding.UTF8);
                Check(writtenLegacy.IndexOf("\"official_saved_dir\"", StringComparison.Ordinal) >= 0 &&
                      writtenLegacy.IndexOf("\"private_saved_dir\"", StringComparison.Ordinal) >= 0 &&
                      writtenLegacy.IndexOf("\"saved_dir\"", StringComparison.Ordinal) < 0,
                    "migrated configuration no longer persists stale single saved_dir");

                // New-schema stale cross-profile value is detected and surfaced, not silently rewritten.
                string stalePath = Path.Combine(tempRoot, "stale-config.json");
                var staleDoc = new Dictionary<string, object>();
                staleDoc["repo_root"] = repoRoot;
                staleDoc["environment"] = "official";
                staleDoc["official_saved_dir"] = legacyPrivateSaved;
                staleDoc["private_saved_dir"] = legacyPrivateSaved;
                staleDoc["official_manifest"] = officialManifestPath;
                File.WriteAllText(stalePath, MiniJson.Serialize(staleDoc), new UTF8Encoding(false));
                AppConfig staleCfg = AppConfig.LoadFrom(stalePath, repoRoot);
                Check(staleCfg.LoadWarnings.Any(delegate(string w) { return w.IndexOf("private client directory", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "stale official profile pointing at private Saved folder detected with warning");
                Check(staleCfg.OfficialSavedDir == legacyPrivateSaved, "explicit stale official Saved folder preserved for detection");
                staleCfg.PsHttpPort = 43180;
                staleCfg.RecorderPort = 43100;
                staleCfg.PsGatePort = 43110;
                staleCfg.RecorderHttpPort = 43181;
                staleCfg.OfficialTarget = SnapshotGateTarget();
                StartPlan stalePlan = new RecorderEngine(staleCfg).BuildPlan();
                Check(stalePlan.Errors.Count > 0, "preflight refuses to run with stale cross-profile configuration");

                // Switching environments persists isolated settings across reload.
                string switchPath = Path.Combine(tempRoot, "switch-config.json");
                AppConfig switchCfg = BaseConfig(Path.Combine(tempRoot, "recordings-switch"), saved);
                switchCfg.ConfigPath = switchPath;
                switchCfg.Environment = "official";
                switchCfg.Save();
                AppConfig reloadedOfficial = AppConfig.LoadFrom(switchPath, repoRoot);
                Check(reloadedOfficial.Environment == "official" && reloadedOfficial.OfficialSavedDir == officialSavedDir &&
                      reloadedOfficial.PrivateSavedDir == legacyPrivateSaved && reloadedOfficial.OfficialManifest == officialManifestPath,
                    "switching to Official persists isolated official/private settings");
                string legacyPrivatePath = reloadedOfficial.PrivateSavedDir;
                reloadedOfficial.Environment = "private";
                reloadedOfficial.Save();
                AppConfig reloadedPrivate = AppConfig.LoadFrom(switchPath, repoRoot);
                Check(reloadedPrivate.Environment == "private" && reloadedPrivate.ActiveSavedDir == legacyPrivatePath &&
                      reloadedPrivate.OfficialSavedDir == officialSavedDir && reloadedPrivate.ActiveManifestPath == Path.Combine(repoRoot, "data", "manifest.json"),
                    "switching back to Private keeps official settings and uses private profile");
                WriteOfficialPatch(43180);

                // Switching back to private from an idle official configuration plans the private server.
                StartPlan switchToPrivatePlan = engine.BuildPlan();
                Check(switchToPrivatePlan.Errors.Count == 0 && switchToPrivatePlan.StartPs && !switchToPrivatePlan.ReusePs,
                    "switching from official to private starts the private server through the recorder");

                // 3c. Version-specific client compatibility workflow and update handling.
                string compatBase = Path.Combine(tempRoot, "compat-case");
                string compatProject = Path.Combine(compatBase, "official-install", "GameCompat");
                string compatSaved = Path.Combine(compatProject, "Saved");
                string compatPaks = Path.Combine(compatSaved, "PersistentDownloadDir", "Paks");
                string compatOldDir = Path.Combine(compatPaks, "BaseSpecial-1.0.1.16-001");
                string compatNewDir = Path.Combine(compatPaks, "BaseSpecial-1.0.1.21-001");
                Directory.CreateDirectory(compatOldDir);
                Directory.CreateDirectory(compatNewDir);
                Directory.CreateDirectory(Path.Combine(compatPaks, "BaseSpecial-1.0.1.9-001"));
                Directory.CreateDirectory(Path.Combine(compatSaved, "Logs"));
                Directory.CreateDirectory(Path.Combine(compatSaved, "Version"));
                File.WriteAllText(Path.Combine(compatSaved, "Version", "Version.txt"), "1.0.1.21\n", Encoding.UTF8);
                File.WriteAllText(Path.Combine(compatSaved, "Logs", "GameCompat.log"), "Connected to compat-gate.invalid:31111\n", Encoding.UTF8);
                File.WriteAllText(Path.Combine(compatOldDir, "pak-one.pak"), "0123456789", Encoding.ASCII);
                File.WriteAllText(Path.Combine(compatOldDir, "pak-one.ucas"), "12345", Encoding.ASCII);
                File.WriteAllText(Path.Combine(compatNewDir, "pak-mod.pak"), "0123456789012345678901234", Encoding.ASCII);
                File.WriteAllText(Path.Combine(compatNewDir, "pak-added.pak"), new string('a', 40), Encoding.ASCII);
                File.WriteAllText(Path.Combine(compatNewDir, "pak-added.ucas"), "123456", Encoding.ASCII);
                string compatOldManifest = Path.Combine(compatBase, "manifest-1.0.1.16.json");
                string compatNewManifest = Path.Combine(compatBase, "manifest-1.0.1.21.json");
                var oldFiles = new Dictionary<string, long>();
                oldFiles["pak-one.pak"] = 10;
                oldFiles["pak-one.ucas"] = 5;
                oldFiles["pak-mod.pak"] = 20;
                oldFiles["pak-removed.pak"] = 30;
                WriteCompatManifest(compatOldManifest, "1.0.1.16", oldFiles);
                string compatOldManifestHash = SessionStore.Sha256File(compatOldManifest);
                var compatCfg = new AppConfig();
                compatCfg.RepoRoot = repoRoot;
                compatCfg.RecordingsRoot = Path.Combine(tempRoot, "recordings-compat");
                compatCfg.Environment = "official";
                compatCfg.OfficialSavedDir = compatSaved;
                compatCfg.PrivateSavedDir = saved;
                compatCfg.OfficialManifest = compatOldManifest;
                compatCfg.OfficialTarget = SnapshotGateTarget();
                compatCfg.PsHttpPort = 43480;
                compatCfg.PsGatePort = 43410;
                compatCfg.RecorderPort = 43400;
                compatCfg.RecorderHttpPort = 43481;
                compatCfg.MinFreeMb = 100;
                compatCfg.StallSeconds = 45;
                compatCfg.StartupWarnSeconds = 30;
                compatCfg.RunDecoder = false;
                compatCfg.PythonExe = "python";
                compatCfg.ServerExeOverride = serverExe;
                compatCfg.ConfigPath = Path.Combine(compatBase, "config.json");
                compatCfg.CompatibilityRoot = Path.Combine(compatBase, "compatibility");
                string compatSavedBefore = SnapshotTree(compatSaved);
                ClientCompatibilityReport cr1 = ClientCompatibility.Check(compatCfg, true);
                Check(cr1.InstalledVersion == "1.0.1.21", "compatibility detects installed official client 1.0.1.21 by numeric version order: " + cr1.InstalledVersion);
                Check(cr1.InstalledVersionSource.IndexOf("Version/Version.txt", StringComparison.OrdinalIgnoreCase) >= 0,
                    "compatibility reports installed version source from Saved/Version/Version.txt: " + cr1.InstalledVersionSource);
                string detectSaved = Path.Combine(compatBase, "detect-fallback", "Saved");
                Directory.CreateDirectory(Path.Combine(detectSaved, "PersistentDownloadDir", "Paks", "BaseSpecial-1.0.1.9-001"));
                Directory.CreateDirectory(Path.Combine(detectSaved, "PersistentDownloadDir", "Paks", "BaseSpecial-1.0.1.21-001"));
                string detectSource;
                string detectVersion = ClientCompatibility.DetectInstalledVersion(detectSaved, out detectSource);
                Check(detectVersion == "1.0.1.21" && detectSource.IndexOf("BaseSpecial-1.0.1.21-001", StringComparison.OrdinalIgnoreCase) >= 0,
                    "package-directory fallback detects newest numeric version over lexical order: " + detectVersion + " / " + detectSource);
                Check(cr1.ManifestVersion == "1.0.1.16" && cr1.MetadataOutdated, "compatibility detects outdated recording metadata version 1.0.1.16");
                Check(cr1.Status == "incompatible" && cr1.StatusText == "Incompatible", "updated client with outdated metadata is Incompatible");
                Check(cr1.InstalledPackages == 5 && cr1.ManifestPackages == 4 && cr1.AddedCount == 2 && cr1.RemovedCount == 1 && cr1.ModifiedCount == 1,
                    "compatibility inventory diff counts are accurate: installed=" + cr1.InstalledPackages + " metadata=" + cr1.ManifestPackages +
                    " +" + cr1.AddedCount + " -" + cr1.RemovedCount + " ~" + cr1.ModifiedCount);
                Check(cr1.Errors.Any(delegate(string e) { return e.IndexOf("outdated recording metadata", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "compatibility report identifies outdated recording metadata");
                Check(cr1.Message.IndexOf("official installation itself is healthy", StringComparison.OrdinalIgnoreCase) >= 0 &&
                      cr1.Message.IndexOf("do not ask the official launcher to repair", StringComparison.OrdinalIgnoreCase) >= 0,
                    "updated client message explains mismatch without claiming a healthy client needs repair: " + cr1.Message);
                Check(!cr1.Errors.Any(delegate(string e) { return e.IndexOf("Repair or update the client with the normal official launcher", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "outdated metadata is not reported as a damaged official client");
                Check(!cr1.RecordingPatchPresent && cr1.Errors.Any(delegate(string e) { return e.IndexOf("missing recording patch", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "missing authorized recording patch is handled as an explicit missing prerequisite");
                Check(cr1.Instructions.Any(delegate(string s) { return s.IndexOf("will not inject", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "missing patch instruction states client files are not injected or restored automatically");
                Check(cr1.GateTargetStale && cr1.Warnings.Any(delegate(string w) { return w.IndexOf("Refresh the captured directory snapshot", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "compatibility report flags stale gate target from latest client log");
                Check(cr1.DecoderStatus == "operational_for_existing_capture_format" &&
                      cr1.Warnings.Any(delegate(string w) { return w.IndexOf("Decoder compatibility requires revalidation", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "compatibility report identifies decoder format compatibility and required revalidation");
                Check(cr1.Instructions.Any(delegate(string s) { return s.IndexOf("NEW version-specific manifest", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "outdated metadata instructions describe new version-specific manifest without overwriting history");
                Check(File.Exists(cr1.InventoryFile) && File.Exists(cr1.ReportJsonFile) && File.Exists(cr1.ReportTextFile) && File.Exists(cr1.LatestReportFile),
                    "compatibility check writes read-only inventory and compatibility report files");
                var invDoc = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(cr1.InventoryFile, Encoding.UTF8)));
                Check(MiniJson.Bool(invDoc, "read_only") && !MiniJson.Bool(invDoc, "client_files_modified") &&
                      MiniJson.Long(invDoc, "package_count") == 5 && MiniJson.AsList(invDoc["packages"]).Count == 5,
                    "package inventory records read-only snapshot of installed packages");
                string compatMetaRoot = compatCfg.CompatibilityRoot;
                Check(File.Exists(Path.Combine(compatMetaRoot, "versions", "1.0.1.16.json")) &&
                      File.Exists(Path.Combine(compatMetaRoot, "versions", "1.0.1.21.json")),
                    "version-specific metadata files created for metadata version and installed version");
                Check(cr1.LastVerifiedVersion == "", "new client version is not automatically marked verified by inventory read");
                Check(SnapshotTree(compatSaved) == compatSavedBefore, "compatibility check is read-only for the official client installation");
                Check(SessionStore.Sha256File(compatOldManifest) == compatOldManifestHash, "compatibility check preserves previous recording manifest");
                string metaOldBytes = File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.16.json"), Encoding.UTF8);
                string metaNewBefore = File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.21.json"), Encoding.UTF8);
                int reportsBefore = Directory.GetFiles(Path.Combine(compatMetaRoot, "reports")).Length;
                ClientCompatibilityReport cr1b = ClientCompatibility.Check(compatCfg, true);
                Check(cr1b.Status == "incompatible" && Directory.GetFiles(Path.Combine(compatMetaRoot, "reports")).Length > reportsBefore,
                    "repeated compatibility check appends new report snapshots");
                Check(File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.16.json"), Encoding.UTF8) == metaOldBytes &&
                      File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.21.json"), Encoding.UTF8) == metaNewBefore,
                    "historical version-specific metadata preserved across repeated checks");

                // Prepare workflow with missing prerequisites and a prepared authorized patch artifact.
                string preparedArtifactPath = ClientCompatibility.PreparedPatchPath(compatCfg, "1.0.1.21");
                Directory.CreateDirectory(Path.GetDirectoryName(preparedArtifactPath));
                File.WriteAllText(preparedArtifactPath,
                    "IsAuth=True\nClientUrlQueryUrlRelease=\"http://127.0.0.1:43480/query_client_url\"\nBlockSavedLogFile=False\n", Encoding.ASCII);
                EnvironmentPreparationResult prepManual = ClientCompatibility.Prepare(compatCfg);
                Check(prepManual.PreparationStatus == "manual_steps_remaining" && prepManual.Report.Status == "incompatible",
                    "Prepare with outdated metadata/missing patch reports manual steps remaining and keeps Incompatible");
                Check(prepManual.PreparedPatchValid && prepManual.CompletedSteps.Any(delegate(string s) { return s.IndexOf("Validated prepared authorized keep-auth recording patch artifact", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "Prepare validates the prepared keep-auth patch artifact without installing it");
                Check(prepManual.ManualSteps.Any(delegate(string s) { return s.IndexOf("prepared authorized keep-auth recording patch artifact", StringComparison.OrdinalIgnoreCase) >= 0 && s.IndexOf("does not copy", StringComparison.OrdinalIgnoreCase) >= 0; }) &&
                      prepManual.ManualSteps.Any(delegate(string s) { return s.IndexOf("NEW version-specific manifest", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "Prepare lists clear minimal manual steps for patch installation and manifest refresh");
                Check(prepManual.CompletedSteps.Any(delegate(string s) { return s.IndexOf("read-only package inventory", StringComparison.OrdinalIgnoreCase) >= 0; }) &&
                      prepManual.CompletedSteps.Any(delegate(string s) { return s.IndexOf("no client file was modified", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "Prepare records supported read-only preparation steps");
                Check(File.Exists(prepManual.PreparationFile), "Prepare writes a versioned preparation record");
                Check(SnapshotTree(compatSaved) == compatSavedBefore, "Prepare workflow leaves official client files untouched");
                Check(File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.16.json"), Encoding.UTF8) == metaOldBytes &&
                      SessionStore.Sha256File(compatOldManifest) == compatOldManifestHash,
                    "Prepare workflow preserves previous version metadata and recording manifest");

                // Complete prerequisites for 1.0.1.21: new manifest matching installed files, keep-auth patch, new metadata.
                var newFiles = new Dictionary<string, long>();
                newFiles["pak-one.pak"] = 10;
                newFiles["pak-one.ucas"] = 5;
                newFiles["pak-mod.pak"] = 25;
                newFiles["pak-added.pak"] = 40;
                newFiles["pak-added.ucas"] = 6;
                WriteCompatManifest(compatNewManifest, "1.0.1.21", newFiles);
                Directory.CreateDirectory(Path.Combine(compatProject, "Content", "Paks"));
                string compatPatchPath = Path.Combine(compatProject, "Content", "Paks", "pakchunk0-zzPatch-WindowsClient_999_P.pak");
                File.WriteAllText(compatPatchPath,
                    "IsAuth=True\nClientUrlQueryUrlRelease=\"http://127.0.0.1:43480/query_client_url\"\nBlockSavedLogFile=False\n", Encoding.ASCII);
                compatCfg.OfficialManifest = compatNewManifest;
                ClientCompatibilityReport cr2 = ClientCompatibility.Check(compatCfg, true);
                Check(cr2.Status == "unverified", "matching inventory and prerequisites without verification are Unverified, not Verified: " + cr2.Status);
                Check(cr2.Errors.Count == 0 && cr2.AddedCount == 0 && cr2.RemovedCount == 0 && cr2.ModifiedCount == 0 && cr2.RecordingPatchPresent,
                    "updated manifest and keep-auth patch satisfy recording prerequisites");
                Check(cr2.Message.IndexOf("has not been verified", StringComparison.OrdinalIgnoreCase) >= 0 &&
                      cr2.Instructions.Any(delegate(string s) { return s.IndexOf("permitted real official gameplay recording", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "unverified status is explained and requires permitted real recording verification");
                EnvironmentPreparationResult prepUnverified = ClientCompatibility.Prepare(compatCfg);
                Check(prepUnverified.PreparationStatus == "prepared_unverified" && prepUnverified.Report.Status == "unverified" && !prepUnverified.Report.RealClientCaptureVerified,
                    "Prepare with valid prerequisites stays Unverified until permitted real gameplay capture");
                Check(prepUnverified.PreparationText.IndexOf("UNVERIFIED", StringComparison.Ordinal) >= 0 &&
                      prepUnverified.PreparationText.IndexOf("Actual gameplay capture is not verified", StringComparison.OrdinalIgnoreCase) >= 0,
                    "Prepare result clearly distinguishes preparation/unverified from verified gameplay capture: " + prepUnverified.PreparationText);
                Check(File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.16.json"), Encoding.UTF8) == metaOldBytes,
                    "older version metadata remains byte-identical after newer version check");
                Check(SessionStore.Sha256File(compatOldManifest) == compatOldManifestHash, "previous manifest remains untouched after new manifest check");
                using (var readyForm = new MainForm(compatCfg))
                {
                    readyForm.TestModeNoDialogs = true;
                    readyForm.Show();
                    Application.DoEvents();
                    readyForm.TestRefreshUi();
                    Check(readyForm.TestIsRecordEnabled(), "Record is enabled for Official Server when prerequisites are satisfied and compatibility is Unverified");
                    readyForm.TestPrepareEnvironment();
                    Check(readyForm.TestPreparationResult() != null && readyForm.TestPreparationResult().PreparationStatus == "prepared_unverified" &&
                          readyForm.TestLogText.IndexOf("Prepare Recording Environment result [prepared_unverified]", StringComparison.Ordinal) >= 0,
                        "GUI Prepare Recording Environment runs, rechecks compatibility and reports unverified state");
                    readyForm.Close();
                    Application.DoEvents();
                }
                Check(ClientCompatibility.MarkRecordingVerified(compatCfg, "1.0.1.21", "compat-selftest-session"), "verified recording marker updates version metadata");
                ClientCompatibilityReport cr3 = ClientCompatibility.Check(compatCfg, true);
                Check(cr3.Status == "verified" && cr3.StatusText == "Verified" && cr3.LastVerifiedVersion == "1.0.1.21" && cr3.RealClientCaptureVerified,
                    "verified recording version yields Verified status and last verified recording version: " + cr3.Status + " / " + cr3.LastVerifiedVersion);
                EnvironmentPreparationResult prepVerified = ClientCompatibility.Prepare(compatCfg);
                Check(prepVerified.PreparationStatus == "prepared_verified" && prepVerified.PreparationText.IndexOf("permitted real-client gameplay capture is recorded", StringComparison.OrdinalIgnoreCase) >= 0,
                    "Prepare distinguishes compatibility verified with recorded gameplay capture from unverified state");
                Check(File.Exists(Path.Combine(compatMetaRoot, "versions", "history", "1.0.1.21-" + "archive.json")) ||
                      Directory.GetFiles(Path.Combine(compatMetaRoot, "versions", "history"), "1.0.1.21-*.json").Length > 0,
                    "verification archives prior version metadata in history");
                Check(File.ReadAllText(Path.Combine(compatMetaRoot, "versions", "1.0.1.16.json"), Encoding.UTF8) == metaOldBytes,
                    "1.0.1.16 metadata preserved after 1.0.1.21 verification");
                StartPlan compatPlan = new RecorderEngine(compatCfg).BuildPlan();
                Check(compatPlan.Errors.Count == 0 && compatPlan.Warnings.Any(delegate(string w) { return w.IndexOf("verified", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "official preflight accepts verified 1.0.1.21 compatibility configuration");
                string compatPrivateBefore = SnapshotTree(saved);
                compatCfg.Environment = "private";
                Check(compatCfg.ActiveSavedDir == saved && compatCfg.ActiveManifestPath == Path.Combine(repoRoot, "data", "manifest.json") &&
                      compatCfg.OfficialSavedDir == compatSaved && compatCfg.OfficialManifest == compatNewManifest,
                    "official compatibility metadata does not change private profile isolation");
                compatCfg.Environment = "official";
                Check(SnapshotTree(saved) == compatPrivateBefore, "compatibility workflow leaves private client profile untouched");

                // Missing recording prerequisite must stay actionable and incompatible.
                File.Delete(compatPatchPath);
                ClientCompatibilityReport crNoPatch = ClientCompatibility.Check(compatCfg, false);
                Check(crNoPatch.Status == "incompatible" && !crNoPatch.RecordingPatchPresent &&
                      crNoPatch.Errors.Any(delegate(string e) { return e.IndexOf("missing recording patch", StringComparison.OrdinalIgnoreCase) >= 0; }) &&
                      crNoPatch.Instructions.Any(delegate(string s) { return s.IndexOf("will not inject", StringComparison.OrdinalIgnoreCase) >= 0; }),
                    "verified version with missing patch becomes Incompatible with clear missing-prerequisite instructions");
                Check(crNoPatch.Message.IndexOf("not prepared for authorized recording", StringComparison.OrdinalIgnoreCase) >= 0 ||
                      crNoPatch.Message.IndexOf("missing recording patch", StringComparison.OrdinalIgnoreCase) >= 0,
                    "missing prerequisite message is specific and actionable");

                // GUI compatibility section displays update mismatch and action; cached metadata must show Incompatible.
                compatCfg.OfficialManifest = compatOldManifest;
                using (var compatForm = new MainForm(compatCfg))
                {
                    compatForm.TestModeNoDialogs = true;
                    compatForm.Show();
                    Application.DoEvents();
                    ClientCompatibilityReport uiReport = compatForm.TestCompatibilityReport();
                    string uiText = compatForm.TestCompatibilityMessages();
                    Check(uiReport != null && uiReport.Status == "incompatible", "GUI startup automatically checks installed official client compatibility");
                    Check(uiText.IndexOf("Installed client: 1.0.1.21", StringComparison.Ordinal) >= 0 &&
                          uiText.IndexOf("Compatibility status: Incompatible", StringComparison.Ordinal) >= 0,
                        "GUI compatibility section displays installed version and status: " + uiText.Replace("\n", " | "));
                    Check(uiText.IndexOf("5 installed, 4 in metadata (+2 / -1 / ~1)", StringComparison.Ordinal) >= 0,
                        "GUI compatibility section displays package inventory summary");
                    Check(uiText.IndexOf("Last verified recording version:", StringComparison.Ordinal) >= 0 &&
                          uiText.IndexOf("Last compatibility check: never", StringComparison.Ordinal) < 0,
                        "GUI compatibility section displays last verified version and last check time");
                    Check(uiText.IndexOf("healthy", StringComparison.OrdinalIgnoreCase) >= 0 &&
                          uiText.IndexOf("needs repair", StringComparison.OrdinalIgnoreCase) < 0 &&
                          uiText.IndexOf("requires repair", StringComparison.OrdinalIgnoreCase) < 0,
                        "GUI updated-client message explains mismatch without suggesting client repair");
                    compatForm.TestCheckCompatibility();
                    Check(compatForm.TestLogText.IndexOf("Client compatibility: Incompatible", StringComparison.Ordinal) >= 0 &&
                          compatForm.TestLogText.IndexOf("Compatibility next step 1:", StringComparison.Ordinal) >= 0,
                        "Check Client Compatibility action logs report and actionable next steps");
                    compatForm.TestRefreshUi();
                    Check(!compatForm.TestIsRecordEnabled(), "Record is disabled for Official Server while compatibility is Incompatible");
                    compatForm.TestPrepareEnvironment();
                    Check(compatForm.TestPreparationResult() != null &&
                          compatForm.TestPreparationResult().PreparationStatus == "manual_steps_remaining" &&
                          compatForm.TestLogText.IndexOf("Prepare Recording Environment result [manual_steps_remaining]", StringComparison.Ordinal) >= 0,
                        "Prepare Recording Environment reports remaining manual requirements");
                    Check(compatForm.TestLogText.IndexOf("Manual requirement / next step:", StringComparison.Ordinal) >= 0 &&
                          compatForm.TestIsRecordEnabled() == false,
                        "Prepare logs manual instructions and keeps Record disabled until prerequisites are satisfied");
                    compatForm.Close();
                    Application.DoEvents();
                }
                WriteOfficialPatch(43180);

                // 4. Recorder process failure preserves data and marks interruption.
                Check(engine.StartSession(true, out err), "third private session starts for failure test: " + err);
                var failReplay = StartReplay(cfg.RecorderPort, "recselftest6", LoginReqs("recselftest6", 30, 10910), 180);
                WaitFor(delegate { return engine.GetSnapshot().Outgoing > 0; }, 6000);
                EngineSnapshot failSnap = engine.GetSnapshot();
                int recPid;
                int.TryParse(failSnap.RecorderPid, out recPid);
                try { if (recPid > 0) Process.GetProcessById(recPid).Kill(); } catch { }
                bool interrupted = WaitFor(delegate { return engine.GetSnapshot().State == RecorderState.Error; }, 8000);
                Check(interrupted, "recorder process failure detected as Error state");
                string failDir = engine.SessionDir;
                WaitFor(delegate { return File.Exists(Path.Combine(failDir, "MANIFEST.sha256")); }, 5000);
                if (File.Exists(Path.Combine(failDir, "session.json")))
                {
                    var fm = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(Path.Combine(failDir, "session.json"), Encoding.UTF8)));
                    Check(MiniJson.Str(fm, "status") == "interrupted" && MiniJson.Bool(fm, "interrupted"), "failed recording marked interrupted in metadata");
                    Check(MiniJson.Str(fm, "interruption_reason").IndexOf("Recorder process exited", StringComparison.OrdinalIgnoreCase) >= 0, "interruption reason recorded");
                    int nf;
                    Check(ManifestValid(failDir, out nf), "interrupted session manifest still valid");
                }
                try { if (!failReplay.HasExited) failReplay.Kill(); } catch { }
                try { failReplay.WaitForExit(1500); } catch { }

                // 5. Interrupted-session recovery from an unfinished session on disk.
                string fakeId = "20990101-000000-private";
                string fakeDir = Path.Combine(recRoot, "private", fakeId);
                Directory.CreateDirectory(Path.Combine(fakeDir, "server"));
                File.WriteAllText(Path.Combine(fakeDir, "server", "partial.txt"), "preserved", Encoding.UTF8);
                File.WriteAllText(Path.Combine(fakeDir, "server", "mitm-1-1.log"),
                    "{\"kind\":\"app\",\"t_ms\":1000,\"dir\":\"c2s\",\"cmd\":10001,\"len\":10}\n" +
                    "{\"kind\":\"app\",\"t_ms\":2000,\"dir\":\"s2c\",\"cmd\":10002,\"len\":5}\n" +
                    "{\"kind\":\"app\",\"t_ms\":62000,\"dir\":\"c2s\",\"cmd\":10303,\"len\":10}\n", Encoding.UTF8);
                var fakeMeta = new Dictionary<string, object>();
                fakeMeta["id"] = fakeId;
                fakeMeta["environment"] = "private";
                fakeMeta["environment_label"] = "Tinsley Private Server";
                fakeMeta["status"] = "recording";
                fakeMeta["started_at"] = SessionStore.Iso(DateTime.UtcNow.AddMinutes(-5));
                fakeMeta["session_dir"] = fakeDir;
                fakeMeta["saved_dir"] = Path.Combine(tempRoot, "empty-client-saved");
                fakeMeta["baseline_logs"] = new List<object>();
                SessionStore.AtomicWrite(Path.Combine(fakeDir, "session.json"), MiniJson.Serialize(fakeMeta));
                AppConfig recoverCfg = BaseConfig(recRoot, saved);
                recoverCfg.RepoRoot = Path.Combine(tempRoot, "isolated-recovery-repo");
                var recoverEngine = new RecorderEngine(recoverCfg);
                recoverEngine.RecoverInterruptedSessions();
                var recoveredMeta = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(Path.Combine(fakeDir, "session.json"), Encoding.UTF8)));
                Check(MiniJson.Str(recoveredMeta, "status") == "interrupted" && MiniJson.Bool(recoveredMeta, "interrupted"), "unfinished session recovered as interrupted");
                Check(File.Exists(Path.Combine(fakeDir, "server", "partial.txt")), "recovery preserved existing partial files");
                Check(File.Exists(Path.Combine(fakeDir, "MANIFEST.sha256")) && File.Exists(Path.Combine(fakeDir, "README.txt")), "recovery wrote manifest and README");
                Check(recoverEngine.RecoveredSessions.Contains(fakeId), "recovered session reported");
                Check(MiniJson.Long(recoveredMeta, "active_duration_ms") == 61000 &&
                      MiniJson.Long(recoveredMeta, "recovered_capture_span_ms") == 61000 &&
                      MiniJson.Long(recoveredMeta, "recovered_max_inter_event_gap_ms") == 60000 &&
                      MiniJson.Long(recoveredMeta, "recovered_app_events_from_raw") == 3 &&
                      MiniJson.Long(recoveredMeta, "outgoing_events") == 2 && MiniJson.Long(recoveredMeta, "incoming_events") == 1 &&
                      !MiniJson.Bool(recoveredMeta, "capture_complete") && MiniJson.Str(recoveredMeta, "status") == "interrupted",
                    "recovery computes active duration, raw counts and idle gap from preserved capture without marking complete");

                // 5a. Accelerated high-volume recovery workload: 100,000 synthetic app events (~20 h equivalent volume at 1.4/s).
                string stressId = "20990102-000000-private";
                string stressDir = Path.Combine(recRoot, "private", stressId);
                Directory.CreateDirectory(Path.Combine(stressDir, "server"));
                var stressSb = new StringBuilder(100000 * 80);
                for (int i = 0; i < 100000; i++)
                {
                    stressSb.Append("{\"kind\":\"app\",\"t_ms\":").Append(i * 100)
                        .Append(",\"dir\":\"").Append((i % 2 == 0) ? "c2s" : "s2c")
                        .Append("\",\"cmd\":").Append((i % 2 == 0) ? "10001" : "10002")
                        .Append(",\"len\":64}\n");
                }
                File.WriteAllText(Path.Combine(stressDir, "server", "mitm-stress.log"), stressSb.ToString(), Encoding.UTF8);
                var stressMeta = new Dictionary<string, object>();
                stressMeta["id"] = stressId;
                stressMeta["environment"] = "private";
                stressMeta["environment_label"] = "Tinsley Private Server";
                stressMeta["status"] = "recording";
                stressMeta["started_at"] = SessionStore.Iso(DateTime.UtcNow.AddMinutes(-5));
                stressMeta["session_dir"] = stressDir;
                stressMeta["saved_dir"] = Path.Combine(tempRoot, "empty-client-saved");
                stressMeta["baseline_logs"] = new List<object>();
                SessionStore.AtomicWrite(Path.Combine(stressDir, "session.json"), MiniJson.Serialize(stressMeta));
                var stressWatch = Stopwatch.StartNew();
                recoverEngine.RecoverInterruptedSessions();
                stressWatch.Stop();
                var stressOut = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(Path.Combine(stressDir, "session.json"), Encoding.UTF8)));
                Check(MiniJson.Long(stressOut, "active_duration_ms") == 9999900 &&
                      MiniJson.Long(stressOut, "outgoing_events") == 50000 && MiniJson.Long(stressOut, "incoming_events") == 50000 &&
                      MiniJson.Long(stressOut, "recovered_app_events_from_raw") == 100000 &&
                      MiniJson.Long(stressOut, "recovered_max_inter_event_gap_ms") == 100,
                    "accelerated 100,000-event recovery parses span/counts/gap accurately");
                Check(stressWatch.Elapsed.TotalSeconds < 20.0,
                    "accelerated 100,000-event recovery completes in bounded time (" + stressWatch.ElapsedMilliseconds + " ms)");

                // 5b. Actual crashed app process recovery: child records, gets killed, parent recovers and stops orphan backend.
                string crashRoot = Path.Combine(tempRoot, "recordings-crash");
                string exePath = Process.GetCurrentProcess().MainModule.FileName;
                var childPsi = new ProcessStartInfo(exePath, "--selftest-child-record \"" + crashRoot + "\" \"" + saved + "\"");
                childPsi.UseShellExecute = false;
                childPsi.CreateNoWindow = true;
                var child = Process.Start(childPsi);
                string crashMeta = null;
                WaitFor(delegate
                {
                    try
                    {
                        if (!Directory.Exists(Path.Combine(crashRoot, "private"))) return false;
                        foreach (string d in Directory.GetDirectories(Path.Combine(crashRoot, "private")))
                        {
                            string mp = Path.Combine(d, "session.json");
                            if (File.Exists(mp))
                            {
                                var md = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(mp, Encoding.UTF8)));
                                if (MiniJson.Str(md, "status") == "waiting_for_game_connection" && MiniJson.Long(md, "recorder_pid") > 0)
                                {
                                    crashMeta = mp;
                                    return true;
                                }
                            }
                        }
                    }
                    catch { }
                    return false;
                }, 15000);
                Check(crashMeta != null, "child recorder process started an unfinished session");
                try { if (!child.HasExited) child.Kill(); } catch { }
                try { child.WaitForExit(3000); } catch { }
                if (crashMeta != null)
                {
                    AppConfig crashCfg = BaseConfig(crashRoot, saved, 43280, 43210, 43200, 43281);
                    var crashEngine = new RecorderEngine(crashCfg);
                    crashEngine.RecoverInterruptedSessions();
                    var cm = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(crashMeta, Encoding.UTF8)));
                    Check(MiniJson.Str(cm, "status") == "interrupted" && MiniJson.Bool(cm, "interrupted"), "crashed app session recovered as interrupted");
                    int nm;
                    Check(ManifestValid(Path.GetDirectoryName(crashMeta), out nm), "crashed app session manifest valid after recovery");
                    bool portsFreed = WaitFor(delegate
                    {
                        return NetHelper.ListeningPids(43200).Count == 0 && NetHelper.ListeningPids(43210).Count == 0 && NetHelper.ListeningPids(43280).Count == 0;
                    }, 5000);
                    Check(portsFreed, "recovery stopped orphaned backend processes from crashed app");
                }

                // 6. UI smoke test: real MainForm starts/stops backend through its controls, filters/search/clear log.
                string recRoot2 = Path.Combine(tempRoot, "recordings-ui");
                AppConfig uiCfg = BaseConfig(recRoot2, saved);
                using (var form = new MainForm(uiCfg))
                {
                    form.TestModeNoDialogs = true;
                    form.Show();
                    Application.DoEvents();
                    Check(form.Visible, "application window starts and is visible");
                    form.TestStressLog(12000);
                    Pump(100);
                    Check(form.TestLogLength > 0 && form.TestLogLength <= 185000 &&
                          form.TestLogText.IndexOf("Synthetic sustained log entry 11999", StringComparison.Ordinal) >= 0,
                        "bounded plain-text live log survives 12,000-entry burst without RichEdit crash");
                    form.TestClearDisplay();
                    Pump(150);
                    form.OnRecordClick();
                    bool uiWaiting = WaitFor(delegate { return form.Engine.GetSnapshot().State == RecorderState.WaitingForGameConnection; }, 15000);
                    Check(uiWaiting, "UI Record control starts backend and reaches Waiting for game connection");
                    string uiOut;
                    ReplaySync(uiCfg.RecorderPort, "recselftest7", LoginReqs("recselftest7", 6, 10910), 150, out uiOut);
                    bool uiCounters = WaitFor(delegate { var s = form.Engine.GetSnapshot(); return s.Incoming > 0 && s.Outgoing > 0 && form.TestLogLength > 0; }, 5000);
                    Check(uiCounters, "UI updates live incoming/outgoing counters and live log after client traffic");
                    form.TestSetSearch("Observed");
                    Pump(150);
                    form.TestRefreshUi();
                    bool searchHit = form.TestLogText.IndexOf("Observed", StringComparison.Ordinal) >= 0;
                    Check(searchHit, "live log search filters displayed entries");
                    form.TestSetSearch("");
                    form.TestSetFilter("Error");
                    Pump(150);
                    form.TestRefreshUi();
                    Check(form.TestLogText.Trim().Length == 0, "live log severity filter shows no entries for Error level in clean run");
                    form.TestSetFilter("All levels");
                    Pump(150);
                    form.TestRefreshUi();
                    long beforeClear = form.Engine.GetSnapshot().Outgoing;
                    form.TestClearDisplay();
                    Pump(400);
                    form.TestRefreshUi();
                    string clearedText = form.TestLogText;
                    Check(clearedText.IndexOf("Displayed log cleared", StringComparison.Ordinal) >= 0 && form.Engine.GetSnapshot().Outgoing == beforeClear,
                        "Clear Display clears UI log without touching recording data");
                    using (var hf = new HistoryForm(form.Engine))
                    {
                        hf.Show();
                        Application.DoEvents();
                        Check(hf.Visible, "session history window opens with existing sessions");
                        hf.Close();
                    }
                    using (var sf = new SettingsForm(uiCfg))
                    {
                        sf.Show();
                        Application.DoEvents();
                        Check(sf.Visible, "settings window opens");
                        sf.Close();
                    }
                    form.OnStopClick();
                    bool uiDone = WaitFor(delegate { return form.Engine.GetSnapshot().State == RecorderState.Completed; }, 20000);
                    Check(uiDone, "UI Stop control finalizes session to Completed");
                    form.Close();
                    Application.DoEvents();
                }
                Check(Directory.Exists(Path.Combine(recRoot2, "private")), "UI session files written under recordings root");

                // 7. Graceful application shutdown during active recording finalizes the session.
                string recRoot3 = Path.Combine(tempRoot, "recordings-ui-close");
                AppConfig closeCfg = BaseConfig(recRoot3, saved);
                string closeSessionDir;
                using (var form2 = new MainForm(closeCfg))
                {
                    form2.TestModeNoDialogs = true;
                    form2.Show();
                    Application.DoEvents();
                    form2.OnRecordClick();
                    bool wait2 = WaitFor(delegate { return form2.Engine.GetSnapshot().State == RecorderState.WaitingForGameConnection; }, 15000);
                    Check(wait2, "second UI session reaches Waiting before close");
                    closeSessionDir = form2.Engine.SessionDir;
                    form2.Close();
                    Application.DoEvents();
                }
                if (!string.IsNullOrEmpty(closeSessionDir) && File.Exists(Path.Combine(closeSessionDir, "session.json")))
                {
                    var closedMeta = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(Path.Combine(closeSessionDir, "session.json"), Encoding.UTF8)));
                    Check(MiniJson.Str(closedMeta, "status") == "no_gameplay_captured" && MiniJson.Str(closedMeta, "finalization_status") == "finalized",
                        "application shutdown during empty recording finalizes cleanly as No gameplay captured: " + MiniJson.Str(closedMeta, "status"));
                    Check(File.Exists(Path.Combine(closeSessionDir, "MANIFEST.sha256")), "shutdown-finalized session has manifest");
                }
                else Check(false, "shutdown during recording produced a finalized session folder");
            }
            catch (Exception ex)
            {
                failures++;
                Console.WriteLine("FAIL: self-test exception: " + ex);
            }
            finally
            {
                try
                {
                    foreach (int port in new[] { 43100, 43110, 43180, 43181, 43200, 43210, 43280, 43281 })
                        foreach (int pid in NetHelper.ListeningPids(port))
                            if (NetHelper.ProcessName(pid).IndexOf("tinsley-server", StringComparison.OrdinalIgnoreCase) >= 0) NetHelper.KillPid(pid, 1500);
                    if (Directory.Exists(logsDir))
                    {
                        foreach (string f in Directory.GetFiles(logsDir))
                        {
                            string name = Path.GetFileName(f);
                            if (!baselineLogs.Contains(name)) { try { File.Delete(f); } catch { } }
                        }
                    }
                    CleanupTestAccounts();
                    if (Environment.GetEnvironmentVariable("TINSLEY_RECORDER_KEEP_TEST") == null)
                    {
                        try { Directory.Delete(tempRoot, true); } catch { }
                    }
                }
                catch { }
            }
            Console.WriteLine();
            Console.WriteLine("Tinsley Gameplay Recorder self-test: " + (failures == 0 ? "ALL PASS" : failures + " FAILURE(S)"));
            return failures == 0 ? 0 : 1;
        }
    }
}
