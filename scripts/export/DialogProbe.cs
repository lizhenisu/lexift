using System;
using System.Runtime.InteropServices;
using System.Text;

namespace Lexift.Export
{
    // No global window enumeration, titles or shell paths are collected.
    public static class DialogProbe
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct GuiThread
        {
            public uint Size, Flags;
            public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
            public int Left, Top, Right, Bottom;
        }

        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint tid, ref GuiThread info);
        [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool IsChild(IntPtr hwnd, IntPtr child);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClassNameW(IntPtr hwnd, StringBuilder name, int length);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr wparam,
            StringBuilder lparam, uint flags, uint timeout, out UIntPtr result);

        private static bool Class(IntPtr hwnd, string expected)
        {
            var name = new StringBuilder(64);
            return GetClassNameW(hwnd, name, name.Capacity) > 0 &&
                String.Equals(name.ToString(), expected, StringComparison.OrdinalIgnoreCase);
        }

        public static bool Modal(int pid, IntPtr dialog, IntPtr owner)
        {
            return pid > 0 && dialog != IntPtr.Zero && owner != IntPtr.Zero &&
                GetForegroundWindow() == dialog && GetWindowThreadProcessId(dialog, out var actual) != 0 &&
                actual == pid && GetWindow(dialog, 4 /* GW_OWNER */) == owner &&
                GetWindowThreadProcessId(owner, out actual) != 0 && actual == pid &&
                Class(dialog, "#32770") && !IsWindowEnabled(owner) && IsWindowEnabled(dialog);
        }

        public static bool IsNestedPrompt(int pid, IntPtr prompt, IntPtr dialog)
        {
            return Modal(pid, prompt, dialog) &&
                GetWindow(dialog, 6 /* GW_ENABLEDPOPUP */) == prompt &&
                GetWindowThreadProcessId(prompt, out _) == GetWindowThreadProcessId(dialog, out _);
        }

        public static IntPtr Edit(int pid, IntPtr dialog, IntPtr owner)
        {
            if (!Modal(pid, dialog, owner)) return IntPtr.Zero;
            var info = new GuiThread { Size = (uint)Marshal.SizeOf<GuiThread>() };
            var tid = GetWindowThreadProcessId(dialog, out var actual);
            return tid != 0 && actual == pid && GetGUIThreadInfo(tid, ref info) &&
                info.Active == dialog && IsChild(dialog, info.Focus) &&
                GetWindowThreadProcessId(info.Focus, out actual) == tid && actual == pid &&
                Class(info.Focus, "Edit") && IsWindowEnabled(info.Focus) ? info.Focus : IntPtr.Zero;
        }

        public static bool Matches(int pid, IntPtr dialog, IntPtr owner, string expected)
        {
            var edit = Edit(pid, dialog, owner);
            var value = new StringBuilder(64);
            return edit != IntPtr.Zero &&
                SendMessageTimeoutW(edit, 13 /* WM_GETTEXT */, (IntPtr)value.Capacity, value,
                    2, 350, out var count) != IntPtr.Zero && count.ToUInt64() < 63 &&
                edit == Edit(pid, dialog, owner) &&
                String.Equals(value.ToString(), expected, StringComparison.Ordinal);
        }
    }
}
