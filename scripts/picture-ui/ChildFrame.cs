// One fixed Win32 group in the controlled desktop_probe surface. Its
// system-drawn border, caption and button depend on desktop rendering.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

namespace Lexift.PictureTests
{
    public sealed class ChildFrame
    {
        public const int Left = 44, Top = 52, Width = 500, Height = 250;
        readonly int[] reference;

        [StructLayout(LayoutKind.Sequential)]
        struct Rect { public int Left, Top, Right, Bottom; }
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        static extern int GetClassNameW(IntPtr hwnd, StringBuilder name, int max);

        static uint RequireWindow(IntPtr hwnd, int pid, string expected)
        {
            var name = new StringBuilder(32);
            uint thread = GetWindowThreadProcessId(hwnd, out uint owner);
            if (thread == 0 || owner != pid || !IsWindowVisible(hwnd) ||
                GetClassNameW(hwnd, name, name.Capacity) == 0 ||
                !name.ToString().Equals(expected, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("unexpected fixture group owner");
            return thread;
        }

        public static void Confirm(Process fixture, string executable, IntPtr card, int x, int y)
        {
            var start = fixture.StartInfo;
            if (fixture.HasExited || !start.RedirectStandardInput || !start.RedirectStandardOutput ||
                start.ArgumentList.Count != 1 || start.ArgumentList[0] != "--surface" ||
                !string.Equals(fixture.MainModule.FileName, executable, StringComparison.OrdinalIgnoreCase) ||
                card == IntPtr.Zero || GetForegroundWindow() != card)
                throw new InvalidOperationException("unexpected fixture surface");
            uint thread = RequireWindow(card, fixture.Id, "STATIC");
            IntPtr group = GetDlgItem(card, 101);
            if (RequireWindow(group, fixture.Id, "STATIC") != thread)
                throw new InvalidOperationException("unexpected fixture group thread");
            IntPtr button = GetDlgItem(group, 102);
            if (RequireWindow(button, fixture.Id, "BUTTON") != thread ||
                GetWindow(card, 5) != group || GetWindow(group, 2) != IntPtr.Zero ||
                GetWindow(group, 5) != button || GetWindow(button, 2) != IntPtr.Zero ||
                !GetWindowRect(group, out Rect bounds) || bounds.Left != x + Left ||
                bounds.Top != y + Top || bounds.Right != bounds.Left + Width ||
                bounds.Bottom != bounds.Top + Height || GetForegroundWindow() != card)
                throw new InvalidOperationException("fixture group moved or changed");
        }

        public ChildFrame(IntPtr scan, int stride)
        {
            if (scan == IntPtr.Zero || Math.Abs((long)stride) != Width * 4)
                throw new InvalidOperationException("unexpected group layout");
            reference = new int[Width * Height];
            bool caption = false, button = false;
            for (int y = 0; y < Height; ++y)
            {
                Marshal.Copy(IntPtr.Add(scan, y * stride), reference, y * Width, Width);
                for (int x = 0; x < Width; ++x)
                {
                    int offset = y * Width + x;
                    reference[offset] |= unchecked((int)0xff000000);
                    if (x > 5 && x < 160 && y > 4 && y < 35)
                        caption |= reference[offset] != reference[4 * Width + 5];
                    if (x > 60 && x < 310 && y > 65 && y < 130)
                        button |= reference[offset] != reference[65 * Width + 60];
                }
            }
            if (!caption || !button) throw new InvalidOperationException("incomplete control group");
        }

        public int Compare(IntPtr scan, int stride, int width, int height)
        {
            if (width < Left + Width || height < Top + Height || (long)width * height > 4000000 ||
                scan == IntPtr.Zero || Math.Abs((long)stride) != width * 4L)
                throw new InvalidOperationException("invalid frozen frame layout");
            var row = new int[Width];
            int count = 0;
            for (int y = 0; y < Height; ++y)
            {
                int offset = checked((y + Top) * stride + Left * 4);
                Marshal.Copy(IntPtr.Add(scan, offset), row, 0, Width);
                for (int x = 0; x < Width; ++x)
                    if (row[x] == reference[y * Width + x]) ++count;
            }
            return count;
        }
    }
}
