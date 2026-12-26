using System;
using System.Runtime.InteropServices;

namespace Lexift.Appearance
{
    // This immutable copy is restricted to one checked client area.
    public sealed class Pixels
    {
        public readonly int Width;
        public readonly int Height;
        private readonly int[] pixels;

        public Pixels(IntPtr scan, int stride, int width, int height)
        {
            Width = width;
            Height = height;
            pixels = new int[checked(width * height)];
            for (int row = 0; row < height; row++)
                Marshal.Copy(IntPtr.Add(scan, row * stride), pixels, row * width, width);
        }

        public int Count(string rgb, int tolerance) => CountRegion(rgb, tolerance, 0, 0, Width, Height);

        public int ChangedPixels(Pixels other)
        {
            if (Width != other.Width || Height != other.Height)
                throw new InvalidOperationException("client extent changed");
            int count = 0;
            for (int i = 0; i < pixels.Length; i++)
                if (((pixels[i] ^ other.pixels[i]) & 0xffffff) != 0) count++;
            return count;
        }

        // A thin SVG can be correct without a single fully opaque pixel.
        // Project every pixel onto the known selection -> foreground ramp.
        // Reject any off-ramp color and require a clear background and stroke.
        public int StrokePixels(string background, string ink, int x, int y, int width, int height)
        {
            if (x < 0 || y < 0 || width <= 0 || height <= 0 ||
                x > Width - width || y > Height - height)
                throw new ArgumentException("stroke outside client");
            int fill = Convert.ToInt32(background, 16), pen = Convert.ToInt32(ink, 16);
            int r = fill >> 16, g = (fill >> 8) & 255, b = fill & 255;
            int dr = (pen >> 16) - r, dg = ((pen >> 8) & 255) - g, db = (pen & 255) - b;
            double lengthSquared = dr * dr + dg * dg + db * db;
            if (lengthSquared == 0) throw new ArgumentException("missing contrast");
            int stroke = 0, clear = 0;
            double peak = 0;
            for (int row = y; row < y + height; ++row)
            {
                int first = row * Width + x;
                for (int index = first; index < first + width; ++index)
                {
                    int value = pixels[index];
                    int red = ((value >> 16) & 255) - r;
                    int green = ((value >> 8) & 255) - g;
                    int blue = (value & 255) - b;
                    double alpha = Math.Clamp((red * dr + green * dg + blue * db) / lengthSquared, 0, 1);
                    if (Math.Abs(red - alpha * dr) > 3 || Math.Abs(green - alpha * dg) > 3 ||
                        Math.Abs(blue - alpha * db) > 3) return -1;
                    peak = Math.Max(peak, alpha);
                    if (alpha >= 0.5) ++stroke;
                    if (alpha < 0.03) ++clear;
                }
            }
            return clear >= width * height / 2 && peak >= 0.90 ? stroke : -1;
        }

        public int CountRegion(string rgb, int tolerance, int x, int y, int width, int height)
        {
            if (x < 0 || y < 0 || x + width > Width || y + height > Height || width <= 0 || height <= 0)
                throw new ArgumentException("region outside client");
            int color = Convert.ToInt32(rgb, 16);
            int r = color >> 16, g = (color >> 8) & 255, b = color & 255;
            int count = 0;
            for (int row = y; row < y + height; row++)
            {
                int first = row * Width + x;
                for (int i = first; i < first + width; i++)
                {
                    int value = pixels[i];
                    if (Math.Abs(((value >> 16) & 255) - r) <= tolerance &&
                        Math.Abs(((value >> 8) & 255) - g) <= tolerance &&
                        Math.Abs((value & 255) - b) <= tolerance) ++count;
                }
            }
            return count;
        }
    }
}
