using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Lexift.Appearance;

namespace Lexift.TrayTest
{
    // Only the isolated child and its current Explorer notification are eligible targets.
    public static class TrayProbe
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct IconId
        {
            public uint Size;
            public IntPtr Window;
            public uint Id;
            public Guid Guid;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct GuiThread
        {
            public uint Size, Flags;
            public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
            public Desktop.Rect CaretBounds;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MenuInfo
        {
            public uint Size;
            public Desktop.Rect Bounds;
            public IntPtr Handle, Window;
            public uint Flags;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct ItemInfo
        {
            public uint Size, Mask, Type, State, Id;
            public IntPtr Submenu, Checked, Unchecked, Data, Text;
            public uint Count;
            public IntPtr Image;
        }

        [StructLayout(LayoutKind.Explicit, Size = 40)]
        private struct Input
        {
            [FieldOffset(0)] public uint Type;
            [FieldOffset(8)] public ushort Key;
            [FieldOffset(12)] public uint Flags;
            [FieldOffset(20)] public uint MouseFlags;
        }

        private delegate bool WindowProc(IntPtr window, IntPtr state);

        [DllImport("user32.dll")] private static extern bool EnumWindows(WindowProc callback, IntPtr state);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
        [DllImport("user32.dll")] private static extern IntPtr GetShellWindow();
        [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Desktop.Point point);
        [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr window, uint flag);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr window, uint command);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out Desktop.Rect bounds);
        [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr window, int index);
        [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint tid, ref GuiThread info);
        [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] private static extern uint SendInput(uint count, Input[] inputs, int size);
        [DllImport("user32.dll")] private static extern bool GetMenuBarInfo(IntPtr window, int kind, int index, ref MenuInfo info);
        [DllImport("user32.dll")] private static extern int GetMenuItemCount(IntPtr menu);
        [DllImport("user32.dll")] private static extern int MenuItemFromPoint(IntPtr hwnd, IntPtr menu, Desktop.Point point);
        [DllImport("user32.dll")] private static extern uint GetMenuItemID(IntPtr menu, int index);
        [DllImport("user32.dll")] private static extern uint GetMenuState(IntPtr menu, uint item, uint flags);
        [DllImport("user32.dll")] private static extern bool GetMenuItemInfoW(IntPtr menu, uint item, bool byPosition, ref ItemInfo info);
        [DllImport("user32.dll")] private static extern bool GetMenuItemRect(IntPtr window, IntPtr menu, uint index, out Desktop.Rect bounds);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern int GetMenuStringW(IntPtr menu, uint item, StringBuilder text, int count, uint flags);
        [DllImport("user32.dll", SetLastError = true)] private static extern bool RegisterHotKey(IntPtr hwnd, int id, uint modifiers, uint key);
        [DllImport("user32.dll", SetLastError = true)] private static extern bool UnregisterHotKey(IntPtr hwnd, int id);
        [DllImport("shell32.dll")] private static extern int Shell_NotifyIconGetRect(ref IconId icon, out Desktop.Rect bounds);

        public static uint ProcessId(IntPtr window)
        {
            GetWindowThreadProcessId(window, out uint pid);
            return pid;
        }

        private static string ClassName(IntPtr window)
        {
            var text = new StringBuilder(128);
            GetClassNameW(window, text, text.Capacity);
            return text.ToString();
        }

        public static IntPtr Shell(bool overflow)
        {
            uint explorer = ProcessId(GetShellWindow());
            if (explorer == 0) return IntPtr.Zero;
            IntPtr found = IntPtr.Zero;
            EnumWindows((window, _) => {
                if (!IsWindowVisible(window) || ProcessId(window) != explorer) return true;
                string cls = ClassName(window);
                if (overflow ? cls != "TopLevelWindowForOverflowXamlIsland" && cls != "NotifyIconOverflowWindow"
                             : cls != "Shell_TrayWnd") return true;
                found = window;
                return false;
            }, IntPtr.Zero);
            return found;
        }

        private static bool IsHost(int pid, IntPtr window)
        {
            uint thread = GetWindowThreadProcessId(window, out uint owner);
            return owner == pid && thread != 0 && ClassName(window) == "LexiftNext.Shell." + thread;
        }

        public static IntPtr Host(int pid)
        {
            IntPtr found = IntPtr.Zero;
            EnumWindows((window, _) => {
                if (!IsHost(pid, window)) return true;
                found = window;
                return false;
            }, IntPtr.Zero);
            return found;
        }

        public static bool AppMenu(int pid, IntPtr host, IntPtr window)
        {
            const int tool = 0x80, noActivate = 0x08000000, app = 0x40000, top = 0x8;
            return IsHost(pid, host) && Desktop.Owned(pid, window)
                && Desktop.GetForegroundWindow() == window && IsWindowVisible(window)
                && (GetWindowLongW(window, -20) & (tool | noActivate | app | top)) == (tool | top);
        }

        public static bool IsPassiveHint(int pid, IntPtr window)
        {
            const int tool = 0x80, noActivate = 0x08000000, app = 0x40000;
            return Desktop.Owned(pid, window)
                && (GetWindowLongW(window, -20) & (tool | noActivate | app)) == (tool | noActivate);
        }

        public static bool Shielded(IntPtr window, IntPtr shield, Desktop.Rect client)
        {
            // Topmost windows can have another topmost surface between the
            // translucent client and its backing. Stop on any overlap.
            for (int i = 0; i < 4096; i++)
            {
                window = GetWindow(window, 2); // GW_HWNDNEXT
                if (window == IntPtr.Zero) return false;
                if (!IsWindowVisible(window)) continue;
                if (!GetWindowRect(window, out var bounds)) return false;
                if (window == shield) return bounds.Contains(client);
                if (bounds.Overlaps(client)) return false;
            }
            return false;
        }

        public static Desktop.Rect Registered(int pid, IntPtr host)
        {
            if (!IsHost(pid, host)) return default;
            var icon = new IconId { Size = (uint)Marshal.SizeOf<IconId>(), Window = host, Id = 1 };
            return Shell_NotifyIconGetRect(ref icon, out var rect) == 0 ? rect : default;
        }

        public static IntPtr Menu(int pid, IntPtr host)
        {
            if (!IsHost(pid, host)) return IntPtr.Zero;
            uint owner = GetWindowThreadProcessId(host, out _);
            IntPtr found = IntPtr.Zero;
            EnumWindows((window, unused) => {
                if (!IsWindowVisible(window) || GetWindowThreadProcessId(window, out uint process) != owner ||
                    process != pid || ClassName(window) != "#32768") return true;
                found = window;
                return false;
            }, IntPtr.Zero);
            return found;
        }

        private static IntPtr MenuHandle(IntPtr window)
        {
            var info = new MenuInfo { Size = (uint)Marshal.SizeOf<MenuInfo>() };
            return GetMenuBarInfo(window, -4, 0, ref info) ? info.Handle : IntPtr.Zero;
        }

        public static Desktop.Rect Item(IntPtr window, uint id)
        {
            IntPtr menu = MenuHandle(window);
            if (menu == IntPtr.Zero) return default;
            int count = GetMenuItemCount(menu);
            for (int i = 0; i < count; ++i)
            {
                if (GetMenuItemID(menu, i) == id && (GetMenuState(menu, id, 0) & 3) == 0 &&
                    GetMenuItemRect(IntPtr.Zero, menu, (uint)i, out var bounds)) return bounds;
            }
            return default;
        }

        public static string Label(IntPtr window, uint id)
        {
            var text = new StringBuilder(128);
            if (GetMenuStringW(MenuHandle(window), id, text, text.Capacity, 0) <= 0) return "";
            return text.ToString();
        }

        public static bool ItemHit(IntPtr window, uint id, int x, int y)
        {
            if (!Hit(window, x, y)) return false;
            IntPtr menu = MenuHandle(window);
            if (menu == IntPtr.Zero || GetMenuItemCount(menu) != 5) return false;
            int index = MenuItemFromPoint(IntPtr.Zero, menu, new Desktop.Point { X = x, Y = y });
            // Panel, settings, guide, separator, quit. Verify the real HMENU
            // order as well as the command at the mouse point.
            var separator = new ItemInfo { Size = (uint)Marshal.SizeOf<ItemInfo>(), Mask = 0x100 }; // MIIM_FTYPE
            return GetMenuItemInfoW(menu, 3, true, ref separator) && (separator.Type & 0x800) != 0 &&
                index == Position(id) && GetMenuItemID(menu, index) == id;
        }

        private static int Position(uint id) => id == 4 ? 4 : (int)id - 1;

        private const int TestHotkey = 0x4931;

        public static bool TryReserve(uint modifiers, uint key)
        {
            if (RegisterHotKey(IntPtr.Zero, TestHotkey, modifiers | 0x4000, key)) return true;
            if (Marshal.GetLastWin32Error() == 1409) return false;
            throw new InvalidOperationException("cannot test hotkey registration");
        }

        public static void ReleaseReservation()
        {
            if (!UnregisterHotKey(IntPtr.Zero, TestHotkey))
                throw new InvalidOperationException("cannot release hotkey reservation");
        }

        public static bool Highlighted(IntPtr window, uint id)
        {
            var menu = MenuHandle(window);
            if (menu == IntPtr.Zero) return false;
            uint state = ItemState(window, id);
            return (state != uint.MaxValue && (state & 0x83) == 0x80) || (BarState(window, id) & 2) == 2;
        }

        public static uint ItemState(IntPtr window, uint id)
        {
            var info = new ItemInfo { Size = (uint)Marshal.SizeOf<ItemInfo>(), Mask = 1 };
            return GetMenuItemInfoW(MenuHandle(window), id, false, ref info) ? info.State : uint.MaxValue;
        }

        public static uint BarState(IntPtr window, uint id)
        {
            var info = new MenuInfo { Size = (uint)Marshal.SizeOf<MenuInfo>() };
            return GetMenuBarInfo(window, -4, Position(id) + 1, ref info) ? info.Flags : 0;
        }

        public static bool MenuActive(int pid, IntPtr host, IntPtr window)
        {
            if (window == IntPtr.Zero || window != Menu(pid, host)) return false;
            uint owner = GetWindowThreadProcessId(host, out _);
            var info = new GuiThread { Size = (uint)Marshal.SizeOf<GuiThread>() };
            return owner == GetWindowThreadProcessId(Desktop.GetForegroundWindow(), out _) &&
                GetGUIThreadInfo(owner, ref info) && info.MenuOwner == host && (info.Flags & 4) != 0;
        }

        public static bool SameBounds(Desktop.Rect rect, double left, double top, double right, double bottom)
        {
            return rect.Width > 0 && rect.Height > 0 && Math.Abs(rect.Left - left) <= 2 &&
                Math.Abs(rect.Right - right) <= 2 && Math.Abs(rect.Top - top) <= 2 && Math.Abs(rect.Bottom - bottom) <= 2;
        }

        private static bool In(Desktop.Rect area, int x, int y) =>
            x >= area.Left && x < area.Right && y >= area.Top && y < area.Bottom;

        public static bool Hit(IntPtr surface, int x, int y)
        {
            var top = GetAncestor(WindowFromPoint(new Desktop.Point { X = x, Y = y }), 2);
            return surface != IntPtr.Zero && surface == top && IsWindowVisible(surface);
        }

        private static void Idle()
        {
            foreach (int key in new[] { 1, 2, 4, 0x10, 0x11, 0x12, 0x5b, 0x5c })
                if ((GetAsyncKeyState(key) & 0x8000) != 0)
                    throw new InvalidOperationException("operator input active");
        }

        private static void Send(params Input[] inputs)
        {
            if (SendInput((uint)inputs.Length, inputs, Marshal.SizeOf<Input>()) != inputs.Length)
                throw new InvalidOperationException("native input rejected");
        }

        private static void Press(bool right, int x, int y)
        {
            var pointer = Desktop.Cursor();
            if (pointer.X != x || pointer.Y != y)
                throw new InvalidOperationException("pointer moved before press");
            Send(new Input { MouseFlags = right ? 8u : 2u });
            try { Thread.Sleep(35); }
            finally { Send(new Input { MouseFlags = right ? 16u : 4u }); }
        }

        // Called only after UIA validates the name, exact rectangle and point hit.
        public static void PressIcon(int pid, IntPtr host, IntPtr shell, int x, int y, bool right)
        {
            Idle();
            var current = Registered(pid, host);
            if (shell == IntPtr.Zero || (shell != Shell(true) && shell != Shell(false)) ||
                !In(current, x, y) || !Hit(shell, x, y))
                throw new InvalidOperationException("tray target changed");
            Press(right, x, y);
        }

        public static void PressItem(int pid, IntPtr host, IntPtr menu, uint id, int x, int y)
        {
            Idle();
            if (!MenuActive(pid, host, menu) || !In(Item(menu, id), x, y) || !ItemHit(menu, id, x, y))
                throw new InvalidOperationException("menu target changed");
            Press(false, x, y);
        }

        // UIA focus and the notification range are checked in the same dispatch path.
        public static void OpenWithKeyboard(int pid, IntPtr host, IntPtr shell, int x, int y, bool appKey)
        {
            Idle();
            if (shell == IntPtr.Zero || (shell != Shell(true) && shell != Shell(false)) ||
                ProcessId(shell) != ProcessId(Desktop.GetForegroundWindow()) ||
                !In(Registered(pid, host), x, y) || !Hit(shell, x, y))
                throw new InvalidOperationException("notification focus changed");
            if (appKey)
            {
                Send(new Input { Type = 1, Key = 0x5D, Flags = 1 }, new Input { Type = 1, Key = 0x5D, Flags = 3 });
                return;
            }
            Send(new Input { Type = 1, Key = 0x10 }, new Input { Type = 1, Key = 0x79 },
                 new Input { Type = 1, Key = 0x79, Flags = 2 }, new Input { Type = 1, Key = 0x10, Flags = 2 });
        }

        public static void MenuKey(int pid, IntPtr host, IntPtr menu, ushort key, uint expected)
        {
            Idle();
            if (!MenuActive(pid, host, menu) ||
                (key == 13 && (expected == 0 || !Highlighted(menu, expected))) ||
                (key != 13 && key != 27 && key != 0x28))
                throw new InvalidOperationException("menu focus or selection changed");
            uint flags = key >= 0x23 ? 1u : 0u;
            Send(new Input { Type = 1, Key = key, Flags = flags },
                 new Input { Type = 1, Key = key, Flags = flags | 2 });
        }
    }
}
