using System;
using System.Runtime.InteropServices;
namespace Lexift.OcrTests {
    public static class Navigation {
        [StructLayout(LayoutKind.Explicit, Size=40)]
        struct Event {
            [FieldOffset(0)] public uint Type;
            [FieldOffset(8)] public ushort Key;
            [FieldOffset(12)] public uint Flags;
        }
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern uint SendInput(uint count, Event[] events, int size);

        // Windows distinguishes the physical navigation cluster from the
        // numeric keypad by the extended flag, including under Shift.
        public static void Press(int pid, IntPtr window, ushort key, ushort modifier) {
            if (!((key==35 || key==36) && modifier==17 || (key==37 || key==39) && modifier==16)) {
                throw new ArgumentException("unsupported navigation");
            }
            var events=new Event[]{
                new Event{Type=1,Key=modifier},
                new Event{Type=1,Key=key,Flags=1},
                new Event{Type=1,Key=key,Flags=3},
                new Event{Type=1,Key=modifier,Flags=2}
            };
            foreach(int check in new[]{1,2,4,16,17,18,91,92}) if(GetAsyncKeyState(check)<0) throw new InvalidOperationException("operator input");
            if (window!=GetForegroundWindow() || GetWindowThreadProcessId(window,out var owner)==0 || owner!=pid) throw new InvalidOperationException("focus changed");
            if (SendInput(4,events,Marshal.SizeOf<Event>())!=4) throw new InvalidOperationException("navigation failed");
        }
    }
}
