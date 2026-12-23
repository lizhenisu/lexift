using System;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace Lexift.PictureTests
{
    // This probe is given the actual synthetic child's Process object.
    // Read counters only, never memory contents, and never open a PID.
    public sealed class ImportMeter
    {
        [StructLayout(LayoutKind.Sequential)] struct Memory {
            public uint Size, Faults;
            public UIntPtr Peak, Working, PeakPaged, Paged, PeakNonPaged, NonPaged, PageFile, PeakPageFile, Private;
        }
        [StructLayout(LayoutKind.Sequential)] struct Io {
            public ulong ReadOps, WriteOps, OtherOps, Read, Write, Other;
        }
        [DllImport("kernel32.dll")] static extern bool K32GetProcessMemoryInfo(IntPtr process,ref Memory memory,uint size);
        [DllImport("kernel32.dll")] static extern bool GetProcessIoCounters(IntPtr process,out Io io);

        public readonly struct Sample
        {
            public readonly long Read, Working, Peak, Private;
            public Sample(long read,long working,long peak,long allocation) {
                Read=read; Working=working; Peak=peak; Private=allocation;
            }
        }

        readonly Process host;
        readonly Sample start;
        public ImportMeter(Process app,string id) {
            var options=app.StartInfo;
            if(!options.RedirectStandardError || app.HasExited ||
                !options.ArgumentList.Contains("--background") ||
                options.ArgumentList.Count<2 || options.ArgumentList[0]!="--test-profile" ||
                options.ArgumentList[1]!=id || !id.StartsWith("p",StringComparison.Ordinal))
                throw new InvalidOperationException("unverified import fixture");
            host=app;
            start=Observe();
        }
        Sample Observe() {
            var m=new Memory{Size=(uint)Marshal.SizeOf<Memory>()};
            if(host.HasExited || !K32GetProcessMemoryInfo(host.Handle,ref m,m.Size) ||
                !GetProcessIoCounters(host.Handle,out var io))
                throw new InvalidOperationException("import counters unavailable");
            return new Sample((long)io.Read,(long)m.Working.ToUInt64(),(long)m.Peak.ToUInt64(),(long)m.Private.ToUInt64());
        }
        public Sample Delta() {
            var s=Observe();
            return new Sample(s.Read-start.Read,s.Working-start.Working,s.Peak>start.Peak ? s.Peak-start.Working : -1,s.Private-start.Private);
        }
    }
}
