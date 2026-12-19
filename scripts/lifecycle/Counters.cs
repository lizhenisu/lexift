using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Lexift.Lifecycle
{
    // The same query covers startup, rendering, teardown and idle. A missing
    // process instance is distinct from a reported zero value or a PDH failure.
    public sealed class GpuCounters : IDisposable
    {
        [DllImport("pdh.dll")]
        private static extern uint PdhOpenQueryW(IntPtr source, UIntPtr tag, out IntPtr query);
        [DllImport("pdh.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern uint PdhAddEnglishCounterW(IntPtr query, string path, UIntPtr tag, out IntPtr counter);
        [DllImport("pdh.dll")]
        private static extern uint PdhCollectQueryData(IntPtr query);
        [DllImport("pdh.dll")]
        private static extern uint PdhGetFormattedCounterArrayW(IntPtr counter, uint format, ref uint size, out uint count, IntPtr buffer);
        [DllImport("pdh.dll")]
        private static extern uint PdhCloseQuery(IntPtr query);

        private const uint MoreData = 0x800007d2;
        internal const uint InvalidData = 0xc0000bba;
        private const uint DoubleFormat = 0x200;
        private IntPtr query;
        private readonly IntPtr committed, dedicated, shared, engine;

        [StructLayout(LayoutKind.Sequential)]
        private struct Item
        {
            public IntPtr Name;
            public uint Status;
            public double Value;
        }

        public GpuCounters()
        {
            Check(PdhOpenQueryW(IntPtr.Zero, UIntPtr.Zero, out query));
            try
            {
                committed = Add(@"\GPU Process Memory(*)\Total Committed");
                dedicated = Add(@"\GPU Process Memory(*)\Dedicated Usage");
                shared = Add(@"\GPU Process Memory(*)\Shared Usage");
                engine = Add(@"\GPU Engine(*)\Utilization Percentage");
                Check(PdhCollectQueryData(query)); // rate counters require two samples
            }
            catch
            {
                Dispose();
                throw;
            }
        }

        private IntPtr Add(string path)
        {
            Check(PdhAddEnglishCounterW(query, path, UIntPtr.Zero, out var counter));
            return counter;
        }

        internal sealed class CounterFailure : InvalidOperationException
        {
            public readonly uint Status;
            public CounterFailure(uint status) : base($"PDH status 0x{status:x8}") { Status = status; }
        }

        private static void Check(uint status)
        {
            if (status != 0) throw new CounterFailure(status);
        }

        public sealed class Reading
        {
            public int MemoryInstances;
            public int EngineInstances;
            public string RetriedStatus;
            public double? CommittedBytes;
            public double? DedicatedBytes;
            public double? SharedBytes;
            public double? BusiestEnginePct;
        }

        // GPU instance lists can change between sizing and formatting. A
        // transient failure discards the entire sample, never just one field.
        internal static Reading WithRetry(Func<Reading> read)
        {
            try { return read(); }
            catch (CounterFailure error) when (error.Status == InvalidData || error.Status == MoreData)
            {
                System.Threading.Thread.Sleep(16);
                var next = read();
                next.RetriedStatus = $"0x{error.Status:x8}";
                return next;
            }
        }

        public Reading Read(int processId) => WithRetry(() => ReadOnce(processId));

        private Reading ReadOnce(int processId)
        {
            Check(PdhCollectQueryData(query));
            string prefix = $"pid_{processId}_";
            var sample = new Reading();
            sample.CommittedBytes = Aggregate(committed, prefix, false, out sample.MemoryInstances);
            sample.DedicatedBytes = Aggregate(dedicated, prefix, false, out _);
            sample.SharedBytes = Aggregate(shared, prefix, false, out _);
            sample.BusiestEnginePct = Aggregate(engine, prefix, true, out sample.EngineInstances);
            return sample;
        }

        private static double? Aggregate(IntPtr counter, string prefix, bool maximum, out int matches)
        {
            matches = 0;
            uint size = 0;
            uint result = PdhGetFormattedCounterArrayW(counter, DoubleFormat, ref size, out var count, IntPtr.Zero);
            if (result != MoreData) Check(result);
            if (size == 0) return null;
            IntPtr buffer = Marshal.AllocHGlobal(checked((int)size));
            try
            {
                Check(PdhGetFormattedCounterArrayW(counter, DoubleFormat, ref size, out count, buffer));
                double total = 0;
                int stride = Marshal.SizeOf<Item>();
                for (int i = 0; i < count; ++i)
                {
                    var item = Marshal.PtrToStructure<Item>(IntPtr.Add(buffer, i * stride));
                    // INVALID_DATA is common on the very first engine sample.
                    if (item.Status > 1 || item.Name == IntPtr.Zero) continue;
                    if (!Marshal.PtrToStringUni(item.Name).StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
                    total = maximum ? Math.Max(total, item.Value) : total + item.Value;
                    matches++;
                }
                return matches == 0 ? (double?)null : total;
            }
            finally { Marshal.FreeHGlobal(buffer); }
        }

        public void Dispose()
        {
            if (query != IntPtr.Zero)
            {
                PdhCloseQuery(query);
                query = IntPtr.Zero;
            }
        }
    }

    public static class Desktop
    {
        [DllImport("user32.dll", SetLastError = true)]
        private static extern uint GetGuiResources(IntPtr process, uint flags);
        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint process);
        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")]
        private static extern uint GetDpiForWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfo info);
        [DllImport("user32.dll")]
        private static extern bool AllowSetForegroundWindow(uint processId);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
        private static extern IntPtr CreateWindowExW(uint ex, string cls, string text, uint style,
            int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr parameter);
        [DllImport("user32.dll")]
        private static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        private static extern bool ShowWindow(IntPtr hwnd, int mode);
        [DllImport("user32.dll")]
        private static extern bool UpdateWindow(IntPtr hwnd);
        [DllImport("user32.dll")]
        private static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")]
        private static extern IntPtr WindowFromPoint(Point point);
        [DllImport("user32.dll")]
        private static extern bool PeekMessageW(out Message message, IntPtr hwnd, uint first, uint last, uint remove);
        [DllImport("user32.dll")]
        private static extern IntPtr DispatchMessageW(ref Message message);
        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool EnumWindows(EnumProc callback, IntPtr param);
        private delegate bool EnumProc(IntPtr hwnd, IntPtr param);
        [DllImport("user32.dll")]
        private static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll", SetLastError = true)]
        private static extern uint SendInput(uint count, Input[] inputs, int size);

        // x64 Windows INPUT including the larger MOUSEINPUT member of its union.
        [StructLayout(LayoutKind.Explicit, Size = 40)]
        private struct Input
        {
            [FieldOffset(0)] public uint Type;
            [FieldOffset(8)] public ushort VirtualKey;
            [FieldOffset(12)] public uint Flags;
            [FieldOffset(20)] public uint MouseFlags;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Sequential, Size = 48)]
        private struct Message { public IntPtr Window; public uint Id; }

        [StructLayout(LayoutKind.Explicit, Size = 40)]
        private struct MonitorInfo
        {
            [FieldOffset(0)] public uint Size;
            [FieldOffset(36)] public uint Flags;
        }

        public static bool GrantForeground(Process process, bool first)
        {
            if (process.HasExited) throw new InvalidOperationException("probe exited");
            uint id = (uint)process.Id;
            if (AllowSetForegroundWindow(id)) return true;
            if (!first) return false; // last input now belongs to the tested process
            // A background runner cannot delegate foreground rights. Use an
            // isolated test surface at the current cursor and click only when
            // both hit testing and the pointer still identify our own surface.
            if (!GetCursorPos(out var start)) throw new Win32Exception();
            const uint topmostTool = 0x00000008 | 0x00000080;
            const uint popupNotify = 0x80000000 | 0x00000100 | 0x00000200 | 1;
            IntPtr host = CreateWindowExW(topmostTool, "STATIC", "Lexift Next", popupNotify,
                start.X - 85, start.Y - 20, 170, 40, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (host == IntPtr.Zero) throw new Win32Exception();
            try
            {
                ShowWindow(host, 4); // SW_SHOWNOACTIVATE
                UpdateWindow(host);
                var click = new[] { new Input { MouseFlags = 2 }, new Input { MouseFlags = 4 } };
                foreach (int key in new[] { 1, 2, 4, 0x10, 0x11, 0x12, 0x5b, 0x5c })
                    if ((GetAsyncKeyState(key) & 0x8000) != 0)
                        throw new InvalidOperationException("operator key held");
                if (!GetCursorPos(out var point) || start.X != point.X || start.Y != point.Y ||
                    WindowFromPoint(point) != host) throw new InvalidOperationException("fixture not under pointer");
                if (SendInput(2, click, Marshal.SizeOf<Input>()) != 2)
                    throw new InvalidOperationException("fixture input rejected");
                var clock = Stopwatch.StartNew();
                bool released = false;
                while (!released && clock.ElapsedMilliseconds < 1000)
                {
                    while (PeekMessageW(out var msg, host, 0, 0, 1))
                    {
                        DispatchMessageW(ref msg);
                        if (msg.Id == 0x0202) released = true; // WM_LBUTTONUP
                    }
                    if (!released) System.Threading.Thread.Sleep(1);
                }
                if (!released || GetForegroundWindow() != host)
                    throw new InvalidOperationException("fixture did not receive click");
                return AllowSetForegroundWindow(id);
            }
            finally { DestroyWindow(host); }
        }

        public static uint Objects(Process process, uint flags)
        {
            uint result = GetGuiResources(process.Handle, flags);
            int error = Marshal.GetLastWin32Error();
            if (result == 0 && error != 0) throw new Win32Exception(error);
            return result;
        }

        public sealed class Windows
        {
            public int Total;
            public int Visible;
            public uint ForegroundDpi;
            public bool? Primary;
        }

        // Never collect window titles or any other desktop contents.
        public static Windows Count(int processId)
        {
            var counts = new Windows();
            var foreground = GetForegroundWindow();
            if (!EnumWindows((hwnd, _) =>
            {
                GetWindowThreadProcessId(hwnd, out uint owner);
                if (processId == owner)
                {
                    counts.Total++;
                    if (IsWindowVisible(hwnd)) counts.Visible++;
                    if (hwnd == foreground)
                    {
                        counts.ForegroundDpi = GetDpiForWindow(hwnd);
                        var monitor = MonitorFromWindow(hwnd, 0);
                        var info = new MonitorInfo { Size = (uint)Marshal.SizeOf<MonitorInfo>() };
                        if (monitor != IntPtr.Zero && GetMonitorInfoW(monitor, ref info))
                            counts.Primary = (info.Flags & 1) != 0;
                    }
                }
                return true;
            }, IntPtr.Zero)) throw new Win32Exception();
            return counts;
        }

        public static void TypeDigit(int processId)
        {
            if (IntPtr.Size != 8) throw new PlatformNotSupportedException("64-bit Windows required");
            const ushort digit = 0x37;
            var input = new[] {
                new Input { Type = 1, VirtualKey = digit },
                new Input { Type = 1, VirtualKey = digit, Flags = 2 }
            };
            var window = GetForegroundWindow();
            var counts = Count(processId);
            if (counts.Visible != 1 || counts.ForegroundDpi == 0)
                throw new InvalidOperationException("probe is not the sole visible target");
            foreach (int key in new[] { 0x10, 0x11, 0x12, 0x5b, 0x5c, digit })
                if ((GetAsyncKeyState(key) & 0x8000) != 0)
                    throw new InvalidOperationException("operator key held");
            GetWindowThreadProcessId(window, out uint owner);
            if (owner != processId || !IsWindowVisible(window) || window != GetForegroundWindow())
                throw new InvalidOperationException("probe lost foreground");
            if (SendInput(2, input, Marshal.SizeOf<Input>()) != 2)
                throw new InvalidOperationException("input rejected");
        }
    }
}
