// Only used on the independently verified single-user Hyper-V guest.
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Lexift.TrayTest;

namespace Lexift.Coexist
{
    public static class GuestShell
    {
        [StructLayout(LayoutKind.Sequential)]
        struct UniqueProcess
        {
            internal uint Id, CreatedLow, CreatedHigh;
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        struct AppInfo
        {
            internal UniqueProcess Process;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] internal string AppName;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] internal string ServiceName;
            internal uint Type, Status, Session;
            [MarshalAs(UnmanagedType.Bool)] internal bool Restartable;
        }

        [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        static extern uint RmStartSession(out uint session, uint flags, StringBuilder key);
        [DllImport("rstrtmgr.dll")] static extern uint RmEndSession(uint session);
        [DllImport("rstrtmgr.dll")] static extern uint RmRegisterResources(uint session, uint files, IntPtr paths,
            uint count, [In] UniqueProcess[] apps, uint services, IntPtr names);
        [DllImport("rstrtmgr.dll")] static extern uint RmGetList(uint session, out uint needed,
            ref uint count, [In, Out] AppInfo[] apps, out uint reason);
        [DllImport("rstrtmgr.dll")] static extern uint RmShutdown(uint session, uint flags, IntPtr callback);
        [DllImport("rstrtmgr.dll")] static extern uint RmRestart(uint session, uint flags, IntPtr callback);

        static bool Same(UniqueProcess a, UniqueProcess b) =>
            a.Id == b.Id && a.CreatedLow == b.CreatedLow && a.CreatedHigh == b.CreatedHigh;

        public static bool RestoreTaskbar(Process explorer, string run)
        {
            using var caller = Process.GetCurrentProcess();
            if (run.Length != 10 || !System.Text.RegularExpressions.Regex.IsMatch(run, "^[0-9a-f]{10}$") ||
                !Environment.MachineName.Equals("LX" + run, StringComparison.OrdinalIgnoreCase) ||
                Environment.UserName != "LxGuest-" + run || caller.SessionId <= 0 ||
                !Environment.UserInteractive || caller.SessionId != explorer.SessionId ||
                explorer.HasExited || explorer.SafeHandle.IsInvalid ||
                !Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe")
                    .Equals(explorer.MainModule.FileName, StringComparison.OrdinalIgnoreCase) ||
                TrayProbe.ProcessId(TrayProbe.Shell(false)) != explorer.Id)
                throw new InvalidOperationException("unverified guest shell");

            var birth = explorer.StartTime.ToFileTimeUtc();
            var expected = new UniqueProcess {
                Id = (uint)explorer.Id, CreatedLow = (uint)birth, CreatedHigh = (uint)(birth >> 32)
            };
            if (RmStartSession(out var session, 0, new StringBuilder(33)) != 0)
                throw new InvalidOperationException("restart session unavailable");
            try
            {
                if (RmRegisterResources(session, 0, IntPtr.Zero, 1, new[] { expected }, 0, IntPtr.Zero) != 0)
                    throw new InvalidOperationException("cannot register guest shell");
                uint count = 1;
                var apps = new AppInfo[1];
                if (RmGetList(session, out uint needed, ref count, apps, out uint reason) != 0 ||
                    needed != 1 || count != 1 || reason != 0 || !Same(apps[0].Process, expected) ||
                    apps[0].Type != 4 /* RmExplorer */ || apps[0].Session != caller.SessionId ||
                    explorer.HasExited || TrayProbe.ProcessId(TrayProbe.Shell(false)) != explorer.Id)
                    throw new InvalidOperationException("restart includes another target");

                // No force flag, no file/service registrations and no external sessions.
                uint stop = RmShutdown(session, 0, IntPtr.Zero);
                uint start = RmRestart(session, 0, IntPtr.Zero);
                if (stop != 0 || start != 0 || !explorer.WaitForExit(15000))
                    throw new InvalidOperationException("guest restart did not complete");
                return apps[0].Restartable;
            }
            finally { RmEndSession(session); }
        }
    }
}
