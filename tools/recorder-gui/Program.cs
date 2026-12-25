using System;
using System.Threading;
using System.Windows.Forms;

namespace TinsleyRecorder
{
    internal static class Program
    {
        [STAThread]
        private static int Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            if (args != null && args.Length > 0 && args[0] == "--selftest")
                return Tests.RunAll();
            if (args != null && args.Length >= 3 && args[0] == "--selftest-child-record")
                return Tests.RunChildRecord(args[1], args[2]);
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
