using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

// Native calls stay here so that a failed input precondition aborts before SendInput.
public static class ShellProbe
{
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(int pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] private static extern short GetKeyState(int key);
    [DllImport("user32.dll")] private static extern uint MapVirtualKey(uint code, uint mapType);
    [DllImport("user32.dll", SetLastError=true)] private static extern uint SendInput(uint count, Input[] input, int size);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder cls, int length);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder title, int length);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern IntPtr FindWindowEx(IntPtr hwnd, IntPtr first, string cls, string title);
    [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr hwnd, int index);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out Bounds bounds);
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr hwnd, out Bounds bounds);
    [DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr hwnd, ref Point origin);
    [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr hwnd, int key, out int value, int size);
    private delegate bool EnumProc(IntPtr hwnd, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc callback, IntPtr state);
    [StructLayout(LayoutKind.Sequential)]
    private struct Point { public int x, y; }
    [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] private static extern bool GetCursorPos(out Point point);
    [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);

    [StructLayout(LayoutKind.Sequential)]
    public struct Bounds { public int Left, Top, Right, Bottom; }

    public static Bounds Rect(IntPtr hwnd)
    {
        if (!GetWindowRect(hwnd, out var result)) throw new InvalidOperationException("Missing window bounds.");
        return result;
    }

    public static Bounds Client(IntPtr hwnd)
    {
        if (!GetClientRect(hwnd, out var result)) throw new InvalidOperationException("Missing client bounds.");
        return result;
    }

    public static bool Shown(IntPtr hwnd)
    {
        return IsWindowVisible(hwnd) && DwmGetWindowAttribute(hwnd, 14, out int cloaked, 4) == 0 && cloaked == 0;
    }

    public static Bounds ClearClient(IntPtr hwnd, uint pid)
    {
        var origin = new Point();
        if (Pid(hwnd) != pid || !Shown(hwnd) || !GetClientRect(hwnd, out var area) || !ClientToScreen(hwnd, ref origin))
            throw new InvalidOperationException("Client is unavailable.");
        // Omit rounded DWM corners. Do not capture overlapping windows, including IME popups.
        var margin = (int)GetDpiForWindow(hwnd) / 12;
        area.Left = origin.x + margin;
        area.Top = origin.y + margin;
        area.Right += origin.x - margin;
        area.Bottom += origin.y - margin;
        foreach (var window in Visible())
        {
            if (window == hwnd) return area;
            if (!Shown(window) || !GetWindowRect(window, out var other)) continue;
            if (other.Left < area.Right && other.Top < area.Bottom && other.Right > area.Left && other.Bottom > area.Top)
                throw new InvalidOperationException("The client area is covered.");
        }
        throw new InvalidOperationException("Window disappeared.");
    }

    public static IntPtr TaskbarBridge()
    {
        return Bridge(FindWindow("Shell_TrayWnd", null));
    }

    public static IntPtr Bridge(IntPtr tray) => tray == IntPtr.Zero ? IntPtr.Zero :
        FindWindowEx(tray, IntPtr.Zero, "Windows.UI.Composition.DesktopWindowContentBridge", null);

    public static uint Pid(IntPtr hwnd)
    {
        GetWindowThreadProcessId(hwnd, out uint pid);
        return pid;
    }

    public static int Language(IntPtr hwnd)
    {
        uint thread = GetWindowThreadProcessId(hwnd, out _);
        return (int)(GetKeyboardLayout(thread).ToInt64() & 0xFFFF);
    }

    public static IntPtr[] Visible()
    {
        var windows = new List<IntPtr>();
        EnumWindows((hwnd, state) => {
            if (IsWindowVisible(hwnd)) windows.Add(hwnd);
            return true;
        }, IntPtr.Zero);
        return windows.ToArray();
    }

    public static string ClassName(IntPtr hwnd)
    {
        var name = new StringBuilder(256);
        GetClassName(hwnd, name, name.Capacity);
        return name.ToString();
    }

    public static IntPtr ProbeWindow(uint pid, string title)
    {
        foreach (var hwnd in Visible())
        {
            if (Pid(hwnd) != pid) continue;
            var text = new StringBuilder(256);
            GetWindowText(hwnd, text, text.Capacity);
            if (text.ToString() == title) return hwnd;
        }
        return IntPtr.Zero;
    }

    public static int Style(IntPtr hwnd) => GetWindowLongW(hwnd, -20);

    // Only observe the process we launched. Capture its first delivered SHOW event
    // before polling for final state. A closed/recreated HWND can have a new role.
    public sealed class Appearance : IDisposable
    {
        private delegate void Event(IntPtr hook, uint kind, IntPtr hwnd, int id, int child, uint thread, uint time);
        [DllImport("user32.dll", SetLastError=true)]
        private static extern IntPtr SetWinEventHook(uint first, uint last, IntPtr library, Event callback, uint pid, uint thread, uint flags);
        [DllImport("user32.dll")] private static extern bool UnhookWinEvent(IntPtr hook);
        private readonly Event observe;
        private readonly IntPtr show, activate;
        private readonly Dictionary<IntPtr, int> initial = new Dictionary<IntPtr, int>();
        private readonly HashSet<IntPtr> activated = new HashSet<IntPtr>();
        public Appearance(uint pid)
        {
            observe = OnEvent;
            show = SetWinEventHook(0x8002, 0x8002, IntPtr.Zero, observe, pid, 0, 0);
            activate = SetWinEventHook(3, 3, IntPtr.Zero, observe, pid, 0, 0);
            if (show == IntPtr.Zero || activate == IntPtr.Zero)
            {
                Dispose();
                throw new InvalidOperationException("Unable to observe native window events.");
            }
        }

        private void OnEvent(IntPtr hook, uint kind, IntPtr hwnd, int id, int child, uint thread, uint time)
        {
            if (id != 0 || child != 0 || hwnd == IntPtr.Zero || GetAncestor(hwnd, 2) != hwnd) return;
            if (kind == 3) activated.Add(hwnd);
            else initial.TryAdd(hwnd, Style(hwnd));
        }

        public bool Activated(IntPtr hwnd) => activated.Contains(hwnd);
        public int FirstStyle(IntPtr hwnd) => initial.TryGetValue(hwnd, out int value) ? value : 0;
        public void Reset() { initial.Clear(); activated.Clear(); }
        public void Dispose()
        {
            if (show != IntPtr.Zero) UnhookWinEvent(show);
            if (activate != IntPtr.Zero) UnhookWinEvent(activate);
            GC.KeepAlive(observe);
        }
    }

    // INPUT on x64. The union's largest member is MOUSEINPUT.
    [StructLayout(LayoutKind.Explicit, Size=40)]
    private struct Input
    {
        [FieldOffset(0)] public uint type;
        [FieldOffset(8)] public ushort key;
        [FieldOffset(10)] public ushort scan;
        [FieldOffset(12)] public uint flags;
        [FieldOffset(20)] public uint mouseFlags;
    }

    public static void ClickFixture(IntPtr expected, uint owner, int x, int y)
    {
        CheckPhysicalState();
        var point = new Point { x = x, y = y };
        if (expected == IntPtr.Zero || Pid(expected) != owner || GetAncestor(WindowFromPoint(point), 2) != expected)
            throw new InvalidOperationException("The test window is covered.");
        if (!GetCursorPos(out var saved) || !SetCursorPos(x, y))
            throw new InvalidOperationException("Cursor unavailable.");
        try
        {
            if (GetAncestor(WindowFromPoint(point), 2) != expected || !GetCursorPos(out var current)
                || current.x != x || current.y != y) throw new InvalidOperationException("Window or cursor moved.");
            var events = new Input[] { new Input { mouseFlags = 2 }, new Input { mouseFlags = 4 } };
            if (SendInput(2, events, Marshal.SizeOf<Input>()) != 2)
                throw new Win32Exception(Marshal.GetLastWin32Error());
            System.Threading.Thread.Sleep(24);
        }
        finally
        {
            if (GetCursorPos(out var current) && current.x == x && current.y == y) SetCursorPos(saved.x, saved.y);
        }
    }

    private static void CheckPhysicalState()
    {
        if (IntPtr.Size != 8) throw new PlatformNotSupportedException();
        foreach (var mod in new int[] { 1, 2, 4, 16, 17, 18, 91, 92 })
            if (GetAsyncKeyState(mod) < 0) throw new InvalidOperationException("A modifier or pointer button is held.");
    }

    public static void Chord(IntPtr expected, uint owner, params ushort[] keys)
    {
        CheckPhysicalState();
        var events = new Input[keys.Length * 2];
        for (int i = 0; i < keys.Length; i++)
        {
            var entry = new Input { type = 1, key = keys[i], scan = (ushort)MapVirtualKey(keys[i], 0) };
            events[i] = entry;
            entry.flags = 2;
            events[events.Length - 1 - i] = entry;
        }
        if ((GetKeyState(20) & 1) != 0) throw new InvalidOperationException("Caps Lock is on.");
        if (expected == IntPtr.Zero || Pid(expected) != owner || GetForegroundWindow() != expected || !Shown(expected))
            throw new InvalidOperationException("Focus changed. Stopped before input.");
        if (SendInput((uint)events.Length, events, Marshal.SizeOf<Input>()) != events.Length)
            throw new Win32Exception(Marshal.GetLastWin32Error());
    }
}
