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
        [StructLayout(LayoutKind.Sequential)] struct Location { public int X,Y; }
        [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Location pointer);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();

        // A PDF viewer can host a separate Chromium renderer child. Only
        // the test app's own, visible renderer under the verified point
        // can accept this gesture. Never bind to an arbitrary hit HWND.
        public static IntPtr PageAt(int child, IntPtr root, int x, int y) {
            var target = WindowFromPoint(new Location { X=x, Y=y });
            if (target == IntPtr.Zero || root != GetForegroundWindow() ||
                GetWindowThreadProcessId(root, out uint parent) == 0 || parent != child ||
                GetWindowThreadProcessId(target, out uint owner) == 0 || owner != child ||
                !IsWindowVisible(target) || GetAncestor(target,2) != root)
                throw new InvalidOperationException("unowned PDF card");
            var kind = new StringBuilder(96);
            if (GetClassNameW(target,kind,kind.Capacity) <= 0 ||
                !(kind.ToString() == "Chrome_RenderWidgetHostHWND" ||
                  target == root && kind.ToString().StartsWith("Chrome_WidgetWin_", StringComparison.Ordinal)))
                throw new InvalidOperationException("unverified PDF renderer");
            return target;
        }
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
