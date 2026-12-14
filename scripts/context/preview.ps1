using namespace Lexift.Appearance
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Runtime.InteropServices

# One real mouse-wheel notch is allowed only over the panel's checked body.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace Lexift.Context {
    public static class Wheel {
        [StructLayout(LayoutKind.Sequential)] struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Explicit,Size=40)] struct Input {
            [FieldOffset(16)] public int Data;
            [FieldOffset(20)] public uint Flags;
        }
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint owner);
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern bool GetCursorPos(out Point p);
        [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
        [DllImport("user32.dll")] static extern uint SendInput(uint n, Input[] data, int bytes);
        public static void Turn(int pid, IntPtr panel, int x, int y, int direction) {
            foreach (int key in new[] { 1, 2, 4, 16, 17, 18, 91, 92 })
                if (GetAsyncKeyState(key)<0) throw new InvalidOperationException("operator input active");
            if (Math.Abs(direction)!=1 || !GetCursorPos(out var p) || p.X!=x || p.Y!=y ||
                GetForegroundWindow()!=panel || WindowFromPoint(p)!=panel ||
                GetWindowThreadProcessId(panel,out var owner)==0 || owner!=pid)
                throw new InvalidOperationException("unexpected wheel target");
            if (SendInput(1,new[] { new Input { Data=direction*120, Flags=0x800 } },Marshal.SizeOf<Input>())!=1)
                throw new InvalidOperationException("wheel input rejected");
        }
    }
}
'@

function Get-BodyFingerprint {
    param([string]$Check, [Rectangle]$Patch)
    # Compare only the opaque body. Caret blinking and the scrollbar lie
    # outside the patch. Digests are ephemeral and are never written to logs.
    $file = Join-Path $evidence "$locale-$($display.Dpi)-$Check.png"
    $image = [Bitmap]::new($file)
    try {
        if ($Patch.IsEmpty) {
            $y = $display.Scale(70)
            $Patch = [Rectangle]::new(0,$y,$image.Width,($image.Height - $y - $display.Scale(45)))
        }
        $lock = $image.LockBits($Patch,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppRgb)
        try {
            $stride = $Patch.Width * 4
            $buffer = [byte[]]::new($stride * $Patch.Height)
            for ($i=0; $i -lt $Patch.Height; ++$i) {
                [Marshal]::Copy([IntPtr]::Add($lock.Scan0,($lock.Stride * $i)),$buffer,($stride * $i),$stride)
            }
            return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($buffer))
        } finally { $image.UnlockBits($lock) }
    } finally { $image.Dispose() }
}

function Save-SyntheticText {
    param([string]$Check)
    $script:stage = "$scene/capture-$Check"
    if ($NativeSelection -ne 'None' -or $scene -notin 'selection','text','long','rich' -or
        [IO.File]::ReadAllText((Join-Path $directory 'context')).Trim() -cne $scene) {
        throw 'preview capture only permitted for synthetic scenarios'
    }
    [Threading.Thread]::Sleep(210)
    $tree = Read-ContextTree
    $client = [Desktop]::Client($app.Id,$panel)
    $content = switch ($scene) {
        selection { 'SEL-7K3-ABCD' }
        text { 'CLIP-8M4-ABCDEFGHI' }
        rich { $richText }
        long { $longText.Substring(0,1024) }
    }
    $metadata = $tree['panel-preview']
    if (-not $metadata -or -not $metadata.name.EndsWith("  $content",[StringComparison]::Ordinal) -or
        -not $tree['panel-search'].focused) { throw 'unrecognized text in controlled preview' }
    $rect = $metadata.bounds
    $patch = [Rectangle]::new(
        ($rect.Left - $client.Left + $display.Scale(12)),($rect.Top - $client.Top + $display.Scale(40)),
        ($rect.Width - $display.Scale(40)),($rect.Height - $display.Scale(54))
    )
    $stem = "$locale-$($display.Dpi)-$Check"
    $pixels = Save-Client $panel $stem
    $ink = if ($theme -eq 'dark') { 'f1f0f7' } else { '252431' }
    $glyphs = $pixels.CountRegion($ink,60,$patch.X,$patch.Y,$patch.Width,$patch.Height)
    if ($glyphs -lt 45) { throw 'preview is not visibly rendered' }
    Write-Record 'checks.jsonl' @{
        test=$stage; capture=$stem; glyph_pixels=$glyphs; expected_chars=$content.Length
        synthetic=$true; focused=$true
    }
    return Get-BodyFingerprint $Check $patch
}

function Assert-PreviewRetired {
    param([string]$Name)
    $script:stage = "$scene/retired-pixels"
    Save-ContextPanel "$Name-closed"
    if ((Get-BodyFingerprint "$Name-hidden" ([Rectangle]::Empty)) -cne
        (Get-BodyFingerprint "$Name-closed" ([Rectangle]::Empty))) {
        throw 'collapsed body changed after preview'
    }
    Write-Record 'checks.jsonl' @{test=$stage; locale=$locale; dpi=$display.Dpi; identical_body=$true}
}

function Send-PreviewWheel {
    param([ValidateSet(-1,1)][int]$Direction)
    $tree = Read-ContextTree
    $rect = $tree['panel-preview'].bounds
    $x = [int]($rect.Left + $rect.Width / 2)
    $y = [int]($rect.Bottom - $display.Scale(30))
    [Desktop]::Move($x,$y)
    [Threading.Thread]::Sleep(25)
    [Lexift.Context.Wheel]::Turn($app.Id,$panel,$x,$y,$Direction)
    [Threading.Thread]::Sleep(110)
    # Avoid hover or scrollbar animation in the comparison.
    $body = [Desktop]::Client($app.Id,$panel)
    [Desktop]::Move(($body.Left + 18),($body.Top + 32))
}

function Test-LongPreview {
    Open-ContextPanel long
    $state = @{Rows=$selectionRows; Selected=$selectionRow; Headers='long'}
    Wait-ContextState 'metadata' @state
    Save-ContextPanel 'long-hidden'
    Send-Key $panel 9
    Wait-ContextState 'bounded-preview' @state -Preview selection
    $initial = Save-SyntheticText 'long-start'
    Send-PreviewWheel -1
    Wait-ContextState 'wheel-down' @state -Preview selection
    $down = Save-SyntheticText 'long-after-down'
    if ($initial -ceq $down) { throw 'wheel did not scroll text' }
    # Reach the top even when precision scrolling is enabled.
    Send-PreviewWheel 1
    Send-PreviewWheel 1
    Wait-ContextState 'wheel-up' @state -Preview selection
    if ($initial -cne (Save-SyntheticText 'long-after-up')) { throw 'preview did not return to top' }
    Send-Key $panel 27
    Wait-ContextState 'close-long-preview' @state
    Assert-PreviewRetired 'long'
    Close-ContextPanel
}
