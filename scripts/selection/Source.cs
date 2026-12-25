using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Lexift.SelectionTests
{
    // This fixture manipulates only windows it creates. There are no calls
    // to keyboard injection, clipboard APIs or external control discovery.
    public sealed partial class Source : IDisposable
    {
        [StructLayout(LayoutKind.Explicit, Size=48)]
        struct Message { [FieldOffset(8)] public uint Id; }
        [DllImport("user32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
        static extern IntPtr CreateWindowExW(uint ex, string cls, string title, uint style, int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr data);
        [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
        [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr window);
        [DllImport("user32.dll")] static extern IntPtr GetFocus();
        [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        static extern int GetClassNameW(IntPtr window, [Out] char[] name, int count);
        delegate IntPtr WindowProc(IntPtr window, uint message, IntPtr wp, IntPtr lp);
        [DllImport("user32.dll")] static extern IntPtr SetWindowLongPtrW(IntPtr window, int index, WindowProc proc);
        [DllImport("user32.dll")] static extern IntPtr CallWindowProcW(IntPtr proc, IntPtr window, uint message, IntPtr wp, IntPtr lp);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern bool SetWindowTextW(IntPtr window, string text);
        [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr window, uint msg, IntPtr first, IntPtr second);
        [DllImport("user32.dll")] static extern bool PeekMessageW(out Message msg, IntPtr window, uint first, uint last, uint flags);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message msg);
        [DllImport("user32.dll")] static extern uint MsgWaitForMultipleObjectsEx(uint count, IntPtr handles, uint timeout, uint mask, uint flags);
        public readonly IntPtr Root;
        private IntPtr edit, other;
        public IntPtr Edit => edit;
        public static bool IsManagedFocus()
        {
            var name = new char[128];
            int count = GetClassNameW(GetFocus(), name, name.Length);
            return count > 0 && new string(name, 0, count).StartsWith("WindowsForms", StringComparison.Ordinal);
        }
        private readonly WindowProc handler;
        private readonly IntPtr original;

        public Source()
        {
            Root = CreateWindowExW(0x80, "STATIC", "Lexift controlled source",
                0x90c00000, 95, 150, 570, 190, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (Root == IntPtr.Zero) throw new Win32Exception();
            // Like a conventional editor, restore its own text control on
            // activation. Never subclass a window in another process.
            handler = Dispatch;
            original = SetWindowLongPtrW(Root, -4, handler);
            if (original == IntPtr.Zero) throw new Win32Exception();
            other = NewEdit(90, false);
        }
        IntPtr Dispatch(IntPtr window, uint message, IntPtr wp, IntPtr lp)
        {
            if (message == 7 && edit != IntPtr.Zero) { SetFocus(edit); return IntPtr.Zero; }
            return CallWindowProcW(original, window, message, wp, lp);
        }
        IntPtr NewEdit(int y, bool password)
        {
            uint style = 0x50800000u | (password ? 0xa0u : 0x84u);
            IntPtr field = CreateWindowExW(0, "EDIT", "", style, 15, y, 500, 54, Root,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (field == IntPtr.Zero) throw new Win32Exception();
            return field;
        }
        public void Pump()
        {
            while (PeekMessageW(out var message, IntPtr.Zero, 0, 0, 1))
                DispatchMessageW(ref message);
        }
        public void Wait()
        {
            MsgWaitForMultipleObjectsEx(0, IntPtr.Zero, 8, 0x4ff, 4);
            Pump();
        }
        public void Select(string scenario)
        {
            if (edit != IntPtr.Zero) DestroyWindow(edit);
            edit = NewEdit(14, scenario == "password" || scenario == "guard-password");
            string sample = scenario switch {
                "limit" => new string('测', 65536),
                "over" => new string('测', 65537),
                "whitespace" => "   ",
                _ => "  测试 β🚀  ",
            };
            SendMessageW(edit, 0xc5, (IntPtr)131072, IntPtr.Zero); // EM_SETLIMITTEXT
            if (!SetWindowTextW(edit, "AA" + sample + "BB")) throw new Win32Exception();
            if (GetForegroundWindow() != Root && !SetForegroundWindow(Root))
                throw new InvalidOperationException("fixture not activated");
            SetFocus(edit);
            SendMessageW(edit, 0xb1, (IntPtr)2, (IntPtr)(scenario == "empty" || scenario == "guard-empty" ? 2 : sample.Length+2));
            Pump();
            if (GetForegroundWindow() != Root || GetFocus() != edit)
                throw new InvalidOperationException("fixture focus missing");
        }
        public void Change(string scenario)
        {
            if (scenario == "stale") SetFocus(other);
            if (scenario == "retired" || scenario == "guard-retired") { DestroyWindow(edit); edit = IntPtr.Zero; }
            Pump();
        }
        public void Dispose()
        {
            DestroyWindow(Root);
            GC.KeepAlive(handler);
        }
    }
}
