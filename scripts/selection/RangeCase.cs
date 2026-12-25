using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Globalization;
using System.Runtime.InteropServices;

namespace Lexift.SelectionTests
{
    // Deliberately independent of UI Automation. Ask the editor that paints
    // the characters where the first and last selected glyphs actually are.
    public sealed partial class Source
    {
        public sealed class RangeCase : IDisposable
        {
            [StructLayout(LayoutKind.Sequential)]
            struct Point { public int X, Y; }
            [StructLayout(LayoutKind.Sequential)]
            struct Bounds { public int X, Y, Right, Bottom; }
            [DllImport("user32.dll", EntryPoint="SendMessageW", ExactSpelling=true)]
            static extern IntPtr Position(IntPtr h, uint msg, ref Point p, IntPtr index);
            [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref Point p);
            [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Bounds rect);
            [DllImport("user32.dll")] static extern int GetDpiForWindow(IntPtr h);
            [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
            static extern IntPtr LoadLibraryExW(string name, IntPtr file, uint flags);
            [DllImport("kernel32.dll")] static extern bool FreeLibrary(IntPtr h);
            [DllImport("gdi32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
            static extern IntPtr CreateFontW(int height, int width, int esc, int angle, int weight,
                uint italic, uint underline, uint strike, uint charset, uint output, uint clip,
                uint quality, uint pitch, string face);
            [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);

            [DllImport("kernel32.dll", CharSet=CharSet.Ansi, ExactSpelling=true)]
            static extern IntPtr GetProcAddress(IntPtr module, string name);
            [UnmanagedFunctionPointer(CallingConvention.StdCall)]
            delegate int Spans(IntPtr window, int create, int a, int b, int c, int d);

            readonly Source host;
            readonly WindowProc route;
            readonly bool rich;
            readonly int dpi;
            readonly int fontPixels;
            readonly int first;
            readonly int end;
            readonly int primaryEnd;
            readonly Spans spans;
            IntPtr controller;
            readonly string[] lines;
            readonly int newline;
            readonly bool negative;
            IntPtr module, font, prior;
            int forbidden;

            public RangeCase(Source host, int dpi, bool rich, string scenario, string id, string helper)
            {
                this.host = host;
                this.rich = rich;
                this.dpi = dpi;
                route = Guard;
                if (host.edit != IntPtr.Zero || GetDpiForWindow(host.Root) != dpi ||
                    (dpi != 96 && dpi != 120) || !Guid.TryParseExact(id, "N", out _))
                    throw new InvalidOperationException("test owner");
                string intro = "Prefix ";
                bool islands = scenario == "islands";
                if (islands != !string.IsNullOrEmpty(helper) || (islands && !rich))
                    throw new InvalidOperationException("controller mode");
                lines = scenario switch {
                    "islands" => new[] { "First 测试 84", "Final 97" },
                    "single" => new[] { "First 测试 β🚀 86" },
                    "multi" or "reverse" or "readonly" => new[] { "First 测试 84", "Second β 32", "Final 97" },
                    "password" or "empty" => new[] { "Controlled 21" },
                    _ => throw new InvalidOperationException("unknown range")
                };
                negative = scenario == "empty" || scenario == "password";
                string br = rich ? "\r" : "\r\n";
                string separator = islands ? " stop\rUnselected 15\rstart " : br;
                newline = separator.Length;
                string value = string.Join(separator, lines);
                first = intro.Length;
                end = first + (scenario == "empty" ? 0 : value.Length);
                primaryEnd = islands ? first + lines[0].Length : end;
                fontPixels = 20 * dpi / 96;
                try {
                    if (rich) {
                        module = LoadLibraryExW("msftedit.dll", IntPtr.Zero, 0x800);
                        if (module == IntPtr.Zero) throw new Win32Exception();
                    }
                    if (host.other != IntPtr.Zero) {
                        if (!DestroyWindow(host.other)) throw new InvalidOperationException("edit overlap");
                        host.other = IntPtr.Zero;
                    }
                    if (!SetWindowTextW(host.Root, "Lexift controlled range " + id))
                        throw new Win32Exception();
                    uint style = 0x50800100u | (scenario == "password" ? 0xa0u : 0x84u);
                    if (scenario == "readonly") style |= 0x800;
                    host.edit = CreateWindowExW(0, rich ? "RICHEDIT50W" : "EDIT", "", style, 12, 12,
                        500 * dpi / 96, 130 * dpi / 96, host.Root, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
                    if (host.edit == IntPtr.Zero || GetDpiForWindow(host.edit) != dpi)
                        throw new InvalidOperationException("editor dpi");
                    prior = SetWindowLongPtrW(host.edit, -4, route);
                    if (prior == IntPtr.Zero) throw new Win32Exception();
                    font = CreateFontW(-fontPixels, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, "Segoe UI");
                    if (font == IntPtr.Zero) throw new Win32Exception();
                    SendMessageW(host.edit, 0x30, font, (IntPtr)1);
                    if (!SetWindowTextW(host.edit, intro + value + " Suffix")) throw new Win32Exception();
                    if (GetForegroundWindow() != host.Root && !SetForegroundWindow(host.Root))
                        throw new InvalidOperationException("activate");
                    SetFocus(host.edit);
                    bool reverse = scenario == "reverse";
                    SendMessageW(host.edit, 0xb1, (IntPtr)(reverse ? primaryEnd : first), (IntPtr)(reverse ? first : primaryEnd));
                    if (islands) {
                        if (!System.IO.Path.IsPathFullyQualified(helper)) throw new InvalidOperationException("controller path");
                        controller = LoadLibraryExW(helper, IntPtr.Zero, 0x800);
                        if (controller == IntPtr.Zero) throw new Win32Exception();
                        var function = GetProcAddress(controller, "ConfirmRanges");
                        if (function == IntPtr.Zero) throw new Win32Exception();
                        spans = Marshal.GetDelegateForFunctionPointer<Spans>(function);
                        if (spans(host.edit, 1, first, primaryEnd, primaryEnd + newline, end) == 0)
                            throw new InvalidOperationException("could not select two ranges");
                    }
                    Verify();
                } catch {
                    Dispose();
                    throw;
                }
            }

            IntPtr Guard(IntPtr h, uint msg, IntPtr w, IntPtr l)
            {
                if ((msg >= 0x300 && msg <= 0x304) || msg == 0x100 || msg == 0x102 || msg == 0x104) {
                    forbidden++;
                    return IntPtr.Zero;
                }
                return CallWindowProcW(prior, h, msg, w, l);
            }

            public void Verify()
            {
                host.Pump();
                long range = SendMessageW(host.edit, 0xb0, IntPtr.Zero, IntPtr.Zero).ToInt64();
                if (spans != null && spans(host.edit, 0, first, primaryEnd, primaryEnd + newline, end) == 0)
                    throw new InvalidOperationException("non-adjacent selection changed");
                if ((range & 0xffff) != first || (range >> 16 & 0xffff) != primaryEnd)
                    throw new InvalidOperationException("selection changed");
                if (GetFocus() != host.edit || GetForegroundWindow() != host.Root || forbidden != 0)
                    throw new InvalidOperationException("focus or input changed");
            }

            Point Locate(int index)
            {
                var p = new Point { X = -1, Y = -1 };
                if (rich) Position(host.edit, 0x426, ref p, (IntPtr)index);
                else {
                    long packed = SendMessageW(host.edit, 0xd6, (IntPtr)index, IntPtr.Zero).ToInt64();
                    p.X = (short)(packed & 0xffff);
                    p.Y = (short)((packed >> 16) & 0xffff);
                }
                if (p.X < 0 || p.Y < 0 || !ClientToScreen(host.edit, ref p))
                    throw new InvalidOperationException("character unavailable");
                return p;
            }

            void Add(List<int> points, int index)
            {
                var start = Locate(index);
                var next = Locate(index + 1);
                if (next.Y != start.Y || next.X <= start.X)
                    throw new InvalidOperationException("bad glyph boundary");
                points.Add(start.X + (next.X - start.X) / 2);
                points.Add(start.Y + fontPixels / 2);
            }

            // Sent through the private stdin pipe only. Last two probes
            // belong to the unselected prefix and suffix.
            public string Plan()
            {
                Verify();
                var p = new Point();
                if (!GetClientRect(host.edit, out var client) || !ClientToScreen(host.edit, ref p))
                    throw new InvalidOperationException("client geometry");
                var marks = new List<int> { p.X, p.Y, client.Right, client.Bottom };
                if (!negative) {
                    int offset = first;
                    foreach (var line in lines) {
                        Add(marks, offset);
                        Add(marks, offset + line.Length - 1);
                        offset += line.Length + newline;
                    }
                    if (spans != null) {
                        Add(marks, primaryEnd + 2);
                        Add(marks, primaryEnd + 9);
                        Add(marks, primaryEnd + newline - 3);
                    }
                    Add(marks, 1);
                    Add(marks, end + 2);
                }
                return string.Join(" ", marks.ConvertAll(n => n.ToString(CultureInfo.InvariantCulture)));
            }

            public void Dispose()
            {
                if (host.edit != IntPtr.Zero) {
                    if (!DestroyWindow(host.edit)) throw new InvalidOperationException("editor retirement");
                    host.edit = IntPtr.Zero;
                }
                GC.KeepAlive(route);
                if (controller != IntPtr.Zero && !FreeLibrary(controller)) throw new InvalidOperationException("controller release");
                controller = IntPtr.Zero;
                if (font != IntPtr.Zero && !DeleteObject(font)) throw new InvalidOperationException("font release");
                font = IntPtr.Zero;
                if (module != IntPtr.Zero && !FreeLibrary(module)) throw new InvalidOperationException("rich edit release");
                module = IntPtr.Zero;
            }
        }
    }
}
