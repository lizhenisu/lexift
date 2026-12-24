using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.Background
{
    // A foreground fixture with its own Win32 queue. It can own a real hotkey
    // for a conflict test without ever bringing a user's document into focus.
    public sealed class Source : IDisposable
    {
        [StructLayout(LayoutKind.Explicit, Size = 48)]
        struct Message { [FieldOffset(8)] public uint Id; }
        [DllImport("user32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
        static extern IntPtr CreateWindowExW(uint ex, string name, string title, uint style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr module, IntPtr data);
        [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
        [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint id, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern int GetMessageW(out Message message, IntPtr window, uint first, uint last);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);
        [DllImport("user32.dll", SetLastError=true)] static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
        [DllImport("user32.dll", SetLastError=true)] static extern bool UnregisterHotKey(IntPtr window, int id);
        [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr window, int index);
        readonly Thread thread;
        readonly ManualResetEventSlim started = new ManualResetEventSlim();
        readonly uint modifiers, key;
        readonly bool application;
        int error;
        public IntPtr Window { get; private set; }
        public bool Active() => SetForegroundWindow(Window);

        [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern IntPtr FindWindowW(string cls, string title);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        // Report only known shell hosts. Never read the title or any user content.
        public static string FocusKind()
        {
            IntPtr front = GetForegroundWindow();
            if(front == IntPtr.Zero) return "none";
            foreach(var cls in new [] { "Shell_TrayWnd","Shell_SecondaryTrayWnd","TopLevelWindowForOverflowXamlIsland","NotifyIconOverflowWindow","Progman","WorkerW" })
                if(front == FindWindowW(cls, null)) return cls;
            return "other";
        }
        public Source(uint modifiers = 0, uint key = 0, bool application = false)
        {
            this.application = application;
            this.modifiers = modifiers;
            this.key = key;
            thread = new Thread(Pump) { IsBackground = true };
            thread.Start();
            if (!started.Wait(2500)) throw new TimeoutException("fixture launch timeout");
            if (error != 0) throw new Win32Exception(error);
        }
        void Pump()
        {
            // A modal helper can disappear while its owner is disabled.
            // Only that test needs an ordinary task-switchable window.
            Window = CreateWindowExW(application ? 0x00040000u : 0x08000080u, "STATIC", "Lexift controlled source",
                0x90000301, 96, 160, 220, 54, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (Window == IntPtr.Zero) { error = Marshal.GetLastWin32Error(); started.Set(); return; }
            if (key != 0 && !RegisterHotKey(Window, 41, modifiers | 0x4000u, key)) {
                error = Marshal.GetLastWin32Error();
                DestroyWindow(Window);
                started.Set();
                return;
            }
            started.Set();
            while (GetMessageW(out var message, IntPtr.Zero, 0, 0) > 0) {
                if (message.Id == 0x8035) break;
                DispatchMessageW(ref message);
            }
            if (key != 0) UnregisterHotKey(Window, 41);
            DestroyWindow(Window);
        }
        // Check before any app is running and after exit. Never send keys
        // that belonged to another program at the start of a test.
        public static bool Free(uint modifiers, uint key)
        {
            if (!RegisterHotKey(IntPtr.Zero, 2057, modifiers | 0x4000u, key)) {
                int code = Marshal.GetLastWin32Error();
                if (code == 1409) return false;
                throw new Win32Exception(code);
            }
            if (!UnregisterHotKey(IntPtr.Zero, 2057)) throw new Win32Exception();
            return true;
        }
        public void Dispose()
        {
            if (thread.IsAlive) {
                PostMessageW(Window, 0x8035, IntPtr.Zero, IntPtr.Zero);
                if (!thread.Join(2000)) throw new TimeoutException("test thread did not exit");
            }
            started.Dispose();
        }
    }
}
