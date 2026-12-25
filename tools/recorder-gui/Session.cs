using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace TinsleyRecorder
{
    internal static class SessionStore
    {
        public static string Iso(DateTime dt)
        {
            return dt.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ", CultureInfo.InvariantCulture);
        }

        public static DateTime ParseIso(string s)
        {
            DateTime dt;
            if (DateTime.TryParse(s, CultureInfo.InvariantCulture, DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal, out dt))
                return dt;
            return DateTime.MinValue;
        }

        public static string HumanBytes(long bytes)
        {
            double n = bytes;
            string[] units = { "B", "KB", "MB", "GB", "TB" };
            int i = 0;
            while (Math.Abs(n) >= 1024 && i < units.Length - 1) { n /= 1024.0; i++; }
            return i == 0 ? ((long)n) + " B" : n.ToString("0.0", CultureInfo.InvariantCulture) + " " + units[i];
        }

        public static string HumanDuration(TimeSpan ts)
        {
            if (ts.TotalMilliseconds < 0) ts = TimeSpan.Zero;
            return string.Format(CultureInfo.InvariantCulture, "{0:00}:{1:00}:{2:00}", (int)ts.TotalHours, ts.Minutes, ts.Seconds);
        }

        public static void AtomicWrite(string path, string text)
        {
            string dir = Path.GetDirectoryName(path);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            string tmp = path + ".tmp-" + Guid.NewGuid().ToString("N");
            File.WriteAllText(tmp, text, new UTF8Encoding(false));
            if (File.Exists(path))
            {
                try { File.Replace(tmp, path, null); }
                catch { try { File.Delete(path); } catch { } File.Move(tmp, path); }
            }
            else File.Move(tmp, path);
        }

        public static void AppendEvent(string path, string text)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(path));
                using (var fs = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite))
                using (var sw = new StreamWriter(fs, new UTF8Encoding(false)))
                {
                    sw.WriteLine(DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture) + "  " + text);
                    sw.Flush();
                    fs.Flush(true);
                }
            }
            catch { }
        }

        public static string Sha256File(string path)
        {
            using (var sha = SHA256.Create())
            using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                byte[] hash = sha.ComputeHash(fs);
                var sb = new StringBuilder(hash.Length * 2);
                foreach (byte b in hash) sb.Append(b.ToString("x2"));
                return sb.ToString();
            }
        }

        public static bool CopyShared(string src, string dst)
        {
            try
            {
                string dir = Path.GetDirectoryName(dst);
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                using (var input = new FileStream(src, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var output = new FileStream(dst, FileMode.Create, FileAccess.Write, FileShare.Read))
                {
                    input.CopyTo(output);
                    output.Flush(true);
                }
                return true;
            }
            catch
            {
                return false;
            }
        }

        public static string GenerateSessionId(string envRoot, string envFolder)
        {
            string baseId = DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture) + "-" + envFolder;
            string id = baseId;
            int suffix = 2;
            while (Directory.Exists(Path.Combine(envRoot, id))) { id = baseId + "-" + suffix; suffix++; }
            return id;
        }

        public static List<string> WriteManifest(string sessionDir)
        {
            var manifest = new List<string>();
            string manifestPath = Path.Combine(sessionDir, "MANIFEST.sha256");
            var files = Directory.GetFiles(sessionDir, "*", SearchOption.AllDirectories)
                .Where(p => !string.Equals(Path.GetFullPath(p), Path.GetFullPath(manifestPath), StringComparison.OrdinalIgnoreCase))
                .OrderBy(p => p, StringComparer.OrdinalIgnoreCase).ToList();
            var lines = new List<string>();
            foreach (string f in files)
            {
                string rel = f.Substring(sessionDir.Length).TrimStart('\\', '/').Replace('\\', '/');
                string hash;
                try { hash = Sha256File(f); }
                catch { hash = "unreadable"; }
                lines.Add(hash + "  " + rel);
                manifest.Add(hash + "  " + rel);
            }
            AtomicWrite(manifestPath, string.Join("\n", lines.ToArray()) + (lines.Count > 0 ? "\n" : ""));
            return manifest;
        }

        public static string PackageSession(string sessionDir, string exportsRoot)
        {
            Directory.CreateDirectory(exportsRoot);
            string name = Path.GetFileName(sessionDir.TrimEnd('\\', '/'));
            string zip = Path.Combine(exportsRoot, name + ".zip");
            int n = 2;
            while (File.Exists(zip)) { zip = Path.Combine(exportsRoot, name + "-" + n + ".zip"); n++; }
            ZipFile.CreateFromDirectory(sessionDir, zip, CompressionLevel.Optimal, false);
            return zip;
        }

        public static List<Dictionary<string, object>> ListSessions(string recordingsRoot)
        {
            var result = new List<Dictionary<string, object>>();
            try
            {
                if (!Directory.Exists(recordingsRoot)) return result;
                foreach (string envDir in Directory.GetDirectories(recordingsRoot))
                {
                    string envName = Path.GetFileName(envDir);
                    if (envName != "official" && envName != "private") continue;
                    foreach (string sdir in Directory.GetDirectories(envDir))
                    {
                        string metaPath = Path.Combine(sdir, "session.json");
                        if (!File.Exists(metaPath)) continue;
                        try
                        {
                            var d = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(metaPath, Encoding.UTF8)));
                            if (!d.ContainsKey("session_dir")) d["session_dir"] = sdir;
                            result.Add(d);
                        }
                        catch { }
                    }
                }
            }
            catch { }
            result.Sort((a, b) => string.CompareOrdinal(MiniJson.Str(b, "started_at"), MiniJson.Str(a, "started_at")));
            return result;
        }

        public static void WriteReadme(string sessionDir, Dictionary<string, object> meta)
        {
            var sb = new StringBuilder();
            sb.AppendLine("Tinsley Gameplay Recorder session");
            sb.AppendLine("Session: " + MiniJson.Str(meta, "id"));
            sb.AppendLine("Environment: " + MiniJson.Str(meta, "environment_label", MiniJson.Str(meta, "environment")));
            sb.AppendLine("Status: " + MiniJson.Str(meta, "status"));
            sb.AppendLine("Finalization: " + MiniJson.Str(meta, "finalization_status", "unknown"));
            sb.AppendLine("Capture status: " + MiniJson.Str(meta, "capture_status", "unknown"));
            sb.AppendLine("Gameplay captured: " + (MiniJson.Bool(meta, "gameplay_captured") ? "yes" : "no"));
            sb.AppendLine("Recorder started: " + (MiniJson.Bool(meta, "recorder_started") ? "yes" : "no"));
            sb.AppendLine("Game connection established: " + (MiniJson.Bool(meta, "game_connection_established") ? "yes" : "no"));
            sb.AppendLine("Started: " + MiniJson.Str(meta, "started_at"));
            sb.AppendLine("Ended: " + MiniJson.Str(meta, "ended_at"));
            sb.AppendLine("Duration: " + SessionStore.HumanDuration(TimeSpan.FromMilliseconds(MiniJson.Long(meta, "duration_ms"))));
            sb.AppendLine("Recorder target: " + MiniJson.Str(meta, "recorder_target"));
            if (MetaHasText(meta, "saved_dir")) sb.AppendLine("Client Saved folder: " + MiniJson.Str(meta, "saved_dir"));
            if (MetaHasText(meta, "official_manifest")) sb.AppendLine("Official recording manifest: " + MiniJson.Str(meta, "official_manifest"));
            if (MetaHasText(meta, "compatibility_status")) sb.AppendLine("Client compatibility at start: " + MiniJson.Str(meta, "compatibility_status") +
                " (installed " + MiniJson.Str(meta, "compatibility_installed_version") + ", metadata " + MiniJson.Str(meta, "compatibility_metadata_version") + ")");
            if (MetaHasText(meta, "compatibility_version_marked_verified")) sb.AppendLine("Compatibility marked verified for version: " + MiniJson.Str(meta, "compatibility_version_marked_verified"));
            sb.AppendLine("Incoming events: " + MiniJson.Long(meta, "incoming_events"));
            sb.AppendLine("Outgoing events: " + MiniJson.Long(meta, "outgoing_events"));
            sb.AppendLine("Captured bytes: " + MiniJson.Long(meta, "capture_bytes"));
            sb.AppendLine("Capture complete: " + (MiniJson.Bool(meta, "capture_complete") ? "yes" : "no"));
            sb.AppendLine("Interrupted: " + (MiniJson.Bool(meta, "interrupted") ? "yes" : "no"));
            if (MiniJson.Bool(meta, "interrupted")) sb.AppendLine("Interruption reason: " + MiniJson.Str(meta, "interruption_reason"));
            if (MetaHasText(meta, "diagnosis")) sb.AppendLine("Diagnosis: " + MiniJson.Str(meta, "diagnosis"));
            if (MetaHasText(meta, "error")) sb.AppendLine("Error: " + MiniJson.Str(meta, "error"));
            sb.AppendLine("Warnings: " + MiniJson.Long(meta, "warnings"));
            sb.AppendLine("Client version: " + MiniJson.Str(meta, "client_version", "unknown"));
            sb.AppendLine("Private server commit: " + MiniJson.Str(meta, "server_commit", "unknown"));
            sb.AppendLine();
            sb.AppendLine("Contents:");
            sb.AppendLine("- server/: raw recorder capture logs (mitm-*.log JSONL), recorder.log, optional server_ps.log and auxiliary gateway logs");
            sb.AppendLine("- client/: associated client logs copied at finalization when configured");
            sb.AppendLine("- decoded/: optional analyzer timelines (observed decoded events) when Python tooling is available");
            sb.AppendLine("- session.json: machine-readable session manifest and counters");
            sb.AppendLine("- MANIFEST.sha256: SHA-256 integrity manifest for every file in this session");
            sb.AppendLine("- session-events.log: recording lifecycle, pause/resume markers, connection boundaries");
            sb.AppendLine();
            sb.AppendLine("Pause semantics: pause stops capture persistence while network forwarding and the game connection continue; gameplay during a pause is not persisted and is recorded as a gap in session metadata and capture markers.");
            sb.AppendLine("All evidence is local. Account credentials, tokens and login payloads are not displayed in the recorder UI or copied into session metadata.");
            AtomicWrite(Path.Combine(sessionDir, "README.txt"), sb.ToString());
        }

        private static bool MetaHasText(Dictionary<string, object> meta, string key)
        {
            if (meta == null || !meta.ContainsKey(key) || meta[key] == null) return false;
            return Convert.ToString(meta[key], CultureInfo.InvariantCulture).Length > 0;
        }
    }
}
