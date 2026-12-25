using System;
using System.IO;
using System.Linq;
using System.Text;

namespace Lexift.Installation
{
    // Compiled only by the offline test. Never call NSIS or a real package.
    public static class PublicationChecks
    {
        const string Name = "Lexift-Next-0.1.0-alpha.9-windows-x86_64-setup.exe";
        static readonly string[] Parts = { ".json", ".sha256", ".source.json", "" };

        static void Require(bool ok)
        {
            if (!ok) throw new IOException("Unexpected bundle state");
        }

        static void Trial(string root, string key, int conflict = -1, int race = -1,
            int fault = -1, int mismatch = -1)
        {
            string folder = Path.Combine(root, key);
            Require(Native.Inspect(folder, true) == "");
            string source = Path.Combine(folder, "current");
            string dest = Path.Combine(folder, "dist");
            Directory.CreateDirectory(source);
            Directory.CreateDirectory(dest);
            string Original(int i) => Path.Combine(source, Name + Parts[i]);
            string Published(int i) => Path.Combine(dest, Name + Parts[i]);
            string[] hashes = new string[Parts.Length];
            for (int i = 0; i < Parts.Length; i++) {
                File.WriteAllText(Original(i), "controlled setup part " + i, Encoding.ASCII);
                hashes[i] = Native.Hash(Original(i));
            }
            if (conflict >= 0) File.WriteAllText(Published(conflict), "other");
            var expected = hashes.ToArray();
            if (mismatch >= 0) expected[mismatch] = new string('A', 64);
            bool rejected = false;
            int progress = 0;
            bool positive = conflict < 0 && race < 0 && fault < 0 && mismatch < 0;
            try {
                if (positive || mismatch >= 0 || conflict >= 0)
                    Native.PublishSetup(source, dest, Name, expected);
                else
                    Native.PublishParts(source, dest, Name, expected, (count) => {
                        progress = count;
                        Require(File.Exists(Published(3)) == (count == 4));
                        if (fault == count) throw new IOException("synthetic interruption");
                        if (race == count) File.WriteAllText(Published(count), "other");
                    });
            } catch (IOException) { rejected = true; }
              catch (System.ComponentModel.Win32Exception) { rejected = true; }
            Require(rejected == !positive);
            if (fault > 0) Require(progress == fault);
            if (race > 0) Require(progress == race);
            for (int i = 0; i < Parts.Length; i++) {
                Require(Native.Hash(Original(i)) == hashes[i]);
                if (positive) Require(Native.Hash(Published(i)) == hashes[i]);
                else if (i == conflict || i == race) Require(File.ReadAllText(Published(i)) == "other");
                else Require(Native.Inspect(Published(i), false) == "");
            }
            if (race > 0 || fault > 0) {
                var stage = Directory.GetDirectories(folder, "publish-*").Single();
                for (int i = 0; i < Parts.Length; i++)
                    Require(Native.Hash(Path.Combine(stage, Name + Parts[i])) == hashes[i]);
            }
        }

        public static int Run(string folder)
        {
            Require(Native.Inspect(folder, true) != "");
            Trial(folder, "complete");
            for (int i = 0; i < Parts.Length; i++) {
                Trial(folder, "existing-" + i, conflict: i);
                Trial(folder, "wrong-" + i, mismatch: i);
                Trial(folder, "interrupted-" + (i + 1), fault: i + 1);
                if (i > 0) Trial(folder, "late-" + i, race: i);
            }
            return 4 * Parts.Length;
        }
    }
}
