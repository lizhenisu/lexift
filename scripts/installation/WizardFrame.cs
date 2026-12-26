using System;
using System.Runtime.InteropServices;

namespace Lexift.Installation
{
    public static partial class Wizard
    {
        [StructLayout(LayoutKind.Sequential)]
        struct Header
        {
            internal uint Size;
            internal int Width, Height;
            internal ushort Planes, Bits;
            internal uint Compression, DataSize, X, Y, Used, Important;
        }

        public sealed class Frame
        {
            public int Width, Height, MaskWidth, MaskHeight, Controls, ArtworkGap;
            public byte[] Pixels;
        }

        [DllImport("user32.dll")] static extern IntPtr GetWindowDpiAwarenessContext(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr mode);
        [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
        [DllImport("user32.dll")] static extern int FillRect(IntPtr dc, ref Rect rect, IntPtr brush);
        [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] static extern bool GdiFlush();
        [DllImport("gdi32.dll")] static extern IntPtr CreateSolidBrush(uint rgb);
        [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
        [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, ref Header header,
            uint usage, out IntPtr pixels, IntPtr file, uint offset);

        static Rect Relative(IntPtr item, Point origin)
        {
            if (!GetWindowRect(item, out var rect)) throw new InvalidOperationException("control geometry");
            rect.Left -= origin.X;
            rect.Top -= origin.Y;
            rect.Right -= origin.X;
            rect.Bottom -= origin.Y;
            return rect;
        }

        static Rect Mask(Rect rect, int width, int height, double ratio)
        {
            double low = Math.Min(ratio,1), high = Math.Max(ratio,1);
            return new Rect {
                Left = Math.Max(0, (int)Math.Floor(rect.Left * low) - 6),
                Top = Math.Max(0, (int)Math.Floor(rect.Top * low) - 6),
                Right = Math.Min(width, (int)Math.Ceiling(rect.Right * high) + 6),
                Bottom = Math.Min(height, (int)Math.Ceiling(rect.Bottom * high) + 6)
            };
        }

        public static Frame Render(int pid, IntPtr hwnd, string page, bool zh, string destination,
            int physicalDpi, int windowDpi)
        {
            if (hwnd == IntPtr.Zero || Active(pid) != hwnd || physicalDpi <= 0 || windowDpi <= 0)
                throw new InvalidOperationException("inactive wizard");
            // Keep control rectangles and the print target in the same coordinate
            // system. The host may be system-DPI-aware on a differently scaled screen.
            var previous = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(hwnd));
            if (previous == IntPtr.Zero) throw new InvalidOperationException("invalid DPI context");
            try
            {
                var selected = Check(pid, hwnd, page, zh, destination);
                var origin = new Point();
                if (selected == null || !GetClientRect(hwnd,out var client) || !ClientToScreen(hwnd, ref origin) ||
                    client.Width < 300 || client.Height < 200 || client.Width > 2600 || client.Height > 1900)
                    throw new InvalidOperationException("page identity");
                foreach (var item in selected.VisibleControls)
                {
                    var rect = Relative(item, origin);
                    if (rect.Width < 1 || rect.Height < 1 || rect.Left < -2 || rect.Top < -2 ||
                        rect.Bottom > client.Height + 2 || rect.Right > client.Width + 2)
                        throw new InvalidOperationException("clipped control");
                }
                var gap = page == "welcome" ? SidebarGap(pid, hwnd) : 0;
                if (page == "welcome" && gap < 12)
                    throw new InvalidOperationException("welcome artwork overlaps text margin");
                Rect mask = default;
                if (page == "directory")
                {
                    var edit = Relative(selected.Path, origin);
                    if (edit.Width < client.Width / 3 || edit.Height < 12 || edit.Top < 40 ||
                        edit.Bottom > client.Height - 23) throw new InvalidOperationException("invalid edit bounds");
                    mask = Mask(edit, client.Width, client.Height, (double)physicalDpi / windowDpi);
                }
                var result = Print(hwnd, client.Width, client.Height, mask);
                if (Active(pid) != hwnd || Check(pid, hwnd, page, zh, destination) == null ||
                    !GetClientRect(hwnd, out var final) || !client.Equals(final) ||
                    (page == "directory" && !mask.Equals(Mask(Relative(selected.Path,origin),
                        client.Width,client.Height,(double)physicalDpi / windowDpi))))
                    throw new InvalidOperationException("page changed");
                result.Controls = selected.VisibleControls.Count;
                result.ArtworkGap = gap;
                return result;
            }
            finally { SetThreadDpiAwarenessContext(previous); }
        }

        static Frame Print(IntPtr hwnd, int width, int height, Rect mask)
        {
            // No screen DC is read. The owned wizard paints its client into
            // a private DIB. No bytes cross into managed memory until the
            // complete edit and padding have been overwritten in that DIB.
            var dc = CreateCompatibleDC(IntPtr.Zero);
            if (dc == IntPtr.Zero) throw new InvalidOperationException("memory DC");
            IntPtr bitmap = IntPtr.Zero, prior = IntPtr.Zero, brush = IntPtr.Zero;
            try
            {
                var header = new Header {
                    Size = (uint)Marshal.SizeOf<Header>(), Width = width, Height = -height, Planes = 1, Bits = 32
                };
                bitmap = CreateDIBSection(dc,ref header,0,out var bits,IntPtr.Zero,0);
                if (bitmap == IntPtr.Zero || bits == IntPtr.Zero) throw new InvalidOperationException("DIB");
                prior = SelectObject(dc,bitmap);
                if (prior == IntPtr.Zero || !PrintWindow(hwnd,dc,1 /* PW_CLIENTONLY */))
                    throw new InvalidOperationException("cannot render");
                if (mask.Width > 0)
                {
                    brush = CreateSolidBrush(0xE8E8E8);
                    if (brush == IntPtr.Zero || FillRect(dc,ref mask,brush) == 0)
                        throw new InvalidOperationException("redaction");
                }
                if (!GdiFlush()) throw new InvalidOperationException("DIB flush");
                var pixels = new byte[checked(width * height * 4)];
                Marshal.Copy(bits, pixels, 0, pixels.Length);
                for (int y = mask.Top; y < mask.Bottom; ++y)
                    for (int x = mask.Left; x < mask.Right; ++x) {
                        int p = 4 * (width * y + x);
                        if (pixels[p] != 232 || pixels[p+1] != 232 || pixels[p+2] != 232)
                            throw new InvalidOperationException("redaction verification");
                    }
                int light=0, dark=0;
                for (int p=0; p<pixels.Length; p+=4) {
                    if (pixels[p+1] < 120) ++dark;
                    if (pixels[p+1] > 230) ++light;
                }
                if (light < 1000 || dark < 100) throw new InvalidOperationException("empty frame");
                return new Frame {
                    Width=width, Height=height, MaskWidth=mask.Width, MaskHeight=mask.Height, Pixels=pixels
                };
            }
            finally
            {
                if (prior != IntPtr.Zero) SelectObject(dc,prior);
                if (brush != IntPtr.Zero) DeleteObject(brush);
                if (bitmap != IntPtr.Zero) DeleteObject(bitmap);
                DeleteDC(dc);
            }
        }
    }
}
