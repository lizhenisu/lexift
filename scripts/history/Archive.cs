using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Lexift.Installation;
using Microsoft.Win32.SafeHandles;

namespace Lexift.HistoryTests
{
    public static class Archive
    {
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        static extern SafeFileHandle CreateFileW(string path, uint access, uint share, IntPtr security,
            uint creation, uint flags, IntPtr template);

        // Alter only the current run's known file object. Re-check under
        // a read-data handle that denies renaming, including on cleanup.
        public static void ChangeReadOnly(string profile, string directoryId, string fileId, bool value)
        {
            string path = Path.Combine(profile, "history", "clipboard-history.dat");
            string relative = Path.GetRelativePath(Path.GetFullPath("target"), profile);
            const string fixture = @"\A(?:m3\\profiles\\h(?:en|zh)(?:96|120)-[0-9a-f]{32}|m11\\history\\checks\\\d{8}T\d{6}\.\d{7}Z)\z";
            if (!Regex.IsMatch(relative, fixture, RegexOptions.CultureInvariant) ||
                String.IsNullOrEmpty(directoryId) || String.IsNullOrEmpty(fileId) ||
                Native.Inspect(profile, true) != directoryId || Native.Inspect(path, false) != fileId)
                throw new IOException("unverified history sample");
            using var file = CreateFileW(path, 0x181, 1, IntPtr.Zero, 3, 0x00200000, IntPtr.Zero);
            if (file.IsInvalid || Native.FileIdentity(file) != fileId)
                throw new IOException("history archive changed");
            var attributes = File.GetAttributes(file);
            if (attributes.HasFlag(FileAttributes.ReadOnly) == value)
                throw new IOException("unexpected starting attribute");
            File.SetAttributes(file, value ? attributes | FileAttributes.ReadOnly : attributes & ~FileAttributes.ReadOnly);
            if (File.GetAttributes(file).HasFlag(FileAttributes.ReadOnly) != value)
                throw new IOException("archive attribute failed");
        }
    }
}
