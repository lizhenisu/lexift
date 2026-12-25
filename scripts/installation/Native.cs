using System;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace Lexift.Installation
{
    public static partial class Native
    {
        const uint DirectoryFlag = 0x10, Reparse = 0x400, Missing = 0xffffffff;
        const uint OpenReparse = 0x200000, BackupSemantics = 0x02000000;
        const uint ReadAttributes = 0x80, ShareAll = 7, OpenExisting = 3;
        [StructLayout(LayoutKind.Sequential)]
        struct FileInfo
        {
            public uint Attributes, CreatedLow, CreatedHigh, AccessLow, AccessHigh, WrittenLow, WrittenHigh;
            public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
        }
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern uint GetFileAttributesW(string name);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr security,
            uint creation, uint flags, IntPtr template);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool GetFileInformationByHandle(SafeFileHandle file, out FileInfo data);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern bool SetFileInformationByHandle(SafeFileHandle file, int kind, ref byte info, uint bytes);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)]
        static extern int GetClassNameW(IntPtr hwnd, StringBuilder name, int capacity);
        [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
        static extern IntPtr LoadLibraryExW(string name, IntPtr file, uint flags);
        [DllImport("kernel32.dll", ExactSpelling=true, SetLastError=true)]
        static extern IntPtr FindResourceW(IntPtr image, IntPtr name, IntPtr type);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern uint SizeofResource(IntPtr image, IntPtr resource);
        [DllImport("kernel32.dll", SetLastError=true)]
        static extern IntPtr LoadResource(IntPtr image, IntPtr resource);
        [DllImport("kernel32.dll")] static extern IntPtr LockResource(IntPtr resource);
        [DllImport("kernel32.dll")] static extern bool FreeLibrary(IntPtr image);

        static FileInfo Details(SafeFileHandle file, bool directory)
        {
            if (file.IsInvalid || !GetFileInformationByHandle(file, out var info))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            if ((info.Attributes & Reparse) != 0 || ((info.Attributes & DirectoryFlag) != 0) != directory ||
                (!directory && info.Links != 1) || (info.IndexHigh == 0 && info.IndexLow == 0))
                throw new IOException("ambiguous object");
            return info;
        }

        static string Id(FileInfo info) =>
            $"{info.Volume:X8}-{info.IndexHigh:X8}{info.IndexLow:X8}-{info.CreatedHigh:X8}{info.CreatedLow:X8}";

        // Reject device and UNC paths, ADS, dot segments, aliases with trailing
        // dots or spaces, every reparse component and multiply linked files.
        // Return an empty identity for confirmed absence only. Access errors fail.
        public static string Inspect(string path, bool directory)
        {
            if (String.IsNullOrEmpty(path) || path.Length < 4 || path[1] != ':' || path[2] != '\\' ||
                !Path.IsPathFullyQualified(path) || Path.GetFullPath(path) != path ||
                path.IndexOf(':', 2) >= 0 || path.IndexOf('/') >= 0)
                throw new IOException("noncanonical path");
            var parts = path.Substring(3).Split('\\');
            var current = path.Substring(0, 3);
            foreach (string part in parts)
                if (part.Length == 0 || part.EndsWith('.') || part.EndsWith(' ') ||
                    part.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                    throw new IOException("invalid component");
            for (int i = 0; i < parts.Length; ++i)
            {
                current = Path.Combine(current, parts[i]);
                uint attrs = GetFileAttributesW(current);
                if (attrs == Missing)
                {
                    int code = Marshal.GetLastWin32Error();
                    if (code == 2 || code == 3) return "";
                    throw new Win32Exception(code);
                }
                bool wantDirectory = i != parts.Length - 1 || directory;
                if ((attrs & Reparse) != 0 || ((attrs & DirectoryFlag) != 0) != wantDirectory)
                    throw new IOException("unexpected object");
            }
            using var file = CreateFileW(path, ReadAttributes, ShareAll, IntPtr.Zero, OpenExisting,
                BackupSemantics | OpenReparse, IntPtr.Zero);
            return Id(Details(file, directory));
        }

        public static string Hash(string path)
        {
            string id = Inspect(path, false);
            if (id == "") throw new IOException("missing file");
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            if (Id(Details(stream.SafeFileHandle, false)) != id) throw new IOException("file changed");
            return Convert.ToHexString(SHA256.HashData(stream));
        }

        public static string FileIdentity(SafeFileHandle file) => Id(Details(file, false));

        // Cross-check the packaged resource with the Windows loader, without
        // resolving imports or executing the submitted binary. Keep the file
        // pinned and verify that this is the same image as the setup payload.
        public static string ManifestDigest(string path, string expected)
        {
            string id = Inspect(path, false);
            if (id == "") throw new IOException("missing payload");
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            if (Id(Details(stream.SafeFileHandle, false)) != id ||
                Convert.ToHexString(SHA256.HashData(stream)) != expected)
                throw new IOException("unexpected payload");
            const uint AsImageResource = 0x20, AsDataFileExclusive = 0x40;
            var image = LoadLibraryExW(path, IntPtr.Zero, AsImageResource | AsDataFileExclusive);
            if (image == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
            try {
                // CREATEPROCESS_MANIFEST_RESOURCE_ID, RT_MANIFEST.
                var item = FindResourceW(image, (IntPtr)1, (IntPtr)24);
                if (item == IntPtr.Zero) throw new IOException("missing application manifest");
                uint size = SizeofResource(image, item);
                if (size == 0 || size > 16384) throw new IOException("invalid manifest size");
                var handle = LoadResource(image, item);
                if (handle == IntPtr.Zero) throw new IOException("invalid manifest resource");
                var data = LockResource(handle);
                if (data == IntPtr.Zero || Inspect(path, false) != id)
                    throw new IOException("manifest changed");
                byte[] bytes = new byte[size];
                Marshal.Copy(data, bytes, 0, bytes.Length);
                return Convert.ToHexString(SHA256.HashData(bytes));
            } finally {
                if (!FreeLibrary(image)) throw new IOException("manifest mapping not released");
            }
        }

        public static string Metadata(string path)
        {
            string id = Inspect(path, false);
            if (id == "") return "";
            using var file = CreateFileW(path, ReadAttributes, ShareAll, IntPtr.Zero,
                OpenExisting, OpenReparse, IntPtr.Zero);
            var info = Details(file, false);
            if (Id(info) != id) throw new IOException("object changed");
            return $"{id}-{info.SizeHigh:X8}{info.SizeLow:X8}-{info.WrittenHigh:X8}{info.WrittenLow:X8}";
        }

        private static void Retire(SafeFileHandle handle)
        {
            // FileDispositionInfo has no recursive deletion mode.
            byte delete = 1; // FILE_DISPOSITION_INFO.DeleteFile is a BOOLEAN.
            if (!SetFileInformationByHandle(handle, 4, ref delete, sizeof(byte)))
                throw new Win32Exception(Marshal.GetLastWin32Error());
        }

        // Extended suite only. Never accept a caller-provided path for the
        // foreign-directory test or retire any existing installation data.
        public static string MoveFixture(string token, bool occupied)
        {
            if (!System.Text.RegularExpressions.Regex.IsMatch(token, @"\A[0-9a-f]{32}\z"))
                throw new IOException("bad fixture id");
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData,
                Environment.SpecialFolderOption.DoNotVerify);
            return Path.Combine(local, "Programs", (occupied ? "冲突 验证 " : "迁移 验证 ") + token, "Lexift Next");
        }

        static SafeFileHandle PinOwnedDirectory(string path, string identity, bool remove)
        {
            if (String.IsNullOrEmpty(identity) || Inspect(path, true) != identity)
                throw new IOException("unknown directory");
            var handle = CreateFileW(path, ReadAttributes | (remove ? 0x10000u : 0u), 3, IntPtr.Zero,
                OpenExisting, BackupSemantics | OpenReparse, IntPtr.Zero);
            try
            {
                if (Id(Details(handle, true)) != identity) throw new IOException("directory changed");
                return handle;
            }
            catch { handle.Dispose(); throw; }
        }

        public static void RetireMoveFixtures(string token, string programsId, string occupiedParentId,
            string occupiedId, string markerId, string emptyParentId)
        {
            string blocked = MoveFixture(token, true);
            string occupiedParent = Path.GetDirectoryName(blocked);
            string emptyParent = Path.GetDirectoryName(MoveFixture(token, false));
            string marker = Path.Combine(blocked, "Lexift-test-" + token + ".txt");
            using var programs = PinOwnedDirectory(Path.GetDirectoryName(occupiedParent), programsId, false);
            using var source = PinOwnedDirectory(occupiedParent, occupiedParentId, true);
            using var destination = PinOwnedDirectory(emptyParent, emptyParentId, true);
            bool Exact(string directory, params string[] paths) =>
                Directory.GetFileSystemEntries(directory).SequenceEqual(paths);
            using (var leaf = PinOwnedDirectory(blocked, occupiedId, true))
            {
                if (!Exact(emptyParent) || !Exact(occupiedParent, blocked) || !Exact(blocked, marker) ||
                    String.IsNullOrEmpty(markerId) || Inspect(marker, false) != markerId)
                    throw new IOException("unknown migration entries retained");
                using var file = CreateFileW(marker, 0x80010000, 0, IntPtr.Zero, OpenExisting, OpenReparse, IntPtr.Zero);
                if (FileIdentity(file) != markerId) throw new IOException("unexpected marker");
                using var input = new FileStream(file, FileAccess.Read);
                var expected = Encoding.UTF8.GetBytes("Owned installation fixture " + token);
                if (input.Length != expected.Length ||
                    !SHA256.HashData(input).SequenceEqual(SHA256.HashData(expected)) ||
                    !Exact(blocked, marker) || !Exact(occupiedParent, blocked) || !Exact(emptyParent))
                    throw new IOException("migration fixtures changed");
                Retire(file);
                input.Dispose();
                if (!Exact(blocked)) throw new IOException("unexpected file retained");
                Retire(leaf);
            }
            if (!Exact(occupiedParent) || !Exact(emptyParent)) throw new IOException("nonempty parents retained");
            Retire(source);
            Retire(destination);
        }

        public static void RemoveTestFiles(string directory, string expectedDirectory, string[] names,
            string[] identities, string[] hashes)
        {
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData,
                Environment.SpecialFolderOption.DoNotVerify);
            bool data = directory == Path.Combine(local, "LexiftNext") &&
                names.SequenceEqual(new[] { "config.toml", "recent.sqlite3" });
            bool sentinel = directory == Path.Combine(local, "Programs", "Lexift Next") &&
                names.Length == 1 && System.Text.RegularExpressions.Regex.IsMatch(names[0],
                    @"^Lexift-test-[0-9a-f]{32}\.txt$");
            if ((!data && !sentinel) || String.IsNullOrEmpty(expectedDirectory) ||
                names.Length != identities.Length || names.Length != hashes.Length ||
                Inspect(directory, true) != expectedDirectory) throw new IOException("unknown directory");

            using var parent = CreateFileW(directory, 0x10000 | ReadAttributes, 3, IntPtr.Zero,
                OpenExisting, BackupSemantics | OpenReparse, IntPtr.Zero);
            if (Id(Details(parent, true)) != expectedDirectory) throw new IOException("directory changed");
            var paths = names.Select(name => Path.Combine(directory, name)).OrderBy(p => p, StringComparer.Ordinal);
            bool ExactSet() => System.IO.Directory.GetFileSystemEntries(directory)
                .OrderBy(p => p, StringComparer.Ordinal).SequenceEqual(paths);
            if (!ExactSet()) throw new IOException("unrecognized entries retained");
            var streams = new FileStream[names.Length];
            try
            {
                for (int i = 0; i < names.Length; ++i)
                {
                    string path = Path.Combine(directory, names[i]);
                    var handle = CreateFileW(path, 0x80010000 /* GENERIC_READ | DELETE */, 0,
                        IntPtr.Zero, OpenExisting, OpenReparse, IntPtr.Zero);
                    try { streams[i] = new FileStream(handle, FileAccess.Read); }
                    catch { handle.Dispose(); throw; }
                    if (Id(Details(handle, false)) != identities[i] ||
                        Convert.ToHexString(SHA256.HashData(streams[i])) != hashes[i])
                        throw new IOException("file changed");
                }
                // Never close a checked handle and then delete by path.
                if (!ExactSet()) throw new IOException("new entries retained");
                foreach (var stream in streams) Retire(stream.SafeFileHandle);
            }
            finally { foreach (var stream in streams) stream?.Dispose(); }
            if (System.IO.Directory.GetFileSystemEntries(directory).Length != 0)
                throw new IOException("nonempty directory retained");
            Retire(parent);
        }

        public static void MenuFor(int pid, IntPtr host, IntPtr settings)
        {
            uint tid = GetWindowThreadProcessId(host, out uint owner);
            var name = new StringBuilder(96);
            if (pid <= 0 || pid != owner || tid == 0 || GetClassNameW(host, name, name.Capacity) == 0 ||
                name.ToString() != "LexiftNext.Shell." + tid || settings != GetForegroundWindow() ||
                GetWindowThreadProcessId(settings, out owner) == 0 || pid != owner)
                throw new InvalidOperationException("unexpected menu owner");
            // Version-4 tray icon #1, WM_CONTEXTMENU. This never asks the
            // app to open its command panel or send input to Explorer.
            if (!PostMessageW(host, 0x8003, IntPtr.Zero, (IntPtr)0x1007b))
                throw new InvalidOperationException("menu activation failed");
        }
    }
}
