using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace TinsleyRecorder
{
    internal class PackageInventoryEntry
    {
        public string Filename = "";
        public string RelativePath = "";
        public long Size;
    }

    internal class PackageDiffEntry
    {
        public string Filename = "";
        public string RelativePath = "";
        public long PreviousSize;
        public long InstalledSize;
    }

    internal class ClientCompatibilityReport
    {
        public string InstalledVersion = "";
        public string InstalledVersionSource = "";
        public string ManifestVersion = "";
        public string ManifestPath = "";
        public string LastVerifiedVersion = "";
        public string Status = "incompatible";
        public string StatusText = "Incompatible";
        public string Message = "";
        public string LastCheckedUtc = "";
        public bool MetadataOutdated;
        public bool ManifestReadable;
        public bool InventoryReadable;
        public bool RecordingPatchPresent;
        public bool DirectorySnapshotValid;
        public bool GateTargetStale;
        public long InstalledPackages;
        public long ManifestPackages;
        public long AddedCount;
        public long RemovedCount;
        public long ModifiedCount;
        public long InstalledTotalBytes;
        public long ManifestTotalBytes;
        public readonly List<string> Errors = new List<string>();
        public readonly List<string> Warnings = new List<string>();
        public readonly List<string> Instructions = new List<string>();
        public readonly List<PackageDiffEntry> AddedPackages = new List<PackageDiffEntry>();
        public readonly List<PackageDiffEntry> RemovedPackages = new List<PackageDiffEntry>();
        public readonly List<PackageDiffEntry> ModifiedPackages = new List<PackageDiffEntry>();
        public string InventoryFile = "";
        public string ReportJsonFile = "";
        public string ReportTextFile = "";
        public string LatestReportFile = "";
        public string DecoderStatus = "";
        public string DecoderSummary = "";
        public string ObservedGate = "";
        public string SnapshotTarget = "";
        public bool RealClientCaptureVerified;

        public Dictionary<string, object> ToDict()
        {
            var d = new Dictionary<string, object>();
            d["installed_version"] = InstalledVersion;
            d["installed_version_source"] = InstalledVersionSource;
            d["manifest_version"] = ManifestVersion;
            d["manifest_path"] = ManifestPath;
            d["last_verified_version"] = LastVerifiedVersion;
            d["status"] = Status;
            d["status_text"] = StatusText;
            d["message"] = Message;
            d["real_client_capture_verified"] = RealClientCaptureVerified;
            d["last_checked_utc"] = LastCheckedUtc;
            d["metadata_outdated"] = MetadataOutdated;
            d["manifest_readable"] = ManifestReadable;
            d["inventory_readable"] = InventoryReadable;
            d["recording_patch_present"] = RecordingPatchPresent;
            d["directory_snapshot_valid"] = DirectorySnapshotValid;
            d["gate_target_stale"] = GateTargetStale;
            d["observed_gate"] = ObservedGate;
            d["snapshot_target"] = SnapshotTarget;
            d["package_summary"] = PackageSummaryDict();
            d["decoder_status"] = DecoderStatus;
            d["decoder_summary"] = DecoderSummary;
            d["errors"] = ToObjectList(Errors);
            d["warnings"] = ToObjectList(Warnings);
            d["instructions"] = ToObjectList(Instructions);
            d["inventory_file"] = InventoryFile;
            d["report_json_file"] = ReportJsonFile;
            d["report_text_file"] = ReportTextFile;
            return d;
        }

        public Dictionary<string, object> PackageSummaryDict()
        {
            var p = new Dictionary<string, object>();
            p["installed_files"] = InstalledPackages;
            p["manifest_files"] = ManifestPackages;
            p["added"] = AddedCount;
            p["removed"] = RemovedCount;
            p["modified_by_size"] = ModifiedCount;
            p["installed_bytes"] = InstalledTotalBytes;
            p["manifest_bytes"] = ManifestTotalBytes;
            return p;
        }

        private static List<object> ToObjectList(List<string> items)
        {
            var l = new List<object>();
            foreach (string s in items) l.Add(s);
            return l;
        }

        public string PackageSummaryText()
        {
            if (!InventoryReadable && !ManifestReadable) return "Inventory unavailable";
            return InstalledPackages.ToString("N0", CultureInfo.InvariantCulture) + " installed, " +
                ManifestPackages.ToString("N0", CultureInfo.InvariantCulture) + " in metadata (+" +
                AddedCount.ToString("N0", CultureInfo.InvariantCulture) + " / -" +
                RemovedCount.ToString("N0", CultureInfo.InvariantCulture) + " / ~" +
                ModifiedCount.ToString("N0", CultureInfo.InvariantCulture) + ")";
        }
    }

    internal class EnvironmentPreparationResult
    {
        public ClientCompatibilityReport Report;
        public string PreparationStatus = "manual_steps_remaining";
        public string PreparationText = "";
        public string PreparationFile = "";
        public string PreparedPatchPath = "";
        public bool PreparedPatchValid;
        public string PreparedPatchStatus = "";
        public readonly List<string> CompletedSteps = new List<string>();
        public readonly List<string> ManualSteps = new List<string>();
    }

    internal static class ClientCompatibility
    {
        private static readonly Regex VersionRx = new Regex(@"(?<!\d)(\d+\.\d+\.\d+\.\d+)(?!\d)", RegexOptions.Compiled);
        private static readonly Regex GateRx = new Regex(@"(?:Connected to|connecting to)\s+([A-Za-z0-9._-]+):(\d+)", RegexOptions.Compiled | RegexOptions.IgnoreCase);

        public static string CompatibilityRoot(AppConfig cfg)
        {
            if (cfg != null && !string.IsNullOrEmpty(cfg.CompatibilityRoot)) return cfg.CompatibilityRoot;
            string repo = cfg != null && !string.IsNullOrEmpty(cfg.RepoRoot) ? cfg.RepoRoot : AppConfig.DiscoverRepoRoot();
            return Path.Combine(repo, "data", "recorder_gui", "compatibility");
        }

        internal static string DetectInstalledVersion(string savedDir, out string source)
        {
            source = "";
            if (string.IsNullOrEmpty(savedDir)) return "";
            // The client records the exact installed hotfix version in Saved/Version/Version.txt.
            try
            {
                string versionFile = Path.Combine(savedDir, "Version", "Version.txt");
                if (File.Exists(versionFile))
                {
                    string text = File.ReadAllText(versionFile, Encoding.UTF8).Trim();
                    Match vm = VersionRx.Match(text);
                    if (vm.Success && vm.Groups[1].Value == text)
                    {
                        source = "Saved/Version/Version.txt";
                        return vm.Groups[1].Value;
                    }
                }
            }
            catch { }
            String best = "";
            Version bestVersion = null;
            string paks = Path.Combine(savedDir, "PersistentDownloadDir", "Paks");
            try
            {
                if (Directory.Exists(paks))
                {
                    foreach (string dir in Directory.GetDirectories(paks))
                    {
                        string name = Path.GetFileName(dir);
                        Match m = VersionRx.Match(name);
                        if (!m.Success) continue;
                        Version v;
                        if (!Version.TryParse(m.Groups[1].Value, out v)) continue;
                        if (bestVersion == null || v > bestVersion)
                        {
                            bestVersion = v;
                            best = m.Groups[1].Value;
                            source = "package directory " + name;
                        }
                    }
                }
            }
            catch { }
            if (best.Length > 0) return best;
            try
            {
                string project = RecorderEngine.ClientProjectName(savedDir);
                string savedParent = Path.GetDirectoryName(savedDir.TrimEnd('\\', '/'));
                if (!string.IsNullOrEmpty(savedParent))
                {
                    string marker = Path.Combine(savedParent, "Content", "Paks", "version.txt");
                    if (File.Exists(marker))
                    {
                        string text = File.ReadAllText(marker, Encoding.UTF8);
                        Match m = VersionRx.Match(text);
                        if (m.Success)
                        {
                            source = "base version marker (not hotfix level)";
                            return m.Groups[1].Value;
                        }
                    }
                }
            }
            catch { }
            return "";
        }

        private static List<PackageInventoryEntry> ReadInventory(string savedDir, out string totalBytes, out string error)
        {
            error = "";
            totalBytes = "";
            var list = new List<PackageInventoryEntry>();
            if (string.IsNullOrEmpty(savedDir) || !Directory.Exists(savedDir))
            {
                error = "Official Saved folder is missing: " + (savedDir ?? "(empty)");
                return null;
            }
            string paks = Path.Combine(savedDir, "PersistentDownloadDir", "Paks");
            if (!Directory.Exists(paks))
            {
                error = "Official package inventory folder is missing: " + paks;
                return null;
            }
            try
            {
                long total = 0;
                foreach (string file in Directory.GetFiles(paks, "*", SearchOption.AllDirectories))
                {
                    var e = new PackageInventoryEntry();
                    e.Filename = Path.GetFileName(file);
                    e.RelativePath = file.Substring(paks.Length).TrimStart('\\', '/').Replace('\\', '/');
                    e.Size = new FileInfo(file).Length;
                    total += e.Size;
                    list.Add(e);
                }
                list.Sort(delegate(PackageInventoryEntry a, PackageInventoryEntry b)
                {
                    return string.Compare(a.RelativePath, b.RelativePath, StringComparison.OrdinalIgnoreCase);
                });
                totalBytes = total.ToString(CultureInfo.InvariantCulture);
            }
            catch (Exception ex)
            {
                error = "Cannot read official package inventory in read-only mode: " + ex.Message;
                return null;
            }
            return list;
        }

        private static bool TryLoadManifest(string path, out string version, out Dictionary<string, object> entry,
            out Dictionary<string, long> files, out string error)
        {
            version = "";
            entry = new Dictionary<string, object>();
            files = new Dictionary<string, long>(StringComparer.OrdinalIgnoreCase);
            error = "";
            if (string.IsNullOrEmpty(path) || !File.Exists(path))
            {
                error = "Official recording manifest is missing: " + (path ?? "(empty)");
                return false;
            }
            try
            {
                var root = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(path, Encoding.UTF8)));
                var data = MiniJson.AsList(root.ContainsKey("Data") ? root["Data"] : null);
                if (data.Count == 0) { error = "Official recording manifest has no Data entry: " + path; return false; }
                entry = MiniJson.AsDict(data[0]);
                version = MiniJson.Str(entry, "ver");
                foreach (object fo in MiniJson.AsList(entry.ContainsKey("fileinfo") ? entry["fileinfo"] : null))
                {
                    var e = MiniJson.AsDict(fo);
                    string name = MiniJson.Str(e, "filename");
                    if (name.Length > 0) files[name] = MiniJson.Long(e, "size");
                }
                if (files.Count == 0) { error = "Official recording manifest lists no files: " + path; return false; }
                return true;
            }
            catch (Exception ex)
            {
                error = "Official recording manifest is not valid JSON: " + ex.Message;
                return false;
            }
        }

        private static string Sha256File(string path)
        {
            try
            {
                using (var sha = SHA256.Create())
                using (var fs = File.OpenRead(path))
                {
                    byte[] hash = sha.ComputeHash(fs);
                    var sb = new StringBuilder();
                    foreach (byte b in hash) sb.Append(b.ToString("x2", CultureInfo.InvariantCulture));
                    return sb.ToString();
                }
            }
            catch { return ""; }
        }

        private static string SafeName(string s)
        {
            if (string.IsNullOrEmpty(s)) return "unknown";
            var sb = new StringBuilder();
            foreach (char c in s)
            {
                if (char.IsLetterOrDigit(c) || c == '.' || c == '-' || c == '_') sb.Append(c);
                else sb.Append('_');
            }
            return sb.ToString();
        }

        private static void AtomicWrite(string path, string text)
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            string tmp = path + ".tmp";
            File.WriteAllText(tmp, text, new UTF8Encoding(false));
            if (File.Exists(path)) File.Delete(path);
            File.Move(tmp, path);
        }

        private static Dictionary<string, object> ReadVersionMetadata(string root, string version)
        {
            try
            {
                string path = Path.Combine(Path.Combine(root, "versions"), SafeName(version) + ".json");
                if (!File.Exists(path)) return null;
                return MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(path, Encoding.UTF8)));
            }
            catch { return null; }
        }

        private static string FindLastVerifiedVersion(string root)
        {
            string best = "";
            Version bestVersion = null;
            try
            {
                string dir = Path.Combine(root, "versions");
                if (!Directory.Exists(dir)) return "";
                foreach (string file in Directory.GetFiles(dir, "*.json"))
                {
                    try
                    {
                        var d = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(file, Encoding.UTF8)));
                        if (!MiniJson.Bool(d, "compatibility_verified")) continue;
                        string vText = MiniJson.Str(d, "version");
                        Version v;
                        if (!Version.TryParse(vText, out v)) continue;
                        if (bestVersion == null || v > bestVersion)
                        {
                            bestVersion = v;
                            best = vText;
                        }
                    }
                    catch { }
                }
            }
            catch { }
            return best;
        }

        private static void EnsureVersionMetadata(string root, string version, string source, string manifestVersion,
            string manifestPath, string status, long installedCount, string now, string reportPath)
        {
            if (string.IsNullOrEmpty(version)) return;
            string dir = Path.Combine(root, "versions");
            string path = Path.Combine(dir, SafeName(version) + ".json");
            if (File.Exists(path)) return;
            var d = new Dictionary<string, object>();
            d["version"] = version;
            d["first_seen_utc"] = now;
            d["source"] = source;
            d["compatibility_verified"] = false;
            d["recording_verified"] = false;
            d["real_client_capture_verified"] = false;
            d["verified_manifest_version"] = "";
            d["verified_at_utc"] = "";
            d["verified_session"] = "";
            d["recording_manifest_path"] = manifestPath ?? "";
            d["recording_manifest_sha256"] = string.IsNullOrEmpty(manifestPath) || !File.Exists(manifestPath) ? "" : Sha256File(manifestPath);
            d["manifest_version_at_first_check"] = manifestVersion ?? "";
            d["installed_package_count"] = installedCount;
            d["status_at_first_check"] = status;
            d["first_report"] = reportPath ?? "";
            AtomicWrite(path, MiniJson.Serialize(d));
        }

        public static bool MarkRecordingVerified(AppConfig cfg, string version, string sessionId)
        {
            if (cfg == null || string.IsNullOrEmpty(version)) return false;
            try
            {
                string root = CompatibilityRoot(cfg);
                Directory.CreateDirectory(Path.Combine(root, "versions"));
                string dir = Path.Combine(root, "versions");
                string path = Path.Combine(dir, SafeName(version) + ".json");
                string now = DateTime.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'", CultureInfo.InvariantCulture);
                Dictionary<string, object> d = ReadVersionMetadata(root, version);
                if (d == null)
                {
                    EnsureVersionMetadata(root, version, "verified recording", "", cfg.OfficialManifest, "verified", 0, now, "");
                    d = ReadVersionMetadata(root, version);
                }
                if (d == null) d = new Dictionary<string, object>();
                if (File.Exists(path))
                {
                    string archiveDir = Path.Combine(dir, "history");
                    Directory.CreateDirectory(archiveDir);
                    string archive = Path.Combine(archiveDir, SafeName(version) + "-" + DateTime.UtcNow.ToString("yyyyMMdd-HHmmssfff", CultureInfo.InvariantCulture) + ".json");
                    try { if (!File.Exists(archive)) File.Copy(path, archive); } catch { }
                }
                string currentManifestVer = "";
                try
                {
                    if (!string.IsNullOrEmpty(cfg.OfficialManifest) && File.Exists(cfg.OfficialManifest))
                    {
                        var mroot = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(cfg.OfficialManifest, Encoding.UTF8)));
                        var mdata = MiniJson.AsList(mroot.ContainsKey("Data") ? mroot["Data"] : null);
                        if (mdata.Count > 0) currentManifestVer = MiniJson.Str(MiniJson.AsDict(mdata[0]), "ver");
                    }
                }
                catch { }
                d["version"] = version;
                d["compatibility_verified"] = true;
                d["recording_verified"] = true;
                d["real_client_capture_verified"] = true;
                d["verified_manifest_version"] = currentManifestVer;
                d["verified_at_utc"] = now;
                d["verified_session"] = sessionId ?? "";
                d["recording_manifest_path"] = cfg.OfficialManifest ?? "";
                d["recording_manifest_sha256"] = !string.IsNullOrEmpty(cfg.OfficialManifest) && File.Exists(cfg.OfficialManifest) ? Sha256File(cfg.OfficialManifest) : "";
                AtomicWrite(path, MiniJson.Serialize(d));
                return true;
            }
            catch { return false; }
        }

        private static string DetectLatestObservedGate(string savedDir)
        {
            try
            {
                string logs = Path.Combine(savedDir, "Logs");
                if (!Directory.Exists(logs)) return "";
                var files = Directory.GetFiles(logs, "*.log").OrderByDescending(delegate(string f) { return File.GetLastWriteTimeUtc(f); }).Take(4);
                foreach (string f in files)
                {
                    string text;
                    try
                    {
                        using (var fs = new FileStream(f, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                        {
                            int take = (int)Math.Min(fs.Length, 262144);
                            if (fs.Length > take) fs.Seek(-take, SeekOrigin.End);
                            using (var sr = new StreamReader(fs, Encoding.UTF8))
                                text = sr.ReadToEnd();
                        }
                    }
                    catch { continue; }
                    MatchCollection ms = GateRx.Matches(text);
                    for (int i = ms.Count - 1; i >= 0; i--)
                    {
                        string host = ms[i].Groups[1].Value;
                        string port = ms[i].Groups[2].Value;
                        if (host.Equals("127.0.0.1", StringComparison.OrdinalIgnoreCase) || host.Equals("localhost", StringComparison.OrdinalIgnoreCase)) continue;
                        return host + ":" + port;
                    }
                }
            }
            catch { }
            return "";
        }

        private static void WriteReportFiles(AppConfig cfg, ClientCompatibilityReport r, string now)
        {
            try
            {
                string root = CompatibilityRoot(cfg);
                string stamp = DateTime.UtcNow.ToString("yyyyMMdd-HHmmssfff", CultureInfo.InvariantCulture);
                string ver = SafeName(r.InstalledVersion.Length > 0 ? r.InstalledVersion : "unknown");
                string invDir = Path.Combine(root, "inventory");
                string repDir = Path.Combine(root, "reports");
                Directory.CreateDirectory(invDir);
                Directory.CreateDirectory(repDir);
                string invPath = Path.Combine(invDir, stamp + "-" + ver + ".json");
                string repPath = Path.Combine(repDir, stamp + "-" + ver + ".json");
                string txtPath = Path.Combine(repDir, stamp + "-" + ver + ".txt");
                string latestPath = Path.Combine(root, "latest-report.json");
                r.InventoryFile = invPath;
                r.ReportJsonFile = repPath;
                r.ReportTextFile = txtPath;
                r.LatestReportFile = latestPath;

                // Package inventory is a read-only snapshot of names, relative paths and sizes.
                var inv = new Dictionary<string, object>();
                inv["generated_at_utc"] = now;
                inv["installed_version"] = r.InstalledVersion;
                inv["version_source"] = r.InstalledVersionSource;
                inv["read_only"] = true;
                inv["client_files_modified"] = false;
                inv["package_count"] = r.InstalledPackages;
                inv["total_bytes"] = r.InstalledTotalBytes;
                var invList = new List<object>();
                string totalBytesOut; string invErr;
                var entries = ReadInventory(cfg.OfficialSavedDir, out totalBytesOut, out invErr);
                if (entries != null)
                {
                    foreach (PackageInventoryEntry e in entries)
                    {
                        var ed = new Dictionary<string, object>();
                        ed["filename"] = e.Filename;
                        ed["relative_path"] = e.RelativePath;
                        ed["size"] = e.Size;
                        invList.Add(ed);
                    }
                }
                inv["packages"] = invList;
                string invJson = MiniJson.Serialize(inv);
                AtomicWrite(invPath, invJson);

                var rd = r.ToDict();
                var added = new List<object>();
                foreach (PackageDiffEntry e in r.AddedPackages)
                {
                    var ed = new Dictionary<string, object>();
                    ed["filename"] = e.Filename;
                    ed["relative_path"] = e.RelativePath;
                    ed["size"] = e.InstalledSize;
                    added.Add(ed);
                }
                var removed = new List<object>();
                foreach (PackageDiffEntry e in r.RemovedPackages)
                {
                    var ed = new Dictionary<string, object>();
                    ed["filename"] = e.Filename;
                    ed["previous_size"] = e.PreviousSize;
                    removed.Add(ed);
                }
                var modified = new List<object>();
                foreach (PackageDiffEntry e in r.ModifiedPackages)
                {
                    var ed = new Dictionary<string, object>();
                    ed["filename"] = e.Filename;
                    ed["previous_size"] = e.PreviousSize;
                    ed["installed_size"] = e.InstalledSize;
                    modified.Add(ed);
                }
                rd["added_packages"] = added;
                rd["removed_packages"] = removed;
                rd["modified_packages"] = modified;
                var prereq = new Dictionary<string, object>();
                prereq["recording_patch_keep_auth"] = r.RecordingPatchPresent;
                prereq["official_manifest_readable"] = r.ManifestReadable;
                prereq["directory_snapshot_valid"] = r.DirectorySnapshotValid;
                prereq["gate_target_snapshot_cache"] = r.SnapshotTarget;
                prereq["latest_observed_gate"] = r.ObservedGate;
                rd["prerequisites"] = prereq;
                string repJson = MiniJson.Serialize(rd);
                AtomicWrite(repPath, repJson);
                AtomicWrite(latestPath, repJson);

                var sb = new StringBuilder();
                sb.AppendLine("Tinsley Gameplay Recorder - Client Compatibility Report");
                sb.AppendLine("Installed client version: " + (r.InstalledVersion.Length > 0 ? r.InstalledVersion : "(unknown)") +
                              (r.InstalledVersionSource.Length > 0 ? " (" + r.InstalledVersionSource + ")" : ""));
                sb.AppendLine("Recording metadata version: " + (r.ManifestVersion.Length > 0 ? r.ManifestVersion : "(unknown)"));
                sb.AppendLine("Last verified recording version: " + (r.LastVerifiedVersion.Length > 0 ? r.LastVerifiedVersion : "(none)"));
                sb.AppendLine("Status: " + r.StatusText + " (" + r.Status + ")");
                sb.AppendLine("Checked at: " + r.LastCheckedUtc);
                sb.AppendLine("Package inventory: " + r.PackageSummaryText());
                sb.AppendLine("Installed bytes: " + r.InstalledTotalBytes + "  Metadata bytes: " + r.ManifestTotalBytes);
                sb.AppendLine("Decoder: " + r.DecoderStatus + " - " + r.DecoderSummary);
                sb.AppendLine("Message: " + r.Message);
                if (r.Errors.Count > 0)
                {
                    sb.AppendLine();
                    sb.AppendLine("Blocking findings:");
                    foreach (string e in r.Errors) sb.AppendLine("  - " + e);
                }
                if (r.Warnings.Count > 0)
                {
                    sb.AppendLine();
                    sb.AppendLine("Warnings / revalidation:");
                    foreach (string w in r.Warnings) sb.AppendLine("  - " + w);
                }
                if (r.Instructions.Count > 0)
                {
                    sb.AppendLine();
                    sb.AppendLine("Next steps:");
                    int n = 1;
                    foreach (string i in r.Instructions) sb.AppendLine("  " + (n++) + ". " + i);
                }
                sb.AppendLine();
                sb.AppendLine("Modified packages (size differs; " + r.ModifiedCount + "):");
                foreach (PackageDiffEntry e in r.ModifiedPackages.Take(100))
                    sb.AppendLine("  ~ " + e.Filename + "  metadata=" + e.PreviousSize + "  installed=" + e.InstalledSize);
                sb.AppendLine();
                sb.AppendLine("Added packages (" + r.AddedCount + "):");
                foreach (PackageDiffEntry e in r.AddedPackages.Take(80))
                    sb.AppendLine("  + " + e.RelativePath + "  (" + e.InstalledSize + " bytes)");
                if (r.AddedCount > 80) sb.AppendLine("  ... " + (r.AddedCount - 80) + " more in the JSON report");
                sb.AppendLine();
                sb.AppendLine("Removed packages (" + r.RemovedCount + "):");
                foreach (PackageDiffEntry e in r.RemovedPackages.Take(80))
                    sb.AppendLine("  - " + e.Filename);
                if (r.RemovedCount > 80) sb.AppendLine("  ... " + (r.RemovedCount - 80) + " more in the JSON report");
                sb.AppendLine();
                sb.AppendLine("Read-only check: client files were only inspected for names, paths and sizes; nothing in the client installation was modified.");
                sb.AppendLine("Inventory snapshot: " + invPath);
                sb.AppendLine("Compatibility report: " + repPath);
                AtomicWrite(txtPath, sb.ToString());
            }
            catch (Exception ex)
            {
                r.Warnings.Add("Could not write compatibility report files: " + ex.Message);
            }
        }

        public static ClientCompatibilityReport Check(AppConfig cfg, bool persist)
        {
            var r = new ClientCompatibilityReport();
            DateTime nowUtc = DateTime.UtcNow;
            string now = nowUtc.ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'", CultureInfo.InvariantCulture);
            r.LastCheckedUtc = now;
            string root = CompatibilityRoot(cfg);
            r.LastVerifiedVersion = FindLastVerifiedVersion(root);
            string saved = cfg.OfficialSavedDir;
            string manifestPath = cfg.OfficialManifest;
            r.ManifestPath = manifestPath ?? "";

            r.InstalledVersion = DetectInstalledVersion(saved, out r.InstalledVersionSource);
            if (string.IsNullOrEmpty(r.InstalledVersion))
                r.Errors.Add("Installed official client version could not be detected from its package directory. Check the Official Saved folder in Settings.");

            string manifestErr;
            Dictionary<string, object> manifestEntry;
            Dictionary<string, long> manifestFiles;
            r.ManifestReadable = TryLoadManifest(manifestPath, out r.ManifestVersion, out manifestEntry, out manifestFiles, out manifestErr);
            if (!r.ManifestReadable) r.Errors.Add(manifestErr);

            if (!string.IsNullOrEmpty(manifestPath) && string.Equals(Path.GetFullPath(manifestPath), Path.GetFullPath(Path.Combine(cfg.RepoRoot, "data", "manifest.json")), StringComparison.OrdinalIgnoreCase))
                r.Errors.Add("Official recording manifest is pointing at the private-server manifest data/manifest.json. Use a version-specific official recording manifest.");

            if (r.ManifestReadable && r.InstalledVersion.Length > 0 &&
                !string.Equals(r.ManifestVersion, r.InstalledVersion, StringComparison.OrdinalIgnoreCase))
            {
                r.MetadataOutdated = true;
                Version iv = null, mv = null;
                Version.TryParse(r.InstalledVersion, out iv);
                Version.TryParse(r.ManifestVersion, out mv);
                string relation = iv != null && mv != null && iv > mv ? "newer than" : "different from";
                r.Errors.Add("Installed official client version " + r.InstalledVersion + " is " + relation +
                    " the recording metadata version " + r.ManifestVersion + " (outdated recording metadata). The official client itself is not reported as broken; do not run a launcher repair for this mismatch. Update the version-specific recording metadata for " +
                    r.InstalledVersion + " before recording.");
            }

            string invTotal; string invErr;
            var inventory = ReadInventory(saved, out invTotal, out invErr);
            r.InventoryReadable = inventory != null;
            long totalBytes = 0;
            if (r.InventoryReadable)
            {
                long.TryParse(invTotal, NumberStyles.Integer, CultureInfo.InvariantCulture, out totalBytes);
                r.InstalledTotalBytes = totalBytes;
                r.InstalledPackages = inventory.Count;
                var byName = new Dictionary<string, PackageInventoryEntry>(StringComparer.OrdinalIgnoreCase);
                foreach (PackageInventoryEntry e in inventory) byName[e.Filename] = e;
                if (r.ManifestReadable)
                {
                    r.ManifestPackages = manifestFiles.Count;
                    long manifestBytes = 0;
                    foreach (KeyValuePair<string, long> kv in manifestFiles) manifestBytes += kv.Value;
                    r.ManifestTotalBytes = manifestBytes;
                    foreach (PackageInventoryEntry e in inventory)
                    {
                        long prev;
                        if (!manifestFiles.TryGetValue(e.Filename, out prev))
                        {
                            r.AddedPackages.Add(new PackageDiffEntry { Filename = e.Filename, RelativePath = e.RelativePath, InstalledSize = e.Size });
                        }
                        else if (prev != e.Size)
                        {
                            r.ModifiedPackages.Add(new PackageDiffEntry { Filename = e.Filename, RelativePath = e.RelativePath, PreviousSize = prev, InstalledSize = e.Size });
                        }
                    }
                    foreach (KeyValuePair<string, long> kv in manifestFiles)
                    {
                        if (!byName.ContainsKey(kv.Key))
                            r.RemovedPackages.Add(new PackageDiffEntry { Filename = kv.Key, PreviousSize = kv.Value });
                    }
                    r.AddedCount = r.AddedPackages.Count;
                    r.RemovedCount = r.RemovedPackages.Count;
                    r.ModifiedCount = r.ModifiedPackages.Count;
                    if (!r.MetadataOutdated && (r.AddedCount > 0 || r.RemovedCount > 0 || r.ModifiedCount > 0))
                    {
                        r.Errors.Add("Official client package inventory differs from recording metadata: " + r.AddedCount +
                            " added, " + r.RemovedCount + " removed, " + r.ModifiedCount +
                            " modified by size. The official client may be healthy; refresh version-specific recording metadata from the current installation instead of assuming the client needs repair.");
                    }
                    else if (r.MetadataOutdated && (r.AddedCount > 0 || r.RemovedCount > 0 || r.ModifiedCount > 0))
                    {
                        r.Warnings.Add("Package inventory also differs from the outdated metadata: " + r.AddedCount +
                            " added, " + r.RemovedCount + " removed, " + r.ModifiedCount + " modified by size.");
                    }
                }
            }
            else if (invErr.Length > 0)
            {
                r.Errors.Add(invErr);
            }

            // Authorized keep-auth recording patch is a required prerequisite. Never inject or restore it automatically.
            string patchErr;
            r.RecordingPatchPresent = RecorderEngine.ValidateOfficialPatch(saved, cfg.PsHttpPort, out patchErr);
            if (!r.RecordingPatchPresent) r.Errors.Add(patchErr);

            string snapErr;
            string worldName;
            long worldId;
            r.DirectorySnapshotValid = RecorderEngine.ValidateOfficialSnapshot(cfg.DataDir, cfg.OfficialTarget, out snapErr, out worldName, out worldId);
            if (!r.DirectorySnapshotValid)
            {
                r.Errors.Add(snapErr);
            }
            else
            {
                try
                {
                    string info = Path.Combine(cfg.DataDir, "server_info_official.json");
                    var sr = MiniJson.AsDict(MiniJson.Parse(File.ReadAllText(info, Encoding.UTF8)));
                    var rec = MiniJson.AsDict(MiniJson.AsList(sr["server_info"])[0]);
                    var addr = MiniJson.AsDict(rec["addr"]);
                    r.SnapshotTarget = MiniJson.Str(addr, "ip") + ":" + MiniJson.Long(addr, "port");
                }
                catch { }
                r.ObservedGate = DetectLatestObservedGate(saved);
                if (r.ObservedGate.Length > 0 && r.SnapshotTarget.Length > 0 &&
                    !string.Equals(r.ObservedGate, r.SnapshotTarget, StringComparison.OrdinalIgnoreCase))
                {
                    r.GateTargetStale = true;
                    r.Warnings.Add("The latest official client log connected to " + r.ObservedGate +
                        " while the captured directory snapshot and Official gate target use " + r.SnapshotTarget +
                        ". Refresh the captured directory snapshot and Official gate target through the authorized workflow before recording; gate addresses rotate with directory responses.");
                }
            }

            // Decoder capability summary. The capture format and existing command dictionary are independent of the client version,
            // but newly changed command/protobuf definitions require revalidation before relying on new command names.
            try
            {
                string analyzer = Path.Combine(cfg.RepoRoot, "tools", "capture", "analyze_capture.py");
                string msgid = Path.Combine(cfg.RepoRoot, "recon", "scripts_src", "ProtoMsgId.lua");
                string project = RecorderEngine.ClientProjectName(saved);
                string protos = project.Length > 0 ? Path.Combine(cfg.RepoRoot, "recon", "project_extract", project, "Content", "Proto") : "";
                bool aOk = File.Exists(analyzer);
                bool mOk = File.Exists(msgid);
                bool pOk = protos.Length > 0 && Directory.Exists(protos);
                r.DecoderStatus = aOk && mOk ? "operational_for_existing_capture_format" : "decoder_tools_missing";
                r.DecoderSummary = "analyzer=" + (aOk ? "present" : "missing") + ", command map=" + (mOk ? "present" : "missing") +
                    ", extracted protos=" + (pOk ? "present" : "missing");
                if (aOk && mOk && (r.MetadataOutdated || r.AddedCount > 0 || r.ModifiedCount > 0))
                {
                    r.Warnings.Add("Decoder compatibility requires revalidation for client version " +
                        (r.InstalledVersion.Length > 0 ? r.InstalledVersion : "(unknown)") +
                        ": the analyzer and existing command dictionary can parse the existing capture format, but new or changed commands, protobuf fields and tables added since the extracted client build may decode as raw or stale until the dictionaries are re-extracted or checked against a permitted sample.");
                }
            }
            catch (Exception ex)
            {
                r.DecoderStatus = "check_failed";
                r.DecoderSummary = ex.Message;
            }

            // Version-specific metadata: preserve history and never mark a version verified just because inventory was readable.
            Dictionary<string, object> meta = string.IsNullOrEmpty(r.InstalledVersion) ? null : ReadVersionMetadata(root, r.InstalledVersion);
            bool verifiedMeta = meta != null && MiniJson.Bool(meta, "compatibility_verified");
            r.RealClientCaptureVerified = meta != null && MiniJson.Bool(meta, "real_client_capture_verified");
            if (verifiedMeta)
            {
                // Verification is bound to the manifest version and manifest file fingerprint used for that verification.
                string verifiedVer = MiniJson.Str(meta, "verified_manifest_version");
                string storedHash = MiniJson.Str(meta, "recording_manifest_sha256");
                if (!string.Equals(verifiedVer, r.ManifestVersion, StringComparison.OrdinalIgnoreCase))
                    verifiedMeta = false;
                else if (storedHash.Length > 0 && manifestPath.Length > 0 && File.Exists(manifestPath) &&
                         !string.Equals(storedHash, Sha256File(manifestPath), StringComparison.OrdinalIgnoreCase))
                    verifiedMeta = false;
            }
            if (r.Errors.Count > 0)
            {
                r.Status = "incompatible";
                r.StatusText = "Incompatible";
            }
            else if (verifiedMeta)
            {
                r.Status = "verified";
                r.StatusText = "Verified";
            }
            else
            {
                r.Status = "unverified";
                r.StatusText = "Unverified";
            }

            if (r.Status == "incompatible")
            {
                if (r.MetadataOutdated)
                    r.Message = "Official client " + r.InstalledVersion + " is updated, but the recorder metadata and/or recording prerequisites still target " +
                        (r.ManifestVersion.Length > 0 ? r.ManifestVersion : "an older version") +
                        ". The official installation itself is healthy; update the version-specific recording metadata and restore required recording prerequisites. Do not ask the official launcher to repair this mismatch.";
                else if (r.Errors.Count > 0)
                    r.Message = r.Errors[0];
                else
                    r.Message = "Official client compatibility is incompatible with the current recorder configuration.";
            }
            else if (r.Status == "unverified")
            {
                r.Message = "Official client " + r.InstalledVersion + " has recording prerequisites present, but this version has not been verified with a permitted official gameplay recording yet. Reading the local package inventory alone does not mark it compatible.";
            }
            else
            {
                r.Message = "Official client " + r.InstalledVersion + " matches the verified recording configuration for this version.";
            }

            if (r.MetadataOutdated)
            {
                r.Instructions.Add("Keep the updated official client as installed; it is not broken by this version mismatch. Do not reinstall or repair the client for this warning.");
                r.Instructions.Add("Refresh the official recording manifest for " + r.InstalledVersion + " through the authorized live-manifest workflow: derive it from the live manifest filtered to the installed files, keep the live one-id-per-pak numbering, save it as a NEW version-specific manifest file (preserve previous manifests), verify distinct ids match the installed pak count, then point Settings > Official recording manifest at it.");
            }
            else if (r.ManifestReadable && r.InventoryReadable && (r.AddedCount > 0 || r.RemovedCount > 0 || r.ModifiedCount > 0))
            {
                r.Instructions.Add("Regenerate the version-specific official recording manifest from the live manifest filtered to the currently installed packages. Preserve previous manifests and recording sessions.");
            }
            if (!r.RecordingPatchPresent)
            {
                r.Instructions.Add("Restore or install the previously established authorized keep-auth recording patch for client " +
                    (r.InstalledVersion.Length > 0 ? r.InstalledVersion : "(current)") + " and local HTTP port " + cfg.PsHttpPort +
                    " using the authorized patch workflow. Tinsley Gameplay Recorder will not inject, restore or modify client files automatically.");
            }
            if (!r.DirectorySnapshotValid || r.GateTargetStale)
            {
                r.Instructions.Add("Refresh the captured official directory answer and Official gate target through the authorized live-session workflow, then save the snapshot without altering the official client installation.");
            }
            if (r.DecoderStatus == "operational_for_existing_capture_format" && (r.MetadataOutdated || r.AddedCount > 0 || r.ModifiedCount > 0))
            {
                r.Instructions.Add("Revalidate the decoder against a permitted capture after recording: compare new and changed command IDs and, if needed, re-extract the client command map and protobuf dictionaries from the updated installation. Existing recording analysis remains available for the existing capture format.");
            }
            if (r.Status == "unverified")
            {
                r.Instructions.Add("Recording prerequisites match client " + r.InstalledVersion + ". Perform a permitted real official gameplay recording with the authorized workflow; a successful verified gameplay capture marks this client version verified in the version-specific metadata.");
            }
            if (r.Status == "verified")
            {
                r.Instructions.Add("No metadata action is required. Re-run Check Client Compatibility after any official update or launcher repair before recording.");
            }
            if (r.Instructions.Count == 0)
            {
                r.Instructions.Add("Run Check Client Compatibility again after any official update or launcher repair.");
            }

            if (persist)
            {
                WriteReportFiles(cfg, r, now);
                if (r.ManifestVersion.Length > 0 && !string.Equals(r.ManifestVersion, r.InstalledVersion, StringComparison.OrdinalIgnoreCase))
                {
                    EnsureVersionMetadata(root, r.ManifestVersion, "existing recording manifest", r.ManifestVersion,
                        manifestPath, r.Status, r.ManifestPackages, now, r.ReportJsonFile);
                }
                if (r.InstalledVersion.Length > 0)
                {
                    EnsureVersionMetadata(root, r.InstalledVersion, "compatibility check", r.ManifestVersion,
                        manifestPath, r.Status, r.InstalledPackages, now, r.ReportJsonFile);
                }
            }
            return r;
        }

        public static string PreparedPatchesRoot(AppConfig cfg)
        {
            string root = CompatibilityRoot(cfg).TrimEnd('\\', '/');
            string parent = Path.GetDirectoryName(root);
            if (string.IsNullOrEmpty(parent)) parent = root;
            return Path.Combine(parent, "prepared", "patches");
        }

        public static string PreparedPatchPath(AppConfig cfg, string version)
        {
            return Path.Combine(PreparedPatchesRoot(cfg), SafeName(version), "pakchunk0-zzPatch-WindowsClient_999_P.pak");
        }

        private static bool ValidatePreparedPatchArtifact(string path, int httpPort, out string status)
        {
            status = "";
            if (string.IsNullOrEmpty(path) || !File.Exists(path))
            {
                status = "not present";
                return false;
            }
            try
            {
                string text = Encoding.ASCII.GetString(File.ReadAllBytes(path));
                bool authTrue = text.IndexOf("IsAuth=True", StringComparison.Ordinal) >= 0;
                bool authFalse = text.IndexOf("IsAuth=False", StringComparison.Ordinal) >= 0;
                bool endpoint = text.IndexOf("127.0.0.1:" + httpPort, StringComparison.Ordinal) >= 0;
                bool logging = text.IndexOf("BlockSavedLogFile=False", StringComparison.Ordinal) >= 0;
                if (!authTrue || authFalse)
                {
                    status = authFalse ? "invalid: contains private IsAuth=False mode" : "invalid: missing IsAuth=True";
                    return false;
                }
                if (!endpoint)
                {
                    status = "invalid: does not point at configured local HTTP port " + httpPort;
                    return false;
                }
                if (!logging)
                {
                    status = "valid keep-auth endpoint, but BlockSavedLogFile=False is missing";
                    return false;
                }
                status = "validated keep-auth patch artifact for local HTTP port " + httpPort + " (not installed by the recorder)";
                return true;
            }
            catch (Exception ex)
            {
                status = "cannot read prepared patch artifact: " + ex.Message;
                return false;
            }
        }

        public static EnvironmentPreparationResult Prepare(AppConfig cfg)
        {
            var result = new EnvironmentPreparationResult();
            DateTime prepStart = DateTime.UtcNow;
            // First pass: detect version, create version-specific metadata and read-only inventory/report snapshots.
            ClientCompatibilityReport first = Check(cfg, true);
            result.CompletedSteps.Add("Detected installed official client version " +
                (first.InstalledVersion.Length > 0 ? first.InstalledVersion : "(unknown)") +
                (first.InstalledVersionSource.Length > 0 ? " from " + first.InstalledVersionSource : "") + ".");
            result.CompletedSteps.Add("Ran compatibility check and generated read-only package inventory: " + first.PackageSummaryText() + ".");
            if (first.MetadataOutdated)
                result.CompletedSteps.Add("Identified outdated recording metadata: client " + first.InstalledVersion +
                    " vs recording metadata " + first.ManifestVersion + ". This is a metadata/prerequisite mismatch, not a broken official client.");
            result.CompletedSteps.Add("Ensured version-specific metadata files exist for the installed version and recording metadata version; previous versions and manifests were preserved, not overwritten.");
            result.CompletedSteps.Add("Client installation was only read for file names, paths and sizes; no client file was modified, injected, restored or redirected.");

            result.PreparedPatchPath = PreparedPatchPath(cfg, first.InstalledVersion);
            string patchStatus;
            result.PreparedPatchValid = ValidatePreparedPatchArtifact(result.PreparedPatchPath, cfg.PsHttpPort, out patchStatus);
            result.PreparedPatchStatus = patchStatus;
            if (result.PreparedPatchValid)
                result.CompletedSteps.Add("Validated prepared authorized keep-auth recording patch artifact: " + result.PreparedPatchPath +
                    " (" + patchStatus + "). It is intentionally not copied into the official client.");

            // Recheck compatibility after the supported preparation steps and report generation.
            ClientCompatibilityReport second = Check(cfg, true);
            result.Report = second;

            if (!second.RecordingPatchPresent && result.PreparedPatchValid)
            {
                result.ManualSteps.Add("A prepared authorized keep-auth recording patch artifact for client " + first.InstalledVersion +
                    " and local HTTP port " + cfg.PsHttpPort + " is ready at " + result.PreparedPatchPath +
                    ". Manual step: review and install it into the official client's Content/Paks using the established authorized workflow. The recorder does not copy, restore or inject client files automatically.");
            }
            foreach (string ins in second.Instructions)
            {
                if (!second.RecordingPatchPresent && result.PreparedPatchValid &&
                    ins.StartsWith("Restore or install the previously established authorized keep-auth recording patch", StringComparison.OrdinalIgnoreCase))
                    continue;
                result.ManualSteps.Add(ins);
            }

            if (second.Status == "incompatible")
            {
                result.PreparationStatus = "manual_steps_remaining";
                result.PreparationText = "Preparation completed all supported automatic read-only steps; manual requirements remain. Record is disabled until client compatibility is no longer Incompatible.";
            }
            else if (second.Status == "unverified")
            {
                result.PreparationStatus = "prepared_unverified";
                result.PreparationText = "Preparation completed supported read-only steps; compatibility is UNVERIFIED. Actual gameplay capture is not verified until a permitted real official gameplay recording succeeds. Record is enabled.";
            }
            else
            {
                result.PreparationStatus = "prepared_verified";
                result.PreparationText = second.RealClientCaptureVerified
                    ? "Preparation completed supported read-only steps; compatibility is VERIFIED and a permitted real-client gameplay capture is recorded for client " + second.InstalledVersion + "."
                    : "Preparation completed supported read-only steps; compatibility metadata is VERIFIED, but actual gameplay capture is not yet verified for client " + second.InstalledVersion + ".";
            }

            try
            {
                string root = CompatibilityRoot(cfg);
                string prepDir = Path.Combine(root, "preparation");
                Directory.CreateDirectory(prepDir);
                string stamp = DateTime.UtcNow.ToString("yyyyMMdd-HHmmssfff", CultureInfo.InvariantCulture);
                string file = Path.Combine(prepDir, stamp + "-" + SafeName(second.InstalledVersion.Length > 0 ? second.InstalledVersion : "unknown") + ".json");
                var d = new Dictionary<string, object>();
                d["prepared_at_utc"] = DateTime.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'", CultureInfo.InvariantCulture);
                d["elapsed_ms"] = (long)(DateTime.UtcNow - prepStart).TotalMilliseconds;
                d["installed_version"] = second.InstalledVersion;
                d["installed_version_source"] = second.InstalledVersionSource;
                d["metadata_version"] = second.ManifestVersion;
                d["compatibility_status"] = second.Status;
                d["preparation_status"] = result.PreparationStatus;
                d["preparation_text"] = result.PreparationText;
                d["read_only_client"] = true;
                d["client_files_modified"] = false;
                d["real_client_capture_verified"] = second.RealClientCaptureVerified;
                d["prepared_patch_artifact_path"] = result.PreparedPatchPath;
                d["prepared_patch_artifact_valid"] = result.PreparedPatchValid;
                d["prepared_patch_artifact_status"] = result.PreparedPatchStatus;
                var completed = new List<object>();
                foreach (string s in result.CompletedSteps) completed.Add(s);
                var manual = new List<object>();
                foreach (string s in result.ManualSteps) manual.Add(s);
                d["completed_steps"] = completed;
                d["manual_steps"] = manual;
                d["compatibility_report"] = second.ToDict();
                d["report_json_file"] = second.ReportJsonFile;
                d["report_text_file"] = second.ReportTextFile;
                d["inventory_file"] = second.InventoryFile;
                AtomicWrite(file, MiniJson.Serialize(d));
                result.PreparationFile = file;
            }
            catch { }
            return result;
        }

        public static string StatusColorName(string status)
        {
            if (status == "verified") return "success";
            if (status == "unverified") return "warning";
            if (status == "incompatible") return "error";
            return "info";
        }

        public static string OneLineSummary(ClientCompatibilityReport r)
        {
            if (r == null) return "Compatibility check has not run.";
            return "Official client " + (r.InstalledVersion.Length > 0 ? r.InstalledVersion : "(unknown)") +
                " | metadata " + (r.ManifestVersion.Length > 0 ? r.ManifestVersion : "(unknown)") +
                " | " + r.StatusText + " | " + r.PackageSummaryText();
        }
    }
}
