// The Q console is a disposable VM with no networking or clipboard channel.
// The scene contains four real top-level windows. No user windows are sampled.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using Lexift.Appearance;

namespace Lexift.Coexist
{
    public sealed partial class GuestScene : IDisposable
    {
        [StructLayout(LayoutKind.Explicit, Size = 48)]
        struct Message {
            [FieldOffset(0)] public IntPtr Window;
            [FieldOffset(8)] public uint Id;
        }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        static extern IntPtr CreateWindowExW(uint ex, string name, string text, uint style, int x, int y,
                                              int width, int height, IntPtr parent, IntPtr menu, IntPtr module, IntPtr data);
        [DllImport("user32.dll")] static extern bool SetLayeredWindowAttributes(IntPtr hwnd, uint key, byte alpha, uint flags);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
        [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr hwnd, uint id, IntPtr arg, IntPtr value);
        [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern int GetMessageW(out Message msg, IntPtr hwnd, uint low, uint high);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message msg);
        [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr hwnd);
        [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
        [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")] static extern IntPtr CreateBitmap(int width, int height, uint planes, uint bpp, int[] data);
        [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr dst, int dx, int dy, int width, int height,
                                                        IntPtr src, int x, int y, uint flags);

        const uint Raise = 0x8201, Hide = 0x8202, Stop = 0x8203;
        const int Back = 0x244971, Covered = 0xe13e7e, Front = 0x2ca181, Glass = 0xe89d33;
        public const int Left = 160, Top = 176, Width = 384, Height = 224;
        readonly AutoResetEvent reply = new AutoResetEvent(false);
        readonly IntPtr[] windows = new IntPtr[4], bitmaps = new IntPtr[4];
        readonly Thread thread;
        volatile bool valid;
        public IntPtr Window => windows[0];

        public GuestScene(string run)
        {
            string root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                                       "QA-" + run + "-Q");
            if (!Environment.Is64BitProcess || !Environment.UserInteractive ||
                !System.Text.RegularExpressions.Regex.IsMatch(run, "^[0-9a-f]{10}$") ||
                !Environment.MachineName.Equals("LX" + run, StringComparison.OrdinalIgnoreCase) ||
                Environment.UserName != "LxGuest-" + run ||
                !AppContext.BaseDirectory.TrimEnd('\\').Equals(
                    Path.Combine(Environment.GetEnvironmentVariable("SystemDrive") + "\\", "LXQ-" + run, "sh"),
                    StringComparison.OrdinalIgnoreCase) ||
                !Directory.Exists(root) || File.GetAttributes(root).HasFlag(FileAttributes.ReparsePoint))
                throw new InvalidOperationException("isolated console required");
            thread = new Thread(Serve) { IsBackground = true };
            thread.Start();
            if (!reply.WaitOne(4000) || !valid) throw new InvalidOperationException("scene startup");
        }

        bool Create(int index, int x, int y, int width, int height, int rgb)
        {
            int[] pixels = new int[width * height];
            Array.Fill(pixels, rgb);
            IntPtr bitmap = bitmaps[index] = CreateBitmap(width, height, 1, 32, pixels);
            if (bitmap == IntPtr.Zero) return false;
            uint style = index == 0 ? 0x80u : 0x08000080u;
            if (index == 3) style |= 0x80000;
            IntPtr hwnd = windows[index] = CreateWindowExW(style, "STATIC", "Lexift Q", 0x8000020e,
                Left + x, Top + y, width, height, index == 0 ? IntPtr.Zero : Window,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            if (hwnd == IntPtr.Zero) return false;
            // STM_SETIMAGE, SS_BITMAP. These bitmaps use zeroed alpha bytes.
            SendMessageW(hwnd, 0x172, IntPtr.Zero, bitmap);
            return SendMessageW(hwnd, 0x173, IntPtr.Zero, IntPtr.Zero) == bitmap &&
                   (index != 3 || SetLayeredWindowAttributes(hwnd, 0, 128, 2));
        }

        bool Stack(bool show)
        {
            for (int i = 1; i < windows.Length; ++i)
            {
                if (!SetWindowPos(windows[i], IntPtr.Zero, 0, 0, 0, 0, show ? 0x53u : 0x97u) ||
                    IsWindowVisible(windows[i]) != show) return false;
            }
            return Desktop.DwmFlush() == 0;
        }

        void Serve()
        {
            IntPtr dpi = IntPtr.Zero;
            try
            {
                dpi = Desktop.UsePhysicalCoordinates();
                valid = Create(0, -48, -48, Width + 96, Height + 96, Back)
                     && Create(1, 50, 52, 104, 44, Covered)
                     && Create(2, 24, 32, 192, 116, Front)
                     && Create(3, 124, 80, 232, 128, Glass)
                     && SetWindowPos(Window, IntPtr.Zero, 0, 0, 0, 0, 0x53);
                reply.Set();
                if (!valid) return;
                while (GetMessageW(out var msg, IntPtr.Zero, 0, 0) > 0)
                {
                    if (msg.Window == Window && msg.Id == Stop) break;
                    if (msg.Window == Window && (msg.Id == Raise || msg.Id == Hide))
                    {
                        valid = Stack(msg.Id == Raise);
                        reply.Set();
                    }
                    else DispatchMessageW(ref msg);
                }
            }
            catch (Exception)
            {
                valid = false;
                reply.Set();
            }
            finally
            {
                for (int i = 3; i >= 0; --i)
                {
                    if (windows[i] != IntPtr.Zero) DestroyWindow(windows[i]);
                    if (bitmaps[i] != IntPtr.Zero) DeleteObject(bitmaps[i]);
                }
                if (dpi != IntPtr.Zero) Desktop.RestoreCoordinates(dpi);
            }
        }

        bool Request(uint code) => thread.IsAlive && valid &&
            PostMessageW(Window, code, IntPtr.Zero, IntPtr.Zero) && reply.WaitOne(2500) && valid;

        public bool Active() => thread.IsAlive && SetForegroundWindow(Window);
        public void ShowLayers()
        {
            if (Desktop.GetForegroundWindow() != Window || !Request(Raise))
                throw new InvalidOperationException("no scene focus");
        }
        public void HideLayers()
        {
            if (!Request(Hide)) throw new InvalidOperationException("layers not retired");
        }

        public void Capture(IntPtr destination)
        {
            if (Desktop.GetForegroundWindow() != Window || !valid || !thread.IsAlive)
                throw new InvalidOperationException("lost scene");
            IntPtr dc = GetDC(IntPtr.Zero);
            if (dc == IntPtr.Zero) throw new InvalidOperationException("desktop DC");
            try
            {
                if (!BitBlt(destination, 0, 0, Width, Height, dc, Left, Top, 0x40cc0020))
                    throw new InvalidOperationException("reference paint");
            }
            finally { ReleaseDC(IntPtr.Zero, dc); }
        }

        public void Dispose()
        {
            if (thread.IsAlive)
            {
                PostMessageW(Window, Stop, IntPtr.Zero, IntPtr.Zero);
                if (!thread.Join(3000)) throw new InvalidOperationException("scene retirement");
            }
            reply.Dispose();
        }
    }
}
