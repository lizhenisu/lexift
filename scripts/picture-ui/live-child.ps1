# Dot-sourced by live.ps1. Keep the 500 x 250 reference only in memory.
using namespace Lexift.Appearance
using namespace Lexift.PictureTests
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Runtime.InteropServices

function Get-TestGroupReference {
    $script:stage="$tag/source-group"
    Set-OcrSourceForeground $desktopSource -Dpi $scale
    $fixture=$desktopSource.Process
    $exe=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../target/platform-check/release/examples/desktop_probe.exe'))
    $window=[IntPtr]$desktopSource.Current.Hwnd
    $bounds=[Desktop]::Client($fixture.Id,$window)
    if ([Desktop]::GetDpiForWindow($window) -ne $scale -or $bounds.Width -lt 1050 -or $bounds.Height -lt 720) {
        throw 'unexpected display for control group'
    }
    [ChildFrame]::Confirm($fixture,$exe,$window,$bounds.Left,$bounds.Top)
    [Desktop]::EnsureClear($fixture.Id,$window,$bounds)
    # Avoid a transient hot-button effect in the independent reference.
    [Desktop]::Move(($bounds.Left+700),($bounds.Top+620))
    [Threading.Thread]::Sleep(350)
    if ([Desktop]::DwmFlush() -ne 0) {throw 'desktop flush failed'}
    $bitmap=[Bitmap]::new([ChildFrame]::Width,[ChildFrame]::Height,[PixelFormat]::Format32bppRgb)
    try {
        $draw=[Graphics]::FromImage($bitmap)
        try {
            [ChildFrame]::Confirm($fixture,$exe,$window,$bounds.Left,$bounds.Top)
            [Desktop]::EnsureClear($fixture.Id,$window,$bounds)
            $draw.CopyFromScreen(($bounds.Left+[ChildFrame]::Left),($bounds.Top+[ChildFrame]::Top),0,0,$bitmap.Size)
            [Desktop]::EnsureClear($fixture.Id,$window,$bounds)
            [ChildFrame]::Confirm($fixture,$exe,$window,$bounds.Left,$bounds.Top)
        } finally {$draw.Dispose()}
        $area=[Rectangle]::new(0,0,$bitmap.Width,$bitmap.Height)
        $lock=$bitmap.LockBits($area,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppRgb)
        try {return [ChildFrame]::new($lock.Scan0,$lock.Stride)}
        finally {$bitmap.UnlockBits($lock)}
    } finally {$bitmap.Dispose()}
}

function Test-GroupComparison {
    # No window or device access. Exercise alpha, last pixel, channel
    # order, negative stride and rejection of a uniform source.
    $w=550
    $h=310
    $fixture=[int[]]::new(500*250)
    $raw=[GCHandle]::Alloc($fixture,[GCHandleType]::Pinned)
    try {
        $rejected=$false
        try {[void][ChildFrame]::new($raw.AddrOfPinnedObject(),2000)}
        catch [InvalidOperationException] {$rejected=$true}
        if (!$rejected) {throw 'empty control group accepted'}
        $fixture[500*9+11]=0x123456
        $fixture[500*90+120]=0x235562
        $reference=[ChildFrame]::new($raw.AddrOfPinnedObject(),2000)
    } finally {$raw.Free()}
    foreach ($reverse in $false,$true) {
        $image=[int[]]::new($w*$h)
        [Array]::Fill[int]($image,0xff000000)
        foreach ($p in (500*9+11),(500*90+120)) {
            $y=52+[int][math]::Floor($p/500)
            if ($reverse) {$y=$h-1-$y}
            $image[$y*$w+44+($p%500)]=$fixture[$p] -bor 0xff000000
        }
        $full=[GCHandle]::Alloc($image,[GCHandleType]::Pinned)
        try {
            $pitch=$w*4
            $pixels=$full.AddrOfPinnedObject()
            if ($reverse) {
                $pixels=[IntPtr]::Add($pixels,$pitch*($h-1))
                $pitch=-$pitch
            }
            if ($reference.Compare($pixels,$pitch,$w,$h) -ne 125000) {throw 'valid group not matched'}
            $last=if ($reverse){$h-1-301}else{301}
            $first=if ($reverse){$h-1-52}else{52}
            $image[$last*$w+543]=0xff000001
            $image[$first*$w+44]=0
            if ($reference.Compare($pixels,$pitch,$w,$h) -ne 124998) {throw 'group mismatch not counted'}
            $rejected=$false
            try {[void]$reference.Compare($pixels,$pitch,543,$h)}
            catch [InvalidOperationException] {$rejected=$true}
            if (!$rejected) {throw 'truncated group accepted'}
        } finally {$full.Free()}
    }
}
