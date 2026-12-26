// This observer only samples a one-pixel row inside the synthetic screenshot
// editor. It keeps edge indices and clocks. It never serializes window pixels.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.Strokes
{
    public static class Probe
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Sequential)]
        private struct CursorInfo {
            public uint Size, Flags;
            public IntPtr Handle;
            public Point Position;
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct Header {
            public uint Size;
            public int Width, Height;
            public ushort Planes, Bits;
            public uint Compression, Length;
            public int X, Y;
            public uint Used, Important;
        }
        [DllImport("user32.dll")] private static extern bool GetCursorInfo(ref CursorInfo state);
        [DllImport("user32.dll")] private static extern IntPtr LoadImageW(IntPtr mod, IntPtr name, uint type, int x, int y, uint flags);
        [DllImport("user32.dll")] private static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point p);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint owner);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr window);
        [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr window, IntPtr dc);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr src);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateDIBSection(IntPtr dc, ref Header bitmap, uint use, out IntPtr pixels, IntPtr section, uint offset);
        [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr bitmap);
        [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern bool BitBlt(IntPtr dc, int x, int y, int width, int height, IntPtr origin, int left, int top, uint operation);
        [DllImport("gdi32.dll")] private static extern bool GdiFlush();
        [DllImport("kernel32.dll")] private static extern IntPtr CreateWaitableTimerExW(IntPtr attributes, IntPtr name, uint flags, uint access);
        [DllImport("kernel32.dll")] private static extern bool SetWaitableTimer(IntPtr timer, ref long due, int period, IntPtr callback, IntPtr arg, bool resume);
        [DllImport("kernel32.dll")] private static extern uint WaitForSingleObject(IntPtr handle, uint timeout);
        [DllImport("kernel32.dll")] private static extern bool CloseHandle(IntPtr handle);

        private static void Guard(int pid, IntPtr window, int x, int y, bool held)
        {
            if (window == IntPtr.Zero || GetForegroundWindow() != window ||
                GetWindowThreadProcessId(window, out uint owner) == 0 || owner != (uint)pid ||
                !GetCursorPos(out var p) || p.X != x || p.Y != y || WindowFromPoint(p) != window ||
                (GetAsyncKeyState(1) < 0) != held)
                throw new InvalidOperationException("stroke target or pointer changed");
            foreach (var k in Modifiers)
                if (GetAsyncKeyState(k) < 0) throw new InvalidOperationException("operator input detected");
        }
        private static readonly int[] Modifiers = { 2,4,16,17,18,91,92 };
        private static readonly (string, int)[] Cursors = {
            ("arrow",32512), ("text",32513), ("cross",32515), ("down",32642), ("up",32643),
            ("horizontal",32644), ("vertical",32645), ("move",32646), ("button",32649)
        };

        public static string Cursor(int pid, IntPtr window, int x, int y, bool held)
        {
            Guard(pid, window, x, y, held);
            var state = new CursorInfo { Size = (uint)Marshal.SizeOf<CursorInfo>() };
            if (!GetCursorInfo(ref state) || state.Flags != 1 || state.Handle == IntPtr.Zero)
                return "hidden";
            foreach (var entry in Cursors)
                if (state.Handle == LoadImageW(IntPtr.Zero,(IntPtr)entry.Item2,2,0,0,0x8040))
                    return entry.Item1;
            return "custom";
        }

        public sealed class Trace
        {
            public double[] Input { get; } = new double[Steps];
            public double[] Seen { get; } = new double[Steps];
            public int[] Sample { get; } = new int[Steps];
            // One bounded observation per poll, including polls with no new edge.
            // Do not allocate or serialize records on the input path.
            internal readonly double[] Clocks = new double[Limit * Phases];
            internal readonly int[] Edges = new int[Limit];
            public double[] Timeline => Clocks[..(Samples * Phases)];
            public int[] VisibleEdges => Edges[..Samples];
            public int Samples;
            public int Frames;
            public int Missing;
            public int Backwards;
        }
        private const int Steps = 78, Increment = 6;
        private const int Phases = 7, Limit = 400;
        private const int Width = Steps * Increment;
        private static bool Blue(int color) =>
            Math.Abs(((color >> 16) & 255) - 0x25) <= 2 &&
            Math.Abs(((color >> 8) & 255) - 0x6f) <= 2 &&
            Math.Abs((color & 255) - 0xe3) <= 2;

        private static int Observe(IntPtr window, IntPtr screen, IntPtr dc, IntPtr data, int x, int y,
            Stopwatch clock, out double readStart, out double readEnd)
        {
            for (int dx=0; dx<=Width; dx+=Width / 3)
                if (WindowFromPoint(new Point { X=x+dx, Y=y }) != window)
                    throw new InvalidOperationException("obscured stroke row");
            readStart = clock.Elapsed.TotalMilliseconds;
            if (!BitBlt(dc,0,0,Width,1,screen,x,y,0x40CC0020) || !GdiFlush())
                throw new InvalidOperationException("stroke observation failed");
            readEnd = clock.Elapsed.TotalMilliseconds;
            for (int sample=Steps; sample>0; sample--)
                if (Blue(Marshal.ReadInt32(data,(sample*Increment-1)*4))) return sample;
            return 0;
        }

        private static void Until(IntPtr timer, Stopwatch clock, double targetMs)
        {
            var delay = targetMs - clock.Elapsed.TotalMilliseconds;
            if (delay <= 0) return;
            long due = -(long)Math.Max(1, delay * 10000);
            if (!SetWaitableTimer(timer, ref due, 0, IntPtr.Zero, IntPtr.Zero, false) ||
                WaitForSingleObject(timer, 200) != 0)
                throw new InvalidOperationException("sample timer unavailable");
        }

        // Invoked inside DragWithCheck, whose finally always releases the
        // synthetic mouse button. Each movement is verified before the next.
        public static Trace Measure(int pid, IntPtr window, int x, int y)
        {
            Guard(pid,window,x,y,true);
            var timer = CreateWaitableTimerExW(IntPtr.Zero,IntPtr.Zero,2,0x100002);
            var screen = GetDC(IntPtr.Zero);
            IntPtr dc=IntPtr.Zero, bitmap=IntPtr.Zero, previous=IntPtr.Zero;
            try {
                if (timer==IntPtr.Zero || screen==IntPtr.Zero) throw new InvalidOperationException("no device");
                dc=CreateCompatibleDC(screen);
                var header=new Header { Size=(uint)Marshal.SizeOf<Header>(), Width=Width, Height=-1, Planes=1, Bits=32 };
                bitmap=CreateDIBSection(screen,ref header,0,out var data,IntPtr.Zero,0);
                if (dc==IntPtr.Zero || bitmap==IntPtr.Zero || data==IntPtr.Zero)
                    throw new InvalidOperationException("DIB allocation failed");
                previous=SelectObject(dc,bitmap);
                if (previous==IntPtr.Zero || previous==new IntPtr(-1)) throw new InvalidOperationException("DIB selection failed");
                var clock=Stopwatch.StartNew();
                if (Observe(window,screen,dc,data,x,y,clock,out _,out _)!=0) throw new InvalidOperationException("stroke row already painted");
                var result=new Trace();
                int shown=0, sent=0;
                double next=0;
                clock.Restart();
                while (clock.Elapsed.TotalMilliseconds<2400 && shown<Steps) {
                    if (result.Samples >= Limit) throw new InvalidOperationException("too many stroke samples");
                    int offset=result.Samples*Phases;
                    result.Clocks[offset]=clock.Elapsed.TotalMilliseconds;
                    Until(timer,clock,next);
                    result.Clocks[offset+1]=clock.Elapsed.TotalMilliseconds;
                    Guard(pid,window,x+sent*Increment,y,true);
                    double now=clock.Elapsed.TotalMilliseconds;
                    result.Clocks[offset+2]=now;
                    if (sent<Steps) {
                        result.Input[sent]=now;
                        sent++;
                        if (!SetCursorPos(x+sent*Increment,y)) throw new InvalidOperationException("stroke movement failed");
                    }
                    result.Clocks[offset+3]=clock.Elapsed.TotalMilliseconds;
                    next=now+1000d/120;
                    int edge=Observe(window,screen,dc,data,x,y,clock,
                        out result.Clocks[offset+4],out result.Clocks[offset+5]);
                    var stamp=clock.Elapsed.TotalMilliseconds;
                    result.Clocks[offset+6]=stamp;
                    result.Edges[result.Samples++]=edge;
                    if (edge>sent) throw new InvalidOperationException("edge preceded the input");
                    if (edge<shown) result.Backwards++;
                    if (edge>shown) {
                        result.Frames++;
                        for (int i=shown;i<edge;i++) {
                            result.Seen[i]=stamp;
                            result.Sample[i]=result.Samples;
                        }
                        shown=edge;
                    }
                }
                Guard(pid,window,x+sent*Increment,y,true);
                result.Missing=Steps-shown;
                return result;
            } finally {
                if (previous!=IntPtr.Zero && previous!=new IntPtr(-1)) SelectObject(dc,previous);
                if (dc!=IntPtr.Zero) DeleteDC(dc);
                if (bitmap!=IntPtr.Zero) DeleteObject(bitmap);
                if (screen!=IntPtr.Zero) ReleaseDC(IntPtr.Zero,screen);
                if (timer!=IntPtr.Zero) CloseHandle(timer);
            }
        }
    }
}
