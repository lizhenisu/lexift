// No clipboard publication or restoration here. The source must be blank
// before the one user action, then a single stable image is examined.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.Coexist
{
    public sealed partial class GuestScene
    {
        [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool CloseClipboard();
        [DllImport("user32.dll")] static extern int CountClipboardFormats();
        [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
        [DllImport("user32.dll")] static extern IntPtr GetClipboardOwner();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll")] static extern IntPtr GetClipboardData(uint format);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern uint RegisterClipboardFormatW(string name);
        [DllImport("kernel32.dll")] static extern UIntPtr GlobalSize(IntPtr data);
        [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr data);
        [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr data);
        uint empty, copied;
        public byte[] Png { get; private set; }
        public byte[] Dib { get; private set; }

        void Open()
        {
            if (!valid || !thread.IsAlive)
                throw new InvalidOperationException("scene unavailable");
            var timer = Stopwatch.StartNew();
            while (!OpenClipboard(Window))
            {
                if (timer.ElapsedMilliseconds >= 600) throw new InvalidOperationException("clipboard busy");
                Thread.Sleep(12);
            }
        }
        static void Close()
        {
            if (!CloseClipboard()) throw new InvalidOperationException("release failed");
        }

        public void CheckBlank()
        {
            Open();
            try
            {
                uint current = GetClipboardSequenceNumber();
                if (current == 0 || copied != 0 || (empty != 0 && current != empty) ||
                    CountClipboardFormats() != 0 || GetClipboardOwner() != IntPtr.Zero)
                    throw new InvalidOperationException("expected blank clipboard");
                empty = current;
            }
            finally { Close(); }
        }
        static byte[] ReadData(uint format)
        {
            IntPtr data = GetClipboardData(format);
            if (data == IntPtr.Zero) throw new InvalidOperationException("missing image format");
            ulong bytes = GlobalSize(data).ToUInt64();
            if (bytes < 32 || bytes > 1024 * 1024) throw new InvalidOperationException("image length");
            IntPtr address = GlobalLock(data);
            if (address == IntPtr.Zero) throw new InvalidOperationException("clipboard block");
            try
            {
                var result = new byte[(int)bytes];
                Marshal.Copy(address, result, 0, result.Length);
                return result;
            }
            finally { GlobalUnlock(data); }
        }

        public bool Unchanged() => copied != 0 && GetClipboardSequenceNumber() == copied;
        public void ReadImage(int app)
        {
            uint png = RegisterClipboardFormatW("PNG");
            if (app <= 0 || empty == 0 || copied != 0 || png < 0xc000)
                throw new InvalidOperationException("image request");
            Open();
            try
            {
                copied = GetClipboardSequenceNumber();
                IntPtr hwnd = GetClipboardOwner();
                if (!Unchanged() || copied == empty || CountClipboardFormats() < 2 ||
                    (hwnd != IntPtr.Zero && (GetWindowThreadProcessId(hwnd, out uint pid) == 0 || pid != app)))
                    throw new InvalidOperationException("unknown publication");
                Png = ReadData(png);
                if (!ExpectedPng(Png)) throw new InvalidOperationException("invalid PNG parameters");
                Dib = ReadData(17);
                if (!Unchanged()) throw new InvalidOperationException("image replaced");
            }
            finally { Close(); }
        }
    }
}
