// The disposable console is the only allowed source. Never load a clipboard
// payload here. The operating system pastes into the real editable control.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Lexift.Coexist
{
    public sealed partial class GuestHistory : IDisposable
    {
        [StructLayout(LayoutKind.Explicit, Size = 48)]
        struct Message
        {
            [FieldOffset(0)] public IntPtr Target;
            [FieldOffset(8)] public uint Id;
            [FieldOffset(16)] public IntPtr WParam;
        }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr CreateWindowExW(uint ex, string cls, string title, uint style, int x, int y, int w, int h,
            IntPtr parent, IntPtr menu, IntPtr module, IntPtr data);
        [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern IntPtr GetFocus();
        [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr hwnd);
        [DllImport("user32.dll")] static extern short GetKeyState(int key);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern int GetMessageW(out Message msg, IntPtr hwnd, uint low, uint high);
        [DllImport("user32.dll")] static extern bool TranslateMessage(ref Message msg);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message msg);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int length);
        [DllImport("user32.dll")] static extern int GetWindowTextLengthW(IntPtr hwnd);

        const uint Focus = 0x8210, Verify = 0x8211, Stop = 0x8212;
        readonly AutoResetEvent reply = new AutoResetEvent(false);
        readonly Thread thread;
        readonly string root;
        readonly IntPtr[] edits = new IntPtr[3];
        bool valid;
        int selected;
        int requests;
        public IntPtr Window { get; private set; }

        public GuestHistory(string run)
        {
            root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                "QA-" + run + "-K");
            if (!Environment.Is64BitProcess || !Environment.UserInteractive ||
                !System.Text.RegularExpressions.Regex.IsMatch(run, "^[0-9a-f]{10}$") ||
                !Environment.MachineName.Equals("LX" + run, StringComparison.OrdinalIgnoreCase) ||
                Environment.UserName != "LxGuest-" + run ||
                !AppContext.BaseDirectory.TrimEnd('\\').Equals(
                    Path.Combine(Environment.GetEnvironmentVariable("SystemDrive") + "\\", "LXQ-" + run, "sh"),
                    StringComparison.OrdinalIgnoreCase) ||
                !Directory.Exists(root) || File.GetAttributes(root).HasFlag(FileAttributes.ReparsePoint))
                throw new InvalidOperationException("isolated console required");
            thread = new Thread(Serve) { IsBackground = true };
            thread.Start();
            if (!reply.WaitOne(3000) || !valid) throw new InvalidOperationException("editor startup");
        }

        [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
        [DllImport("kernel32.dll")] static extern uint GetProcessIdOfThread(IntPtr thread);
        [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr name);
        [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr data);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

        // Count only the two known threads on the signed-off, active test
        // image. A racing thread exit invalidates this entire observation.
        public int Listeners(System.Diagnostics.Process program)
        {
            int writers = 0, listeners = 0;
            program.Refresh();
            if (program.HasExited || program.MainModule == null ||
                !program.MainModule.FileName.Equals(Path.Combine(root, "target", "next", "lexift-next.exe"),
                                                    StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("unexpected history process");
            foreach (System.Diagnostics.ProcessThread item in program.Threads)
            {
                using (item)
                {
                    IntPtr handle = OpenThread(0x0800, false, (uint)item.Id);
                    if (handle == IntPtr.Zero) return -1;
                    try
                    {
                        if (GetProcessIdOfThread(handle) != program.Id ||
                            GetThreadDescription(handle, out var value) < 0) return -1;
                        try
                        {
                            string name = Marshal.PtrToStringUni(value);
                            if (name == "Lexift encrypted history") ++writers;
                            if (name == "Lexift history notifications") ++listeners;
                        }
                        finally { LocalFree(value); }
                    }
                    finally { CloseHandle(handle); }
                }
            }
            return writers == 1 ? listeners : -1;
        }

        void Serve()
        {
            Window = CreateWindowExW(0x80, "STATIC", "Lexift Next Test Input", 0x90c00000, 12, 14, 230, 222,
                                     IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (Window == IntPtr.Zero) { reply.Set(); return; }
            try
            {
                for (int i = 0; i < edits.Length; ++i)
                {
                    uint style = 0x50010000u | (i == 0 ? 0x800u : i == 1 ? 0x20u : 4u);
                    edits[i] = CreateWindowExW(0x200, "EDIT", "", style, 8, 8 + i*49, 190, i == 2 ? 62 : 32,
                                               Window, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
                    if (edits[i] == IntPtr.Zero) { reply.Set(); return; }
                }
                valid = true;
                reply.Set();
                while (GetMessageW(out var message, IntPtr.Zero, 0, 0) > 0)
                {
                    if (message.Target == Window && message.Id == Stop) break;
                    if (message.Target == Window && (message.Id == Focus || message.Id == Verify))
                    {
                        if (message.Id == Focus && GetForegroundWindow() == Window) SetFocus(edits[selected]);
                        valid = GetFocus() == edits[selected] && GetForegroundWindow() == Window;
                        reply.Set();
                        continue;
                    }
                    if (message.Id == 0x100 && message.WParam == (IntPtr)0x56 && GetKeyState(0x11) < 0)
                        Interlocked.Increment(ref requests);
                    TranslateMessage(ref message);
                    DispatchMessageW(ref message);
                }
            }
            finally { DestroyWindow(Window); }
        }

        bool Check(uint code) =>
            thread.IsAlive && PostMessageW(Window, code, IntPtr.Zero, IntPtr.Zero) && reply.WaitOne(2000) && valid;

        public bool Active()
        {
            if (!thread.IsAlive || !SetForegroundWindow(Window)) return false;
            var timer = System.Diagnostics.Stopwatch.StartNew();
            while (GetForegroundWindow() != Window)
            {
                if (timer.ElapsedMilliseconds >= 1000) return false;
                Thread.Sleep(12);
            }
            return Check(Focus);
        }

        public void Choose(int field)
        {
            if (field < 0 || field >= edits.Length) throw new ArgumentException("editor role");
            selected = field;
            if (!Check(Focus)) throw new InvalidOperationException("editor focus");
        }

        public bool Matches(bool pasted)
        {
            if (!Check(Verify) || Volatile.Read(ref requests) != (pasted ? 1 : 0)) return false;
            for (int i = 0; i < edits.Length; ++i)
            {
                if (!pasted || i != 2)
                {
                    if (GetWindowTextLengthW(edits[i]) != 0) return false;
                    continue;
                }
                var text = new StringBuilder(96);
                GetWindowTextW(edits[i], text, text.Capacity);
                if (text.ToString() != Samples[1]) return false;
            }
            return true;
        }

        public void Dispose()
        {
            if (thread.IsAlive)
            {
                PostMessageW(Window, Stop, IntPtr.Zero, IntPtr.Zero);
                if (!thread.Join(3000)) throw new InvalidOperationException("editor retirement");
            }
            reply.Dispose();
        }
    }
}
