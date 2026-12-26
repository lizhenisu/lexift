// Used only by the ordinary account in the dedicated disposable guest.
// Only matching NSIS option and finish pages of the bound process are accepted.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;

namespace Lexift.Installation
{
    public static partial class Wizard
    {

        public static IntPtr UninstallWindow(int pid)
        {
            var window = GetForegroundWindow();
            if (!Owned(pid, window) || Class(window) != "#32770" || GetWindow(window, 4) != IntPtr.Zero ||
                !IsWindowEnabled(window) || Button(pid, window, 1) == IntPtr.Zero ||
                !Text(pid, window).Contains("Lexift Next", StringComparison.Ordinal)) return IntPtr.Zero;
            return window;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        static extern uint GetLongPathNameW(string path, System.Text.StringBuilder value, uint capacity);

        // NSIS inherits the temporary directory in 8.3 form on some guests.
        // Expand an existing local path only. Inspect the expanded object and
        // every parent for links before using the file identity or contents.
        public static string ExistingLongName(string path)
        {
            if (path == null || !path.StartsWith(Environment.GetEnvironmentVariable("SystemDrive") + "\\", StringComparison.OrdinalIgnoreCase) ||
                path.IndexOf(':', 2) >= 0 || path.Contains('/') || path.EndsWith('\\'))
                throw new InvalidOperationException("unexpected local path");
            foreach (var piece in path.Substring(3).Split('\\'))
                if (piece.Length == 0 || piece.EndsWith('.') || piece.EndsWith(' ') ||
                    piece.IndexOfAny(System.IO.Path.GetInvalidFileNameChars()) >= 0)
                    throw new InvalidOperationException("unexpected component");
            var result = new System.Text.StringBuilder(1024);
            var count = GetLongPathNameW(path, result, 1024);
            if (count == 0 || count >= 1024) throw new InvalidOperationException("cannot verify temporary path");
            return result.ToString();
        }

        // Option state: -1 if this is not the expected page, 0 unchecked, 1 checked.
        public static int RemovalOption(int pid, IntPtr window, string expectedDirectory, out IntPtr control)
        {
            control = IntPtr.Zero;
            if (window == IntPtr.Zero || UninstallWindow(pid) != window) return -1;
            var primary = Button(pid, window, 1);
            var cancel = Button(pid, window, 2);
            if (cancel == IntPtr.Zero) return -1;
            bool zh = Caption(pid, cancel) == "取消";
            if (!zh && Caption(pid, cancel) != "Cancel") return -1;
            string caption = Caption(pid, primary);
            if (caption != (zh ? "卸载" : "Uninstall") && caption != (zh ? "下一步" : "Next")) return -1;
            bool title = false, destination = false, warning = false;
            foreach (var item in Children(pid, window))
            {
                string kind = Class(item);
                if (kind != "Static" && kind != "Button") continue;
                string label = Text(pid, item);
                if (kind == "Static")
                {
                    title |= label == (zh ? "卸载 Lexift Next" : "Uninstall Lexift Next");
                    warning |= label == (zh ? "移除当前账户中的 Lexift Next 及其快捷方式。默认保留应用数据。" :
                        "Remove Lexift Next and its shortcuts from this account. Your data is kept by default.");
                    destination |= String.Equals(label, expectedDirectory, StringComparison.OrdinalIgnoreCase);
                }
                else if ((GetWindowLongW(item, -16) & 0xf) == 3) // BS_AUTOCHECKBOX
                {
                    if (control != IntPtr.Zero || !IsWindowEnabled(item) ||
                        label != (zh ? "同时删除我的 Lexift Next 数据" : "Also delete my Lexift Next data")) return -1;
                    control = item;
                }
            }
            if (!title || !warning || !destination || control == IntPtr.Zero || UninstallWindow(pid) != window ||
                SendMessageTimeoutW(control, 0xf0 /* BM_GETCHECK */, IntPtr.Zero, IntPtr.Zero,
                    2, 600, out var state) == IntPtr.Zero || state.ToUInt64() > 1) return -1;
            return (int)state.ToUInt64();
        }

        public static void SelectRemoval(int pid, IntPtr window, string path, IntPtr option)
        {
            if (RemovalOption(pid, window, path, out var actual) != 0 || actual != option ||
                !PostMessageW(actual, 245 /* BM_CLICK */, IntPtr.Zero, IntPtr.Zero))
                throw new InvalidOperationException("expected default removal page");
        }

        public static void ConfirmRemoval(int pid, IntPtr window, string path, IntPtr option, bool purge)
        {
            if (RemovalOption(pid, window, path, out var actual) != (purge ? 1 : 0) || actual != option ||
                UninstallWindow(pid) != window ||
                !PostMessageW(Button(pid, window, 1), 245, IntPtr.Zero, IntPtr.Zero))
                throw new InvalidOperationException("removal page changed");
        }

        // Only dismiss a known, single-action failure owned by the bound
        // uninstaller. There is no retry or "continue" path in this test.
        public static bool DismissRemovalFailure(int pid, IntPtr window)
        {
            var warning = GetForegroundWindow();
            if (!Owned(pid, window) || !Owned(pid, warning) || GetWindow(warning, 4) != window ||
                Class(warning) != "#32770" || IsWindowEnabled(window)) return false;
            var button = Button(pid, warning, 1);
            if (button == IntPtr.Zero || Caption(pid, button) is not ("OK" or "确定")) return false;
            int buttons = 0;
            bool expected = false;
            foreach (var child in Children(pid, warning))
            {
                if (Class(child) == "Button") ++buttons;
                if (Class(child) == "Static")
                    expected |= Text(pid, child) is
                        "操作未完成。请检查可用空间、文件权限和快捷方式后重试。" or
                        "The operation could not finish. Check available space, file permissions and shortcuts, then try again.";
            }
            return buttons == 1 && expected && GetForegroundWindow() == warning &&
                button == Button(pid, warning, 1) && PostMessageW(button, 245, IntPtr.Zero, IntPtr.Zero);
        }

        public static bool CloseAbortedRemoval(int pid, IntPtr window)
        {
            if (window == IntPtr.Zero || window != UninstallWindow(pid)) return false;
            var button = Button(pid, window, 1);
            return button != IntPtr.Zero && Caption(pid, button) is ("关闭" or "Close") &&
                Button(pid, window, 2) == IntPtr.Zero && button == Button(pid, window, 1) &&
                PostMessageW(button, 245, IntPtr.Zero, IntPtr.Zero);
        }

        static IntPtr FinishButton(int pid, IntPtr window)
        {
            if (window == IntPtr.Zero || window != UninstallWindow(pid)) return IntPtr.Zero;
            var button = Button(pid, window, 1);
            if (button == IntPtr.Zero || Button(pid, window, 2) != IntPtr.Zero) return IntPtr.Zero;
            // NSIS disables/replaces the action button while swapping pages.
            // Never post a click until the same finish control is stable.
            string caption;
            try { caption = Caption(pid, button); }
            catch (InvalidOperationException) when (!Owned(pid, button) || Button(pid, window, 1) != button)
            {
                return IntPtr.Zero;
            }
            if (caption is not ("完成" or "Finish") || window != UninstallWindow(pid) ||
                button != Button(pid, window, 1)) return IntPtr.Zero;
            return button;
        }

        public static bool FinishReady(int pid, IntPtr window) => FinishButton(pid, window) != IntPtr.Zero;

        public static void FinishRemoval(int pid, IntPtr window)
        {
            var button = FinishButton(pid, window);
            if (button == IntPtr.Zero || button != FinishButton(pid, window) ||
                !PostMessageW(button, 245, IntPtr.Zero, IntPtr.Zero))
                throw new InvalidOperationException("finish page changed");
        }
    }

    // Test-only sharing conflict for scenario F. Never creates or writes
    // a file. A bounded reader holds the third installed file through the
    // first retirement and releases it after a short controlled delay.
    public sealed class BriefReader : IDisposable
    {
        readonly ManualResetEventSlim cancel = new(false);
        readonly Task<int> reader;

        public BriefReader(string directory, string id, string digest, string run)
        {
            var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            var root = Path.Combine(local, "Programs", "Lexift Next");
            if (run.Length != 10 || !Environment.MachineName.Equals("LX" + run, StringComparison.OrdinalIgnoreCase) ||
                Environment.UserName != "LxGuest-" + run || !String.Equals(directory, root, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("unexpected sharing test");
            var program = Path.Combine(root, "lexift-next.exe");
            var license = Path.Combine(root, "LICENSE.txt");
            if (Native.Inspect(license, false) != id || String.IsNullOrEmpty(Native.Inspect(program, false)))
                throw new InvalidOperationException("wrong installed file");
            var stream = File.Open(license, FileMode.Open, FileAccess.Read, FileShare.Read);
            try
            {
                if (Native.FileIdentity(stream.SafeFileHandle) != id ||
                    Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(stream)) != digest)
                    throw new InvalidOperationException("changed sharing target");
                reader = Task.Run(() => Hold(stream, program));
            }
            catch { stream.Dispose(); throw; }
        }

        int Hold(FileStream stream, string program)
        {
            using (stream)
            {
                var timer = System.Diagnostics.Stopwatch.StartNew();
                while (timer.ElapsedMilliseconds < 15000 && !cancel.Wait(4))
                {
                    try { File.GetAttributes(program); }
                    catch (FileNotFoundException)
                    {
                        timer.Restart();
                        if (cancel.Wait(90)) return -1;
                        return checked((int)timer.ElapsedMilliseconds);
                    }
                }
                return -1;
            }
        }

        public int Completed() => reader.GetAwaiter().GetResult();

        public void Dispose()
        {
            cancel.Set();
            try { reader.GetAwaiter().GetResult(); }
            finally { cancel.Dispose(); }
        }
    }
}
