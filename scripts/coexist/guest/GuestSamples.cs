// A fixed one-way sequence, on the dedicated K guest only. Stop on any
// unknown clipboard owner, replacement or pre-existing format.
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Lexift.Coexist
{
    public sealed partial class GuestHistory
    {
        [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr owner);
        [DllImport("user32.dll")] static extern bool CloseClipboard();
        [DllImport("user32.dll")] static extern int CountClipboardFormats();
        [DllImport("user32.dll")] static extern bool EmptyClipboard();
        [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
        [DllImport("user32.dll")] static extern IntPtr GetClipboardOwner();
        [DllImport("user32.dll")] static extern IntPtr SetClipboardData(uint format, IntPtr data);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern uint RegisterClipboardFormatW(string name);
        [DllImport("kernel32.dll")] static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
        [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr data);
        [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr data);
        [DllImport("kernel32.dll")] static extern IntPtr GlobalFree(IntPtr data);

        static readonly string[] Samples = {
            "LXQ-NoConsent-110", "LXQ-First-211\r\n录入测试 Ω",
            "LXQ-Excluded-312", "LXQ-HistoryOptOut-413", "LXQ-CloudOptOut-514",
            "LXQ-Second-615", "LXQ-Paused-716"
        };
        static readonly string[] Exclusions = {
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
            "CanUploadToCloudClipboard"
        };
        int expected;
        uint sequence;

        public static string Row(int index) => Samples[index];

        public bool Current() => sequence != 0 && GetClipboardSequenceNumber() == sequence &&
                                 GetClipboardOwner() == Window;

        public bool Pasted() => expected == Samples.Length && GetClipboardSequenceNumber() != 0 &&
                                GetClipboardSequenceNumber() != sequence && Matches(true);

        sealed class Block : IDisposable
        {
            IntPtr memory;
            public Block(byte[] bytes)
            {
                memory = GlobalAlloc(0x42, new UIntPtr((uint)bytes.Length));
                if (memory == IntPtr.Zero) throw new InvalidOperationException("sample allocation");
                IntPtr destination = GlobalLock(memory);
                if (destination == IntPtr.Zero)
                {
                    Dispose();
                    throw new InvalidOperationException("sample memory");
                }
                try { Marshal.Copy(bytes, 0, destination, bytes.Length); }
                finally { GlobalUnlock(memory); }
            }
            public void Submit(uint format)
            {
                if (memory == IntPtr.Zero || SetClipboardData(format, memory) == IntPtr.Zero)
                    throw new InvalidOperationException("sample write");
                memory = IntPtr.Zero; // only Windows owns this allocation now
            }
            public void Dispose()
            {
                if (memory != IntPtr.Zero) GlobalFree(memory);
                memory = IntPtr.Zero;
            }
        }

        public void Publish(int index)
        {
            if (index != expected || expected >= Samples.Length || !Matches(false))
                throw new InvalidOperationException("invalid sample order");
            bool excluded = index >= 2 && index <= 4;
            uint marker = excluded ? RegisterClipboardFormatW(Exclusions[index - 2]) : 0;
            if (excluded && marker < 0xc000) throw new InvalidOperationException("format registration");
            using var text = new Block(Encoding.Unicode.GetBytes(Samples[index] + "\0"));
            using var flag = excluded ? new Block(BitConverter.GetBytes(0u)) : null;
            var clock = System.Diagnostics.Stopwatch.StartNew();
            while (!OpenClipboard(Window))
            {
                if (clock.ElapsedMilliseconds >= 500) throw new InvalidOperationException("clipboard busy");
                Thread.Sleep(10);
            }
            try
            {
                bool known = index == 0
                    ? CountClipboardFormats() == 0 && GetClipboardOwner() == IntPtr.Zero
                    : Current();
                if (!known || !thread.IsAlive || GetForegroundWindow() != Window)
                    throw new InvalidOperationException("clipboard ownership changed");
                if (!EmptyClipboard()) throw new InvalidOperationException("clipboard unavailable");
                flag?.Submit(marker);
                text.Submit(13);
                sequence = GetClipboardSequenceNumber();
            }
            finally
            {
                if (!CloseClipboard()) throw new InvalidOperationException("clipboard not released");
            }
            if (!Current()) throw new InvalidOperationException("sample superseded");
            ++expected;
        }
    }
}
