using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Lexift.Appearance
{
    // All coordinates cross the Win32 boundary in physical desktop pixels.
    public static class Desktop
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct Point { public int X, Y; }

        [StructLayout(LayoutKind.Sequential)]
        public struct Rect
        {
            public int Left, Top, Right, Bottom;
            public int Width => Right - Left;
            public int Height => Bottom - Top;
            public bool Overlaps(Rect other) =>
                Left < other.Right && Top < other.Bottom && Right > other.Left && Bottom > other.Top;
            public bool Contains(Rect other) =>
                Left <= other.Left && Top <= other.Top && Right >= other.Right && Bottom >= other.Bottom;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MonitorInfo
        {
            public uint Size;
            public Rect Full, Work;
            public uint Flags;
        }

        [StructLayout(LayoutKind.Explicit, Size = 40)]
        private struct Input
        {
            [FieldOffset(0)] public uint Type;
            [FieldOffset(8)] public ushort Key;
            [FieldOffset(10)] public ushort Scan;
            [FieldOffset(12)] public uint Flags;
            [FieldOffset(16)] public int MouseData;
            [FieldOffset(20)] public uint MouseFlags;
        }

        [StructLayout(LayoutKind.Explicit, Size = 48)]
        private struct Message { [FieldOffset(8)] public uint Id; }

        public sealed class Display
        {
            public bool Primary;
            public uint Dpi;
            public Rect Work;
            public int Scale(int dip) => (int)Math.Round(dip * Dpi / 96d);
        }

        private delegate bool WindowProc(IntPtr hwnd, IntPtr param);
        private delegate bool MonitorProc(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data);

        [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr mode);
        [DllImport("user32.dll")] private static extern bool EnumWindows(WindowProc proc, IntPtr param);
        [DllImport("user32.dll")] private static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr rect, MonitorProc proc, IntPtr data);
        [DllImport("user32.dll")] private static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfo info);
        [DllImport("shcore.dll")] private static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint x, out uint y);
        [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
        [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
        [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr window,uint flags);
        [DllImport("user32.dll")] private static extern IntPtr SendMessageW(IntPtr window,uint message,IntPtr first,IntPtr last);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern int GetWindowTextW(IntPtr hwnd, StringBuilder title, int size);
        [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint command);
        [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr hwnd, int index);
        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
        private static extern IntPtr CreateWindowExW(uint ex, string cls, string caption, uint style, int left, int top,
            int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr data);
        [DllImport("user32.dll")] private static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr hwnd, int mode);
        [DllImport("user32.dll")] private static extern bool UpdateWindow(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool PeekMessageW(out Message msg, IntPtr hwnd, uint first, uint last, uint remove);
        [DllImport("user32.dll")] private static extern IntPtr DispatchMessageW(ref Message msg);
        [DllImport("user32.dll")] private static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point point);
        [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] private static extern uint SendInput(uint count, Input[] inputs, int size);
        [DllImport("user32.dll")] private static extern bool PostMessageW(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
        [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr hwnd, uint attribute, out uint value, uint size);
        [DllImport("dwmapi.dll")] public static extern int DwmFlush();

        public static IntPtr UsePhysicalCoordinates()
        {
            if (IntPtr.Size != 8) throw new PlatformNotSupportedException("x64 Windows required");
            var previous = SetThreadDpiAwarenessContext(new IntPtr(-4)); // PerMonitorV2
            if (previous == IntPtr.Zero) throw new InvalidOperationException("DPI awareness unavailable");
            return previous;
        }

        public static void RestoreCoordinates(IntPtr previous) => SetThreadDpiAwarenessContext(previous);

        public static Display[] Displays()
        {
            var displays = new List<Display>();
            bool complete = EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (monitor, dc, rect, data) =>
            {
                var info = new MonitorInfo { Size = (uint)Marshal.SizeOf<MonitorInfo>() };
                if (!GetMonitorInfoW(monitor, ref info) || GetDpiForMonitor(monitor, 0, out var x, out var y) < 0 ||
                    x == 0 || x != y) return false;
                displays.Add(new Display { Primary = (info.Flags & 1) != 0, Dpi = x, Work = info.Work });
                return true;
            }, IntPtr.Zero);
            if (!complete) throw new InvalidOperationException("monitor enumeration failed");
            return displays.ToArray();
        }

        public static bool Alive(int pid, IntPtr window)
        {
            return GetWindowThreadProcessId(window, out uint owner) != 0 && owner == pid;
        }

        public static bool Owned(int pid, IntPtr window)
        {
            GetWindowThreadProcessId(window, out uint owner);
            return owner == pid && IsWindowVisible(window) && !IsIconic(window);
        }

        public static IntPtr Find(int pid, string title) => FindExcept(pid, title, IntPtr.Zero);

        public static IntPtr FindExcept(int pid, string title, IntPtr except)
            => FindAtDpi(pid, title, 0, except);

        public static IntPtr FindAtDpi(int pid, string title, uint dpi, IntPtr except)
        {
            IntPtr found = IntPtr.Zero;
            bool unique = EnumWindows((window, _) =>
            {
                if (window == except || !Owned(pid, window) || (dpi != 0 && GetDpiForWindow(window) != dpi)) return true;
                var value = new StringBuilder(128);
                GetWindowTextW(window, value, value.Capacity);
                if (!String.Equals(value.ToString(), title, StringComparison.Ordinal)) return true;
                if (found != IntPtr.Zero) return false;
                found = window;
                return true;
            }, IntPtr.Zero);
            if (!unique) throw new InvalidOperationException("ambiguous app window");
            return found;
        }

        public static Rect Client(int pid, IntPtr window)
        {
            var origin = new Point();
            if (!Owned(pid, window) || !GetClientRect(window, out var bounds) || !ClientToScreen(window, ref origin))
                throw new InvalidOperationException("app window unavailable");
            return new Rect {
                Left = origin.X, Top = origin.Y, Right = origin.X + bounds.Width, Bottom = origin.Y + bounds.Height
            };
        }

        public static void Place(int pid, IntPtr window, Display display, int widthDip, int heightDip)
        {
            int w = Math.Min(display.Scale(widthDip), display.Work.Width);
            int h = Math.Min(display.Scale(heightDip), display.Work.Height);
            int x = display.Work.Left + (display.Work.Width - w) / 2;
            int y = display.Work.Top + (display.Work.Height - h) / 2;
            // The backend may consume WM_DPICHANGED's suggested size on the
            // first move. Apply the target size once on the destination.
            for (int i = 0; i < 2; ++i)
            {
                if (!Owned(pid, window)) throw new InvalidOperationException("app window closed");
                if (!SetWindowPos(window, IntPtr.Zero, x, y, w, h, 0x0014)) throw new Win32Exception();
                if (GetWindowRect(window, out var result) && result.Width == w && result.Height == h &&
                    GetDpiForWindow(window) == display.Dpi) break;
            }
            if (GetDpiForWindow(window) != display.Dpi || !display.Work.Contains(Client(pid, window)))
                throw new InvalidOperationException("window outside destination work area");
        }

        public static Point Cursor()
        {
            if (!GetCursorPos(out Point current)) throw new InvalidOperationException("pointer unavailable");
            return current;
        }

        public static void Move(int x, int y)
        {
            if (!SetCursorPos(x, y)) throw new InvalidOperationException("pointer movement failed");
        }

        private static void CheckInput()
        {
            foreach (int key in new[] { 1, 2, 4, 0x10, 0x11, 0x12, 0x5b, 0x5c })
                if ((GetAsyncKeyState(key) & 0x8000) != 0)
                    throw new InvalidOperationException("operator input active");
        }

        private static void Send(Input[] inputs)
        {
            if (SendInput((uint)inputs.Length, inputs, Marshal.SizeOf<Input>()) != inputs.Length)
                throw new InvalidOperationException("native input rejected");
        }

        private static void ClickAt(IntPtr window, int x, int y)
        {
            CheckInput();
            var pointer = Cursor();
            bool moved = pointer.X != x || pointer.Y != y;
            if (moved || WindowFromPoint(pointer) != window)
            {
                // Preserve the reason without recording coordinates, the
                // handle under the pointer or the identity of another app.
                var refused = new InvalidOperationException("pointer target changed");
                refused.Data["pointer-check"] = moved ? "position" : "hit-test";
                throw refused;
            }
            Send(new[] { new Input { MouseFlags = 2 }, new Input { MouseFlags = 4 } });
        }

        public static void Click(int pid, IntPtr window, int x, int y)
        {
            if (!Owned(pid, window)) throw new InvalidOperationException("app window closed");
            Move(x, y);
            Thread.Sleep(25);
            ClickAt(window, x, y);
        }

        public static void AbortCapturedDrag(int pid, IntPtr window)
        {
            if (GetAsyncKeyState(1) >= 0 || GetAsyncKeyState(27) < 0 ||
                !Owned(pid,window) || GetForegroundWindow() != window)
                throw new InvalidOperationException("lost drag before cancellation");
            foreach (int key in new[] { 2,4,0x10,0x11,0x12,0x5b,0x5c })
                if (GetAsyncKeyState(key) < 0) throw new InvalidOperationException("operator input active");
            Send(new[] { new Input { Type = 1, Key = 27 }, new Input { Type = 1, Key = 27, Flags = 2 } });
        }

        // Called only from DragWithCheck on the synthetic screen fixture.
        // Do not relax CheckInput for any ordinary keyboard or mouse action.
        public static void OutputDuringStroke(int pid, IntPtr window, string action)
        {
            if (GetAsyncKeyState(1) >= 0 || !Owned(pid, window) ||
                GetForegroundWindow() != window || WindowFromPoint(Cursor()) != window)
                throw new InvalidOperationException("lost drawing before command");
            foreach (int key in new[] { 2, 4, 13, 67, 83, 84, 0x10, 0x11, 0x12, 0x5b, 0x5c })
                if (GetAsyncKeyState(key) < 0) throw new InvalidOperationException("operator input active");
            if (action == "finish") {
                Send(new[] { new Input { MouseFlags = 8 }, new Input { MouseFlags = 16 } });
                return;
            }
            ushort keyCode = action switch {
                "enter" => 13, "copy" => 67, "save" or "quick" => 83, "pin" => 84,
                _ => throw new InvalidOperationException("unexpected drawing command")
            };
            var keys = new List<Input>();
            if (keyCode != 13) keys.Add(new Input { Type = 1, Key = 17 });
            if (action == "quick") keys.Add(new Input { Type = 1, Key = 16 });
            keys.Add(new Input { Type = 1, Key = keyCode });
            keys.Add(new Input { Type = 1, Key = keyCode, Flags = 2 });
            if (action == "quick") keys.Add(new Input { Type = 1, Key = 16, Flags = 2 });
            if (keyCode != 13) keys.Add(new Input { Type = 1, Key = 17, Flags = 2 });
            Send(keys.ToArray());
        }

        public static void Wheel(int pid, IntPtr window, int x, int y, int steps)
        {
            if (!Owned(pid,window) || steps < -8 || steps > 8 || steps == 0)
                throw new InvalidOperationException("invalid wheel gesture");
            Move(x, y);
            Thread.Sleep(35);
            CheckInput();
            var pointer = Cursor();
            if (!Owned(pid,window) || pointer.X != x || pointer.Y != y ||
                GetAncestor(window, 2) != GetForegroundWindow() || WindowFromPoint(pointer) != window)
                throw new InvalidOperationException("lost wheel target");
            Send(new[] { new Input { MouseFlags = 0x0800, MouseData = 120 * steps } });
        }

        public static void RightClick(int pid, IntPtr window, int x, int y)
        {
            Move(x, y);
            Thread.Sleep(25);
            CheckInput();
            var position = Cursor();
            if (!Owned(pid, window) || position.X != x || position.Y != y ||
                GetAncestor(window, 2) != GetForegroundWindow() || WindowFromPoint(position) != window)
                throw new InvalidOperationException("lost secondary target");
            Send(new[] { new Input { MouseFlags = 8 }, new Input { MouseFlags = 16 } });
        }

        public static void ActivateEdit(int pid, IntPtr root, IntPtr edit, int from, int to)
        {
            if (!Owned(pid, root) || !Owned(pid, edit) || GetAncestor(edit, 2) != root ||
                from < 0 || to < from || to > 14)
                throw new InvalidOperationException("invalid owned editor");
            var transition = PrepareLaunch();
            try {
                if (root != GetForegroundWindow()) SetForegroundWindow(root);
            } finally { Release(transition); }
            Thread.Sleep(90);
            if (root != GetForegroundWindow() || !Owned(pid, edit))
                throw new InvalidOperationException("editor did not activate");
            SendMessageW(edit,0xB1,(IntPtr)from,(IntPtr)to);
        }

        public static void Drag(int pid, IntPtr window, int x, int y, int dx, int dy)
            => DragWithCheck(pid, window, x, y, dx, dy, null);

        public static void DragWithCheck(int pid, IntPtr window, int x, int y, int dx, int dy, Action check)
        {
            if (!Owned(pid, window) || GetAncestor(window, 2) != GetForegroundWindow())
                throw new InvalidOperationException("lost drag owner");
            Move(x,y);
            Thread.Sleep(45);
            CheckInput();
            if (WindowFromPoint(Cursor()) != window || !Owned(pid, window))
                throw new InvalidOperationException("lost drag origin");
            Send(new[] { new Input { MouseFlags = 2 } });
            try {
                Thread.Sleep(85);
                for (int n=1; n<=10; ++n) {
                    if (GetAncestor(window, 2) != GetForegroundWindow() || !Owned(pid, window))
                        throw new InvalidOperationException("lost drag focus");
                    Move(x+dx*n/10,y+dy*n/10);
                    Thread.Sleep(18);
                }
                if (check != null) {
                    if (GetAncestor(window, 2) != GetForegroundWindow() || !Owned(pid, window))
                        throw new InvalidOperationException("lost drag after motion");
                    check();
                }
            } finally {
                Send(new[] { new Input { MouseFlags = 4 } });
            }
            Thread.Sleep(190);
        }

        public static void Key(int pid, IntPtr window, ushort key, ushort modifier)
        {
            var inputs = new List<Input>();
            if (modifier != 0) inputs.Add(new Input { Type = 1, Key = modifier });
            // Navigation keys on the dedicated keypad have an E0 prefix.
            // Omitting it can turn Shift+Up into a numeric keypad gesture.
            uint extended = (key >= 0x21 && key <= 0x28) || key == 0x2D || key == 0x2E ? 1u : 0u;
            inputs.Add(new Input { Type = 1, Key = key, Flags = extended });
            inputs.Add(new Input { Type = 1, Key = key, Flags = extended | 2 });
            if (modifier != 0) inputs.Add(new Input { Type = 1, Key = modifier, Flags = 2 });
            CheckInput();
            if (!Owned(pid, window) || window != GetForegroundWindow())
                throw new InvalidOperationException("lost keyboard target");
            Send(inputs.ToArray());
        }

        public static void QuickSave(int pid, IntPtr window)
        {
            CheckInput();
            if (!Owned(pid, window) || window != GetForegroundWindow())
                throw new InvalidOperationException("lost save target");
            Send(new[] {
                new Input { Type=1, Key=17 }, new Input { Type=1, Key=16 },
                new Input { Type=1, Key=83 }, new Input { Type=1, Key=83, Flags=2 },
                new Input { Type=1, Key=16, Flags=2 }, new Input { Type=1, Key=17, Flags=2 }
            });
        }

        public static void Unicode(int pid, IntPtr window, string text)
        {
            foreach (char c in text)
            {
                CheckInput();
                if (!Owned(pid, window) || window != GetForegroundWindow())
                    throw new InvalidOperationException("lost keyboard target");
                Send(new[] {
                    new Input { Type = 1, Scan = c, Flags = 4 },
                    new Input { Type = 1, Scan = c, Flags = 6 }
                });
            }
        }

        public static void Close(int pid, IntPtr window)
        {
            if (Owned(pid, window)) PostMessageW(window, 0x0010, IntPtr.Zero, IntPtr.Zero); // WM_CLOSE
        }

        public static void MinimizeAndRestore(int pid, IntPtr window)
        {
            if (!Owned(pid, window)) throw new InvalidOperationException("settings not visible");
            ShowWindow(window, 6); // SW_MINIMIZE
            Thread.Sleep(250);
            GetWindowThreadProcessId(window, out uint owner);
            if (owner != pid || !IsIconic(window)) throw new InvalidOperationException("minimize failed");
            ShowWindow(window, 9); // SW_RESTORE
            Thread.Sleep(300);
            if (!Owned(pid, window)) throw new InvalidOperationException("restore failed");
        }

        // A fixture under the current pointer receives one click. Keep it alive
        // only while launching our child, so the child may enter the foreground.
        public static IntPtr PrepareLaunch()
        {
            var start = Cursor();
            IntPtr host = CreateWindowExW(0x88, "STATIC", "Lexift Next", 0x80000301,
                start.X - 85, start.Y - 20, 170, 40, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (host == IntPtr.Zero) throw new Win32Exception();
            try
            {
                ShowWindow(host, 4);
                UpdateWindow(host);
                ClickAt(host, start.X, start.Y);
                var timer = Stopwatch.StartNew();
                while (timer.ElapsedMilliseconds < 1000)
                {
                    while (PeekMessageW(out var message, host, 0, 0, 1))
                    {
                        DispatchMessageW(ref message);
                        if (message.Id == 0x0202 && GetForegroundWindow() == host) return host;
                    }
                    Thread.Sleep(1);
                }
                throw new InvalidOperationException("test fixture did not receive input");
            }
            catch { DestroyWindow(host); throw; }
        }

        // A neutral surface behind the app prevents translucent corners from
        // disclosing anything that may be underneath the tested client area.
        public static IntPtr Backdrop(IntPtr window, Rect client)
        {
            // Use the same topmost band as the tested window. An ordinary
            // backdrop cannot rise above the shell's notification overflow.
            uint top = (uint)GetWindowLongW(window, -20) & 8u;
            IntPtr surface = CreateWindowExW(0x08000080u | top, "STATIC", "", 0x80000005,
                client.Left, client.Top, client.Width, client.Height,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (surface == IntPtr.Zero) throw new Win32Exception();
            if (!SetWindowPos(surface, window, client.Left, client.Top, client.Width, client.Height, 0x0050))
            {
                DestroyWindow(surface);
                throw new InvalidOperationException("could not place capture backdrop");
            }
            UpdateWindow(surface);
            return surface;
        }

        public static void Release(IntPtr fixture) => DestroyWindow(fixture);

        public static void EnsureClear(int pid, IntPtr window, Rect client)
        {
            if (!Client(pid, window).Equals(client)) throw new InvalidOperationException("window moved during capture");
            int guard = 0;
            for (IntPtr above = GetWindow(window, 3); above != IntPtr.Zero; above = GetWindow(above, 3))
            {
                if (++guard > 4096) throw new InvalidOperationException("unstable window order");
                if (!IsWindowVisible(above) || IsIconic(above) || !GetWindowRect(above, out var bounds) ||
                    !bounds.Overlaps(client)) continue;
                if (DwmGetWindowAttribute(above, 14, out uint cloaked, 4) == 0 && cloaked != 0) continue;
                throw new InvalidOperationException("another window obscures the capture");
            }
        }
    }
}
