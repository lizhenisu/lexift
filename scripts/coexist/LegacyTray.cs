using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Lexift.Appearance;
using Lexift.TrayTest;

namespace Lexift.Coexist
{
    // Both versions use uID 1. The originating HWND and process are the
    // identity; the caption alone must never select or click a notification.
    public static class LegacyTray
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct IconIdentifier
        {
            public uint Size;
            public IntPtr Window;
            public uint Id;
            public Guid Guid;
        }

        [StructLayout(LayoutKind.Explicit, Size = 40)]
        private struct Input { [FieldOffset(20)] public uint MouseFlags; }

        private delegate bool WindowProc(IntPtr hwnd, IntPtr data);
        [DllImport("user32.dll")] private static extern bool EnumWindows(WindowProc proc, IntPtr data);
        [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        private static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int max);
        [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr hwnd, int index);
        [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] private static extern uint SendInput(uint count, Input[] input, int size);
        [DllImport("shell32.dll")] private static extern int Shell_NotifyIconGetRect(ref IconIdentifier id, out Desktop.Rect rect);

        private static bool IsHost(int pid, IntPtr hwnd)
        {
            if (pid <= 0 || TrayProbe.ProcessId(hwnd) != pid) return false;
            var text = new StringBuilder(64);
            return GetClassNameW(hwnd, text, text.Capacity) > 0 && text.ToString() == "LexiftTrayWindow";
        }

        public static IntPtr Host(int pid)
        {
            IntPtr found = IntPtr.Zero;
            bool unique = EnumWindows((h, _) => {
                if (!IsHost(pid, h)) return true;
                if (found != IntPtr.Zero) return false;
                found = h;
                return true;
            }, IntPtr.Zero);
            if (!unique) throw new InvalidOperationException("ambiguous controlled host");
            return found;
        }

        public static Desktop.Rect Bounds(int pid, IntPtr host)
        {
            if (!IsHost(pid, host)) return default;
            var id = new IconIdentifier { Size=(uint)Marshal.SizeOf<IconIdentifier>(), Window=host, Id=1 };
            return Shell_NotifyIconGetRect(ref id, out var rect) == 0 ? rect : default;
        }

        public static bool IsOwnedRole(int pid, IntPtr window, bool settings)
        {
            const int app = 0x40000, tool = 0x80;
            if (!Desktop.Owned(pid,window)) return false;
            int extended = GetWindowLongW(window,-20);
            return (extended & (app | tool)) == (settings ? app : tool);
        }

        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
        [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        private static extern int GetWindowTextW(IntPtr window,StringBuilder text,int max);

        // Several rc.18 helper windows can have an empty caption. Check the
        // foreground menu against the actual pin and its originating UI thread.
        public static bool IsImageMenu(int pid, IntPtr pin, IntPtr menu)
        {
            if (pin == menu || !IsOwnedRole(pid,pin,false) || !IsOwnedRole(pid,menu,false)
                || menu != Desktop.GetForegroundWindow() || (GetWindowLongW(menu,-20) & 8) == 0)
                return false;
            uint a = GetWindowThreadProcessId(pin,out uint left);
            uint b = GetWindowThreadProcessId(menu,out uint right);
            var name = new StringBuilder(2);
            return a != 0 && a == b && left == pid && right == pid
                && GetWindowTextW(menu,name,name.Capacity) == 0 && Desktop.Owned(pid,menu);
        }

        [DllImport("user32.dll")] private static extern bool GetWindowDisplayAffinity(IntPtr window,out uint affinity);

        public static uint MenuExclusion(int pid, IntPtr pin, IntPtr menu)
        {
            if (!IsImageMenu(pid,pin,menu) || !GetWindowDisplayAffinity(menu,out uint affinity))
                throw new InvalidOperationException("unknown image menu exclusion");
            return affinity;
        }

        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out Desktop.Rect rect);

        // The old program sometimes reopens its settings under the taskbar.
        // Only the disposable one-screen guest can request this move. Keep
        // the original client size and leave obstruction checks to the caller.
        public static bool RecenterGuestSettings(int pid, IntPtr window)
        {
            var displays = Desktop.Displays();
            if (displays.Length != 1 || !IsOwnedRole(pid, window, true) ||
                window != Desktop.GetForegroundWindow() || Desktop.Find(pid, "Lexift Settings") != window ||
                !GetWindowRect(window, out var bounds))
                throw new InvalidOperationException("unexpected guest settings window");
            var work = displays[0].Work;
            var before = Desktop.Client(pid, window);
            if (work.Contains(bounds)) return false;
            if (bounds.Width > work.Width || bounds.Height > work.Height ||
                !SetWindowPos(window, IntPtr.Zero, work.Left + (work.Width - bounds.Width) / 2,
                    work.Top + (work.Height - bounds.Height) / 2, 0, 0, 0x0015))
                throw new InvalidOperationException("cannot place guest settings");
            Desktop.DwmFlush();
            var after = Desktop.Client(pid, window);
            if (window != Desktop.GetForegroundWindow() || !work.Contains(after) ||
                before.Width != after.Width || before.Height != after.Height)
                throw new InvalidOperationException("guest settings changed while moving");
            return true;
        }

        public static void BackMenu(int pid, IntPtr menu, IntPtr backdrop)
        {
            // The old popup is topmost. A regular static backing may be put
            // below another topmost surface by Windows. Move only our own
            // backing into that band, then re-check the entire client area.
            const uint passive = 1 | 2 | 16 | 512;
            if (!IsOwnedRole(pid,menu,false) || menu != Desktop.GetForegroundWindow() ||
                !Desktop.Owned(Environment.ProcessId,backdrop) || (GetWindowLongW(menu,-20) & 8) == 0 ||
                !SetWindowPos(backdrop,new IntPtr(-1),0,0,0,0,passive) ||
                !SetWindowPos(backdrop,menu,0,0,0,0,passive))
                throw new InvalidOperationException("menu backing unavailable");
        }

        public static void Press(int pid, IntPtr host, IntPtr shell, Desktop.Rect prior, bool menu)
        {
            foreach (int key in new[] { 1, 2, 4, 16, 17, 18, 91, 92 })
                if (GetAsyncKeyState(key)<0) throw new InvalidOperationException("operator input active");
            var now = Bounds(pid,host);
            var pointer = Desktop.Cursor();
            if (!now.Equals(prior) || now.Width <= 0 || now.Height <= 0 || shell == IntPtr.Zero ||
                (TrayProbe.Shell(false) != shell && TrayProbe.Shell(true) != shell) ||
                pointer.X != now.Left + (int)Math.Round(now.Width / 2d) ||
                pointer.Y != now.Top + (int)Math.Round(now.Height / 2d) ||
                !TrayProbe.Hit(shell,pointer.X,pointer.Y))
                throw new InvalidOperationException("notification target changed");
            var down = new[] { new Input { MouseFlags = menu ? 8u : 2u } };
            var up = new[] { new Input { MouseFlags = menu ? 16u : 4u } };
            if (SendInput(1,down,Marshal.SizeOf<Input>())!=1)
                throw new InvalidOperationException("notification press rejected");
            try { Thread.Sleep(35); }
            finally {
                if (SendInput(1,up,Marshal.SizeOf<Input>())!=1)
                    throw new InvalidOperationException("notification release rejected");
            }
        }
    }
}
