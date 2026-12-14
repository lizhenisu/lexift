using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

namespace Lexift.Installation
{
    public static partial class Wizard
    {
        [StructLayout(LayoutKind.Sequential)]
        struct Rect
        {
            internal int Left, Top, Right, Bottom;
            public int Width => Right - Left;
            public int Height => Bottom - Top;
        }

        [StructLayout(LayoutKind.Sequential)]
        struct Point { internal int X, Y; }
        delegate bool Visit(IntPtr child, IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr root, Visit visit, IntPtr data);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern bool IsChild(IntPtr window, IntPtr item);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint mode);
        [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr window, int id);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr hwnd, ref Point origin);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)]
        static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int length);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)]
        static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, IntPtr w, StringBuilder result,
            uint flags, uint timeout, out UIntPtr count);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)]
        static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, IntPtr w, IntPtr value,
            uint flags, uint timeout, out UIntPtr result);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

        static bool Owned(int pid, IntPtr hwnd)
        {
            return hwnd != IntPtr.Zero && pid > 0 && GetWindowThreadProcessId(hwnd, out var owner) != 0 &&
                owner == pid && IsWindowVisible(hwnd) && !IsIconic(hwnd);
        }

        static string Class(IntPtr hwnd)
        {
            var name = new StringBuilder(100);
            return GetClassNameW(hwnd, name, name.Capacity) == 0 ? "" : name.ToString();
        }

        static string Text(int pid, IntPtr hwnd)
        {
            var value = new StringBuilder(1024);
            if (!Owned(pid, hwnd) ||
                SendMessageTimeoutW(hwnd, 13 /* WM_GETTEXT */, (IntPtr)value.Capacity, value,
                    2, 600, out var count) == IntPtr.Zero || count.ToUInt64() >= 1023)
                throw new InvalidOperationException("unavailable control");
            return value.ToString();
        }

        static List<IntPtr> Children(int pid, IntPtr window)
        {
            var children = new List<IntPtr>();
            if (!Owned(pid,window)) throw new InvalidOperationException("unknown owner");
            EnumChildWindows(window, (item, _) => {
                if (IsWindowVisible(item)) children.Add(item);
                return children.Count < 150;
            }, IntPtr.Zero);
            if (children.Count >= 150 || children.Exists(item => !Owned(pid, item) || !IsChild(window, item)))
                throw new InvalidOperationException("unexpected descendants");
            return children;
        }

        static IntPtr Button(int pid, IntPtr window, int id)
        {
            var button = GetDlgItem(window, id);
            if (!Owned(pid,button) || !IsChild(window,button) || Class(button) != "Button" || !IsWindowEnabled(button))
                return IntPtr.Zero;
            return button;
        }

        public static bool Visible(int pid, IntPtr window) => Owned(pid, window);

        public static IntPtr Active(int pid)
        {
            var hwnd = GetForegroundWindow();
            if (!Owned(pid, hwnd) || Class(hwnd) != "#32770" || GetWindow(hwnd, 4) != IntPtr.Zero ||
                !IsWindowEnabled(hwnd) || Button(pid, hwnd, 1) == IntPtr.Zero ||
                Button(pid, hwnd, 2) == IntPtr.Zero) return IntPtr.Zero;
            return Text(pid, hwnd).Contains("Lexift Next",StringComparison.Ordinal) ? hwnd : IntPtr.Zero;
        }

        public static void Place(int pid, IntPtr hwnd, int left, int top, int width, int height)
        {
            if (hwnd == IntPtr.Zero || Active(pid) != hwnd || !GetWindowRect(hwnd, out var bounds) ||
                width < bounds.Width || height < bounds.Height ||
                !SetWindowPos(hwnd, IntPtr.Zero, left + (width-bounds.Width)/2, top + (height-bounds.Height)/2,
                    0, 0, 0x0015 /* no size, z-order or activation change */))
                throw new InvalidOperationException("wizard placement");
        }

        public static bool OnDisplay(int pid, IntPtr hwnd, int left, int top, int right, int bottom) =>
            hwnd != IntPtr.Zero && Active(pid) == hwnd && GetWindowRect(hwnd, out var rect) &&
            rect.Left >= left && rect.Top >= top && rect.Right <= right && rect.Bottom <= bottom;

        static string Caption(int pid, IntPtr button)
        {
            var text = Text(pid, button).Replace("&", "").Replace(" ", "").Replace(">", "").Replace("<", "");
            return Regex.Replace(text, @"\([a-zA-Z]\)$", "");
        }

        sealed class Page
        {
            internal IntPtr Next, Cancel, Path, Tree;
            internal readonly List<IntPtr> VisibleControls = new List<IntPtr>();
        }

        static Page Check(int pid, IntPtr hwnd, string page, bool zh, string destination)
        {
            if (hwnd == IntPtr.Zero || Active(pid) != hwnd) return null;
            var state = new Page { Next = Button(pid, hwnd, 1), Cancel = Button(pid, hwnd, 2) };
            if (Caption(pid,state.Cancel) != (zh ? "取消" : "Cancel")) return null;
            bool title = false, intro = false, choice = false, folder = false;
            foreach (var item in Children(pid,hwnd))
            {
                var kind = Class(item);
                if (kind == "Edit")
                {
                    if (state.Path != IntPtr.Zero || page != "directory" ||
                        !String.Equals(Text(pid,item),destination,StringComparison.OrdinalIgnoreCase)) return null;
                    state.Path = item;
                    state.VisibleControls.Add(item);
                }
                if (kind == "SysTreeView32")
                {
                    if (state.Tree != IntPtr.Zero || page != "components" ||
                        SendMessageTimeoutW(item,0x1105 /* TVM_GETCOUNT */,IntPtr.Zero,IntPtr.Zero,
                            2,500,out var count) == IntPtr.Zero || count.ToUInt64() != 2) return null;
                    state.Tree = item;
                    state.VisibleControls.Add(item);
                }
                if (kind != "Static" && kind != "Button") continue;
                string label = Text(pid,item);
                if (label.Contains(@":\") || label.Contains(@"\\") || label.Contains(@"\Users\",StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("path outside edit");
                if (label.Length == 0) continue;
                state.VisibleControls.Add(item);
                title |= label == (zh ? "安装 Lexift Next" : "Install Lexift Next");
                intro |= label.Contains("Alt+Space") && label.Contains(zh ? "快捷面板" : "command panel");
                choice |= label.Contains(zh ? "组件" : "components", StringComparison.OrdinalIgnoreCase);
                folder |= label.Contains(zh ? "空文件夹" : "empty folder") && label.Contains("Lexift Next");
            }
            string primary = Caption(pid,state.Next);
            bool next = primary == (zh ? "下一步" : "Next");
            bool install = primary == (zh ? "安装" : "Install");
            bool matched = page switch {
                "welcome" => title && intro && next && state.Path == IntPtr.Zero && state.Tree == IntPtr.Zero,
                "components" => choice && next && state.Tree != IntPtr.Zero && state.Path == IntPtr.Zero,
                "directory" => folder && install && state.Path != IntPtr.Zero && state.Tree == IntPtr.Zero,
                _ => false
            };
            return matched ? state : null;
        }

        public static bool Ready(int pid, IntPtr hwnd, string page, bool zh, string destination) =>
            Check(pid, hwnd, page, zh, destination) != null;

        public static void Next(int pid, IntPtr hwnd, string page, bool zh)
        {
            if (page != "welcome" && page != "components") throw new InvalidOperationException("no forward action");
            var state = Check(pid, hwnd, page, zh, "");
            if (state == null || Active(pid) != hwnd || state.Next != Button(pid, hwnd, 1) ||
                Caption(pid,state.Next) != (zh ? "下一步" : "Next") ||
                !PostMessageW(state.Next, 245 /* BM_CLICK */, IntPtr.Zero, IntPtr.Zero))
                throw new InvalidOperationException("not a next button");
        }

        public static bool Cancel(int pid, IntPtr hwnd)
        {
            if (hwnd == IntPtr.Zero || Active(pid) != hwnd) return false;
            var btn = Button(pid,hwnd,2);
            if (btn == IntPtr.Zero) return false;
            string name = Caption(pid,btn);
            return (name == "Cancel" || name == "取消") &&
                PostMessageW(btn,245,IntPtr.Zero,IntPtr.Zero);
        }

        public static bool ConfirmCancel(int pid, IntPtr hwnd)
        {
            IntPtr warning = GetForegroundWindow();
            if (!Owned(pid, hwnd) || !Owned(pid,warning) || GetWindow(warning,4) != hwnd ||
                Class(warning) != "#32770" || IsWindowEnabled(hwnd)) return false;
            var yes = Button(pid, warning, 6);
            var no = Button(pid, warning, 7);
            if (yes == IntPtr.Zero || no == IntPtr.Zero) return false;
            foreach (var child in Children(pid,warning))
            {
                if (Class(child) != "Static") continue;
                var body = Text(pid,child);
                if (body.Contains("Lexift Next") &&
                    (body.Contains("quit",StringComparison.OrdinalIgnoreCase) ||
                     body.Contains("退出") || body.Contains("取消")) && warning == GetForegroundWindow() &&
                    Button(pid,warning,6) == yes)
                    return PostMessageW(yes,245,IntPtr.Zero,IntPtr.Zero);
            }
            return false;
        }
    }
}
