# Optional diagnostics. Query only the already verified Chrome process and
# its foreground UI thread. Do not instantiate UIA before the app's own read.
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
namespace Lexift.Context {
    public sealed class FocusSample {
        [StructLayout(LayoutKind.Sequential)] struct Info {
            public uint Size, Flags;
            public IntPtr Active, Focus, Capture, Menu, MoveSize, Caret;
            public int L, T, R, B;
        }
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
        [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref Info info);
        [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint flag);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int size);
        public readonly IntPtr Handle;
        public readonly bool Own, Rooted, Visible;
        public readonly string Kind = "none";
        public FocusSample(int child, IntPtr root) {
            uint tid = GetWindowThreadProcessId(root, out uint owner);
            var info = new Info { Size = (uint)Marshal.SizeOf<Info>() };
            if (tid == 0 || owner != child || !GetGUIThreadInfo(tid,ref info))
                throw new InvalidOperationException("controlled source unavailable");
            Handle = info.Focus;
            if (Handle == IntPtr.Zero) return;
            Own = GetWindowThreadProcessId(Handle,out uint pid) != 0 && pid == child;
            Rooted = Own && GetAncestor(Handle,2) == root;
            if (!Rooted) return;
            Visible = IsWindowVisible(Handle);
            var name = new StringBuilder(128);
            GetClassNameW(Handle,name,name.Capacity);
            string value = name.ToString();
            Kind = value == "Chrome_RenderWidgetHostHWND" ? "renderer" :
                value.StartsWith("Chrome_WidgetWin_",StringComparison.Ordinal) ? "widget" : "other";
        }
        public bool Valid(int child, IntPtr root) => Rooted &&
            GetWindowThreadProcessId(Handle,out uint pid) != 0 && pid == child && GetAncestor(Handle,2) == root;
    }
}
'@

function Get-BrowserFocusFlags {
    param([Lexift.Context.FocusSample]$Sample)
    return @{
        present=$Sample.Handle -ne [IntPtr]::Zero; visible=$Sample.Visible
        owned=$Sample.Own; rooted=$Sample.Rooted; class=$Sample.Kind
    }
}
