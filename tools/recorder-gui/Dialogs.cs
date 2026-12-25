using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Windows.Forms;

namespace TinsleyRecorder
{
    internal class DarkDialog : Form
    {
        public string Result = "";

        public DarkDialog(string title, string message, string[] buttons)
        {
            Text = title;
            BackColor = Theme.Bg;
            ForeColor = Theme.Text;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;
            Font = Theme.Ui(9.5f, false);
            ClientSize = new Size(520, 230);
            var msg = new TextBox();
            msg.Multiline = true;
            msg.ReadOnly = true;
            msg.BorderStyle = BorderStyle.None;
            msg.BackColor = Theme.Bg;
            msg.ForeColor = Theme.Text;
            msg.Font = Theme.Ui(10f, false);
            msg.ScrollBars = ScrollBars.Vertical;
            msg.Left = 22; msg.Top = 20; msg.Width = ClientSize.Width - 44; msg.Height = 140;
            msg.Text = message;
            Controls.Add(msg);
            int bx = ClientSize.Width - 22;
            for (int i = buttons.Length - 1; i >= 0; i--)
            {
                string text = buttons[i];
                Color col = i == 0 ? Theme.Accent : Theme.PanelAlt;
                var b = new DarkButton(text, col);
                b.Width = Math.Max(96, TextRenderer.MeasureText(text, b.Font).Width + 26);
                bx -= b.Width;
                b.Left = bx; b.Top = 174;
                string captured = text;
                b.Click += delegate { Result = captured; DialogResult = i == 0 ? DialogResult.Yes : DialogResult.No; Close(); };
                Controls.Add(b);
                bx -= 10;
            }
            HandleCreated += delegate { NativeTheme.ApplyDarkTitleBar(this); };
        }

        public static string Show(IWin32Window owner, string title, string message, string[] buttons)
        {
            using (var d = new DarkDialog(title, message, buttons))
            {
                d.ShowDialog(owner);
                return d.Result;
            }
        }
    }

    internal class SettingsForm : Form
    {
        private readonly AppConfig cfg;
        private DarkComboBox env;
        private DarkTextBox officialTarget, officialSaved, privateSaved, officialManifest, recordingsRoot, repoRoot, pythonExe;
        private DarkTextBox psHttp, psGate, recGate, recHttp, minFree, stallSec, startupSec;
        private CheckBox runDecoder;

        public SettingsForm(AppConfig config)
        {
            cfg = config;
            Text = "Recorder Settings";
            BackColor = Theme.Bg;
            ForeColor = Theme.Text;
            Font = Theme.Ui(9.5f, false);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false; MinimizeBox = false;
            ClientSize = new Size(760, 730);
            var title = new Label();
            title.Text = "Recorder settings";
            title.Font = Theme.Ui(15f, true);
            title.ForeColor = Theme.Text;
            title.Left = 24; title.Top = 18; title.AutoSize = true;
            Controls.Add(title);

            int y = 64;
            AddLabel("Environment", 24, y);
            env = new DarkComboBox();
            env.Items.Add("Official Server");
            env.Items.Add("Tinsley Private Server");
            env.SelectedIndex = cfg.Environment == "private" ? 1 : 0;
            env.Left = 240; env.Top = y - 3; env.Width = 480;
            Controls.Add(env);
            y += 38;
            officialTarget = AddField("Official gate target (host:port)", 24, y, 480, cfg.OfficialTarget); y += 38;
            officialSaved = AddField("Official Saved folder", 24, y, 480, cfg.OfficialSavedDir); y += 38;
            privateSaved = AddField("Private Saved folder", 24, y, 480, cfg.PrivateSavedDir); y += 38;
            officialManifest = AddField("Official recording manifest", 24, y, 480, cfg.OfficialManifest); y += 38;
            recordingsRoot = AddField("Recordings root folder", 24, y, 480, cfg.RecordingsRoot); y += 38;
            repoRoot = AddField("Repository root (backend)", 24, y, 480, cfg.RepoRoot); y += 38;
            psHttp = new DarkTextBox();
            psHttp.Text = cfg.PsHttpPort.ToString();
            int px = 24;
            AddLabel("Ports: HTTP", px, y); px += 86;
            psHttp.Left = px; psHttp.Top = y - 3; psHttp.Width = 64; Controls.Add(psHttp); px += 74;
            AddLabel("PS gate", px, y); px += 58;
            psGate = new DarkTextBox(); psGate.Text = cfg.PsGatePort.ToString(); psGate.Left = px; psGate.Top = y - 3; psGate.Width = 64; Controls.Add(psGate); px += 74;
            AddLabel("Recorder gate", px, y); px += 98;
            recGate = new DarkTextBox(); recGate.Text = cfg.RecorderPort.ToString(); recGate.Left = px; recGate.Top = y - 3; recGate.Width = 64; Controls.Add(recGate); px += 74;
            AddLabel("Recorder HTTP", px, y); px += 100;
            recHttp = new DarkTextBox(); recHttp.Text = cfg.RecorderHttpPort.ToString(); recHttp.Left = px; recHttp.Top = y - 3; recHttp.Width = 64; Controls.Add(recHttp);
            y += 42;
            minFree = AddField("Minimum free disk space (MB)", 24, y, 160, cfg.MinFreeMb.ToString()); y += 38;
            stallSec = AddField("Capture stall threshold (seconds)", 24, y, 160, cfg.StallSeconds.ToString()); y += 38;
            startupSec = AddField("Connection wait warning (seconds)", 24, y, 160, cfg.StartupWarnSeconds.ToString()); y += 38;
            pythonExe = AddField("Python executable (optional decoder)", 24, y, 220, cfg.PythonExe); y += 38;
            runDecoder = new CheckBox();
            runDecoder.Text = "Run optional decoder at finalization to save observed decoded timelines";
            runDecoder.Checked = cfg.RunDecoder;
            runDecoder.ForeColor = Theme.Text;
            runDecoder.BackColor = Theme.Bg;
            runDecoder.Left = 24; runDecoder.Top = y; runDecoder.Width = 620;
            Controls.Add(runDecoder);
            y += 36;
            var note = new Label();
            note.Text = "Official mode uses the official Saved folder, the official keep-auth recording patch, the official recording manifest derived from the live manifest, and the captured directory snapshot. It never starts the private server and will not fabricate patch responses.\nPrivate mode uses the private Saved folder and starts/reuses the local game server through the recorder port. Changes apply to the next recording; active sessions keep their original settings.";
            note.ForeColor = Theme.Muted;
            note.Font = Theme.Ui(8.5f, false);
            note.Left = 24; note.Top = y; note.Width = 710; note.Height = 58;
            Controls.Add(note);
            var save = new DarkButton("Save Settings", Theme.Accent);
            save.Left = ClientSize.Width - 260; save.Top = ClientSize.Height - 50; save.Width = 120;
            save.Click += delegate { if (SaveChanges()) { DialogResult = DialogResult.OK; Close(); } };
            Controls.Add(save);
            var cancel = new DarkButton("Cancel", Theme.PanelAlt);
            cancel.Left = ClientSize.Width - 130; cancel.Top = ClientSize.Height - 50; cancel.Width = 106;
            cancel.Click += delegate { DialogResult = DialogResult.Cancel; Close(); };
            Controls.Add(cancel);
            HandleCreated += delegate { NativeTheme.ApplyDarkTitleBar(this); };
        }

        private void AddLabel(string text, int x, int y)
        {
            var l = new Label();
            l.Text = text;
            l.ForeColor = Theme.Muted;
            l.Left = x; l.Top = y; l.AutoSize = true;
            Controls.Add(l);
        }

        private DarkTextBox AddField(string label, int x, int y, int width, string value)
        {
            AddLabel(label, x, y);
            var tb = new DarkTextBox();
            tb.Text = value ?? "";
            tb.Left = 240; tb.Top = y - 3; tb.Width = width;
            Controls.Add(tb);
            return tb;
        }

        private bool SaveChanges()
        {
            int a, b, c, d, e, f, g;
            if (!int.TryParse(psHttp.Text.Trim(), out a) || !int.TryParse(psGate.Text.Trim(), out b) ||
                !int.TryParse(recGate.Text.Trim(), out c) || !int.TryParse(recHttp.Text.Trim(), out d) ||
                !int.TryParse(minFree.Text.Trim(), out e) || !int.TryParse(stallSec.Text.Trim(), out f) ||
                !int.TryParse(startupSec.Text.Trim(), out g))
            {
                DarkDialog.Show(this, "Invalid settings", "Port numbers and numeric thresholds must be integers.", new[] { "OK" });
                return false;
            }
            if (a < 1 || a > 65535 || b < 1 || b > 65535 || c < 1 || c > 65535 || d < 1 || d > 65535 || e < 50 || f < 10 || g < 5)
            {
                DarkDialog.Show(this, "Invalid settings", "Ports must be 1-65535, minimum disk space at least 50 MB, stall threshold at least 10 seconds and connection warning at least 5 seconds.", new[] { "OK" });
                return false;
            }
            string envChoice = env.SelectedIndex == 1 ? "private" : "official";
            string target = officialTarget.Text.Trim();
            if (envChoice == "official" && !System.Text.RegularExpressions.Regex.IsMatch(target, @"^[^:\s]+:\d+$"))
            {
                DarkDialog.Show(this, "Invalid settings", "Official gate target must be host:port (for example host.example:30042).", new[] { "OK" });
                return false;
            }
            cfg.Environment = envChoice;
            cfg.OfficialTarget = target;
            cfg.OfficialSavedDir = officialSaved.Text.Trim();
            cfg.PrivateSavedDir = privateSaved.Text.Trim();
            cfg.OfficialManifest = officialManifest.Text.Trim();
            cfg.RecordingsRoot = recordingsRoot.Text.Trim();
            cfg.RepoRoot = repoRoot.Text.Trim();
            cfg.PsHttpPort = a; cfg.PsGatePort = b; cfg.RecorderPort = c; cfg.RecorderHttpPort = d;
            cfg.MinFreeMb = e; cfg.StallSeconds = f; cfg.StartupWarnSeconds = g;
            cfg.PythonExe = pythonExe.Text.Trim();
            cfg.RunDecoder = runDecoder.Checked;
            cfg.LoadWarnings.Clear();
            cfg.Save();
            return true;
        }
    }

    internal class SummaryForm : Form
    {
        public SummaryForm(Dictionary<string, object> meta, RecorderEngine engine, string zipPath)
        {
            Text = "Recording Summary";
            BackColor = Theme.Bg;
            ForeColor = Theme.Text;
            Font = Theme.Ui(9.5f, false);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            StartPosition = FormStartPosition.CenterParent;
            MaximizeBox = false; MinimizeBox = false;
            ClientSize = new Size(640, 470);
            string status = RecorderEngine.EffectiveStatus(meta);
            bool interrupted = MiniJson.Bool(meta, "interrupted");
            string title;
            Color titleColor;
            if (status == "completed") { title = "Recording complete and verified"; titleColor = Theme.Success; }
            else if (status == "no_gameplay_captured") { title = "No gameplay captured"; titleColor = Theme.Warning; }
            else if (status == "partial_capture") { title = "Partial capture"; titleColor = Theme.Warning; }
            else if (status == "interrupted") { title = "Recording interrupted"; titleColor = Theme.Warning; }
            else if (status == "error") { title = "Recording failed"; titleColor = Theme.Error; }
            else { title = "Recording summary"; titleColor = Theme.Text; }
            var lblTitle = new Label();
            lblTitle.Text = title;
            lblTitle.Font = Theme.Ui(16f, true);
            lblTitle.ForeColor = titleColor;
            lblTitle.Left = 24; lblTitle.Top = 20; lblTitle.AutoSize = true;
            Controls.Add(lblTitle);
            var body = new TextBox();
            body.Multiline = true; body.ReadOnly = true; body.BorderStyle = BorderStyle.None;
            body.BackColor = Theme.Bg; body.ForeColor = Theme.Text; body.Font = Theme.Mono(9.5f);
            body.Left = 24; body.Top = 64; body.Width = ClientSize.Width - 48; body.Height = 320;
            body.ScrollBars = ScrollBars.Vertical;
            var sb = new StringBuilder();
            sb.AppendLine("Session: " + MiniJson.Str(meta, "id"));
            sb.AppendLine("Environment: " + MiniJson.Str(meta, "environment_label"));
            sb.AppendLine("Status: " + status + (interrupted ? "  (interrupted)" : ""));
            sb.AppendLine("File finalization: " + MiniJson.Str(meta, "finalization_status", "unknown") +
                          "   Capture status: " + MiniJson.Str(meta, "capture_status", "unknown"));
            sb.AppendLine("Recorder started: " + (MiniJson.Bool(meta, "recorder_started") ? "yes" : "no") +
                          "   Game connection established: " + (MiniJson.Bool(meta, "game_connection_established") ? "yes" : "no") +
                          "   Gameplay captured: " + (MiniJson.Bool(meta, "gameplay_captured") ? "yes" : "no"));
            if (MiniJson.Str(meta, "diagnosis").Length > 0) sb.AppendLine("Diagnosis: " + MiniJson.Str(meta, "diagnosis"));
            if (interrupted) sb.AppendLine("Reason: " + MiniJson.Str(meta, "interruption_reason"));
            sb.AppendLine("Started: " + MiniJson.Str(meta, "started_at_local"));
            sb.AppendLine("Duration: " + SessionStore.HumanDuration(TimeSpan.FromMilliseconds(MiniJson.Long(meta, "duration_ms"))) +
                          "  active " + SessionStore.HumanDuration(TimeSpan.FromMilliseconds(MiniJson.Long(meta, "active_duration_ms"))));
            sb.AppendLine("Outgoing events: " + MiniJson.Long(meta, "outgoing_events") + "   Incoming events: " + MiniJson.Long(meta, "incoming_events") +
                          "   Bytes: " + MiniJson.Long(meta, "capture_bytes"));
            sb.AppendLine("Capture complete: " + (MiniJson.Bool(meta, "capture_complete") ? "yes" : "no") +
                          "   Pause markers: " + MiniJson.Long(meta, "pause_count"));
            sb.AppendLine("Client version: " + MiniJson.Str(meta, "client_version", "unknown") + "   Server commit: " + MiniJson.Str(meta, "server_commit", "unknown"));
            sb.AppendLine("Session folder: " + MiniJson.Str(meta, "session_dir"));
            sb.AppendLine("Manifest entries: " + MiniJson.Long(meta, "manifest_entries"));
            var decoded = MiniJson.AsList(meta.ContainsKey("decoded_files") ? meta["decoded_files"] : null);
            if (decoded.Count > 0) sb.AppendLine("Decoded timelines: " + decoded.Count + " file(s) in decoded/");
            if (!string.IsNullOrEmpty(zipPath)) sb.AppendLine("Export package: " + zipPath);
            body.Text = sb.ToString();
            Controls.Add(body);
            var open = new DarkButton("Open Session Folder", Theme.PanelAlt);
            open.Left = 24; open.Top = ClientSize.Height - 48; open.Width = 170;
            open.Click += delegate { OpenFolder(MiniJson.Str(meta, "session_dir")); };
            Controls.Add(open);
            var pack = new DarkButton("Package Session (.zip)", Theme.PanelAlt);
            pack.Left = 204; pack.Top = ClientSize.Height - 48; pack.Width = 180;
            string finalZip = zipPath;
            pack.Click += delegate
            {
                string sdir = MiniJson.Str(meta, "session_dir");
                if (string.IsNullOrEmpty(finalZip) || !File.Exists(finalZip))
                {
                    finalZip = engine.PackageSession(sdir);
                    DarkDialog.Show(this, "Session packaged", "Export zip created:\n" + finalZip + "\n\nOriginal session files were preserved.", new[] { "OK" });
                }
                else
                {
                    DarkDialog.Show(this, "Session packaged", "Export zip:\n" + finalZip, new[] { "OK" });
                }
            };
            Controls.Add(pack);
            var close = new DarkButton("Close", Theme.Accent);
            close.Left = ClientSize.Width - 124; close.Top = ClientSize.Height - 48; close.Width = 100;
            close.Click += delegate { Close(); };
            Controls.Add(close);
            HandleCreated += delegate { NativeTheme.ApplyDarkTitleBar(this); };
        }

        private static void OpenFolder(string dir)
        {
            try
            {
                if (!string.IsNullOrEmpty(dir) && Directory.Exists(dir)) Process.Start("explorer.exe", "\"" + dir + "\"");
            }
            catch { }
        }
    }

    internal class HistoryForm : Form
    {
        private readonly RecorderEngine engine;
        private ListView list;
        private DarkTextBox details;
        private Button openBtn, metaBtn, copyBtn, packBtn;
        private List<Dictionary<string, object>> sessions = new List<Dictionary<string, object>>();

        public HistoryForm(RecorderEngine eng)
        {
            engine = eng;
            Text = "Recording History";
            BackColor = Theme.Bg;
            ForeColor = Theme.Text;
            Font = Theme.Ui(9.5f, false);
            ClientSize = new Size(1040, 620);
            StartPosition = FormStartPosition.CenterParent;
            var title = new Label();
            title.Text = "Recording sessions";
            title.Font = Theme.Ui(15f, true);
            title.Left = 20; title.Top = 16; title.AutoSize = true;
            Controls.Add(title);
            list = new ListView();
            list.View = View.Details;
            list.FullRowSelect = true;
            list.HideSelection = false;
            list.MultiSelect = false;
            list.BackColor = Theme.Panel;
            list.ForeColor = Theme.Text;
            list.BorderStyle = BorderStyle.FixedSingle;
            list.Left = 20; list.Top = 58; list.Width = 580; list.Height = 500;
            list.Columns.Add("Session", 210);
            list.Columns.Add("Environment", 100);
            list.Columns.Add("Started", 140);
            list.Columns.Add("Size", 78);
            list.Columns.Add("Out / In", 86);
            list.Columns.Add("Status", 100);
            Controls.Add(list);
            details = new DarkTextBox();
            details.Multiline = true; details.ReadOnly = true; details.ScrollBars = ScrollBars.Vertical;
            details.Font = Theme.Mono(9f);
            details.Left = 616; details.Top = 58; details.Width = 404; details.Height = 500;
            Controls.Add(details);
            int y = 574;
            openBtn = MakeBtn("Open Folder", 20, y, 112, delegate { OpenSelectedFolder(); });
            metaBtn = MakeBtn("View Metadata", 140, y, 126, delegate { ShowSelectedMetadata(); });
            copyBtn = MakeBtn("Copy Path", 274, y, 104, delegate { CopySelectedPath(); });
            packBtn = MakeBtn("Package Session", 386, y, 136, delegate { PackageSelected(); });
            var refresh = MakeBtn("Refresh", 530, y, 92, delegate { Reload(); });
            var close = MakeBtn("Close", ClientSize.Width - 110, y, 90, delegate { Close(); });
            close.SetBaseColor(Theme.Accent);
            list.SelectedIndexChanged += delegate { UpdateButtons(); };
            list.DoubleClick += delegate { OpenSelectedFolder(); };
            Reload();
            HandleCreated += delegate { NativeTheme.ApplyDarkTitleBar(this); };
        }

        private DarkButton MakeBtn(string text, int x, int y, int w, EventHandler click)
        {
            var b = new DarkButton(text);
            b.Left = x; b.Top = y; b.Width = w;
            b.Click += click;
            Controls.Add(b);
            return b;
        }

        private void Reload()
        {
            sessions = engine.GetHistory(true);
            list.Items.Clear();
            string latest = "";
            foreach (var s in sessions)
            {
                if (RecorderEngine.EffectiveStatus(s) == "completed") { latest = MiniJson.Str(s, "id"); break; }
            }
            foreach (var s in sessions)
            {
                string id = MiniJson.Str(s, "id");
                string status = RecorderEngine.EffectiveStatus(s);
                string statusText;
                switch (status)
                {
                    case "completed": statusText = "Completed"; break;
                    case "no_gameplay_captured": statusText = "No gameplay captured"; break;
                    case "partial_capture": statusText = "Partial capture"; break;
                    case "interrupted": statusText = "Interrupted"; break;
                    case "error": statusText = "Error"; break;
                    case "waiting_for_game_connection": statusText = "Waiting (unfinished)"; break;
                    default: statusText = status; break;
                }
                if (id == latest) statusText = "Completed (latest)";
                var item = new ListViewItem(id);
                item.SubItems.Add(MiniJson.Str(s, "environment_label", MiniJson.Str(s, "environment")));
                string started = MiniJson.Str(s, "started_at_local");
                item.SubItems.Add(started);
                long dur = MiniJson.Long(s, "duration_ms");
                string sizeText = "-";
                try
                {
                    string sdir = MiniJson.Str(s, "session_dir");
                    if (Directory.Exists(sdir))
                    {
                        long total = 0;
                        foreach (string f in Directory.GetFiles(sdir, "*", SearchOption.AllDirectories))
                        {
                            try { if (!f.EndsWith("MANIFEST.sha256", StringComparison.OrdinalIgnoreCase)) total += new FileInfo(f).Length; } catch { }
                        }
                        sizeText = SessionStore.HumanBytes(total);
                    }
                }
                catch { }
                item.SubItems.Add(sizeText);
                item.SubItems.Add(MiniJson.Long(s, "outgoing_events") + " / " + MiniJson.Long(s, "incoming_events"));
                item.SubItems.Add(statusText);
                item.Tag = s;
                if (id == latest) item.ForeColor = Theme.Success;
                else if (status == "no_gameplay_captured" || status == "partial_capture" || status == "interrupted" || MiniJson.Bool(s, "interrupted"))
                    item.ForeColor = Theme.Warning;
                else if (status == "error") item.ForeColor = Theme.Error;
                list.Items.Add(item);
            }
            if (list.Items.Count > 0) list.Items[0].Selected = true;
            UpdateButtons();
            details.Text = "Sessions: " + sessions.Count + "\r\nLatest completed: " + (latest.Length > 0 ? latest : "(none)") + "\r\n\r\nSelect a session to view metadata.";
        }

        private Dictionary<string, object> Selected()
        {
            if (list.SelectedItems.Count == 0) return null;
            return list.SelectedItems[0].Tag as Dictionary<string, object>;
        }

        private void UpdateButtons()
        {
            bool has = Selected() != null;
            openBtn.Enabled = has; metaBtn.Enabled = has; copyBtn.Enabled = has; packBtn.Enabled = has;
        }

        private void OpenSelectedFolder()
        {
            var s = Selected();
            if (s == null) return;
            string dir = MiniJson.Str(s, "session_dir");
            try { if (Directory.Exists(dir)) Process.Start("explorer.exe", "\"" + dir + "\""); } catch { }
        }

        private void ShowSelectedMetadata()
        {
            var s = Selected();
            if (s == null) return;
            details.Text = MiniJson.Serialize(s);
            details.SelectionStart = 0;
            details.ScrollToCaret();
        }

        private void CopySelectedPath()
        {
            var s = Selected();
            if (s == null) return;
            try { Clipboard.SetText(MiniJson.Str(s, "session_dir")); } catch { }
        }

        private void PackageSelected()
        {
            var s = Selected();
            if (s == null) return;
            string dir = MiniJson.Str(s, "session_dir");
            try
            {
                string zip = engine.PackageSession(dir);
                DarkDialog.Show(this, "Session packaged", "Export zip created:\n" + zip + "\n\nOriginal session files were preserved.", new[] { "OK" });
                Reload();
            }
            catch (Exception ex)
            {
                DarkDialog.Show(this, "Packaging failed", ex.Message, new[] { "OK" });
            }
        }
    }
}
