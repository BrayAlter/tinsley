using System;
using System.Threading;
using System.Windows.Forms;

namespace TinsleyRecorder
{
    internal static class Program
    {
        [STAThread]
        private static int RunPrepareEnvironmentCli()
        {
            try
            {
                AppConfig cfg = AppConfig.Load();
                EnvironmentPreparationResult p = ClientCompatibility.Prepare(cfg);
                Console.WriteLine("Tinsley Gameplay Recorder - Prepare Recording Environment");
                Console.WriteLine("Preparation status: " + p.PreparationStatus);
                Console.WriteLine("Preparation result: " + p.PreparationText);
                Console.WriteLine("Installed client: " + p.Report.InstalledVersion + " (" + p.Report.InstalledVersionSource + ")");
                Console.WriteLine("Recording metadata: " + p.Report.ManifestVersion + "  Compatibility: " + p.Report.StatusText);
                Console.WriteLine("Packages: " + p.Report.PackageSummaryText());
                Console.WriteLine("Prepared patch artifact: " + p.PreparedPatchPath + " (" + p.PreparedPatchStatus + ")");
                foreach (string s in p.CompletedSteps) Console.WriteLine("DONE: " + s);
                foreach (string s in p.ManualSteps) Console.WriteLine("MANUAL: " + s);
                if (!string.IsNullOrEmpty(p.PreparationFile)) Console.WriteLine("Preparation record: " + p.PreparationFile);
                if (!string.IsNullOrEmpty(p.Report.ReportTextFile)) Console.WriteLine("Compatibility report: " + p.Report.ReportTextFile);
                return p.PreparationStatus == "manual_steps_remaining" ? 2 : 0;
            }
            catch (Exception ex)
            {
                Console.WriteLine("Prepare environment failed: " + ex.Message);
                return 1;
            }
        }

        private static int RunCompatibilityCheckCli()
        {
            try
            {
                AppConfig cfg = AppConfig.Load();
                ClientCompatibilityReport r = ClientCompatibility.Check(cfg, true);
                Console.WriteLine("Tinsley Gameplay Recorder - Client Compatibility Check");
                Console.WriteLine("Installed client: " + r.InstalledVersion + " (" + r.InstalledVersionSource + ")");
                Console.WriteLine("Recording metadata: " + r.ManifestVersion + "  Last verified recording version: " + (r.LastVerifiedVersion.Length > 0 ? r.LastVerifiedVersion : "(none)"));
                Console.WriteLine("Status: " + r.StatusText + " (" + r.Status + ")");
                Console.WriteLine("Last checked (UTC): " + r.LastCheckedUtc);
                Console.WriteLine("Packages: " + r.PackageSummaryText());
                Console.WriteLine("Decoder: " + r.DecoderStatus + " - " + r.DecoderSummary);
                Console.WriteLine("Message: " + r.Message);
                foreach (string e in r.Errors) Console.WriteLine("ERROR: " + e);
                foreach (string w in r.Warnings) Console.WriteLine("WARNING: " + w);
                int n = 1;
                foreach (string i in r.Instructions) Console.WriteLine("NEXT " + (n++) + ": " + i);
                if (!string.IsNullOrEmpty(r.ReportTextFile)) Console.WriteLine("Report: " + r.ReportTextFile);
                return r.Status == "incompatible" ? 2 : 0;
            }
            catch (Exception ex)
            {
                Console.WriteLine("Compatibility check failed: " + ex.Message);
                return 1;
            }
        }

        private static int Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            if (args != null && args.Length > 0 && args[0] == "--selftest")
                return Tests.RunAll();
            if (args != null && args.Length >= 3 && args[0] == "--selftest-child-record")
                return Tests.RunChildRecord(args[1], args[2]);
            if (args != null && args.Length > 0 && args[0] == "--compat-check")
                return RunCompatibilityCheckCli();
            if (args != null && args.Length > 0 && args[0] == "--prepare")
                return RunPrepareEnvironmentCli();
            bool createdNew;
            using (var mutex = new Mutex(true, "Local\\TinsleyGameplayRecorder", out createdNew))
            {
                if (!createdNew)
                {
                    MessageBox.Show("Tinsley Gameplay Recorder is already running.", "Tinsley Gameplay Recorder",
                        MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return 0;
                }
                try
                {
                    AppConfig cfg = AppConfig.Load();
                    Application.Run(new MainForm(cfg));
                    return 0;
                }
                catch (Exception ex)
                {
                    MessageBox.Show("Tinsley Gameplay Recorder failed to start:\n" + ex.Message,
                        "Tinsley Gameplay Recorder", MessageBoxButtons.OK, MessageBoxIcon.Error);
                    return 1;
                }
            }
        }
    }
}
