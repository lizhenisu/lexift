using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Lexift.Coexist
{
    // Receives a child Process object from the isolated launcher. No command
    // or text query is sent to windows outside that process.
    public sealed class RestoreWindow
    {
        private readonly Process child;
        private readonly string caption;
        private readonly uint thread;
        private readonly bool isLegacy;
        public readonly IntPtr Window;

        [StructLayout(LayoutKind.Sequential)]
        struct LastInput { public uint Size, Tick; }
        [DllImport("user32.dll")] private static extern bool GetLastInputInfo(ref LastInput input);
        [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr h);

        public static uint InputTick()
        {
            var input = new LastInput { Size = (uint)Marshal.SizeOf<LastInput>() };
            if (!GetLastInputInfo(ref input)) throw new InvalidOperationException("input state");
            return input.Tick;
        }

        private delegate bool Visitor(IntPtr h, IntPtr data);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr h);
        [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr h, int command);
        [DllImport("user32.dll")] private static extern bool ShowWindowAsync(IntPtr h, int command);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor callback, IntPtr data);
        [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        private static extern int GetWindowTextW(IntPtr h, StringBuilder text, int length);
        [DllImport("dwmapi.dll")] private static extern int DwmFlush();

        [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr h, int index);
        [DllImport("user32.dll")] private static extern bool SetWindowPos(
            IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);

        // A sample can be protected against a persistent overlay only after
        // all native focus and role checks have completed. Never activate a
        // window, never reposition a foreign owner or change its attributes.
        private sealed class Photo : IDisposable
        {
            private RestoreWindow subject;
            private readonly uint input;
            private const uint passive = 1 | 2 | 16 | 512;

            internal Photo(RestoreWindow owner, uint before)
            {
                owner.Check(false);
                input = before;
                if (InputTick() != before || (GetWindowLongW(owner.Window, -20) & 8) != 0 ||
                    !SetWindowPos(owner.Window, new IntPtr(-1), 0, 0, 0, 0, passive))
                    throw new InvalidOperationException("capture protection unavailable");
                subject = owner;
                try
                {
                    owner.Check(false);
                    if ((GetWindowLongW(owner.Window, -20) & 8) == 0 || DwmFlush() < 0)
                        throw new InvalidOperationException("capture protection unavailable");
                }
                catch { Dispose(); throw; }
            }

            public void Dispose()
            {
                var owner = subject;
                if (owner == null) return;
                subject = null;
                if (owner.child.HasExited || !owner.Owner(owner.Window) || !owner.Settings(owner.Window) ||
                    !SetWindowPos(owner.Window, new IntPtr(-2), 0, 0, 0, 0, passive) ||
                    DwmFlush() < 0 || (GetWindowLongW(owner.Window, -20) & 8) != 0 ||
                    InputTick() != input)
                    throw new InvalidOperationException("capture protection not retired");
                owner.Check(false);
            }
        }

        public IDisposable ProtectSample(uint before) => new Photo(this, before);

        public RestoreWindow(Process host, IntPtr window, bool legacy)
        {
            child = host;
            isLegacy = legacy;
            Window = window;
            caption = legacy ? "Lexift Settings" : "Lexift Next · Settings";
            thread = GetWindowThreadProcessId(window, out uint pid);
            if (child.HasExited || pid != child.Id || thread == 0 || window == IntPtr.Zero)
                throw new InvalidOperationException("unowned settings");
            Check(false);
        }

        private bool Owner(IntPtr h)
        {
            uint tid = GetWindowThreadProcessId(h, out uint pid);
            return tid != 0 && pid == child.Id && (h != Window || tid == thread);
        }

        private bool Settings(IntPtr h)
        {
            if (!Owner(h)) return false;
            var text = new StringBuilder(64);
            return GetWindowTextW(h, text, text.Capacity) > 0 && text.ToString() == caption && Owner(h);
        }

        // Desktop.Find ignores minimized windows. Include them as well so
        // opening a new window while the first stays iconic is never a pass.
        private int Count()
        {
            if (child.HasExited) throw new InvalidOperationException("unexpected process exit");
            int count = 0;
            if (!EnumWindows((h, _) =>
                {
                    if (Owner(h) && (IsWindowVisible(h) || IsIconic(h)) && Settings(h)) count++;
                    return true;
                }, IntPtr.Zero)) throw new InvalidOperationException("settings enumeration");
            return count;
        }

        private bool Current(bool minimized) => !child.HasExited && Owner(Window)
            && IsWindowVisible(Window) && IsIconic(Window) == minimized &&
            (minimized || GetForegroundWindow() == Window);

        public void Check(bool minimized)
        {
            if (!Current(minimized) || Count() != 1 || !Settings(Window) || !Current(minimized))
                throw new InvalidOperationException("wrong settings instance or focus");
        }

        private void WaitForState(bool minimized)
        {
            var clock = Stopwatch.StartNew();
            while (!Current(minimized))
            {
                if (child.HasExited || !Owner(Window)) throw new InvalidOperationException("retired during transition");
                if (clock.ElapsedMilliseconds >= 4500)
                    throw new InvalidOperationException(!IsWindowVisible(Window) ? "window hidden" :
                        IsIconic(Window) != minimized ? "iconic state mismatch" : "restore without foreground");
                Thread.Sleep(4);
            }
        }

        // Invoking the Shell button to close our test flyout can put the
        // taskbar in front. This is fixture cleanup, never a way to make
        // the initial request or a native Restore() pass its focus check.
        public void ReturnAfterCleanup(IntPtr taskbar, uint before)
        {
            if (taskbar == IntPtr.Zero || GetForegroundWindow() != taskbar ||
                child.HasExited || !Owner(Window) || !Settings(Window) || Count() != 1 ||
                !IsWindowVisible(Window) || IsIconic(Window) || InputTick() != before ||
                GetForegroundWindow() != taskbar || !SetForegroundWindow(Window))
                throw new InvalidOperationException("shell cleanup focus");
            WaitForState(false);
            Check(false);
        }

        public void Minimize()
        {
            Check(false);
            if (!ShowWindowAsync(Window, 6)) throw new InvalidOperationException("minimize not dispatched");
            WaitForState(true);
            Thread.Sleep(250);
            Check(true);
        }

        public long Restore()
        {
            Check(true);
            var timer = Stopwatch.StartNew();
            // Same operation as the appearance suite. ShowWindow returns
            // previous visibility. Use the actual state as the verdict.
            _ = ShowWindow(Window, 9);
            WaitForState(false);
            if (DwmFlush() != 0) throw new InvalidOperationException("composition fence");
            long elapsed = timer.Elapsed.Ticks / 10;
            Check(false);
            return elapsed;
        }

        // Only the comparative diagnostic may recover the old release
        // after a recorded failure to activate. No new product window,
        // user window, minimized or exchanged instance can use this path.
        public void RecoverLegacy(IntPtr fixture, uint before)
        {
            if (!isLegacy || fixture == IntPtr.Zero ||
                GetWindowThreadProcessId(fixture, out uint pid) == 0 ||
                pid != Environment.ProcessId || GetForegroundWindow() != fixture ||
                !IsWindowVisible(fixture) || IsIconic(fixture) || InputTick() != before)
                throw new InvalidOperationException("legacy activation denied");
            ReturnAfterCleanup(fixture, before);
            if (DwmFlush() != 0) throw new InvalidOperationException("composition fence");
            Check(false);
        }

        public bool Closed(bool requireDestroy)
        {
            var timer = Stopwatch.StartNew();
            do
            {
                if (child.HasExited) throw new InvalidOperationException("closed app instead of settings");
                if (Count() == 0 && !Owner(Window)) return true;
                if (!requireDestroy && timer.ElapsedMilliseconds >= 700 && Count() == 0 &&
                    Owner(Window) && !IsWindowVisible(Window) && !IsIconic(Window)) return false;
                Thread.Sleep(25);
            } while (timer.ElapsedMilliseconds < 5000);
            throw new InvalidOperationException("settings did not retire");
        }
    }
}
