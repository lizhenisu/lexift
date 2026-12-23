using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text.RegularExpressions;

namespace Lexift.FirstPaint {
    // Never accept HWNDs, TIDs, PIDs or arbitrary library locations from the CLI.
    // Both the target and DLL are locked while the worker can sample.
    public sealed class Client : IDisposable {
        [StructLayout(LayoutKind.Sequential)]
        struct Binding {
            public IntPtr Process, Window;
            public uint Pid, Thread;
            public int Dpi, X, Y, Width, Height, PointerX, PointerY;
        }
        [StructLayout(LayoutKind.Sequential)]
        public struct Report {
            public long Arm, Baseline, Ready, Input, Sent, Field, Result, Flush, Stop;
            public long HeightFrame, Matched, Received, Copied, ReferenceA, ReferenceB;
            public long FrameCount, Eligible, Early, IconDelta, TextDelta, CaptureOffsetAbsMax;
        }
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        delegate int Begin(ref Binding binding, int size, out IntPtr handle);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        delegate int End(IntPtr handle, long input, long sent, long field, long row, long flush,
                         out Report report, int size);
        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        delegate void Release(IntPtr handle);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
        static extern IntPtr LoadLibraryExW(string path, IntPtr reserved, uint flags);
        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
        [DllImport("user32.dll")]
        static extern IntPtr GetForegroundWindow();

        FileStream library;
        IntPtr module, handle;
        Begin begin;
        End end;
        Release release;
        bool used;
        public int Stage { get; private set; }

        public Client(string folder, string sha) {
            if (IntPtr.Size != 8 || !Path.IsPathFullyQualified(folder) ||
                !Regex.IsMatch(sha, @"\A[A-F0-9]{64}\z") ||
                !folder.EndsWith(@"\target\first-paint\bin", StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException();
            try {
                var dll = Path.Combine(folder,"paint-"+sha+".dll");
                library = File.Open(dll, FileMode.Open, FileAccess.Read, FileShare.Read);
                if (Convert.ToHexString(SHA256.HashData(library)) != sha) throw new InvalidOperationException();
                module = LoadLibraryExW(dll, IntPtr.Zero, 0x800); // system-only dependency search
                if (module==IntPtr.Zero) throw new InvalidOperationException();
                begin = Entry<Begin>("BeginPaintTrial");
                end = Entry<End>("EndPaintTrial");
                release = Entry<Release>("ReleasePaintTrial");
            } catch {
                Dispose();
                throw;
            }
        }
        T Entry<T>(string name) where T : Delegate =>
            Marshal.GetDelegateForFunctionPointer<T>(NativeLibrary.GetExport(module,name));

        public void Arm(Process app, string profile, IntPtr panel, int dpi, int x, int y,
                        int width, int height, int pointerX, int pointerY) {
            var args = app.StartInfo.ArgumentList;
            string exe = app.StartInfo.FileName;
            if (used || module==IntPtr.Zero || panel==IntPtr.Zero || app.HasExited || app.Id==Environment.ProcessId ||
                args.Count!=3 || args[0]!="--test-profile" || args[1]!=profile || args[2]!="--en" ||
                !Regex.IsMatch(profile, @"\Aperf-[0-9a-f]{32}\z") ||
                !Regex.IsMatch(exe, @"\\target\\first-paint\\runs\\[0-9]{8}T[0-9]{6}\.[0-9]{7}Z\\lexift-next-native\.exe\z") ||
                Path.GetDirectoryName(exe)!=app.StartInfo.WorkingDirectory ||
                !String.Equals(app.MainModule.FileName,exe,StringComparison.OrdinalIgnoreCase) ||
                GetForegroundWindow()!=panel) throw new InvalidOperationException();
            used = true;
            uint thread = GetWindowThreadProcessId(panel, out uint pid);
            if (thread==0 || pid!=app.Id) throw new InvalidOperationException();
            var pinned = app.SafeHandle;
            bool held = false;
            try {
                pinned.DangerousAddRef(ref held);
                var binding = new Binding {
                    Process=pinned.DangerousGetHandle(), Window=panel, Pid=pid, Thread=thread,
                    Dpi=dpi, X=x, Y=y, Width=width, Height=height, PointerX=pointerX, PointerY=pointerY
                };
                Stage = begin(ref binding,Marshal.SizeOf<Binding>(),out handle);
                if (Stage!=0 || handle==IntPtr.Zero) throw new InvalidOperationException();
            } finally {
                if (held) pinned.DangerousRelease();
            }
        }

        public Report Finish(long input, long sent, long field, long result, long flush) {
            if (handle==IntPtr.Zero) throw new InvalidOperationException();
            try {
                Stage = end(handle,input,sent,field,result,flush,out var report,Marshal.SizeOf<Report>());
                if (Stage!=0) throw new InvalidOperationException();
                return report;
            } finally { release(handle); handle=IntPtr.Zero; }
        }
        public void Dispose() {
            if (handle!=IntPtr.Zero) { release(handle); handle=IntPtr.Zero; }
            if (module!=IntPtr.Zero) { NativeLibrary.Free(module); module=IntPtr.Zero; }
            if (library!=null) { library.Dispose(); library=null; }
        }
    }
}
