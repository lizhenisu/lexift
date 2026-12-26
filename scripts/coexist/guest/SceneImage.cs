// Q compares the actual monitor composite, the PNG decoded by GDI+ and
// the native DIBV5 independently. No bytes are exported from the guest.
using System;
using System.Buffers.Binary;
using System.Runtime.InteropServices;

namespace Lexift.Coexist
{
    public sealed partial class GuestScene
    {
        public static int[] Pixels(IntPtr scan, int stride)
        {
            if (scan == IntPtr.Zero || stride != Width * 4)
                throw new InvalidOperationException("invalid bitmap layout");
            var pixels = new int[Width * Height];
            Marshal.Copy(scan, pixels, 0, pixels.Length);
            return pixels;
        }

        static bool MatchesTint(int rgb, int background)
        {
            for (int shift = 0; shift < 24; shift += 8)
            {
                int back = (background >> shift) & 255, front = (Glass >> shift) & 255;
                int expected = (back * 127 + front * 128 + 127) / 255;
                if (Math.Abs(expected - ((rgb >> shift) & 255)) > 1) return false;
            }
            return true;
        }

        // The reference is checked before and after selection. Only the
        // predicted rounding of the 128/255 blend may vary.
        public static bool Scene(int[] pixels, bool layers)
        {
            if (pixels.Length != Width * Height) return false;
            for (int y = 0; y < Height; y++)
                for (int x = 0; x < Width; x++)
                {
                    int rgb = pixels[y * Width + x] & 0xffffff;
                    bool green = layers && x >= 24 && x < 216 && y >= 32 && y < 148;
                    bool tint = layers && x >= 124 && x < 356 && y >= 80 && y < 208;
                    int bg = green ? Front : Back;
                    if (tint ? !MatchesTint(rgb, bg) : rgb != bg) return false;
                }
            return true;
        }

        // Bound the declared raster and avoid allocating on an unknown PNG.
        public static bool ExpectedPng(byte[] data)
        {
            ReadOnlySpan<byte> signature = stackalloc byte[] {
                137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82
            };
            return data.Length >= 45 && data.Length <= 1024 * 1024 &&
                   data.AsSpan(0, 16).SequenceEqual(signature) &&
                   BinaryPrimitives.ReadUInt32BigEndian(data.AsSpan(16, 4)) == Width &&
                   BinaryPrimitives.ReadUInt32BigEndian(data.AsSpan(20, 4)) == Height &&
                   data[24] == 8 && (data[25] == 2 || data[25] == 6) &&
                   data[26] == 0 && data[27] == 0 && data[28] <= 1;
        }

        public static void Compare(int[] reference, int[] png, byte[] dib)
        {
            const int body = Width * Height * 4;
            if (reference.Length != Width * Height || png.Length != reference.Length ||
                dib.Length < 124 + body || dib.Length > 124 + body + 64 ||
                BitConverter.ToUInt32(dib, 0) != 124 || BitConverter.ToInt32(dib, 4) != Width ||
                BitConverter.ToInt32(dib, 8) != -Height || BitConverter.ToUInt32(dib, 12) != 0x00200001 ||
                BitConverter.ToUInt32(dib, 16) != 3 || BitConverter.ToUInt32(dib, 20) != body ||
                BitConverter.ToUInt32(dib, 40) != 0xff0000 || BitConverter.ToUInt32(dib, 44) != 0xff00 ||
                BitConverter.ToUInt32(dib, 48) != 0xff || BitConverter.ToUInt32(dib, 52) != 0xff000000 ||
                BitConverter.ToUInt32(dib, 56) != 0x73524742)
                throw new InvalidOperationException("invalid image header");
            for (int index = 0; index < png.Length; ++index)
            {
                int expected = reference[index] | unchecked((int)0xff000000);
                if (expected != png[index] || expected != BitConverter.ToInt32(dib, 124 + index * 4))
                    throw new InvalidOperationException("unexpected pixel");
            }
        }
    }
}
