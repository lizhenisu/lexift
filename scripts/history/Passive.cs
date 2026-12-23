using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.HistoryTests
{
    // Watch the final name only. A failed config write can create and remove
    // temporary files. Neither action counts as a committed side effect.
    public sealed class ConfigPublications : IDisposable
    {
        readonly FileSystemWatcher watcher;
        int count;
        int unavailable;
        public int Count => Volatile.Read(ref unavailable) != 0 ? -1 : Volatile.Read(ref count);

        public ConfigPublications(string directory)
        {
            watcher = new FileSystemWatcher(directory, "config.toml") {
                IncludeSubdirectories = false,
                NotifyFilter = NotifyFilters.FileName
            };
            watcher.Created += Published;
            watcher.Renamed += Published;
            watcher.Error += (_, _) => Interlocked.Exchange(ref unavailable, 1);
            watcher.EnableRaisingEvents = true;
        }
        void Published(object sender, FileSystemEventArgs change)
        {
            if (string.Equals(change.Name, "config.toml", StringComparison.OrdinalIgnoreCase))
                Interlocked.Increment(ref count);
        }
        public void Dispose() => watcher.Dispose();
    }

    public static class Passive
    {
        [StructLayout(LayoutKind.Sequential)] struct Point { public int X,Y; }
        [StructLayout(LayoutKind.Explicit,Size=40)] struct Input {
            [FieldOffset(16)] public int Delta;
            [FieldOffset(20)] public uint Flags;
        }
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint owner);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
        [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
        [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd,uint message,IntPtr w,IntPtr l);
        [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] input,int size);
        [DllImport("user32.dll")] public static extern uint GetDoubleClickTime();
        static void Verify(int pid,IntPtr popup,IntPtr owner) {
            if(GetForegroundWindow()!=owner ||
                GetWindowThreadProcessId(owner,out var current)==0 || current!=Environment.ProcessId ||
                GetWindowThreadProcessId(popup,out var target)==0 || target!=pid)
                throw new InvalidOperationException("unowned fixture");
        }
        static void Mouse(uint flags) {
            if(SendInput(1,new[]{new Input{Flags=flags}},Marshal.SizeOf<Input>())!=1)
                throw new InvalidOperationException("pointer event failed");
        }
        // A passive popup never owns the foreground. The pointer and the
        // foreground must both still belong to this two-process fixture.
        public static void Wheel(int pid,IntPtr popup,IntPtr owner,int x,int y,int steps) {
            Verify(pid,popup,owner);
            if((steps!=8 && steps!=-8) || !SetCursorPos(x,y))
                throw new InvalidOperationException("unexpected wheel motion");
            Thread.Sleep(24);
            foreach(int key in new[]{1,2,4,16,17,18,91,92})
                if(GetAsyncKeyState(key)<0) throw new InvalidOperationException("operator input detected");
            Verify(pid,popup,owner);
            if(!GetCursorPos(out var at) || at.X!=x || at.Y!=y || WindowFromPoint(at)!=popup)
                throw new InvalidOperationException("wheel target changed");
            if(SendInput(1,new[]{new Input{Flags=0x0800,Delta=steps*120}},Marshal.SizeOf<Input>())!=1)
                throw new InvalidOperationException("wheel event failed");
            Thread.Sleep(36);
            Verify(pid,popup,owner);
        }
        // Deliver only the scoped WM_HOTKEY notification. No system-wide
        // Escape is injected if a third party wins the registration race.
        public static void EscapeMessage(int pid,IntPtr popup,IntPtr owner) {
            Verify(pid,popup,owner);
            if(!GetCursorPos(out var at) || WindowFromPoint(at)!=popup ||
               !PostMessageW(popup,0x312,(IntPtr)0x4c58,(IntPtr)(27 << 16)))
                throw new InvalidOperationException("scoped escape delivery failed");
        }
        public static void Drag(int pid,IntPtr popup,IntPtr owner,int x,int y,int dx,int dy,bool immediate) {
            Verify(pid,popup,owner);
            if(Math.Abs(dx)>120 || Math.Abs(dy)>85 || !SetCursorPos(x,y)) throw new InvalidOperationException("fixture drag bounds");
            Thread.Sleep(70);
            foreach(int key in new[]{1,2,4,16,17,18,91,92})
                if(GetAsyncKeyState(key)<0) throw new InvalidOperationException("operator input detected");
            Verify(pid,popup,owner);
            if(!GetCursorPos(out var at) || at.X!=x || at.Y!=y || WindowFromPoint(at)!=popup)
                throw new InvalidOperationException("drag origin changed");
            Mouse(2);
            try {
                Thread.Sleep(80);
                for(int i=1;i<=16;++i) {
                    Verify(pid,popup,owner);
                    if(!SetCursorPos(x+i*dx/16,y+i*dy/16)) throw new InvalidOperationException("pointer position failed");
                    if(i<16 || !immediate) Thread.Sleep(21);
                }
                // Hold the final position through a rendered resize frame
                // before releasing capture, even on a busy compositor.
                if(!immediate) Thread.Sleep(120);
                Verify(pid,popup,owner);
            } finally { Mouse(4); }
            Thread.Sleep(180);
            Verify(pid,popup,owner);
        }
    }
}
