using System;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.HistoryTests
{
    // The host may inspect editability and identity only in this process.
    // The toolbar case alone seeds a fixed sentence in the first field.
    public sealed class Editor : IDisposable
    {
        [StructLayout(LayoutKind.Explicit, Size = 48)]
        struct Message
        {
            [FieldOffset(8)] public uint Id;
            [FieldOffset(16)] public IntPtr WParam;
        }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr CreateWindowExW(uint ex, string cls, string title, uint style, int x, int y, int width, int height,
            IntPtr parent, IntPtr menu, IntPtr module, IntPtr data);
        [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
        [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool SetWindowTextW(IntPtr window, string text);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr window);
        [DllImport("user32.dll")] static extern IntPtr GetFocus();
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint id, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern int GetMessageW(out Message message, IntPtr window, uint first, uint last);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);
        [DllImport("user32.dll")] static extern int GetWindowTextLengthW(IntPtr window);

        const uint Focus = 0x8031;
        const uint Verify = 0x8032;
        const uint Stop = 0x8033;
        readonly Thread thread;
        readonly AutoResetEvent reply = new AutoResetEvent(false);
        readonly IntPtr[] fields = new IntPtr[5];
        int selected;
        bool initialize;
        string expected = "";
        bool ok;
        public IntPtr Window { get; private set; }
        public IntPtr Field => fields[0];

        public Editor()
        {
            thread = new Thread(Pump) { IsBackground = true };
            thread.Start();
            if (!reply.WaitOne(3000) || !ok)
            {
                Dispose();
                throw new InvalidOperationException("editor fixture did not start");
            }
        }

        void Pump()
        {
            Window = CreateWindowExW(0x80, "STATIC", "Lexift controlled editor", 0x90c00000,
                48, 150, 420, 240, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (Window == IntPtr.Zero) { reply.Set(); return; }
            try
            {
                for (int i = 0; i < fields.Length; i++)
                {
                    uint style = 0x50010000u | (i == 1 ? 0x800u : i == 2 ? 0x20u : 0u);
                    fields[i] = CreateWindowExW(0x200, i == 3 ? "BUTTON" : "EDIT", "",
                        style, 8, 8 + i * 36, 360, 28, Window, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
                    if (fields[i] == IntPtr.Zero) { reply.Set(); return; }
                }
                bool clean = true;
                ok = true;
                reply.Set();
                while (GetMessageW(out var msg, IntPtr.Zero, 0, 0) > 0)
                {
                    if (msg.Id == Stop) break;
                    if (msg.Id == Focus || msg.Id == Verify)
                    {
                        if (msg.Id == Focus && GetForegroundWindow() == Window) {
                            if (initialize) {
                                clean &= SetWindowTextW(fields[0], expected);
                                initialize = false;
                            }
                            SetFocus(fields[selected]);
                        }
                        ok = clean && GetForegroundWindow() == Window && GetFocus() == fields[selected];
                        foreach (var field in fields)
                            if (GetWindowTextLengthW(field) != (field == fields[0] ? expected.Length : 0)) ok = false;
                        reply.Set();
                    }
                    else if (msg.Id == 0x302 || msg.Id == 0x301 || msg.Id == 0x300 ||
                        (msg.Id == 0x100 && msg.WParam == (IntPtr)0x56))
                    {
                        // Never deliver a copy, cut or paste to a real control.
                        clean = false;
                    }
                    else DispatchMessageW(ref msg);
                }
            }
            finally { DestroyWindow(Window); }
        }

        bool Call(uint command)
        {
            if (!thread.IsAlive || !PostMessageW(Window, command, IntPtr.Zero, IntPtr.Zero) || !reply.WaitOne(3000))
                throw new InvalidOperationException("editor fixture stopped");
            return ok;
        }
        public void Choose(string name)
        {
            selected = name switch {
                "writable" => 0, "readonly" => 1, "password" => 2, "button" => 3,
                "changed" => 0, "closed" => 0, "toolbar" => 0, _ => throw new ArgumentException("unknown editor")
            };
            expected = name == "toolbar" ? "Lexift controlled selection" : "";
            initialize = true;
        }
        public void Place(int x, int y)
        {
            if (!thread.IsAlive || !SetWindowPos(Window, IntPtr.Zero, x, y, 0, 0, 0x15))
                throw new InvalidOperationException("editor position unavailable");
        }
        public bool Active()
        {
            if (!SetForegroundWindow(Window)) return false;
            // The test editor owns a different queue. Wait for this single
            // activation request before asking that thread to focus a field.
            var elapsed = System.Diagnostics.Stopwatch.StartNew();
            while (GetForegroundWindow() != Window)
            {
                if (!thread.IsAlive || elapsed.ElapsedMilliseconds > 1200) return false;
                Thread.Sleep(12);
            }
            return Call(Focus);
        }
        public void VerifyFocus()
        {
            if (!Call(Verify)) throw new InvalidOperationException("editor focus or contents changed");
        }
        public void SwitchFocus()
        {
            VerifyFocus();
            selected = 4;
            if (!Call(Focus)) throw new InvalidOperationException("editor did not switch");
        }
        public void Dispose()
        {
            if (thread.IsAlive)
            {
                PostMessageW(Window, Stop, IntPtr.Zero, IntPtr.Zero);
                if (!thread.Join(3000)) throw new TimeoutException("editor thread still active");
            }
            reply.Dispose();
        }
    }
}
