using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using Lexift.Appearance;
using Microsoft.Win32.SafeHandles;

namespace Lexift.Resident
{
    // Thread.Sleep(1) can consume an entire 15.6 ms scheduler tick. A private
    // one-shot waitable timer avoids changing the system timer resolution.
    public sealed class Poll : IDisposable
    {
        [DllImport("kernel32.dll", ExactSpelling = true)]
        static extern SafeWaitHandle CreateWaitableTimerExW(IntPtr attrs, IntPtr name, uint flags, uint access);
        [DllImport("kernel32.dll")]
        static extern bool SetWaitableTimer(SafeWaitHandle timer, ref long due, int period, IntPtr fn, IntPtr arg, bool resume);
        [DllImport("kernel32.dll")]
        static extern uint WaitForSingleObject(SafeWaitHandle timer, uint milliseconds);
        readonly SafeWaitHandle timer = CreateWaitableTimerExW(IntPtr.Zero, IntPtr.Zero, 2, 0x100002);
        public void Once()
        {
            long due = -10000; // 1 ms in relative 100 ns units
            if (timer.IsInvalid || !SetWaitableTimer(timer, ref due, 0, IntPtr.Zero, IntPtr.Zero, false) ||
                WaitForSingleObject(timer, 1000) != 0)
                throw new InvalidOperationException("high resolution timer failed");
        }
        public void Dispose() => timer.Dispose();
    }

    // Only one point in an opaque, unoccluded part of the owned client is
    // sampled. No pixels, titles or other desktop contents leave this class.
    public static class Gesture
    {
        [StructLayout(LayoutKind.Explicit, Size = 40)]
        struct Input { [FieldOffset(20)] public uint MouseFlags; }
        [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] events, int size);
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Desktop.Point point);
        [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
        [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr window, IntPtr dc);
        [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
        [StructLayout(LayoutKind.Sequential)]
        struct LastInput { public uint Size, Tick; }
        [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LastInput info);
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll")] static extern bool GetProcessHandleCount(IntPtr process, out uint count);

        // A pseudo-handle to this observer only. Never open or enumerate
        // handles from the application or other desktop processes.
        public static uint ObserverHandles()
        {
            if (!GetProcessHandleCount(GetCurrentProcess(), out uint count) || count == 0)
                throw new InvalidOperationException("observer handle count unavailable");
            return count;
        }

        // Compare only inside this process, without collecting key codes,
        // pointer history or logging timestamps from other applications.
        public static uint LastInputTick()
        {
            var info = new LastInput { Size = (uint)Marshal.SizeOf<LastInput>() };
            if (!GetLastInputInfo(ref info)) throw new InvalidOperationException("input state unavailable");
            return info.Tick;
        }

        static int Brightness(int pid, IntPtr panel, Desktop.Point point)
        {
            if (!Desktop.Owned(pid, panel) || Desktop.GetForegroundWindow() != panel ||
                WindowFromPoint(point) != panel)
                throw new InvalidOperationException("panel obscured or closed");
            IntPtr dc = GetDC(IntPtr.Zero);
            if (dc == IntPtr.Zero) throw new InvalidOperationException("display unavailable");
            uint rgb;
            try { rgb = GetPixel(dc, point.X, point.Y); }
            finally { ReleaseDC(IntPtr.Zero, dc); }
            if (rgb == 0xffffffff || WindowFromPoint(point) != panel)
                throw new InvalidOperationException("panel sample unavailable");
            return (int)((rgb & 255) + ((rgb >> 8) & 255) + ((rgb >> 16) & 255)) / 3;
        }

        public static bool Matches(int brightness, bool dark) =>
            dark ? brightness <= 80 : brightness >= 185;

        public static bool ShowsTheme(int pid, IntPtr panel, bool dark)
        {
            var bounds = Desktop.Client(pid, panel);
            var point = new Desktop.Point {
                X = bounds.Left + bounds.Width / 2,
                Y = bounds.Top + (int)(8 * Desktop.GetDpiForWindow(panel) / 96)
            };
            return point.Y < bounds.Bottom && Matches(Brightness(pid, panel, point), dark);
        }

        // The clock starts after pointer placement and hover. It includes
        // SendInput, application work, DWM presentation and GetPixel readback.
        public static double ClickToTheme(int pid, IntPtr panel, int x, int y, bool wasDark, Poll poll)
        {
            var bounds = Desktop.Client(pid, panel);
            var point = new Desktop.Point {
                X = bounds.Left + bounds.Width / 2,
                Y = bounds.Top + (int)(8 * Desktop.GetDpiForWindow(panel) / 96)
            };
            if (point.Y >= bounds.Bottom || x < bounds.Left || y < bounds.Top ||
                x >= bounds.Right || y >= bounds.Bottom)
                throw new InvalidOperationException("invalid panel geometry");
            Desktop.Move(x, y);
            Thread.Sleep(25);
            if (!Matches(Brightness(pid, panel, point), wasDark))
                throw new InvalidOperationException("unexpected initial theme");
            foreach (int key in new[] { 1, 2, 4, 0x10, 0x11, 0x12, 0x5b, 0x5c })
                if ((GetAsyncKeyState(key) & 0x8000) != 0)
                    throw new InvalidOperationException("operator input active");
            var cursor = Desktop.Cursor();
            if (cursor.X != x || cursor.Y != y || WindowFromPoint(cursor) != panel ||
                !Desktop.Owned(pid, panel) || Desktop.GetForegroundWindow() != panel)
                throw new InvalidOperationException("click target changed");
            var events = new[] { new Input { MouseFlags = 2 }, new Input { MouseFlags = 4 } };
            var clock = Stopwatch.StartNew();
            if (SendInput(2, events, Marshal.SizeOf<Input>()) != 2)
                throw new InvalidOperationException("click rejected");
            do
            {
                if (Matches(Brightness(pid, panel, point), !wasDark))
                    return clock.Elapsed.TotalMilliseconds;
                poll.Once();
            } while (clock.ElapsedMilliseconds < 3000);
            throw new TimeoutException("theme did not change on screen");
        }
    }
}
