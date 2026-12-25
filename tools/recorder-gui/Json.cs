using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace TinsleyRecorder
{
    /// <summary>Small dependency-free JSON reader/writer for local config and session metadata.</summary>
    internal static class MiniJson
    {
        public static object Parse(string s)
        {
            int i = 0;
            object v = ParseValue(s, ref i);
            SkipWs(s, ref i);
            return v;
        }

        private static void SkipWs(string s, ref int i)
        {
            while (i < s.Length && char.IsWhiteSpace(s[i])) i++;
        }

        private static object ParseValue(string s, ref int i)
        {
            SkipWs(s, ref i);
            if (i >= s.Length) return null;
            char c = s[i];
            if (c == '{')
            {
                i++;
                var d = new Dictionary<string, object>(StringComparer.Ordinal);
                SkipWs(s, ref i);
                if (i < s.Length && s[i] == '}') { i++; return d; }
                while (i < s.Length)
                {
                    SkipWs(s, ref i);
                    if (i >= s.Length || s[i] != '"') break;
                    string k = ParseString(s, ref i);
                    SkipWs(s, ref i);
                    if (i < s.Length && s[i] == ':') i++;
                    object v = ParseValue(s, ref i);
                    d[k] = v;
                    SkipWs(s, ref i);
                    if (i < s.Length && s[i] == ',') { i++; continue; }
                    if (i < s.Length && s[i] == '}') { i++; break; }
                    break;
                }
                return d;
            }
            if (c == '[')
            {
                i++;
                var l = new List<object>();
                SkipWs(s, ref i);
                if (i < s.Length && s[i] == ']') { i++; return l; }
                while (i < s.Length)
                {
                    l.Add(ParseValue(s, ref i));
                    SkipWs(s, ref i);
                    if (i < s.Length && s[i] == ',') { i++; continue; }
                    if (i < s.Length && s[i] == ']') { i++; break; }
                    break;
                }
                return l;
            }
            if (c == '"') return ParseString(s, ref i);
            if (string.Compare(s, i, "true", 0, 4, StringComparison.Ordinal) == 0) { i += 4; return true; }
            if (string.Compare(s, i, "false", 0, 5, StringComparison.Ordinal) == 0) { i += 5; return false; }
            if (string.Compare(s, i, "null", 0, 4, StringComparison.Ordinal) == 0) { i += 4; return null; }
            int start = i;
            while (i < s.Length && "-+0123456789.eE".IndexOf(s[i]) >= 0) i++;
            string num = s.Substring(start, i - start);
            double dval;
            if (double.TryParse(num, NumberStyles.Float, CultureInfo.InvariantCulture, out dval))
            {
                if (dval >= long.MinValue && dval <= long.MaxValue && Math.Floor(dval) == dval && num.IndexOf('.') < 0 && num.IndexOf('e') < 0 && num.IndexOf('E') < 0)
                    return (long)dval;
                return dval;
            }
            return null;
        }

        private static string ParseString(string s, ref int i)
        {
            var sb = new StringBuilder();
            i++; // opening quote
            while (i < s.Length)
            {
                char c = s[i++];
                if (c == '"') break;
                if (c != '\\') { sb.Append(c); continue; }
                if (i >= s.Length) break;
                char e = s[i++];
                switch (e)
                {
                    case 'n': sb.Append('\n'); break;
                    case 'r': sb.Append('\r'); break;
                    case 't': sb.Append('\t'); break;
                    case 'b': sb.Append('\b'); break;
                    case 'f': sb.Append('\f'); break;
                    case '"': sb.Append('"'); break;
                    case '\\': sb.Append('\\'); break;
                    case '/': sb.Append('/'); break;
                    case 'u':
                        if (i + 4 <= s.Length)
                        {
                            string hex = s.Substring(i, 4);
                            int code;
                            if (int.TryParse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out code))
                                sb.Append((char)code);
                            i += 4;
                        }
                        break;
                    default: sb.Append(e); break;
                }
            }
            return sb.ToString();
        }

        public static string Serialize(object value, bool pretty = true)
        {
            var sb = new StringBuilder();
            WriteValue(sb, value, pretty, 0);
            return sb.ToString();
        }

        private static void WriteValue(StringBuilder sb, object v, bool pretty, int depth)
        {
            if (v == null) { sb.Append("null"); return; }
            if (v is bool) { sb.Append(((bool)v) ? "true" : "false"); return; }
            if (v is int || v is long || v is uint || v is ulong)
            {
                sb.Append(Convert.ToString(v, CultureInfo.InvariantCulture));
                return;
            }
            if (v is float || v is double || v is decimal)
            {
                sb.Append(Convert.ToDouble(v, CultureInfo.InvariantCulture).ToString("R", CultureInfo.InvariantCulture));
                return;
            }
            if (v is string) { WriteString(sb, (string)v); return; }
            var dict = v as IDictionary;
            if (dict != null)
            {
                sb.Append('{');
                bool first = true;
                foreach (DictionaryEntry e in dict)
                {
                    if (!first) sb.Append(',');
                    first = false;
                    if (pretty) { sb.Append('\n'); sb.Append(' ', (depth + 1) * 2); }
                    WriteString(sb, Convert.ToString(e.Key, CultureInfo.InvariantCulture));
                    sb.Append(pretty ? ": " : ":");
                    WriteValue(sb, e.Value, pretty, depth + 1);
                }
                if (pretty && dict.Count > 0) { sb.Append('\n'); sb.Append(' ', depth * 2); }
                sb.Append('}');
                return;
            }
            var en = v as IEnumerable;
            if (en != null)
            {
                sb.Append('[');
                bool first = true;
                foreach (object item in en)
                {
                    if (!first) sb.Append(',');
                    first = false;
                    if (pretty) { sb.Append('\n'); sb.Append(' ', (depth + 1) * 2); }
                    WriteValue(sb, item, pretty, depth + 1);
                }
                if (pretty && !first) { sb.Append('\n'); sb.Append(' ', depth * 2); }
                sb.Append(']');
                return;
            }
            WriteString(sb, Convert.ToString(v, CultureInfo.InvariantCulture));
        }

        private static void WriteString(StringBuilder sb, string s)
        {
            sb.Append('"');
            foreach (char c in s ?? "")
            {
                switch (c)
                {
                    case '"': sb.Append("\\\""); break;
                    case '\\': sb.Append("\\\\"); break;
                    case '\n': sb.Append("\\n"); break;
                    case '\r': sb.Append("\\r"); break;
                    case '\t': sb.Append("\\t"); break;
                    case '\b': sb.Append("\\b"); break;
                    case '\f': sb.Append("\\f"); break;
                    default:
                        if (c < 32)
                        {
                            sb.Append("\\u");
                            sb.Append(((int)c).ToString("x4"));
                        }
                        else
                        {
                            sb.Append(c);
                        }
                        break;
                }
            }
            sb.Append('"');
        }

        public static Dictionary<string, object> AsDict(object v)
        {
            return v as Dictionary<string, object> ?? new Dictionary<string, object>();
        }

        public static List<object> AsList(object v)
        {
            return v as List<object> ?? new List<object>();
        }

        public static string Str(Dictionary<string, object> d, string key, string fallback = "")
        {
            object v;
            if (d == null || !d.TryGetValue(key, out v) || v == null) return fallback;
            return Convert.ToString(v, CultureInfo.InvariantCulture);
        }

        public static long Long(Dictionary<string, object> d, string key, long fallback = 0)
        {
            object v;
            if (d == null || !d.TryGetValue(key, out v) || v == null) return fallback;
            try { return Convert.ToInt64(v, CultureInfo.InvariantCulture); } catch { return fallback; }
        }

        public static bool Bool(Dictionary<string, object> d, string key, bool fallback = false)
        {
            object v;
            if (d == null || !d.TryGetValue(key, out v) || v == null) return fallback;
            if (v is bool) return (bool)v;
            string s = Convert.ToString(v, CultureInfo.InvariantCulture);
            return string.Equals(s, "true", StringComparison.OrdinalIgnoreCase) || s == "1";
        }
    }

    internal class AppConfig
    {
        public string RepoRoot = "";
        public string OfficialSavedDir = "";
        public string PrivateSavedDir = "";
        public string OfficialManifest = "";
        public string LegacySavedDir = "";
        public string RecordingsRoot = "";
        public string Environment = "official"; // official | private
        public string OfficialTarget = "";
        public int PsHttpPort = 8080;
        public int PsGatePort = 41000;
        public int RecorderPort = 40000;
        public int RecorderHttpPort = 18080;
        public int MinFreeMb = 1000;
        public int StallSeconds = 90;
        public int StartupWarnSeconds = 60;
        public bool AutoScroll = true;
        public bool RunDecoder = true;
        public string PythonExe = "python";
        public string ServerExeOverride = "";
        public string ConfigPath = "";
        public string CompatibilityRoot = "";
        public bool Migrated = false;
        public readonly List<string> LoadWarnings = new List<string>();

        public string ActiveSavedDir
        {
            get { return Environment == "private" ? PrivateSavedDir : OfficialSavedDir; }
        }

        public string ActiveManifestPath
        {
            get
            {
                if (Environment == "private") return Path.Combine(RepoRoot, "data", "manifest.json");
                return OfficialManifest;
            }
        }

        // Legacy alias used by older call sites/tests; maps to the active profile.
        public string SavedDir
        {
            get { return ActiveSavedDir; }
            set
            {
                if (Environment == "private") PrivateSavedDir = value;
                else OfficialSavedDir = value;
            }
        }

        public static string DiscoverRepoRoot()
        {
            string exeDir = AppDomain.CurrentDomain.BaseDirectory;
            DirectoryInfo d = new DirectoryInfo(exeDir);
            for (int i = 0; i < 8 && d != null; i++)
            {
                if (File.Exists(Path.Combine(d.FullName, "target", "release", "tinsley-server.exe")) ||
                    Directory.Exists(Path.Combine(d.FullName, "crates", "tinsley-server")))
                    return d.FullName;
                d = d.Parent;
            }
            return exeDir.TrimEnd('\\');
        }

        public static string DefaultOfficialTarget(string repoRoot)
        {
            try
            {
                string p = Path.Combine(repoRoot, "data", "server_info_official.json");
                if (File.Exists(p))
                {
                    var root = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(p, Encoding.UTF8)));
                    var list = MiniJson.AsList(root.ContainsKey("server_info") ? root["server_info"] : null);
                    if (list.Count > 0)
                    {
                        var rec = MiniJson.AsDict(list[0]);
                        var addr = MiniJson.AsDict(rec.ContainsKey("addr") ? rec["addr"] : null);
                        string ip = MiniJson.Str(addr, "ip");
                        long port = MiniJson.Long(addr, "port");
                        if (ip.Length > 0 && port > 0) return ip + ":" + port;
                    }
                }
            }
            catch { }
            return "";
        }

        public static string LauncherRootHint(string savedDir)
        {
            if (string.IsNullOrEmpty(savedDir)) return "";
            try
            {
                // <launcher>\<install>\<project>\Saved -> <launcher>
                string p = Path.GetFullPath(savedDir).TrimEnd('\\', '/');
                string a = Path.GetDirectoryName(p); // project
                string b = a == null ? null : Path.GetDirectoryName(a); // install
                string c = b == null ? null : Path.GetDirectoryName(b); // launcher
                return c ?? "";
            }
            catch { return ""; }
        }

        public static string GuessLauncherRoot()
        {
            try
            {
                foreach (DriveInfo drive in DriveInfo.GetDrives())
                {
                    if (drive.DriveType != DriveType.Fixed || !drive.IsReady) continue;
                    string gameRoot = Path.Combine(drive.RootDirectory.FullName, "Game");
                    if (!Directory.Exists(gameRoot)) continue;
                    foreach (string launcher in Directory.GetDirectories(gameRoot))
                    {
                        try
                        {
                            foreach (string install in Directory.GetDirectories(launcher))
                            {
                                foreach (string project in Directory.GetDirectories(install))
                                {
                                    string saved = Path.Combine(project, "Saved");
                                    if (Directory.Exists(saved) && Directory.Exists(Path.Combine(project, "Content")))
                                        return launcher;
                                }
                            }
                        }
                        catch { }
                    }
                }
            }
            catch { }
            return "";
        }

        public static string FindInstallSaved(string launcherRoot, bool preferPrivate)
        {
            if (string.IsNullOrEmpty(launcherRoot) || !Directory.Exists(launcherRoot)) return "";
            try
            {
                foreach (string install in Directory.GetDirectories(launcherRoot))
                {
                    string installName = Path.GetFileName(install);
                    bool isPrivate = installName.IndexOf(" PS", StringComparison.OrdinalIgnoreCase) >= 0 ||
                                     installName.IndexOf("private", StringComparison.OrdinalIgnoreCase) >= 0;
                    if (preferPrivate != isPrivate) continue;
                    foreach (string project in Directory.GetDirectories(install))
                    {
                        string saved = Path.Combine(project, "Saved");
                        if (Directory.Exists(saved)) return saved;
                    }
                }
            }
            catch { }
            return "";
        }

        public static string DefaultSavedDirFor(string env, string repoRoot, string legacyHint)
        {
            bool priv = env == "private";
            string explicitDir = System.Environment.GetEnvironmentVariable(priv ? "TINSLEY_PRIVATE_SAVED_DIR" : "TINSLEY_OFFICIAL_SAVED_DIR");
            if (!string.IsNullOrEmpty(explicitDir) && Directory.Exists(explicitDir)) return explicitDir;
            var roots = new List<string>();
            string envRoot = System.Environment.GetEnvironmentVariable("TINSLEY_LAUNCHER_ROOT");
            if (!string.IsNullOrEmpty(envRoot)) roots.Add(envRoot);
            string hintRoot = LauncherRootHint(legacyHint);
            if (hintRoot.Length > 0) roots.Add(hintRoot);
            string guessed = GuessLauncherRoot();
            if (guessed.Length > 0) roots.Add(guessed);
            foreach (string launcher in roots)
            {
                string found = FindInstallSaved(launcher, priv);
                if (found.Length > 0) return found;
            }
            if (!string.IsNullOrEmpty(legacyHint) && Directory.Exists(legacyHint))
            {
                bool legacyPrivate = LooksLikePrivateInstall(legacyHint);
                if (legacyPrivate == priv) return legacyHint;
            }
            return "";
        }

        public static string DefaultSavedDir()
        {
            return DefaultSavedDirFor("private", DiscoverRepoRoot(), "");
        }

        public static bool LooksLikePrivateInstall(string savedDir)
        {
            if (string.IsNullOrEmpty(savedDir)) return false;
            string norm = savedDir.Replace('/', '\\');
            if (norm.IndexOf(" PS\\", StringComparison.OrdinalIgnoreCase) >= 0) return true;
            if (norm.IndexOf("private", StringComparison.OrdinalIgnoreCase) >= 0) return true;
            return false;
        }

        public static AppConfig Load()
        {
            string repo = DiscoverRepoRoot();
            string cfgDir = Path.Combine(repo, "data", "recorder_gui");
            string path = Path.Combine(cfgDir, "config.json");
            return LoadFrom(path, repo);
        }

        public static AppConfig LoadFrom(string path, string repo)
        {
            var cfg = new AppConfig();
            cfg.RepoRoot = repo;
            cfg.ConfigPath = path;
            bool hadNewFields = false;
            if (File.Exists(path))
            {
                try
                {
                    var d = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(path, Encoding.UTF8)));
                    cfg.RepoRoot = MiniJson.Str(d, "repo_root", repo);
                    cfg.LegacySavedDir = MiniJson.Str(d, "saved_dir", "");
                    cfg.OfficialSavedDir = MiniJson.Str(d, "official_saved_dir", "");
                    cfg.PrivateSavedDir = MiniJson.Str(d, "private_saved_dir", "");
                    cfg.OfficialManifest = MiniJson.Str(d, "official_manifest", "");
                    hadNewFields = d.ContainsKey("official_saved_dir") || d.ContainsKey("private_saved_dir");
                    cfg.RecordingsRoot = MiniJson.Str(d, "recordings_root", "");
                    cfg.Environment = MiniJson.Str(d, "environment", "official");
                    cfg.OfficialTarget = MiniJson.Str(d, "official_target", "");
                    cfg.PsHttpPort = (int)MiniJson.Long(d, "ps_http_port", 8080);
                    cfg.PsGatePort = (int)MiniJson.Long(d, "ps_gate_port", 41000);
                    cfg.RecorderPort = (int)MiniJson.Long(d, "recorder_port", 40000);
                    cfg.RecorderHttpPort = (int)MiniJson.Long(d, "recorder_http_port", 18080);
                    cfg.MinFreeMb = (int)MiniJson.Long(d, "min_free_mb", 1000);
                    cfg.StallSeconds = (int)MiniJson.Long(d, "stall_seconds", 90);
                    cfg.StartupWarnSeconds = (int)MiniJson.Long(d, "startup_warn_seconds", 60);
                    cfg.AutoScroll = MiniJson.Bool(d, "auto_scroll", true);
                    cfg.RunDecoder = MiniJson.Bool(d, "run_decoder", true);
                    cfg.PythonExe = MiniJson.Str(d, "python_exe", "python");
                    cfg.CompatibilityRoot = MiniJson.Str(d, "compatibility_dir", "");
                }
                catch { }
            }
            string legacy = cfg.LegacySavedDir;
            string defaultOfficial = DefaultSavedDirFor("official", cfg.RepoRoot, legacy);
            string defaultPrivate = DefaultSavedDirFor("private", cfg.RepoRoot, legacy);
            if (!hadNewFields && legacy.Length > 0)
            {
                // Migrate the old single saved_dir. The private path was the stale
                // value that broke official mode; never carry it into Official.
                if (LooksLikePrivateInstall(legacy))
                {
                    if (cfg.PrivateSavedDir.Length == 0) cfg.PrivateSavedDir = legacy;
                    if (cfg.OfficialSavedDir.Length == 0) cfg.OfficialSavedDir = defaultOfficial;
                    cfg.LoadWarnings.Add("Migrated legacy saved_dir (private client) to Private Saved folder; Official Saved folder set to " + cfg.OfficialSavedDir);
                }
                else
                {
                    if (cfg.OfficialSavedDir.Length == 0) cfg.OfficialSavedDir = legacy;
                    if (cfg.PrivateSavedDir.Length == 0) cfg.PrivateSavedDir = defaultPrivate;
                    cfg.LoadWarnings.Add("Migrated legacy saved_dir to Official Saved folder; Private Saved folder set to " + cfg.PrivateSavedDir);
                }
                cfg.Migrated = true;
            }
            if (cfg.OfficialSavedDir.Length == 0) cfg.OfficialSavedDir = defaultOfficial;
            if (cfg.PrivateSavedDir.Length == 0) cfg.PrivateSavedDir = defaultPrivate;
            if (cfg.OfficialManifest.Length == 0)
                cfg.OfficialManifest = Path.Combine(cfg.RepoRoot, "data", "manifest_record.json");
            if (cfg.RecordingsRoot.Length == 0) cfg.RecordingsRoot = Path.Combine(cfg.RepoRoot, "recordings");
            if (cfg.CompatibilityRoot.Length == 0) cfg.CompatibilityRoot = Path.Combine(cfg.RepoRoot, "data", "recorder_gui", "compatibility");
            if (cfg.OfficialTarget.Length == 0) cfg.OfficialTarget = DefaultOfficialTarget(cfg.RepoRoot);
            if (cfg.Environment != "private") cfg.Environment = "official";
            if (cfg.StartupWarnSeconds < 5) cfg.StartupWarnSeconds = 60;
            // Explicit stale cross-profile configuration is preserved for detection
            // by preflight instead of being silently rewritten.
            if (hadNewFields && cfg.OfficialSavedDir.Length > 0 && LooksLikePrivateInstall(cfg.OfficialSavedDir))
                cfg.LoadWarnings.Add("Official Saved folder points at a private client directory: " + cfg.OfficialSavedDir);
            if (cfg.OfficialSavedDir.Length > 0 && cfg.PrivateSavedDir.Length > 0 &&
                string.Equals(Path.GetFullPath(cfg.OfficialSavedDir).TrimEnd('\\', '/'), Path.GetFullPath(cfg.PrivateSavedDir).TrimEnd('\\', '/'), StringComparison.OrdinalIgnoreCase))
                cfg.LoadWarnings.Add("Official and Private Saved folders are identical; separate profiles are required.");
            if (!File.Exists(path) || cfg.Migrated)
            {
                try { cfg.Save(); } catch { }
            }
            return cfg;
        }

        public void Save()
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(ConfigPath));
                var d = new Dictionary<string, object>();
                d["repo_root"] = RepoRoot;
                d["official_saved_dir"] = OfficialSavedDir;
                d["private_saved_dir"] = PrivateSavedDir;
                d["official_manifest"] = OfficialManifest;
                d["recordings_root"] = RecordingsRoot;
                d["environment"] = Environment;
                d["official_target"] = OfficialTarget;
                d["ps_http_port"] = PsHttpPort;
                d["ps_gate_port"] = PsGatePort;
                d["recorder_port"] = RecorderPort;
                d["recorder_http_port"] = RecorderHttpPort;
                d["min_free_mb"] = MinFreeMb;
                d["stall_seconds"] = StallSeconds;
                d["startup_warn_seconds"] = StartupWarnSeconds;
                d["auto_scroll"] = AutoScroll;
                d["run_decoder"] = RunDecoder;
                d["python_exe"] = PythonExe;
                d["compatibility_dir"] = CompatibilityRoot;
                string tmp = ConfigPath + ".tmp";
                File.WriteAllText(tmp, MiniJson.Serialize(d), new UTF8Encoding(false));
                if (File.Exists(ConfigPath)) File.Delete(ConfigPath);
                File.Move(tmp, ConfigPath);
            }
            catch { }
        }

        public string EnvLabel
        {
            get { return Environment == "private" ? "Tinsley Private Server" : "Official Server"; }
        }

        public string EnvFolder
        {
            get { return Environment == "private" ? "private" : "official"; }
        }

        public string ServerExe
        {
            get
            {
                if (!string.IsNullOrEmpty(ServerExeOverride) && File.Exists(ServerExeOverride)) return ServerExeOverride;
                return Path.Combine(RepoRoot, "target", "release", "tinsley-server.exe");
            }
        }

        public string DataDir
        {
            get { return Path.Combine(RepoRoot, "data"); }
        }
    }
}
