// A single synthetic generic credential on the disposable guest. No enumeration,
// real provider identifiers, password parameters or plaintext in the receipts.
using System;
using System.Runtime.InteropServices;
using System.Text;

namespace Lexift.Coexist
{
    public static class GuestCredential
    {
        [StructLayout(LayoutKind.Sequential)]
        struct Credential
        {
            internal uint Flags, Kind;
            internal IntPtr Target, Comment;
            internal uint WrittenLow, WrittenHigh, Size;
            internal IntPtr Blob;
            internal uint Persist, AttributeCount;
            internal IntPtr Attributes, Alias, User;
        }

        [DllImport("advapi32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
        static extern bool CredReadW(string target, uint type, uint flags, out IntPtr credential);
        [DllImport("advapi32.dll", ExactSpelling=true, SetLastError=true)]
        static extern bool CredWriteW(ref Credential credential, uint flags);
        [DllImport("advapi32.dll")] static extern void CredFree(IntPtr credential);

        delegate bool Visit(IntPtr window, IntPtr state);
        [DllImport("user32.dll")] static extern bool EnumWindows(Visit callback, IntPtr state);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint owner);

        public static bool BackgroundOnly(int pid)
        {
            bool found = false;
            bool enumerated = EnumWindows((window, _) =>
            {
                if (GetWindowThreadProcessId(window, out uint owner) != 0 && owner == pid && IsWindowVisible(window))
                    found = true;
                return !found;
            }, IntPtr.Zero);
            return enumerated && !found;
        }

        static string Name(string run)
        {
            if (run.Length != 10 || !System.Text.RegularExpressions.Regex.IsMatch(run, "^[0-9a-f]{10}$") ||
                !Environment.MachineName.Equals("LX" + run, StringComparison.OrdinalIgnoreCase) ||
                Environment.UserName != "LxGuest-" + run || !Environment.UserInteractive)
                throw new InvalidOperationException("wrong synthetic account");
            return "LexiftNext.Service.v1/translation.test." + run + ".migration";
        }

        static byte[] Sample(string run) => Encoding.UTF8.GetBytes("offline-check-" + run);

        public static void Create(string run)
        {
            string target = Name(run);
            if (CredReadW(target, 1, 0, out var record))
            {
                CredFree(record);
                throw new InvalidOperationException("unexpected sample");
            }
            if (Marshal.GetLastWin32Error() != 1168 /* ERROR_NOT_FOUND */)
                throw new InvalidOperationException("credential store unavailable");
            var bytes = Sample(run);
            var pinned = GCHandle.Alloc(bytes, GCHandleType.Pinned);
            IntPtr name = IntPtr.Zero;
            try
            {
                name = Marshal.StringToHGlobalUni(target);
                var input = new Credential {
                    Kind=1, Target=name, Size=(uint)bytes.Length, Blob=pinned.AddrOfPinnedObject(), Persist=2
                };
                if (!CredWriteW(ref input, 0)) throw new InvalidOperationException("fixture write failed");
            }
            finally
            {
                if (name != IntPtr.Zero) Marshal.FreeHGlobal(name);
                pinned.Free();
                Array.Clear(bytes);
            }
            Verify(run);
        }

        public static void Verify(string run)
        {
            string target = Name(run);
            if (!CredReadW(target, 1, 0, out var record)) throw new InvalidOperationException("fixture not retained");
            byte[] expected = Sample(run);
            byte[] copy = new byte[expected.Length];
            try
            {
                var input = Marshal.PtrToStructure<Credential>(record);
                if (input.Kind != 1 || input.Persist != 2 || input.Size != copy.Length ||
                    input.Blob == IntPtr.Zero || !String.Equals(target, Marshal.PtrToStringUni(input.Target),
                        StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("wrong synthetic item");
                Marshal.Copy(input.Blob, copy, 0, copy.Length);
                if (!copy.AsSpan().SequenceEqual(expected)) throw new InvalidOperationException("changed synthetic item");
            }
            finally { CredFree(record); Array.Clear(expected); Array.Clear(copy); }
        }
    }
}
