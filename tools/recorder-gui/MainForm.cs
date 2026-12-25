using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace TinsleyRecorder
{
    internal class MainForm : Form
    {
        private readonly AppConfig cfg;
        private readonly RecorderEngine engine;
        private readonly List<LogEntry> allEntries = new List<LogEntry>();
        private readonly object entriesLock = new object();
        private readonly System.Windows.Forms.Timer uiTimer = new System.Windows.Forms.Timer();
        private readonly System.Windows.Forms.Timer diagTimer = new System.Windows.Forms.Timer();

        private Panel leftPanel;
        private Panel rightPanel;
        private Label statusLabel, timerLabel, healthLabel, connLabel, sessionValue;
        private Label incomingVal, outgoingVal, sizeVal, diskVal;
        private Panel statusDot;
        private DarkComboBox envCombo;
        private DarkButton recordBtn, pauseBtn, stopBtn, openFolderBtn, historyBtn, settingsBtn, advancedBtn;
        private TextBox advancedBox;
        private bool advancedVisible;
        private Panel rightHeader;
        private Label titleRight;
        private DarkComboBox filterCombo;
        private DarkTextBox searchBox;
        private CheckBox autoScrollCheck;
        private DarkButton copyBtn, clearBtn;
        private TextBox logBox;
        private Panel compatPanel;
        private Label compatStatusLabel, compatInstalledLabel, compatVerifiedLabel, compatMetadataLabel;
        private Label compatCheckedLabel, compatInventoryLabel, compatMessageLabel, compatPrepStatusLabel;
        private DarkButton compatCheckBtn, compatPrepareBtn;
        private ClientCompatibilityReport lastCompatReport;
        private EnvironmentPreparationResult lastPreparationResult;
        private bool closingAfterStop;
        private bool suppressEnvEvent;
        internal bool TestModeNoDialogs;
        internal int TestLogLength { get { return logBox.TextLength; } }
        internal string TestLogText { get { return logBox.Text; } }
        internal void TestSetFilter(string label)
        {
            int idx = filterCombo.Items.IndexOf(label);
            if (idx >= 0) filterCombo.SelectedIndex = idx;
        }
        internal void TestSetSearch(string q) { searchBox.Text = q ?? ""; }
        internal void TestClearDisplay() { clearBtn.PerformClick(); }
        internal void TestRefreshUi() { UiTick(); }
        internal void TestStressLog(int count)
        {
            for (int i = 0; i < count; i++)
                engine.AddUi((i % 97 == 0) ? "warning" : "info", (i % 3 == 0) ? "IN" : "SYS",
                    "Synthetic sustained log entry " + i + " with a representative payload length for stability testing.");
            UiTick();
        }
        internal ClientCompatibilityReport TestCompatibilityReport() { return lastCompatReport; }
        internal EnvironmentPreparationResult TestPreparationResult() { return lastPreparationResult; }
        internal void TestCheckCompatibility() { RunCompatibilityCheck(true); }
        internal void TestPrepareEnvironment() { RunPrepareEnvironment(); }
        internal bool TestIsRecordEnabled() { return recordBtn.Enabled; }
        internal string TestCompatibilityMessages()
        {
            return compatStatusLabel.Text + "\n" + compatInstalledLabel.Text + "\n" + compatVerifiedLabel.Text + "\n" +
                   compatMetadataLabel.Text + "\n" + compatCheckedLabel.Text + "\n" + compatInventoryLabel.Text + "\n" +
                   compatPrepStatusLabel.Text + "\n" + compatMessageLabel.Text;
        }

        public MainForm(AppConfig config)
        {
            cfg = config;
            engine = new RecorderEngine(cfg);
            Text = "Tinsley Gameplay Recorder";
            BackColor = Theme.Bg;
            ForeColor = Theme.Text;
            Font = Theme.Ui(9.5f, false);
            ClientSize = new Size(1220, 820);
            MinimumSize = new Size(1020, 700);
            StartPosition = FormStartPosition.CenterScreen;
            DoubleBuffered = true;
            BuildUi();
            uiTimer.Interval = 250;
            uiTimer.Tick += delegate { UiTick(); };
            uiTimer.Start();
            diagTimer.Interval = 1000;
            diagTimer.Tick += delegate { UpdateAdvancedOnly(); };
            diagTimer.Start();
            Load += delegate
            {
                RefreshEnvironmentUi();
                List<string> recovered = new List<string>();
                Thread rt = new Thread(delegate()
                {
                    engine.RecoverInterruptedSessions();
                });
                rt.IsBackground = true;
                rt.Start();
                foreach (string lw in cfg.LoadWarnings) engine.AddUi("warning", "SYS", lw);
                RunCompatibilityCheck(false);
                engine.AddUi("info", "SYS", "Recorder ready. Click Record, then launch or continue the game.");
            };
            FormClosing += OnFormClosing;
            HandleCreated += delegate { NativeTheme.ApplyDarkTitleBar(this); };
        }

        public RecorderEngine Engine { get { return engine; } }

        private void BuildUi()
        {
            rightPanel = new Panel();
            rightPanel.Dock = DockStyle.Fill;
            rightPanel.BackColor = Theme.Bg;
            rightPanel.Padding = new Padding(16, 12, 16, 16);
            leftPanel = new Panel();
            leftPanel.Dock = DockStyle.Left;
            leftPanel.Width = 380;
            leftPanel.BackColor = Theme.Panel;
            Controls.Add(rightPanel);
            Controls.Add(leftPanel);

            var brand = new Label();
            brand.Text = "TINSLEY";
            brand.ForeColor = Theme.Accent;
            brand.Font = Theme.Ui(9f, true);
            brand.Left = 20; brand.Top = 16; brand.AutoSize = true;
            leftPanel.Controls.Add(brand);
            var title = new Label();
            title.Text = "Gameplay Recorder";
            title.ForeColor = Theme.Text;
            title.Font = Theme.Ui(16f, true);
            title.Left = 20; title.Top = 32; title.AutoSize = true;
            leftPanel.Controls.Add(title);

            var envLabel = new Label();
            envLabel.Text = "Recording environment";
            envLabel.ForeColor = Theme.Muted;
            envLabel.Left = 20; envLabel.Top = 78; envLabel.AutoSize = true;
            leftPanel.Controls.Add(envLabel);
            envCombo = new DarkComboBox();
            envCombo.Items.Add("Official Server");
            envCombo.Items.Add("Tinsley Private Server");
            envCombo.Left = 20; envCombo.Top = 96; envCombo.Width = 338;
            envCombo.SelectedIndexChanged += delegate
            {
                if (suppressEnvEvent) return;
                if (engine.IsActive) return;
                cfg.Environment = envCombo.SelectedIndex == 1 ? "private" : "official";
                cfg.Save();
                engine.AddUi("info", "SYS", "Recording environment selected: " + cfg.EnvLabel + ". Output folder: " + Path.Combine(cfg.RecordingsRoot, cfg.EnvFolder));
                if (cfg.Environment == "official") RunCompatibilityCheck(false);
                UiTick();
            };
            leftPanel.Controls.Add(envCombo);

            var statusCard = new Panel();
            statusCard.Left = 20; statusCard.Top = 138; statusCard.Width = 338; statusCard.Height = 174;
            statusCard.BackColor = Theme.PanelAlt;
            statusCard.Paint += delegate(object s, PaintEventArgs e)
            {
                using (var pen = new Pen(Theme.Border)) e.Graphics.DrawRectangle(pen, 0, 0, statusCard.Width - 1, statusCard.Height - 1);
            };
            leftPanel.Controls.Add(statusCard);
            statusDot = new Panel();
            statusDot.Left = 18; statusDot.Top = 20; statusDot.Width = 14; statusDot.Height = 14;
            statusDot.BackColor = Theme.Muted;
            statusCard.Controls.Add(statusDot);
            statusLabel = new Label();
            statusLabel.Text = "Idle";
            statusLabel.Font = Theme.Ui(16f, true);
            statusLabel.ForeColor = Theme.Text;
            statusLabel.Left = 42; statusLabel.Top = 12; statusLabel.Width = 280; statusLabel.Height = 30;
            statusLabel.AutoEllipsis = true;
            statusCard.Controls.Add(statusLabel);
            timerLabel = new Label();
            timerLabel.Text = "00:00:00";
            timerLabel.Font = Theme.Mono(25f);
            timerLabel.ForeColor = Theme.Text;
            timerLabel.Left = 18; timerLabel.Top = 46; timerLabel.AutoSize = true;
            statusCard.Controls.Add(timerLabel);
            healthLabel = new Label();
            healthLabel.Text = "Capture health: not recording";
            healthLabel.ForeColor = Theme.Muted;
            healthLabel.Left = 18; healthLabel.Top = 98; healthLabel.Width = 304; healthLabel.Height = 22;
            healthLabel.AutoEllipsis = true;
            statusCard.Controls.Add(healthLabel);
            connLabel = new Label();
            connLabel.Text = "Recorder connection: not started";
            connLabel.ForeColor = Theme.Muted;
            connLabel.Left = 18; connLabel.Top = 122; connLabel.Width = 304; connLabel.Height = 40;
            statusCard.Controls.Add(connLabel);

            var sessTitle = new Label();
            sessTitle.Text = "Current session";
            sessTitle.ForeColor = Theme.Muted;
            sessTitle.Left = 20; sessTitle.Top = 324; sessTitle.AutoSize = true;
            leftPanel.Controls.Add(sessTitle);
            sessionValue = new Label();
            sessionValue.Text = "(none)";
            sessionValue.ForeColor = Theme.Text;
            sessionValue.Font = Theme.Mono(9.2f);
            sessionValue.Left = 20; sessionValue.Top = 342; sessionValue.Width = 338; sessionValue.Height = 20;
            sessionValue.AutoEllipsis = true;
            leftPanel.Controls.Add(sessionValue);

            int gx1 = 20, gx2 = 194, gy = 376;
            incomingVal = AddStat("INCOMING EVENTS (S2C)", gx1, gy);
            outgoingVal = AddStat("OUTGOING EVENTS (C2S)", gx2, gy);
            sizeVal = AddStat("RECORDING FILE SIZE", gx1, gy + 58);
            diskVal = AddStat("AVAILABLE DISK SPACE", gx2, gy + 58);

            recordBtn = new DarkButton("Record", Theme.Accent);
            recordBtn.Left = 20; recordBtn.Top = 512; recordBtn.Width = 338; recordBtn.Height = 46;
            recordBtn.Font = Theme.Ui(11.5f, true);
            recordBtn.Click += delegate { OnRecordClick(); };
            leftPanel.Controls.Add(recordBtn);

            pauseBtn = new DarkButton("Pause Recording", Theme.PanelAlt);
            pauseBtn.Left = 20; pauseBtn.Top = 568; pauseBtn.Width = 164; pauseBtn.Height = 38;
            pauseBtn.Click += delegate { OnPauseResumeClick(); };
            leftPanel.Controls.Add(pauseBtn);
            stopBtn = new DarkButton("Stop Recording", Theme.PanelAlt);
            stopBtn.Left = 194; stopBtn.Top = 568; stopBtn.Width = 164; stopBtn.Height = 38;
            stopBtn.Click += delegate { OnStopClick(); };
            leftPanel.Controls.Add(stopBtn);

            openFolderBtn = new DarkButton("Open Recordings Folder", Theme.PanelAlt);
            openFolderBtn.Left = 20; openFolderBtn.Top = 616; openFolderBtn.Width = 164; openFolderBtn.Height = 34;
            openFolderBtn.Font = Theme.Ui(8.5f, true);
            openFolderBtn.Click += delegate { OpenFolders(); };
            leftPanel.Controls.Add(openFolderBtn);
            historyBtn = new DarkButton("Session History", Theme.PanelAlt);
            historyBtn.Left = 194; historyBtn.Top = 616; historyBtn.Width = 164; historyBtn.Height = 34;
            historyBtn.Click += delegate { ShowHistory(); };
            leftPanel.Controls.Add(historyBtn);

            settingsBtn = new DarkButton("Settings", Theme.PanelAlt);
            settingsBtn.Left = 20; settingsBtn.Top = 658; settingsBtn.Width = 338; settingsBtn.Height = 34;
            settingsBtn.Click += delegate { ShowSettings(); };
            leftPanel.Controls.Add(settingsBtn);

            advancedBtn = new DarkButton("Advanced diagnostics  +", Theme.Panel);
            advancedBtn.Left = 20; advancedBtn.Top = 704; advancedBtn.Width = 338; advancedBtn.Height = 30;
            advancedBtn.Font = Theme.Ui(8.5f, true);
            advancedBtn.Click += delegate
            {
                advancedVisible = !advancedVisible;
                advancedBox.Visible = advancedVisible;
                advancedBtn.Text = advancedVisible ? "Advanced diagnostics  -" : "Advanced diagnostics  +";
            };
            leftPanel.Controls.Add(advancedBtn);
            advancedBox = new TextBox();
            advancedBox.Multiline = true;
            advancedBox.ReadOnly = true;
            advancedBox.ScrollBars = ScrollBars.Vertical;
            advancedBox.BackColor = Theme.Bg;
            advancedBox.ForeColor = Theme.Muted;
            advancedBox.BorderStyle = BorderStyle.FixedSingle;
            advancedBox.Font = Theme.Mono(7.8f);
            advancedBox.Left = 20; advancedBox.Top = 738; advancedBox.Width = 338; advancedBox.Height = 68;
            advancedBox.Visible = false;
            leftPanel.Controls.Add(advancedBox);

            // Right panel: live activity.
            rightHeader = new Panel();
            rightHeader.Dock = DockStyle.Top;
            rightHeader.Height = 94;
            rightHeader.BackColor = Theme.Bg;
            rightPanel.Controls.Add(rightHeader);
            titleRight = new Label();
            titleRight.Text = "Live activity";
            titleRight.Font = Theme.Ui(15f, true);
            titleRight.ForeColor = Theme.Text;
            titleRight.Left = 2; titleRight.Top = 4; titleRight.AutoSize = true;
            rightHeader.Controls.Add(titleRight);
            autoScrollCheck = new CheckBox();
            autoScrollCheck.Text = "Auto-scroll";
            autoScrollCheck.Checked = cfg.AutoScroll;
            autoScrollCheck.ForeColor = Theme.Text;
            autoScrollCheck.BackColor = Theme.Bg;
            autoScrollCheck.Left = 2; autoScrollCheck.Top = 48; autoScrollCheck.AutoSize = true;
            autoScrollCheck.CheckedChanged += delegate { cfg.AutoScroll = autoScrollCheck.Checked; cfg.Save(); };
            rightHeader.Controls.Add(autoScrollCheck);
            filterCombo = new DarkComboBox();
            filterCombo.Items.AddRange(new object[] { "All levels", "Info", "Success", "Warning", "Error", "Incoming (S2C)", "Outgoing (C2S)", "Warnings & Errors" });
            filterCombo.SelectedIndex = 0;
            filterCombo.Left = 120; filterCombo.Top = 44; filterCombo.Width = 150;
            filterCombo.SelectedIndexChanged += delegate { RebuildLog(); };
            rightHeader.Controls.Add(filterCombo);
            copyBtn = new DarkButton("Copy Selected", Theme.PanelAlt);
            copyBtn.Top = 40; copyBtn.Height = 28; copyBtn.Width = 118; copyBtn.Font = Theme.Ui(8.5f, true);
            copyBtn.Click += delegate { CopySelectedLog(); };
            rightHeader.Controls.Add(copyBtn);
            clearBtn = new DarkButton("Clear Display", Theme.PanelAlt);
            clearBtn.Top = 40; clearBtn.Height = 28; clearBtn.Width = 112; clearBtn.Font = Theme.Ui(8.5f, true);
            clearBtn.Click += delegate
            {
                lock (entriesLock) allEntries.Clear();
                logBox.Clear();
                engine.AddUi("info", "SYS", "Displayed log cleared. Recording data and files are untouched.");
            };
            rightHeader.Controls.Add(clearBtn);
            searchBox = new DarkTextBox();
            searchBox.Top = 6; searchBox.Height = 26; searchBox.Width = 260;
            searchBox.TextChanged += delegate { RebuildLog(); };
            rightHeader.Controls.Add(searchBox);
            var searchLbl = new Label();
            searchLbl.Text = "Search:";
            searchLbl.ForeColor = Theme.Muted;
            searchLbl.Top = 10; searchLbl.AutoSize = true;
            rightHeader.Controls.Add(searchLbl);
            searchLbl.Tag = "searchLbl";
            rightHeader.Resize += delegate { LayoutRightHeader(); };
            LayoutRightHeader();

            // Bounded plain-text multiline TextBox. The previous RichTextBox path crashed inside
            // RichEd20.DLL during high-volume colored append/rebuild (see docs/RECORDER-CRASH-ANALYSIS.md).
            logBox = new TextBox();
            logBox.Dock = DockStyle.Fill;
            logBox.Multiline = true;
            logBox.MaxLength = 1000000;
            logBox.BackColor = Theme.Panel;
            logBox.ForeColor = Theme.Text;
            logBox.BorderStyle = BorderStyle.FixedSingle;
            logBox.Font = Theme.Mono(9.5f);
            logBox.ReadOnly = true;
            logBox.WordWrap = true;
            logBox.ScrollBars = ScrollBars.Vertical;
            rightPanel.Controls.Add(logBox);
            rightPanel.Controls.SetChildIndex(logBox, 0);
            rightPanel.Controls.SetChildIndex(rightHeader, 1);
            logBox.Margin = new Padding(0, 10, 0, 0);
            logBox.Padding = new Padding(4);

            // Official client compatibility section, above the live activity header.
            compatPanel = new Panel();
            compatPanel.Dock = DockStyle.Top;
            compatPanel.Height = 224;
            compatPanel.BackColor = Theme.PanelAlt;
            compatPanel.Paint += delegate(object s, PaintEventArgs e)
            {
                using (var pen = new Pen(Theme.Border)) e.Graphics.DrawRectangle(pen, 0, 0, compatPanel.Width - 1, compatPanel.Height - 1);
            };
            rightPanel.Controls.Add(compatPanel);
            var compatTitle = new Label();
            compatTitle.Text = "Official client compatibility";
            compatTitle.Font = Theme.Ui(11f, true);
            compatTitle.ForeColor = Theme.Text;
            compatTitle.Left = 14; compatTitle.Top = 10; compatTitle.AutoSize = true;
            compatPanel.Controls.Add(compatTitle);
            compatCheckBtn = new DarkButton("Check Client Compatibility", Theme.PanelAlt);
            compatCheckBtn.Width = 190; compatCheckBtn.Height = 28;
            compatCheckBtn.Font = Theme.Ui(8.5f, true);
            compatCheckBtn.Top = 8;
            compatCheckBtn.Left = Math.Max(320, compatPanel.ClientSize.Width - compatCheckBtn.Width - 14);
            compatCheckBtn.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            compatCheckBtn.Click += delegate { RunCompatibilityCheck(true); };
            compatPanel.Controls.Add(compatCheckBtn);
            compatPrepareBtn = new DarkButton("Prepare Recording Environment", Theme.Accent);
            compatPrepareBtn.Width = 220; compatPrepareBtn.Height = 28;
            compatPrepareBtn.Font = Theme.Ui(8.5f, true);
            compatPrepareBtn.Top = 8;
            compatPrepareBtn.Left = Math.Max(240, compatCheckBtn.Left - compatPrepareBtn.Width - 8);
            compatPrepareBtn.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            compatPrepareBtn.Click += delegate { RunPrepareEnvironment(); };
            compatPanel.Controls.Add(compatPrepareBtn);
            compatStatusLabel = AddCompatLabel(14, 36, 420);
            compatStatusLabel.Font = Theme.Ui(10f, true);
            compatInstalledLabel = AddCompatLabel(14, 62, 360);
            compatVerifiedLabel = AddCompatLabel(390, 62, 360);
            compatMetadataLabel = AddCompatLabel(14, 86, 360);
            compatCheckedLabel = AddCompatLabel(390, 86, 360);
            compatInventoryLabel = AddCompatLabel(14, 110, 760);
            compatPrepStatusLabel = AddCompatLabel(14, 134, 760);
            compatPrepStatusLabel.Height = 36;
            compatMessageLabel = AddCompatLabel(14, 176, 760);
            compatMessageLabel.Height = 40;
            compatPanel.Resize += delegate
            {
                int w = compatPanel.ClientSize.Width;
                if (compatCheckBtn != null) compatCheckBtn.Left = Math.Max(320, w - compatCheckBtn.Width - 14);
                if (compatPrepareBtn != null) compatPrepareBtn.Left = Math.Max(240, compatCheckBtn.Left - compatPrepareBtn.Width - 8);
                if (compatVerifiedLabel != null) compatVerifiedLabel.Left = Math.Min(390, Math.Max(300, w / 2));
                if (compatCheckedLabel != null) compatCheckedLabel.Left = compatVerifiedLabel.Left;
                if (compatInstalledLabel != null) compatInstalledLabel.Width = Math.Max(180, compatVerifiedLabel.Left - 24);
                if (compatMetadataLabel != null) compatMetadataLabel.Width = Math.Max(180, compatVerifiedLabel.Left - 24);
                if (compatVerifiedLabel != null) compatVerifiedLabel.Width = Math.Max(180, w - compatVerifiedLabel.Left - 14);
                if (compatCheckedLabel != null) compatCheckedLabel.Width = Math.Max(180, w - compatCheckedLabel.Left - 14);
                if (compatInventoryLabel != null) compatInventoryLabel.Width = Math.Max(200, w - 28);
                if (compatPrepStatusLabel != null) compatPrepStatusLabel.Width = Math.Max(200, w - 28);
                if (compatMessageLabel != null) compatMessageLabel.Width = Math.Max(200, w - 28);
            };
            rightPanel.Controls.SetChildIndex(logBox, 0);
            rightPanel.Controls.SetChildIndex(rightHeader, 1);
            rightPanel.Controls.SetChildIndex(compatPanel, 2);
        }

        private Label AddCompatLabel(int x, int y, int width)
        {
            var l = new Label();
            l.Text = "";
            l.ForeColor = Theme.Text;
            l.Font = Theme.Ui(9f, false);
            l.Left = x; l.Top = y; l.Width = width; l.Height = 22;
            l.AutoEllipsis = true;
            compatPanel.Controls.Add(l);
            return l;
        }

        internal void RunCompatibilityCheck(bool explicitAction)
        {
            try
            {
                ClientCompatibilityReport r = ClientCompatibility.Check(cfg, true);
                lastCompatReport = r;
                lastPreparationResult = null;
                UpdateCompatibilityUi();
                UpdatePreparationUi(null);
                string sev = r.Status == "incompatible" ? "error" : (r.Status == "unverified" ? "warning" : "success");
                engine.AddUi(sev, "SYS", "Client compatibility: " + r.StatusText + ". " + r.Message);
                if (explicitAction)
                {
                    engine.AddUi("info", "SYS", "Compatibility inventory: " + r.PackageSummaryText() + ". Decoder: " + r.DecoderStatus + " (" + r.DecoderSummary + ").");
                    foreach (string err in r.Errors) engine.AddUi("error", "SYS", "Compatibility finding: " + err);
                    foreach (string warn in r.Warnings) engine.AddUi("warning", "SYS", "Compatibility warning: " + warn);
                    int n = 1;
                    foreach (string ins in r.Instructions) engine.AddUi("info", "SYS", "Compatibility next step " + (n++) + ": " + ins);
                    if (!string.IsNullOrEmpty(r.ReportTextFile))
                        engine.AddUi("info", "SYS", "Compatibility report: " + r.ReportTextFile);
                }
                DrainNow();
                UiTick();
            }
            catch (Exception ex)
            {
                engine.AddUi("error", "SYS", "Client compatibility check failed: " + ex.Message);
                DrainNow();
            }
        }

        internal void RunPrepareEnvironment()
        {
            if (engine.IsActive) return;
            try
            {
                engine.AddUi("info", "SYS", "Prepare Recording Environment: starting supported read-only preparation (no client files will be modified).");
                EnvironmentPreparationResult prep = ClientCompatibility.Prepare(cfg);
                lastPreparationResult = prep;
                lastCompatReport = prep.Report;
                UpdateCompatibilityUi();
                UpdatePreparationUi(prep);
                foreach (string s in prep.CompletedSteps) engine.AddUi("info", "SYS", "Preparation completed: " + s);
                if (!prep.PreparedPatchValid && prep.PreparedPatchPath.Length > 0 && !prep.Report.RecordingPatchPresent)
                    engine.AddUi("info", "SYS", "Prepared patch artifact status: " + prep.PreparedPatchPath + " (" + prep.PreparedPatchStatus + ").");
                foreach (string s in prep.ManualSteps) engine.AddUi("warning", "SYS", "Manual requirement / next step: " + s);
                string sev = prep.PreparationStatus == "prepared_verified" ? "success" :
                    (prep.PreparationStatus == "prepared_unverified" ? "warning" : "error");
                engine.AddUi(sev, "SYS", "Prepare Recording Environment result [" + prep.PreparationStatus + "]: " + prep.PreparationText);
                if (!string.IsNullOrEmpty(prep.PreparationFile))
                    engine.AddUi("info", "SYS", "Preparation record: " + prep.PreparationFile);
                if (prep.Report != null && !string.IsNullOrEmpty(prep.Report.ReportTextFile))
                    engine.AddUi("info", "SYS", "Compatibility report: " + prep.Report.ReportTextFile);
                DrainNow();
                UiTick();
            }
            catch (Exception ex)
            {
                engine.AddUi("error", "SYS", "Prepare Recording Environment failed: " + ex.Message);
                DrainNow();
                UiTick();
            }
        }

        private void UpdatePreparationUi(EnvironmentPreparationResult prep)
        {
            if (prep == null)
            {
                compatPrepStatusLabel.Text = "Preparation: not run. Click Prepare Recording Environment to run supported read-only preparation and recheck compatibility.";
                compatPrepStatusLabel.ForeColor = Theme.Muted;
                return;
            }
            compatPrepStatusLabel.Text = "Preparation: " + prep.PreparationText;
            compatPrepStatusLabel.ForeColor = prep.PreparationStatus == "prepared_verified" ? Theme.Success :
                (prep.PreparationStatus == "prepared_unverified" ? Theme.Warning : Theme.Error);
        }

        private void UpdateCompatibilityUi()
        {
            ClientCompatibilityReport r = lastCompatReport;
            if (r == null)
            {
                compatStatusLabel.Text = "Compatibility status: not checked";
                compatInstalledLabel.Text = "Installed client: unknown";
                compatVerifiedLabel.Text = "Last verified recording version: (none)";
                compatMetadataLabel.Text = "Recording metadata: unknown";
                compatCheckedLabel.Text = "Last compatibility check: never";
                compatInventoryLabel.Text = "Package inventory: not checked";
                compatPrepStatusLabel.Text = "Preparation: not run. Click Prepare Recording Environment to run supported read-only preparation and recheck compatibility.";
                compatPrepStatusLabel.ForeColor = Theme.Muted;
                compatMessageLabel.Text = "Click Check Client Compatibility to inspect the official client and recording prerequisites.";
                compatMessageLabel.ForeColor = Theme.Muted;
                return;
            }
            compatStatusLabel.Text = "Compatibility status: " + r.StatusText;
            compatStatusLabel.ForeColor = r.Status == "verified" ? Theme.Success : (r.Status == "unverified" ? Theme.Warning : Theme.Error);
            compatInstalledLabel.Text = "Installed client: " + (r.InstalledVersion.Length > 0 ? r.InstalledVersion : "(not detected)");
            compatVerifiedLabel.Text = "Last verified recording version: " + (r.LastVerifiedVersion.Length > 0 ? r.LastVerifiedVersion : "(none yet)");
            compatMetadataLabel.Text = "Recording metadata version: " + (r.ManifestVersion.Length > 0 ? r.ManifestVersion : "(missing)");
            string checkedText = r.LastCheckedUtc;
            try
            {
                DateTime t = DateTime.Parse(r.LastCheckedUtc, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind);
                checkedText = t.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture);
            }
            catch { }
            compatCheckedLabel.Text = "Last compatibility check: " + checkedText;
            compatInventoryLabel.Text = "Package inventory: " + r.PackageSummaryText();
            compatMessageLabel.Text = r.Message;
            compatMessageLabel.ForeColor = r.Status == "incompatible" ? Theme.Warning : (r.Status == "verified" ? Theme.Success : Theme.Text);
        }

        private void LayoutRightHeader()
        {
            int w = rightHeader.ClientSize.Width;
            if (searchBox == null) return;
            Label searchLbl = null;
            foreach (Control c in rightHeader.Controls) if (c is Label && Equals(c.Tag, "searchLbl")) searchLbl = (Label)c;
            int searchW = Math.Max(140, Math.Min(300, w / 3));
            searchBox.Width = searchW;
            searchBox.Left = w - searchW - 2;
            if (searchLbl != null) searchLbl.Left = searchBox.Left - 54;
            clearBtn.Left = filterCombo.Right + 10;
            copyBtn.Left = clearBtn.Right + 8;
            autoScrollCheck.Left = copyBtn.Right + 14;
        }

        private Label AddStat(string caption, int x, int y)
        {
            var cap = new Label();
            cap.Text = caption;
            cap.ForeColor = Theme.Muted;
            cap.Font = Theme.Ui(7.8f, true);
            cap.Left = x; cap.Top = y; cap.Width = 160; cap.Height = 16;
            leftPanel.Controls.Add(cap);
            var val = new Label();
            val.Text = "0";
            val.ForeColor = Theme.Text;
            val.Font = Theme.Mono(14f);
            val.Left = x; val.Top = y + 18; val.Width = 160; val.Height = 28;
            leftPanel.Controls.Add(val);
            return val;
        }

        private void RefreshEnvironmentUi()
        {
            suppressEnvEvent = true;
            envCombo.SelectedIndex = cfg.Environment == "private" ? 1 : 0;
            suppressEnvEvent = false;
        }

        internal void OnRecordClick()
        {
            if (engine.IsActive) return;
            if (cfg.Environment == "official" && (lastCompatReport == null || lastCompatReport.Status == "incompatible"))
            {
                string msg = "Record is disabled for Official Server until recording prerequisites are satisfied. Click Prepare Recording Environment and follow the manual requirements listed in the preparation log.";
                engine.AddUi("error", "SYS", msg);
                DrainNow();
                if (!TestModeNoDialogs) DarkDialog.Show(this, "Official recording not ready", msg, new[] { "OK" });
                return;
            }
            StartPlan plan = engine.BuildPlan();
            if (plan.Errors.Count > 0)
            {
                foreach (string e in plan.Errors) engine.AddUi("error", "SYS", e);
                DrainNow();
                if (!TestModeNoDialogs) DarkDialog.Show(this, "Preflight failed", string.Join("\n", plan.Errors.ToArray()), new[] { "OK" });
                return;
            }
            if (plan.NeedsReplaceConfirmation && !TestModeNoDialogs)
            {
                string msg = "Existing Tinsley server/recorder process(es) are using the required ports:\n";
                foreach (string n in plan.StopNotes) msg += "  - " + n + "\n";
                if (plan.ExistingClientConnected)
                    msg += "\nA game client appears connected to the existing recorder. Stopping it will disconnect that client.\n";
                msg += "\nStart a new recording session now?";
                string res = DarkDialog.Show(this, "Replace existing backend?", msg, new[] { "Start New Recording", "Cancel" });
                if (res != "Start New Recording") return;
            }
            recordBtn.Enabled = false;
            engine.AddUi("info", "SYS", "Starting recording session...");
            Thread t = new Thread(delegate()
            {
                string err;
                bool ok = engine.StartSession(true, out err);
                if (!ok)
                {
                    try
                    {
                        BeginInvoke(new Action(delegate()
                        {
                            if (!TestModeNoDialogs && engine.GetSnapshot().State == RecorderState.Error && err.Length > 0)
                                DarkDialog.Show(this, "Recording could not start", err, new[] { "OK" });
                        }));
                    }
                    catch { }
                }
            });
            t.IsBackground = true;
            t.Start();
        }

        internal void OnPauseResumeClick()
        {
            string err;
            EngineSnapshot snap = engine.GetSnapshot();
            if (snap.State == RecorderState.Paused)
            {
                if (!engine.ResumeSession(out err)) engine.AddUi("error", "SYS", err);
            }
            else
            {
                if (snap.State == RecorderState.Recording || snap.State == RecorderState.CaptureStalled ||
                    snap.State == RecorderState.Reconnecting || snap.State == RecorderState.WaitingForGameConnection)
                {
                    if (!engine.PauseSession(out err)) engine.AddUi("error", "SYS", err);
                }
            }
            DrainNow();
            UiTick();
        }

        internal void OnStopClick()
        {
            EngineSnapshot snap = engine.GetSnapshot();
            if (!engine.IsActive || snap.State == RecorderState.Preparing || snap.State == RecorderState.Finalizing) return;
            bool connected = snap.State == RecorderState.Recording || snap.State == RecorderState.Paused ||
                             snap.State == RecorderState.Reconnecting || snap.State == RecorderState.CaptureStalled ||
                             NetHelper.HasEstablishedToLocalPort(cfg.RecorderPort);
            if (connected && !TestModeNoDialogs)
            {
                string msg = "Stopping the recorder closes the local gate. If the game is still connected it will be disconnected from the server.\n\nStop recording and finalize this session?";
                string res = DarkDialog.Show(this, "Stop and finalize recording?", msg, new[] { "Stop and Finalize", "Cancel" });
                if (res != "Stop and Finalize") return;
            }
            recordBtn.Enabled = false;
            pauseBtn.Enabled = false;
            stopBtn.Enabled = false;
            engine.AddUi("info", "SYS", "Stopping recording and finalizing session...");
            Thread t = new Thread(delegate()
            {
                Dictionary<string, object> met = engine.StopSession();
                try
                {
                    BeginInvoke(new Action(delegate()
                    {
                        DrainNow();
                        UiTick();
                        if (!TestModeNoDialogs && met != null && met.Count > 0)
                        {
                            using (var sf = new SummaryForm(met, engine, "")) sf.ShowDialog(this);
                        }
                    }));
                }
                catch { }
            });
            t.IsBackground = true;
            t.Start();
        }

        private void ShowSettings()
        {
            if (engine.IsActive) return;
            EngineSnapshot before = engine.GetSnapshot();
            using (var sf = new SettingsForm(cfg))
            {
                if (sf.ShowDialog(this) == DialogResult.OK)
                {
                    RefreshEnvironmentUi();
                    RunCompatibilityCheck(false);
                    engine.AddUi("success", "SYS", "Settings saved. Environment: " + cfg.EnvLabel + ". Changes apply to the next recording.");
                }
            }
        }

        private void ShowHistory()
        {
            using (var hf = new HistoryForm(engine)) hf.ShowDialog(this);
            UiTick();
        }

        private void OpenFolders()
        {
            try
            {
                string dir = cfg.RecordingsRoot;
                if (!string.IsNullOrEmpty(engine.SessionDir) && Directory.Exists(engine.SessionDir)) dir = Path.Combine(cfg.RecordingsRoot, cfg.EnvFolder);
                Directory.CreateDirectory(dir);
                Process.Start("explorer.exe", "\"" + dir + "\"");
            }
            catch (Exception ex) { engine.AddUi("error", "SYS", "Could not open folder: " + ex.Message); DrainNow(); }
        }

        private void CopySelectedLog()
        {
            if (logBox.SelectionLength > 0)
            {
                try { Clipboard.SetText(logBox.SelectedText); engine.AddUi("info", "SYS", "Selected log text copied to clipboard."); } catch { }
            }
            else
            {
                engine.AddUi("info", "SYS", "No log text selected. Drag-select log lines first.");
            }
            DrainNow();
        }

        private void DrainNow()
        {
            List<LogEntry> entries = engine.DrainLog();
            if (entries.Count == 0) return;
            lock (entriesLock)
            {
                foreach (LogEntry e in entries) allEntries.Add(e);
                while (allEntries.Count > 5000) allEntries.RemoveAt(0);
            }
            if (entries.Count > 64)
            {
                // Burst path: one bounded rebuild instead of thousands of native append calls.
                RebuildLog();
            }
            else
            {
                foreach (LogEntry e in entries)
                {
                    if (Matches(e)) AppendEntry(e);
                }
                if (autoScrollCheck.Checked) logBox.ScrollToCaret();
                if (logBox.Lines.Length > 2000 || logBox.TextLength > 180000) RebuildLog();
            }
        }

        private bool Matches(LogEntry e)
        {
            string f = filterCombo.SelectedItem != null ? filterCombo.SelectedItem.ToString() : "All levels";
            if (f == "Info" && e.Severity != "info" && e.Severity != "system") return false;
            if (f == "Success" && e.Severity != "success") return false;
            if (f == "Warning" && e.Severity != "warning") return false;
            if (f == "Error" && e.Severity != "error") return false;
            if (f == "Incoming (S2C)" && e.Severity != "incoming") return false;
            if (f == "Outgoing (C2S)" && e.Severity != "outgoing") return false;
            if (f == "Warnings & Errors" && e.Severity != "warning" && e.Severity != "error") return false;
            string q = searchBox.Text.Trim();
            if (q.Length > 0)
            {
                if (e.Text.IndexOf(q, StringComparison.OrdinalIgnoreCase) < 0 &&
                    e.Direction.IndexOf(q, StringComparison.OrdinalIgnoreCase) < 0) return false;
            }
            return true;
        }

        private static string SeverityTag(string sev)
        {
            switch (sev)
            {
                case "success": return "OK";
                case "warning": return "WARN";
                case "error": return "ERR";
                case "incoming": return "IN";
                case "outgoing": return "OUT";
                case "system": return "SYS";
                default: return "INFO";
            }
        }

        private static string FormatEntry(LogEntry e)
        {
            string dir = string.IsNullOrEmpty(e.Direction) ? "" : "[" + e.Direction + "] ";
            return e.Timestamp.ToString("HH:mm:ss.fff", CultureInfo.InvariantCulture) + "  " +
                   SeverityTag(e.Severity).PadRight(4) + "  " + dir + e.Text;
        }

        private void AppendEntry(LogEntry e)
        {
            // Plain TextBox append only: no RichEdit selection/color/StreamOut native calls.
            logBox.AppendText(FormatEntry(e) + "\r\n");
        }

        private void RebuildLog()
        {
            if (logBox == null) return;
            List<LogEntry> copy;
            lock (entriesLock) copy = new List<LogEntry>(allEntries);
            var lines = new List<string>();
            foreach (LogEntry e in copy)
            {
                if (Matches(e)) lines.Add(FormatEntry(e));
            }
            // Keep at most the most recent 1500 displayed lines or ~180 KB.
            int start = lines.Count;
            long chars = 0;
            for (int i = lines.Count - 1; i >= 0; i--)
            {
                chars += lines[i].Length + 2;
                if (chars > 180000 || lines.Count - i > 1500) break;
                start = i;
            }
            string text = start < lines.Count ? string.Join("\r\n", lines.GetRange(start, lines.Count - start).ToArray()) + "\r\n" : "";
            logBox.SuspendLayout();
            logBox.Text = text;
            logBox.ResumeLayout();
            if (autoScrollCheck != null && autoScrollCheck.Checked)
            {
                logBox.SelectionStart = logBox.TextLength;
                logBox.ScrollToCaret();
            }
        }

        private void UpdateAdvancedOnly()
        {
            if (advancedBox == null || !advancedVisible) return;
            try
            {
                EngineSnapshot snap = engine.GetSnapshot();
                advancedBox.Text = snap.Advanced;
            }
            catch { }
        }

        private void UiTick()
        {
            DrainNow();
            EngineSnapshot snap = engine.GetSnapshot();
            statusLabel.Text = snap.StateText;
            timerLabel.Text = SessionStore.HumanDuration(snap.ActiveElapsed);
            healthLabel.Text = "Capture health: " + snap.HealthText;
            connLabel.Text = "Recorder connection: " + snap.ConnectionText;
            sessionValue.Text = snap.SessionId.Length > 0 ? snap.SessionId : "(none)";
            incomingVal.Text = snap.Incoming.ToString("N0", CultureInfo.InvariantCulture);
            outgoingVal.Text = snap.Outgoing.ToString("N0", CultureInfo.InvariantCulture);
            sizeVal.Text = SessionStore.HumanBytes(snap.FileSize);
            diskVal.Text = snap.FreeBytes > 0 ? SessionStore.HumanBytes(snap.FreeBytes) : "unknown";
            Color dot = Theme.Muted;
            switch (snap.State)
            {
                case RecorderState.Recording: dot = Theme.Success; break;
                case RecorderState.Paused: dot = Theme.Paused; break;
                case RecorderState.WaitingForGameConnection: dot = Theme.Accent; break;
                case RecorderState.Preparing: dot = Theme.Accent; break;
                case RecorderState.Reconnecting: dot = Theme.Warning; break;
                case RecorderState.CaptureStalled: dot = Theme.Warning; break;
                case RecorderState.Finalizing: dot = Theme.Accent; break;
                case RecorderState.Completed: dot = Theme.Success; break;
                case RecorderState.NoGameplayCaptured: dot = Theme.Warning; break;
                case RecorderState.PartialCapture: dot = Theme.Warning; break;
                case RecorderState.Error: dot = Theme.Error; break;
            }
            statusDot.BackColor = dot;
            statusLabel.ForeColor = snap.State == RecorderState.Error ? Theme.Error :
                (snap.State == RecorderState.NoGameplayCaptured || snap.State == RecorderState.PartialCapture) ? Theme.Warning : Theme.Text;
            bool active = engine.IsActive;
            bool compatAllowsRecord = true;
            if (cfg.Environment == "official")
                compatAllowsRecord = lastCompatReport != null && lastCompatReport.Status != "incompatible";
            recordBtn.Enabled = !active && (snap.State == RecorderState.Idle || snap.State == RecorderState.Completed ||
                snap.State == RecorderState.NoGameplayCaptured || snap.State == RecorderState.PartialCapture || snap.State == RecorderState.Error) && compatAllowsRecord;
            compatCheckBtn.Enabled = !active;
            compatPrepareBtn.Enabled = !active;
            bool canPause = snap.State == RecorderState.Recording || snap.State == RecorderState.CaptureStalled ||
                            snap.State == RecorderState.Reconnecting || snap.State == RecorderState.WaitingForGameConnection;
            bool canResume = snap.State == RecorderState.Paused;
            pauseBtn.Text = snap.State == RecorderState.Paused ? "Resume Recording" : "Pause Recording";
            pauseBtn.Enabled = canPause || canResume;
            pauseBtn.SetBaseColor(snap.State == RecorderState.Paused ? Theme.Warning : Theme.PanelAlt);
            stopBtn.Enabled = active && snap.State != RecorderState.Preparing && snap.State != RecorderState.Finalizing;
            envCombo.Enabled = !active;
            settingsBtn.Enabled = !active;
            if (advancedVisible) UpdateAdvancedOnly();
        }

        private void OnFormClosing(object sender, FormClosingEventArgs e)
        {
            if (closingAfterStop) return;
            EngineSnapshot snap = engine.GetSnapshot();
            if (snap.State == RecorderState.Preparing)
            {
                e.Cancel = true;
                DarkDialog.Show(this, "Preparing recording", "Please wait for recording preparation to finish, then stop the session before closing.", new[] { "OK" });
                return;
            }
            if (snap.State == RecorderState.Finalizing)
            {
                e.Cancel = true;
                DarkDialog.Show(this, "Finalizing recording", "Please wait for finalization to finish before closing.", new[] { "OK" });
                return;
            }
            if (engine.IsActive)
            {
                string res = TestModeNoDialogs ? "Stop and Finalize and Exit" : DarkDialog.Show(this, "Stop recording and exit?",
                    "Recording is active. Closing the application must stop and finalize this session first.\n\nStopping the recorder will close the local gate and may disconnect a connected game client.\n\nStop and finalize now, then exit?",
                    new[] { "Stop and Finalize and Exit", "Cancel" });
                if (res != "Stop and Finalize and Exit")
                {
                    e.Cancel = true;
                    return;
                }
                engine.StopSession();
                closingAfterStop = true;
            }
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            try { uiTimer.Stop(); diagTimer.Stop(); } catch { }
            base.OnFormClosed(e);
        }
    }
}
