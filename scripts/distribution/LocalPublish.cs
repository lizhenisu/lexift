using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using Microsoft.Win32.SafeHandles;

namespace Lexift.Installation
{
    // Loaded by the local packager only. NSIS and the installed app do not
    // load this assembly. Reuse the identity and single-link checks.
    public static partial class Native
    {
        const uint WriteNew = 1, DataAccess = 0xc0010000; // GENERIC_READ | GENERIC_WRITE | DELETE
        static readonly string[] BundleParts = { ".json", ".sha256", ".source.json", "" };

        static void MoveNew(SafeFileHandle handle, string path)
        {
            // x64 FILE_RENAME_INFO, absolute destination, no replacement.
            // sizeof(BOOLEAN + padding + HANDLE + DWORD) before FileName is 20.
            byte[] name = Encoding.Unicode.GetBytes(path);
            byte[] buffer = new byte[checked(24 + name.Length)];
            BitConverter.TryWriteBytes(buffer.AsSpan(16, 4), name.Length);
            name.CopyTo(buffer, 20);
            if (!SetFileInformationByHandle(handle, 3, ref buffer[0], (uint)buffer.Length))
                throw new Win32Exception(Marshal.GetLastWin32Error());
        }

        static void StageFile(string source, string stage, string expected, List<FileStream> pinned)
        {
            string identity = Inspect(source, false);
            if (identity == "" || !Regex.IsMatch(expected, @"\A[0-9A-F]{64}\z"))
                throw new IOException("Missing or unverified setup part");
            using var input = new FileStream(source, FileMode.Open, FileAccess.Read, FileShare.Read);
            if (FileIdentity(input.SafeFileHandle) != identity || input.Length <= 0 || input.Length > (128L << 20))
                throw new IOException("Ambiguous setup source");
            var raw = CreateFileW(stage, DataAccess, 1, IntPtr.Zero, WriteNew, OpenReparse, IntPtr.Zero);
            if (raw.IsInvalid) {
                int error = Marshal.GetLastWin32Error();
                raw.Dispose();
                throw new Win32Exception(error);
            }
            FileStream output;
            try { output = new FileStream(raw, FileAccess.ReadWrite); }
            catch { raw.Dispose(); throw; }
            pinned.Add(output);
            if (FileIdentity(raw) != Inspect(stage, false))
                throw new IOException("Staged file changed");
            input.CopyTo(output);
            output.Flush(true);
            output.Position = 0;
            if (Convert.ToHexString(SHA256.HashData(output)) != expected)
                throw new IOException("Staged file hash mismatch");
        }

        public static void PublishSetup(string source, string target, string name, string[] digests)
        {
            PublishParts(source, target, name, digests, null);
        }

        // A separate test assembly can inject a competing file between moves.
        internal static void PublishParts(string source, string target, string name, string[] digests,
            Action<int> afterMove)
        {
            if (IntPtr.Size != 8 || digests.Length != BundleParts.Length ||
                !Regex.IsMatch(name, @"\ALexift-Next-[0-9]+\.[0-9]+\.[0-9]+(?:-(?:alpha|beta|rc)\.[0-9]+)?-windows-x86_64-setup\.exe\z") ||
                Path.GetFileName(source) != "current" || Path.GetFileName(target) != "dist" ||
                !String.Equals(Path.GetPathRoot(source), Path.GetPathRoot(target), StringComparison.OrdinalIgnoreCase))
                throw new IOException("Invalid publication scope");
            using var buildPin = PinOwnedDirectory(source, Inspect(source, true), false);
            var distId = Inspect(target, true);
            if (distId == "") {
                Directory.CreateDirectory(target);
                distId = Inspect(target, true);
            }
            using var distPin = PinOwnedDirectory(target, distId, false);
            foreach (string suffix in BundleParts)
                if (Inspect(Path.Combine(target, name + suffix), false) != "")
                    throw new IOException("Local distribution name already occupied");
            var stage = Path.Combine(Path.GetDirectoryName(source), "publish-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(stage);
            using var stagePin = PinOwnedDirectory(stage, Inspect(stage, true), false);
            var pinned = new List<FileStream>(BundleParts.Length);
            int placed = 0;
            try {
                foreach (string suffix in BundleParts) {
                    var part = name + suffix;
                    StageFile(Path.Combine(source, part), Path.Combine(stage, part), digests[pinned.Count], pinned);
                }
                // The setup executable is the last visible entry. Keep all
                // handles through publication and every ordinary-error rollback.
                while (placed < pinned.Count) {
                    string dest = Path.Combine(target, name + BundleParts[placed]);
                    SafeFileHandle h = pinned[placed].SafeFileHandle;
                    string owned = FileIdentity(h);
                    MoveNew(h, dest);
                    ++placed;
                    if (Inspect(dest, false) != owned) throw new IOException("Publication identity changed");
                    afterMove?.Invoke(placed);
                }
            } catch (Exception failure) {
                var errors = new List<Exception> { failure };
                while (placed > 0) {
                    --placed;
                    try {
                        var h = pinned[placed].SafeFileHandle;
                        var path = Path.Combine(stage, name + BundleParts[placed]);
                        if (FileIdentity(h) != Inspect(Path.Combine(target, name + BundleParts[placed]), false))
                            throw new IOException("Cannot roll back changed identity");
                        MoveNew(h, path);
                        if (FileIdentity(h) != Inspect(path, false))
                            throw new IOException("Rollback identity changed");
                    } catch (Exception ex) { errors.Add(ex); }
                }
                if (errors.Count != 1) throw new AggregateException("Incomplete publication rollback", errors);
                throw;
            } finally {
                foreach (FileStream file in pinned) file.Dispose();
            }
        }
    }
}
