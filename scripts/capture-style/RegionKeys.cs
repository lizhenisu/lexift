using System;
using System.Runtime.InteropServices;

namespace Lexift.HistoryTests
{
    public static class RegionKeys
    {
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr key, IntPtr value);
        [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint key, uint map);

        // Deliver only the R messages to this checked overlay. The repeat bit
        // and mouse button condition are explicit, without a global key hold.
        public static void Region(int pid, IntPtr window, bool repeat, bool dragging)
        {
            foreach (var key in new[] {2, 4, 16, 17, 18, 82, 91, 92})
                if (GetAsyncKeyState(key) < 0) throw new InvalidOperationException("operator input");
            uint scan = MapVirtualKeyW(82, 0);
            if (scan == 0 || scan > 255 || window == IntPtr.Zero || GetForegroundWindow() != window ||
                GetWindowThreadProcessId(window, out var owner) == 0 || owner != pid ||
                (GetAsyncKeyState(1) < 0) != dragging)
                throw new InvalidOperationException("invalid selection key owner");
            uint flags = (scan << 16) | 1;
            if (!PostMessageW(window, 0x100, (IntPtr)82, (IntPtr)(flags | (repeat ? 0x40000000u : 0u))) ||
                !PostMessageW(window, 0x101, (IntPtr)82, (IntPtr)(flags | 0xc0000000u)))
                throw new InvalidOperationException("selection message failed");
        }
    }
}
