using System;
using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Lexift.ObserverControl {
    // No window enumeration, foreground query, input events or screen access.
    // Both processes report their own counters via the current-process handle.
    public static class Meter {
        [StructLayout(LayoutKind.Sequential)]
        struct Memory {
            internal uint Size, Faults;
            internal UIntPtr Peak, Working, PeakPaged, Paged, PeakNonPaged, NonPaged, PageFile, PeakPageFile, Private;
        }
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll")] static extern bool GetProcessHandleCount(IntPtr process, out uint count);
        [DllImport("kernel32.dll")] static extern bool K32GetProcessMemoryInfo(IntPtr process, ref Memory counters, uint size);
        [DllImport("user32.dll", SetLastError=true)] static extern uint GetGuiResources(IntPtr process, uint flags);

        static uint Objects(IntPtr self, uint kind) {
            uint count = GetGuiResources(self, kind);
            if (count == 0 && Marshal.GetLastWin32Error() != 0) throw new InvalidOperationException();
            return count;
        }
        public static long[] Snapshot() {
            var self = GetCurrentProcess();
            var m = new Memory { Size = (uint)Marshal.SizeOf<Memory>() };
            if (!K32GetProcessMemoryInfo(self, ref m, m.Size) ||
                !GetProcessHandleCount(self, out uint count) || count == 0)
                throw new InvalidOperationException();
            return new long[] {
                count, Objects(self, 0), Objects(self, 1), (long)m.Private.ToUInt64(),
                (long)m.Working.ToUInt64(), GC.GetTotalMemory(false), GC.CollectionCount(2)
            };
        }
    }

    static class Native {
        internal const uint NoActivate = 0x08000000, Tool = 0x80, Child = 0x40000000, Popup = 0x80000000;
        const uint Visible = 0x10000000;
        internal const int EditId = 101;
        [DllImport("user32.dll", CharSet=CharSet.Unicode)]
        internal static extern IntPtr CreateWindowExW(uint ex, string cls, string title, uint style,
            int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr args);
        [DllImport("user32.dll")] internal static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")] internal static extern bool IsWindow(IntPtr hwnd);
        [DllImport("user32.dll")] internal static extern IntPtr GetActiveWindow();
        [DllImport("user32.dll")] internal static extern IntPtr GetFocus();
        [DllImport("kernel32.dll")] internal static extern uint GetCurrentThreadId();
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] internal static extern bool SetPropW(IntPtr w, string name, IntPtr value);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] internal static extern IntPtr RemovePropW(IntPtr w, string name);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr GetPropW(IntPtr w, string name);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr w, StringBuilder name, int size);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out int pid);
        [DllImport("user32.dll")] static extern uint GetWindowLongW(IntPtr w, int index);
        [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr w);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr w, uint flag);
        [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr w);

        internal static void Require(bool ok) {
            if (!ok) throw new InvalidOperationException();
        }
        internal static string Property(string nonce) {
            Require(Guid.TryParseExact(nonce, "N", out var id) && id != Guid.Empty);
            return "LexiftObserver." + nonce;
        }
        internal static bool Owned(IntPtr w, int pid, uint thread) {
            return w != IntPtr.Zero && thread != 0 &&
                GetWindowThreadProcessId(w, out int actual) == thread && actual == pid;
        }
        static void Window(IntPtr w, int pid, uint thread, string prop, int birth,
                           string cls, uint kind, uint extended) {
            Require(Owned(w, pid, thread));
            var name = new StringBuilder(24);
            Require(GetPropW(w, prop) == (IntPtr)birth &&
                GetClassNameW(w, name, name.Capacity) == cls.Length &&
                name.ToString().Equals(cls, StringComparison.OrdinalIgnoreCase) &&
                (GetWindowLongW(w, -16) & (Popup | Child | Visible)) == kind &&
                (GetWindowLongW(w, -20) & extended) == extended && !IsWindowVisible(w));
        }
        internal static void Pair(IntPtr host, IntPtr edit, int pid, uint thread, string prop, int birth) {
            Require(host != edit && birth > 0);
            Window(host, pid, thread, prop, birth, "STATIC", Popup, NoActivate | Tool);
            Window(edit, pid, thread, prop, birth, "EDIT", Child, NoActivate);
            // Limit traversal to this exact one-child tree. Never query a
            // returned handle from an unexpected parent, sibling or child.
            Require(GetParent(host) == IntPtr.Zero && GetParent(edit) == host &&
                GetWindow(host, 5) == edit && GetWindow(edit, 2) == IntPtr.Zero &&
                GetWindow(edit, 5) == IntPtr.Zero && GetDlgCtrlID(edit) == EditId);
        }
    }

    // The child has one pumping UI thread. Its input reader can queue one
    // fixed operation at a time, with no caller-supplied handles or targets.
    public sealed class Source {
        [StructLayout(LayoutKind.Sequential)]
        struct Message {
            internal IntPtr Window;
            internal uint Id;
            internal UIntPtr W;
            internal IntPtr L;
            internal uint Time;
            internal int X, Y;
            internal uint Private;
        }
        [DllImport("user32.dll")] static extern bool PeekMessageW(out Message message, IntPtr h, uint from, uint to, uint flags);
        [DllImport("user32.dll")] static extern int GetMessageW(out Message message, IntPtr h, uint from, uint to);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);
        [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint tid, uint id, UIntPtr w, IntPtr l);

        const uint Wake = 0x8000 + 391;
        readonly uint thread = Native.GetCurrentThreadId();
        readonly string property;
        readonly int limit;
        readonly bool reuse;
        IntPtr host, edit;
        int rounds, birth;
        bool leased, retired;
        string pending;

        Source(string nonce, int count, bool keep) {
            property = Native.Property(nonce);
            limit = count;
            reuse = keep;
        }

        static void Reply(string line) {
            Console.Out.WriteLine(line);
            Console.Out.Flush();
        }
        static string Operation() {
            var value = new StringBuilder(8);
            for (int i=0; i<12; i++) {
                int c = Console.In.Read();
                if (c == '\n') return value.ToString();
                if (c == '\r') continue;
                if (c < 'a' || c > 'z') break;
                value.Append((char)c);
            }
            return "abort";
        }
        void Listen() {
            try {
                for (int i=0; i<limit*4+16; i++) {
                    string op = Operation();
                    if (Interlocked.CompareExchange(ref pending, op, null) != null ||
                        !PostThreadMessageW(thread, Wake, UIntPtr.Zero, IntPtr.Zero)) break;
                    if (op == "stop") return;
                    if (op == "abort") break;
                }
            } catch { }
            // Lost controller. Do not leave a hidden process behind even
            // if a synchronous client request wedged this thread's queue.
            PostThreadMessageW(thread, 0x12, UIntPtr.Zero, IntPtr.Zero);
            Thread.Sleep(4000);
            Environment.Exit(23);
        }
        void Inactive() {
            Native.Require(thread == Native.GetCurrentThreadId() &&
                Native.GetActiveWindow() == IntPtr.Zero && Native.GetFocus() == IntPtr.Zero);
        }
        void Check() {
            Inactive();
            Native.Pair(host, edit, Environment.ProcessId, thread, property, birth);
        }
        void Release(ref IntPtr window) {
            if (window == IntPtr.Zero) return;
            Native.Require(Native.Owned(window, Environment.ProcessId, thread));
            var prior = Native.RemovePropW(window, property);
            Native.Require(Native.DestroyWindow(window) && !Native.IsWindow(window));
            window = IntPtr.Zero;
            Native.Require(prior == (IntPtr)birth);
        }
        void Close() {
            try { Release(ref edit); } finally { Release(ref host); }
            Inactive();
        }
        void Open() {
            Native.Require(!leased && !retired && rounds < limit);
            rounds++;
            if (host == IntPtr.Zero) {
                Native.Require(edit == IntPtr.Zero);
                birth = rounds;
                host = Native.CreateWindowExW(Native.NoActivate | Native.Tool, "STATIC", "",
                    Native.Popup, 0,0,320,96, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
                Native.Require(host != IntPtr.Zero && Native.SetPropW(host, property, (IntPtr)birth));
                edit = Native.CreateWindowExW(Native.NoActivate, "EDIT", "",
                    Native.Child | 0x0800, 8,8,280,36, host, (IntPtr)Native.EditId, IntPtr.Zero, IntPtr.Zero);
                Native.Require(edit != IntPtr.Zero && Native.SetPropW(edit, property, (IntPtr)birth));
            }
            Check();
            leased = true;
            Reply(FormattableString.Invariant($"owned {rounds} {birth} {host.ToInt64()} {edit.ToInt64()}"));
        }
        void Pump() {
            Inactive();
            PeekMessageW(out _, IntPtr.Zero, 0, 0, 0);
            new Thread(Listen) { IsBackground = true }.Start();
            Reply(FormattableString.Invariant($"ready {Environment.ProcessId} {thread}"));
            while (GetMessageW(out var message, IntPtr.Zero, 0, 0) > 0) {
                if (message.Window != IntPtr.Zero || message.Id != Wake) {
                    DispatchMessageW(ref message);
                    continue;
                }
                switch (Interlocked.Exchange(ref pending, null)) {
                    case "open":
                        Open();
                        break;
                    case "end":
                        Native.Require(leased);
                        Check();
                        if (!reuse) Close();
                        leased = false;
                        Reply(reuse ? "retained" : "destroyed");
                        break;
                    case "sample":
                        Native.Require(!leased);
                        if (host != IntPtr.Zero) Check(); else Inactive();
                        Reply("sample " + string.Join(" ", Meter.Snapshot()));
                        break;
                    case "retire":
                        Native.Require(!leased && rounds == limit && !retired);
                        if (reuse) Check();
                        Close();
                        retired = true;
                        Reply("retired");
                        break;
                    case "stop":
                        Native.Require(retired && host == IntPtr.Zero && edit == IntPtr.Zero);
                        Inactive();
                        Reply("stopped");
                        return;
                    default: throw new InvalidOperationException();
                }
            }
            throw new InvalidOperationException();
        }
        public static void Serve(string nonce, int count, bool reuse) {
            Native.Require(Console.IsInputRedirected && Console.IsOutputRedirected &&
                count >= 1 && count <= 2100 && Environment.GetEnvironmentVariable("LEXIFT_OBSERVER_SOURCE") == nonce);
            var source = new Source(nonce, count, reuse);
            try { source.Pump(); } finally { source.Close(); }
        }
    }

    // These identities are kept off the evidence stream. The child cannot
    // accept a replacement PID or HWND from its controller.
    public sealed class Lease {
        readonly Process process;
        readonly uint thread;
        readonly string property;
        readonly bool reuse;
        int rounds, birth;
        bool held, retired;
        public IntPtr Host { get; private set; }
        public IntPtr Edit { get; private set; }
        public int NativeHostId => unchecked((int)Host.ToInt64());
        public int NativeEditId => unchecked((int)Edit.ToInt64());
        string Read() {
            string line = process.StandardOutput.ReadLine();
            Native.Require(line != null && line.Length <= 192);
            return line;
        }
        string Request(string op) {
            Native.Require(!process.HasExited);
            process.StandardInput.WriteLine(op);
            return Read();
        }
        static long Value(string value) => long.Parse(value, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture);
        public Lease(Process source, string nonce, bool keep) {
            Native.Require(source.Id != Environment.ProcessId && !source.HasExited &&
                source.StartInfo.Environment["LEXIFT_OBSERVER_SOURCE"] == nonce);
            process = source;
            property = Native.Property(nonce);
            reuse = keep;
            var fields = Read().Split(' ');
            Native.Require(fields.Length == 3 && fields[0] == "ready" && Value(fields[1]) == source.Id);
            thread = checked((uint)Value(fields[2]));
            Native.Require(thread != 0);
        }
        public void Check() {
            Native.Require(!process.HasExited);
            Native.Pair(Host, Edit, process.Id, thread, property, birth);
        }
        public void Open() {
            Native.Require(!held && !retired);
            var fields = Request("open").Split(' ');
            rounds++;
            birth = reuse ? 1 : rounds;
            Native.Require(fields.Length == 5 && fields[0] == "owned" &&
                Value(fields[1]) == rounds && Value(fields[2]) == birth);
            IntPtr host = (IntPtr)Value(fields[3]), edit = (IntPtr)Value(fields[4]);
            if (reuse && rounds > 1) Native.Require(Host == host && Edit == edit);
            Host = host;
            Edit = edit;
            Check();
            held = true;
        }
        void ConfirmGone() {
            Native.Require(!Native.IsWindow(Edit) && !Native.IsWindow(Host));
        }
        public void End() {
            Native.Require(held);
            Check();
            Native.Require(Request("end") == (reuse ? "retained" : "destroyed"));
            if (reuse) Check(); else ConfirmGone();
            held = false;
        }
        public void Retire() {
            Native.Require(!held && !retired && Request("retire") == "retired");
            ConfirmGone();
            retired = true;
        }
        public long[] Snapshot() {
            Native.Require(!held);
            var fields = Request("sample").Split(' ');
            Native.Require(fields.Length == 8 && fields[0] == "sample");
            var result = new long[7];
            for (int i=0; i<7; ++i) {
                result[i] = Value(fields[i+1]);
                Native.Require(result[i] >= 0);
            }
            Native.Require(result[0] > 0);
            return result;
        }
        public void Stop() {
            Native.Require(retired && Request("stop") == "stopped" &&
                process.WaitForExit(6000) && process.ExitCode == 0);
        }
    }
}
