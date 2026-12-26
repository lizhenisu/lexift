// Only used by the disposable Windows console. No clipboard opening,
// reading, emptying, writing or content logging.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

namespace Lexift.Coexist {
    public static class GuestNotepad {
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern int GetPackageFamilyName(SafeProcessHandle process, ref uint capacity, StringBuilder name);
        [DllImport("user32.dll")]
        private static extern uint GetClipboardSequenceNumber();
        [DllImport("user32.dll")]
        private static extern bool IsClipboardFormatAvailable(uint format);

        public static bool Packaged(Process editor) {
            uint capacity = 128;
            var family = new StringBuilder((int)capacity);
            return !editor.HasExited && editor.ProcessName.Equals("notepad", StringComparison.OrdinalIgnoreCase)
                && GetPackageFamilyName(editor.SafeHandle, ref capacity, family) == 0
                && family.ToString().Equals("Microsoft.WindowsNotepad_8wekyb3d8bbwe", StringComparison.Ordinal);
        }

        public static long Signature() {
            uint sequence = GetClipboardSequenceNumber();
            if (sequence == 0) throw new InvalidOperationException("missing clipboard sequence");
            long value = (long)sequence << 3;
            if (IsClipboardFormatAvailable(2)) value |= 1;  // CF_BITMAP
            if (IsClipboardFormatAvailable(8)) value |= 2;  // CF_DIB
            if (IsClipboardFormatAvailable(17)) value |= 4; // CF_DIBV5
            if (GetClipboardSequenceNumber() != sequence) throw new InvalidOperationException("unstable sequence");
            return value;
        }
    }
}
