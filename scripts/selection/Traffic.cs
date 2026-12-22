using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.SelectionTests
{
    // Own only a synthetic EDIT in this harness. The window procedure never
    // reads text or observes keys outside that control. Clipboard commands
    // terminate here, even if the application under test is busy.
    public sealed class Traffic : IDisposable
    {
        [StructLayout(LayoutKind.Sequential)]
        struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Explicit, Size=40)]
        struct Input { [FieldOffset(20)] public uint Flags; }
        delegate IntPtr Procedure(IntPtr w, uint m, IntPtr a, IntPtr b);

        [DllImport("user32.dll")] static extern IntPtr SetWindowLongPtrW(IntPtr w, int i, Procedure p);
        [DllImport("user32.dll")] static extern IntPtr CallWindowProcW(IntPtr proc, IntPtr w, uint m, IntPtr a, IntPtr b);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
        [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")] static extern short GetKeyState(int key);
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] inputs, int size);
        [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);

        [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
        [DllImport("kernel32.dll")] static extern uint GetProcessIdOfThread(IntPtr thread);
        [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr description);
        [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

        // Inspect only the two explicitly named workers in our test child.
        public static int[] ListenerCounts(Process child) {
            int hook=0, resolver=0;
            child.Refresh();
            if (child.HasExited) throw new InvalidOperationException("test host exited");
            foreach (ProcessThread thread in child.Threads) {
                using (thread) {
                    var handle=OpenThread(0x0800, false, (uint)thread.Id);
                    if (handle==IntPtr.Zero) {
                        child.Refresh();
                        throw new InvalidOperationException("thread changed");
                    }
                    try {
                        if (GetProcessIdOfThread(handle)!=child.Id || GetThreadDescription(handle, out var value)<0)
                            throw new InvalidOperationException("thread identity");
                        try {
                            var name=Marshal.PtrToStringUni(value);
                            if (name=="lexift-pointer") hook++;
                            if (name=="lexift-pointer-target") resolver++;
                        } finally { LocalFree(value); }
                    } finally { CloseHandle(handle); }
                }
            }
            return new[]{hook,resolver};
        }

        readonly Thread pump;
        readonly ManualResetEventSlim ready = new ManualResetEventSlim(false);
        readonly ManualResetEventSlim stop = new ManualResetEventSlim(false);
        readonly Procedure callback;
        readonly long[] delivered = new long[160];
        readonly long[] issued = new long[160];
        volatile Exception failure;
        IntPtr next;
        int copy, cut, undo, wheel, down, up;
        volatile bool sample;

        public IntPtr Root { get; private set; }
        public IntPtr Edit { get; private set; }
        public int Copy => Volatile.Read(ref copy);
        public int Cut => Volatile.Read(ref cut);
        public int Undo => Volatile.Read(ref undo);
        public int Wheel => Volatile.Read(ref wheel);

        public Traffic() {
            callback = Receive;
            pump = new Thread(Run) { IsBackground=true };
            pump.SetApartmentState(ApartmentState.STA);
            pump.Start();
            if (!ready.Wait(5000) || failure != null) {
                stop.Set();
                pump.Join(2500);
                throw new InvalidOperationException("controlled editor did not start", failure);
            }
        }

        void Run() {
            var previous = SetThreadDpiAwarenessContext((IntPtr)(-4));
            try {
                using var fixture = new Source();
                fixture.Select("plain");
                Root = fixture.Root;
                Edit = fixture.Edit;
                next = SetWindowLongPtrW(Edit, -4, callback);
                if (next == IntPtr.Zero) throw new Win32Exception();
                ready.Set();
                while (!stop.IsSet) fixture.Wait();
            } catch (Exception e) {
                failure = e;
                ready.Set();
            } finally {
                SetThreadDpiAwarenessContext(previous);
                GC.KeepAlive(callback);
            }
        }

        IntPtr Receive(IntPtr w, uint message, IntPtr key, IntPtr arg) {
            if (message == 0x100 && (GetKeyState(0x11) & 0x8000) != 0) {
                switch ((int)key) {
                    case 67: Interlocked.Increment(ref copy); return IntPtr.Zero;
                    case 88: Interlocked.Increment(ref cut); return IntPtr.Zero;
                    case 90: Interlocked.Increment(ref undo); return IntPtr.Zero;
                }
            }
            if (message >= 0x300 && message <= 0x304) return IntPtr.Zero;
            if (message == 0x20a) {
                Interlocked.Increment(ref wheel);
                return IntPtr.Zero;
            }
            if (sample) {
                // Keep the selection empty during the throughput sample.
                if (message == 0x201 || message == 0x203) {
                    int index = down;
                    if (index < delivered.Length) delivered[index] = Stopwatch.GetTimestamp();
                    Volatile.Write(ref down, index+1);
                    return IntPtr.Zero;
                }
                if (message == 0x202) {
                    Interlocked.Increment(ref up);
                    return IntPtr.Zero;
                }
            }
            return CallWindowProcW(next, w, message, key, arg);
        }

        void Guard(int x, int y) {
            if (failure != null || GetForegroundWindow() != Root ||
                !GetCursorPos(out var pt) || pt.X != x || pt.Y != y || WindowFromPoint(pt) != Edit)
                throw new InvalidOperationException("source lost the pointer");
            foreach (int key in new[] { 1, 2, 4, 16, 17, 18, 91, 92 }) {
                if (GetAsyncKeyState(key) < 0) throw new InvalidOperationException("other input active");
            }
        }

        // Arrival at the actual EDIT thread, including time spent in system
        // dispatch. Repeat every 4 ms, without catching up after a long wait.
        public double[] Measure(int x, int y, Action during) {
            var pair = new[] { new Input { Flags=2 }, new Input { Flags=4 } };
            int n = issued.Length;
            Guard(x,y);
            Volatile.Write(ref down, 0);
            Volatile.Write(ref up, 0);
            sample = true;
            try {
                for (int i=0; i<n; i++) {
                    if (i==24 && during!=null) during();
                    Guard(x,y);
                    issued[i]=Stopwatch.GetTimestamp();
                    uint sent=SendInput(2,pair,40);
                    if (sent!=2) {
                        if (sent==1) SendInput(1,new[] { pair[1] },40);
                        throw new InvalidOperationException("pair not delivered");
                    }
                    long until=issued[i]+Stopwatch.Frequency/250;
                    while (Stopwatch.GetTimestamp()<until) Thread.SpinWait(64);
                }
                if (!SpinWait.SpinUntil(()=>Volatile.Read(ref up)>=n, 1200) ||
                    Volatile.Read(ref down)!=n || Volatile.Read(ref up)!=n)
                    throw new InvalidOperationException("mismatched source click count");
                Guard(x,y);
                var values=new double[n+1];
                for (int i=0;i<n;i++) {
                    if (delivered[i]<issued[i]) throw new InvalidOperationException("source order");
                    values[i]=(delivered[i]-issued[i])*1000.0/Stopwatch.Frequency;
                }
                values[n]=(issued[n-1]-issued[0])*1000.0/Stopwatch.Frequency;
                return values;
            } finally {
                sample=false;
            }
        }

        public void Dispose() {
            stop.Set();
            if (!pump.Join(3000)) throw new InvalidOperationException("source did not stop");
            ready.Dispose();
            stop.Dispose();
            if (failure!=null) throw new InvalidOperationException("source fault",failure);
        }
    }
}
