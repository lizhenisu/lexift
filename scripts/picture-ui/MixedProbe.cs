// No foreign command lines, paths, window titles, screen content or input.
// Keep the verified tray identifier when its host is destroyed. Calling a
// helper that first checks IsWindow would not prove Shell removed the icon.
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace Lexift.PictureTests {
    public sealed class MixedProbe {
        [StructLayout(LayoutKind.Sequential)]
        struct Icon { public uint Size; public IntPtr Window; public uint Id; public Guid Guid; }
        [StructLayout(LayoutKind.Sequential)]
        struct Rect { public int Left, Top, Right, Bottom; }
        // PROCESSENTRY32W on x64. Leave the executable name opaque.
        [StructLayout(LayoutKind.Explicit, Size = 568)]
        struct Entry {
            [FieldOffset(0)] public uint Size;
            [FieldOffset(8)] public uint Id;
            [FieldOffset(32)] public uint Parent;
        }
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern SafeFileHandle CreateToolhelp32Snapshot(uint kind, uint id);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool Process32FirstW(SafeFileHandle list, ref Entry entry);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool Process32NextW(SafeFileHandle list, ref Entry entry);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetProcessHandleCount(SafeProcessHandle process, out uint count);
        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr window, out uint owner);
        [DllImport("shell32.dll")]
        static extern int Shell_NotifyIconGetRect(ref Icon icon, out Rect rect);

        readonly uint pid;
        Icon icon;
        public MixedProbe(uint pid, IntPtr window) {
            if (IntPtr.Size != 8 || pid == 0 ||
                GetWindowThreadProcessId(window, out uint actual) == 0 || actual != pid)
                throw new InvalidOperationException("wrong mixed shell host");
            this.pid = pid;
            icon = new Icon { Size = (uint)Marshal.SizeOf<Icon>(), Window = window, Id = 1 };
        }
        public int IconStatus() {
            if (GetWindowThreadProcessId(icon.Window, out uint current) != 0 && current != pid)
                throw new InvalidOperationException("changed mixed shell host");
            return Shell_NotifyIconGetRect(ref icon, out var rect);
        }
        public static uint Handles(SafeProcessHandle process) {
            if (!GetProcessHandleCount(process, out uint count))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return count;
        }
        public int Child() {
            using var list = CreateToolhelp32Snapshot(2, 0);
            if (list.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error());
            var entry = new Entry { Size = (uint)Marshal.SizeOf<Entry>() };
            int result = 0;
            bool next = Process32FirstW(list, ref entry);
            while (next) {
                if (entry.Parent == pid) {
                    if (result != 0 || entry.Id == 0)
                        throw new InvalidOperationException("ambiguous live pin worker");
                    result = checked((int)entry.Id);
                }
                next = Process32NextW(list, ref entry);
            }
            int error = Marshal.GetLastWin32Error();
            if (error != 18) throw new Win32Exception(error); // ERROR_NO_MORE_FILES
            return result;
        }
    }
}
