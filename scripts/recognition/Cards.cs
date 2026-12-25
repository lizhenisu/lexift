using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Lexift.Recognition
{
    // Only the child process we started can own the two synthetic cards.
    // Put them away during the real idle interval. Do not hook input.
    public static class Cards
    {
        [StructLayout(LayoutKind.Sequential)]
        struct LastInput { public uint Size, Tick; }
        [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LastInput info);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint id);
        [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int command);

        public static uint Tick()
        {
            var sample = new LastInput { Size = (uint)Marshal.SizeOf<LastInput>() };
            if (!GetLastInputInfo(ref sample)) throw new InvalidOperationException("Cannot guard input");
            return sample.Tick;
        }

        static bool Visible(Process child, IntPtr window)
        {
            if (child.HasExited || window == IntPtr.Zero ||
                GetWindowThreadProcessId(window, out uint owner) == 0 || owner != child.Id ||
                IsIconic(window)) throw new InvalidOperationException("Stale OCR source");
            return IsWindowVisible(window);
        }

        public static void Show(Process child, IntPtr window, bool show, uint tick)
        {
            if (Tick() != tick || Visible(child, window) == show ||
                !ShowWindowAsync(window, show ? 4 : 0)) // SW_SHOWNOACTIVATE or SW_HIDE
                throw new InvalidOperationException("Card visibility rejected");
            var timer = Stopwatch.StartNew();
            while (Visible(child, window) != show)
            {
                if (timer.ElapsedMilliseconds >= 1300 || tick != Tick())
                    throw new InvalidOperationException("Card visibility timeout");
                System.Threading.Thread.Sleep(10);
            }
        }
    }
}
