using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace TinsleyRecorder
{
    internal static class Theme
    {
        public static readonly Color Bg = Color.FromArgb(17, 19, 23);
        public static readonly Color Panel = Color.FromArgb(24, 27, 33);
        public static readonly Color PanelAlt = Color.FromArgb(30, 34, 42);
        public static readonly Color Border = Color.FromArgb(48, 54, 66);
        public static readonly Color Text = Color.FromArgb(228, 232, 239);
        public static readonly Color Muted = Color.FromArgb(142, 151, 166);
        public static readonly Color Accent = Color.FromArgb(88, 166, 255);
        public static readonly Color Success = Color.FromArgb(63, 185, 80);
        public static readonly Color Warning = Color.FromArgb(210, 153, 34);
        public static readonly Color Error = Color.FromArgb(248, 81, 73);
        public static readonly Color Incoming = Color.FromArgb(86, 211, 199);
        public static readonly Color Outgoing = Color.FromArgb(177, 146, 255);
        public static readonly Color Paused = Color.FromArgb(219, 130, 45);
        public static readonly Color RecordRed = Color.FromArgb(229, 72, 77);

        public static Font Ui(float size, bool bold)
        {
            return new Font("Segoe UI", size, bold ? FontStyle.Bold : FontStyle.Regular, GraphicsUnit.Point);
        }

        public static Font Mono(float size)
        {
            return new Font("Consolas", size, FontStyle.Regular, GraphicsUnit.Point);
        }
    }

    internal class DarkButton : Button
    {
        private Color baseColor;
        private bool hovered;

        public DarkButton(string text, Color? color = null)
        {
            Text = text;
            baseColor = color ?? Theme.PanelAlt;
            FlatStyle = FlatStyle.Flat;
            FlatAppearance.BorderSize = 0;
            BackColor = baseColor;
            ForeColor = Theme.Text;
            Font = Theme.Ui(9.5f, true);
            Height = 34;
            Cursor = Cursors.Hand;
            UseVisualStyleBackColor = false;
            TabStop = true;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
        }

        public void SetBaseColor(Color c)
        {
            baseColor = c;
            BackColor = c;
            Invalidate();
        }

        private static Color Lighten(Color c, int amount)
        {
            return Color.FromArgb(
                255,
                Math.Min(255, c.R + amount),
                Math.Min(255, c.G + amount),
                Math.Min(255, c.B + amount));
        }

        protected override void OnMouseEnter(EventArgs e)
        {
            hovered = true;
            Invalidate();
            base.OnMouseEnter(e);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hovered = false;
            Invalidate();
            base.OnMouseLeave(e);
        }

        protected override void OnEnabledChanged(EventArgs e)
        {
            base.OnEnabledChanged(e);
            Invalidate();
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Color bg;
            Color fg;
            if (!Enabled)
            {
                bg = Color.FromArgb(46, 51, 61);
                fg = Color.FromArgb(158, 168, 184);
            }
            else
            {
                bg = hovered ? Lighten(baseColor, 18) : baseColor;
                fg = Theme.Text;
            }
            using (var brush = new SolidBrush(bg)) e.Graphics.FillRectangle(brush, ClientRectangle);
            using (var pen = new Pen(Enabled ? Theme.Border : Color.FromArgb(66, 73, 86))) e.Graphics.DrawRectangle(pen, 0, 0, Width - 1, Height - 1);
            TextRenderer.DrawText(e.Graphics, Text, Font, ClientRectangle, fg,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }
    }

    internal class DarkTextBox : TextBox
    {
        public DarkTextBox()
        {
            BackColor = Theme.PanelAlt;
            ForeColor = Theme.Text;
            BorderStyle = BorderStyle.FixedSingle;
            Font = Theme.Ui(9.5f, false);
        }
    }

    internal class DarkComboBox : ComboBox
    {
        public DarkComboBox()
        {
            DropDownStyle = ComboBoxStyle.DropDownList;
            FlatStyle = FlatStyle.Flat;
            BackColor = Theme.PanelAlt;
            ForeColor = Theme.Text;
            Font = Theme.Ui(9.5f, false);
        }
    }

    internal static class NativeTheme
    {
        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

        public static void ApplyDarkTitleBar(Form form)
        {
            try
            {
                int on = 1;
                // 20 = DWMWA_USE_IMMERSIVE_DARK_MODE on Windows 10 2004+, 19 on older builds.
                if (DwmSetWindowAttribute(form.Handle, 20, ref on, sizeof(int)) != 0)
                    DwmSetWindowAttribute(form.Handle, 19, ref on, sizeof(int));
            }
            catch
            {
                // Dark title bar is cosmetic; ignore on unsupported systems.
            }
        }
    }
}
