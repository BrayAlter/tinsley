using System;
using System.Collections.Generic;
using System.Diagnostics;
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

        private static AppConfig BaseConfig(string recRoot, string savedDir, int http, int psGate, int recGate, int recHttp)
        {
            var cfg = new AppConfig();
            cfg.RepoRoot = repoRoot;
            cfg.RecordingsRoot = recRoot;
            cfg.SavedDir = savedDir;
            cfg.Environment = "private";
            cfg.OfficialTarget = "127.0.0.1:30042";
            cfg.PsHttpPort = http;
            cfg.PsGatePort = psGate;
            cfg.RecorderPort = recGate;
            cfg.RecorderHttpPort = recHttp;
            cfg.MinFreeMb = 100;
            cfg.StallSeconds = 45;
            cfg.AutoScroll = true;
            cfg.RunDecoder = true;
            cfg.PythonExe = "python";
            cfg.ServerExeOverride = serverExe;
            cfg.ConfigPath = Path.Combine(tempRoot, "config.json");
            return cfg;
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
            string saved = Path.Combine(tempRoot, "Saved");
            Directory.CreateDirectory(Path.Combine(saved, "Logs"));
            Directory.CreateDirectory(Path.Combine(saved, "PersistentDownloadDir", "Paks", "BaseSpecial-1.0.0.99-Test"));
            File.WriteAllText(Path.Combine(saved, "Logs", "SilverPalace.log"), "Self-test client log\n", Encoding.UTF8);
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
                Check(File.Exists(Path.Combine(session1Dir, "client", "SilverPalace.log")), "client log associated when available");
                Check(MiniJson.Str(meta1, "client_version") == "1.0.0.99", "client version recorded: " + MiniJson.Str(meta1, "client_version"));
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
                cfg.OfficialTarget = "127.0.0.1:30042";
                bool startedOfficial = engine.StartSession(true, out err);
                Check(startedOfficial, "official profile starts in dedicated single-process mode: " + err);
                if (startedOfficial)
                {
                    EngineSnapshot osnap = engine.GetSnapshot();
                    Check(osnap.State == RecorderState.WaitingForGameConnection, "official recording waits for game connection");
                    Check(engine.SessionDir.IndexOf("recordings" + Path.DirectorySeparatorChar + "official", StringComparison.OrdinalIgnoreCase) >= 0,
                        "official profile uses separate output directory");
                    Dictionary<string, object> metaOff = engine.StopSession();
                    Check(MiniJson.Str(metaOff, "status") == "completed", "official no-traffic session finalizes cleanly");
                    Check(!MiniJson.Bool(metaOff, "capture_complete"), "official no-traffic session marks capture incomplete");
                }
                cfg.Environment = "private";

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
                var fakeMeta = new Dictionary<string, object>();
                fakeMeta["id"] = fakeId;
                fakeMeta["environment"] = "private";
                fakeMeta["environment_label"] = "Tinsley Private Server";
                fakeMeta["status"] = "recording";
                fakeMeta["started_at"] = SessionStore.Iso(DateTime.UtcNow.AddMinutes(-5));
                fakeMeta["session_dir"] = fakeDir;
                fakeMeta["baseline_logs"] = new List<object>();
                SessionStore.AtomicWrite(Path.Combine(fakeDir, "session.json"), MiniJson.Serialize(fakeMeta));
                engine.RecoverInterruptedSessions();
                var recoveredMeta = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(Path.Combine(fakeDir, "session.json"), Encoding.UTF8)));
                Check(MiniJson.Str(recoveredMeta, "status") == "interrupted" && MiniJson.Bool(recoveredMeta, "interrupted"), "unfinished session recovered as interrupted");
                Check(File.Exists(Path.Combine(fakeDir, "server", "partial.txt")), "recovery preserved existing partial files");
                Check(File.Exists(Path.Combine(fakeDir, "MANIFEST.sha256")) && File.Exists(Path.Combine(fakeDir, "README.txt")), "recovery wrote manifest and README");
                Check(engine.RecoveredSessions.Contains(fakeId), "recovered session reported");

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
                    Check(MiniJson.Str(closedMeta, "status") == "completed", "application shutdown during recording finalizes session cleanly");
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
