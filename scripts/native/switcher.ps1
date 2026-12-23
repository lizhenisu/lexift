# The Win11 switcher exposes only the XAML host through UIA on some builds.
# Windows PowerShell has native WinRT projections. Keep the image and all
# recognized text in that process and return only known roles and coordinates.
function Get-SwitcherCounts([IntPtr]$Handle) {
    $counts = powershell.exe -NoProfile -NonInteractive -Command {
        param([long]$Target)
        $ErrorActionPreference = 'Stop'
        $ProgressPreference = 'SilentlyContinue'
        Add-Type -AssemblyName System.Runtime.WindowsRuntime, System.Drawing, System.Windows.Forms
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Switcher {
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int left, top, right, bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Box box);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(long point);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, int flags);
    public static bool OwnPoint(long hwnd, int x, int y) {
        var point=(long)(uint)x | ((long)y << 32);
        return GetAncestor(WindowFromPoint(point), 2).ToInt64()==hwnd;
    }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
}
'@
        [void][Switcher]::SetThreadDpiAwarenessContext(-4)
        $null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
        $null = [Windows.Media.Ocr.OcrResult, Windows.Foundation, ContentType=WindowsRuntime]
        $null = [Windows.Graphics.Imaging.SoftwareBitmap, Windows.Foundation, ContentType=WindowsRuntime]
        $null = [Windows.Globalization.Language, Windows.Foundation, ContentType=WindowsRuntime]
        $convert = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
            $_.Name -eq 'AsTask' -and $_.GetParameters().Length -eq 1 -and
            $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
        } | Select-Object -First 1
        $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('en-US'))
        if (!$engine) { throw 'The en-US Windows OCR language is unavailable.' }
        $box=[Switcher+Box]::new()
        if (![Switcher]::GetWindowRect([IntPtr]$Target,[ref]$box)) {throw 'missing switcher rectangle'}
        $display = [Windows.Forms.Screen]::FromHandle([IntPtr]$Target).Bounds
        $bounds=[Drawing.Rectangle]::FromLTRB($box.left,$box.top,$box.right,$box.bottom)
        if (!$display.Contains($bounds) -or $bounds.Width -lt 100 -or $bounds.Height -lt 80) {
            throw 'task switcher not fully visible on one display'
        }
        $bitmap = [Drawing.Bitmap]::new($bounds.Width, $bounds.Height, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try {
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try {
                if ([Switcher]::GetForegroundWindow() -ne $Target -or ![Switcher]::IsWindowVisible($Target)) {
                    throw 'Switcher lost focus.'
                }
                $graphics.CopyFromScreen($bounds.Location, [Drawing.Point]::Empty, $bounds.Size)
            } finally { $graphics.Dispose() }
            # Windows 11 can shrink a caption to a few pixels as the number
            # of thumbnails changes. Upscale in memory, never to a disk image.
            if ([Switcher]::GetForegroundWindow() -ne $Target -or ![Switcher]::IsWindowVisible($Target)) {
                throw 'Switcher changed during observation.'
            }
            $limit=[Windows.Media.Ocr.OcrEngine]::MaxImageDimension
            $factor=if ($bounds.Width*2 -le $limit -and $bounds.Height*2 -le $limit -and
                [long]$bounds.Width*$bounds.Height -le 5000000) {2} else {1}
            if($factor -gt 1){
                $old=$bitmap
                $bitmap=[Drawing.Bitmap]::new([int]($old.Width*$factor),[int]($old.Height*$factor),[Drawing.Imaging.PixelFormat]::Format32bppArgb)
                try {
                    $enlarge=[Drawing.Graphics]::FromImage($bitmap)
                    try {
                        $enlarge.InterpolationMode=[Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                        $enlarge.PixelOffsetMode=[Drawing.Drawing2D.PixelOffsetMode]::Half
                        $enlarge.DrawImage($old,[Drawing.Rectangle]::new(0,0,$bitmap.Width,$bitmap.Height))
                    } finally { $enlarge.Dispose() }
                } finally { $old.Dispose() }
            }
            $width=$bitmap.Width
            $height=$bitmap.Height
            $memory = $bitmap.LockBits([Drawing.Rectangle]::new(0, 0, $bitmap.Width, $bitmap.Height),
                [Drawing.Imaging.ImageLockMode]::ReadOnly, $bitmap.PixelFormat)
            try {
                $bytes = [byte[]]::new($memory.Stride * $bitmap.Height)
                [Runtime.InteropServices.Marshal]::Copy($memory.Scan0, $bytes, 0, $bytes.Length)
            } finally { $bitmap.UnlockBits($memory) }
        } finally { $bitmap.Dispose() }
        $buffer = [System.Runtime.InteropServices.WindowsRuntime.WindowsRuntimeBufferExtensions]::AsBuffer($bytes)
        $source = [Windows.Graphics.Imaging.SoftwareBitmap]::CreateCopyFromBuffer(
            $buffer, [Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8, $width, $height,
            [Windows.Graphics.Imaging.BitmapAlphaMode]::Ignore)
        try {
            $task = $convert.MakeGenericMethod([Windows.Media.Ocr.OcrResult]).Invoke($null, @($engine.RecognizeAsync($source)))
            if (!$task.Wait(5000)) { throw 'Switcher recognition timed out.' }
            $result = @{ ambiguous = 0; captions = @(); unresolved = @()
                frame=@($bounds.X,$bounds.Y,$bounds.Width,$bounds.Height) }
            foreach ($line in $task.Result.Lines) {
                $normalized = $line.Text.ToLowerInvariant() -replace '[^a-z0-9]', ''
                # The font sometimes renders "i" like "l" or "1". Match the
                # remainder of the title too. Never accept an unknown LX role.
                if ($normalized -match 'lex[a-z0-9]{2,4}next(fixture|panel|settings|hint|imageeditor|imagepin|recordingpreview|videoeditor)') {
                    $role = $Matches[1]
                    $first = @($line.Words)[0].BoundingRect
                    $result.captions += [PSCustomObject]@{ role = $role; x = $first.X/$factor; y = $first.Y/$factor; h = $first.Height/$factor }
                } elseif ($normalized -match 'lex[a-z0-9]{2,4}next') {
                    $result.ambiguous++
                    $first=@($line.Words)[0].BoundingRect
                    $result.unresolved += [PSCustomObject]@{
                        x=$first.X/$factor; y=$first.Y/$factor; h=$first.Height/$factor
                        brandOnly=($normalized -match '^lex[a-z0-9]{2,4}next$')
                        onSwitcher=[Switcher]::OwnPoint($Target,($bounds.Left+$first.X/$factor+3),($bounds.Top+$first.Y/$factor+3))
                    }
                }
            }
            [PSCustomObject]$result
        } finally { $source.Dispose() }
    } -Args ($Handle.ToInt64())
    if ($LASTEXITCODE -ne 0 -or !$counts) { throw 'Switcher recognition unavailable.' }
    $summary=Measure-SwitcherTiles $counts.captions $counts.ambiguous
    $summary.frame=@($counts.frame)
    return Measure-CaptionSize $summary @($counts.unresolved)
}

function Measure-CaptionSize([hashtable]$Summary,[object[]]$Unknown) {
    # Windows uses one caption font across the task switcher. OCR also sees
    # text drawn inside thumbnails. Only exclude a larger in-content label
    # when every identified Shell caption agrees with the positive control.
    $reference=@($Summary.captions | Where-Object role -eq 'fixture')
    $inside=@()
    if($reference.Count -eq 1 -and $reference[0].h -gt 0 -and $Unknown.Count -eq $Summary.ambiguous){
        $height=$reference[0].h
        $relative=@($Summary.captions | Where-Object { $_.h -lt $height*0.75 -or $_.h -gt $height*1.25 })
        if(!$relative.Count) {
            $inside=@($Unknown | Where-Object {
                !$_.brandOnly -and $_.h -gt $height*1.5
            })
        }
    }
    $Summary.unresolved=$Unknown
    $Summary.oversize=$inside.Count
    $Summary.ambiguous-=$inside.Count
    return $Summary
}

function Measure-SwitcherTiles([object[]]$Captions, [int]$Ambiguous = 0) {
    $result = @{ fixture = 0; panel = 0; settings = 0; hint = 0; imageeditor = 0; imagepin = 0
                 recordingpreview = 0; videoeditor = 0; ambiguous = $Ambiguous; captions = $Captions }
    # Ordinary windows can include a second title inside the native window
    # decoration. Collapse it only if it sits just under the shell caption.
    # Keep the original coordinates in the report for independent review.
    foreach ($caption in $Captions) {
        $sameTile = $Captions | Where-Object {
            $caption.role -in 'settings','imageeditor','recordingpreview','videoeditor' -and $_.role -eq $caption.role -and
            [Math]::Abs($_.x - $caption.x) -lt 2 * $_.h -and
            $caption.y - $_.y -gt 2 * $_.h -and $caption.y - $_.y -lt 6 * $_.h
        }
        if (!$sameTile) { $result[$caption.role]++ }
    }
    return $result
}

function Get-TaskbarCounts {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ClassNameProperty, 'Taskbar.TaskListButtonAutomationPeer')
    $bars = @()
    $total = 0
    $maximum = 0
    foreach ($tray in [ShellProbe]::Visible()) {
        $class = [ShellProbe]::ClassName($tray)
        if ($class -notin 'Shell_TrayWnd', 'Shell_SecondaryTrayWnd') { continue }
        $bridge = [ShellProbe]::Bridge($tray)
        if ($bridge -eq 0) { throw 'The Windows 11 taskbar could not be located.' }
        $root = [Windows.Automation.AutomationElement]::FromHandle($bridge)
        $buttons = $root.FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
        $count = 0
        foreach ($button in $buttons) {
            if ($button.Current.AutomationId -match 'lexift[ -]?next' -or $button.Current.Name -match 'lexift[ -]?next') {
                $count++
            }
        }
        $bars += @{ primary = $class -eq 'Shell_TrayWnd'; total = $buttons.Count; matching = $count }
        $total += $buttons.Count
        # Windows can mirror a single application's button on several displays.
        $maximum = [Math]::Max($maximum, $count)
    }
    return @{ total = $total; matching = $maximum; bars = $bars }
}

function Test-Switcher([string]$Case, [int]$Panel = 0, [int]$Settings = 0, [int]$Hint = 0,
                       [int]$ImageEditor = 0, [int]$RecordingPreview = 0, [int]$ImagePin = 0, [int]$VideoEditor = 0) {
    # Ctrl pins the real Alt+Tab surface while we inspect it. No sticky keys
    # remain down if a check fails. Escape is only sent to Explorer's switcher.
    Set-FixtureFocus $sourceWindow
    $shell = [ShellProbe]::Pid([ShellProbe]::TaskbarBridge())
    if (!$shell) { throw 'Explorer unavailable.' }
    $switcher = [IntPtr]::Zero
    try {
        [ShellProbe]::Chord($sourceWindow.Handle, $PID, 17, 18, 9)
        Wait-Condition {
            $window = [ShellProbe]::GetForegroundWindow()
            [ShellProbe]::Pid($window) -eq $shell -and [ShellProbe]::Shown($window) -and
            [ShellProbe]::ClassName($window) -eq 'XamlExplorerHostIslandWindow'
        }
        $switcher = [ShellProbe]::GetForegroundWindow()
        if ([ShellProbe]::Pid($switcher) -ne $shell -or
            [Windows.Automation.AutomationElement]::FromHandle($switcher).Current.Name -notmatch '任务切换|Task Switching') {
            $switcher = [IntPtr]::Zero
            throw 'Unable to identify the active task switcher.'
        }
        Wait-Events 350
        $observed = Get-SwitcherCounts $switcher
        if ($observed.ambiguous) {
            $element=[Windows.Automation.AutomationElement]::FromHandle($switcher)
            $geometry=@($element.FindAll([Windows.Automation.TreeScope]::Descendants,
                [Windows.Automation.Condition]::TrueCondition) | Select-Object -First 24 | ForEach-Object {
                $r=$_.Current.BoundingRectangle
                if (!$r.IsEmpty) {
                    @{x=$r.X;y=$r.Y;w=$r.Width;h=$r.Height;type=$_.Current.ControlType.ProgrammaticName}
                }
            })
            $observed.geometry=$geometry
        }
        $valid = $observed.fixture -eq 1 -and $observed.panel -eq $Panel -and $observed.settings -eq $Settings -and
            $observed.hint -eq $Hint -and $observed.ambiguous -eq 0 -and
            $observed.imageeditor -eq $ImageEditor -and $observed.recordingpreview -eq $RecordingPreview -and
            $observed.imagepin -eq $ImagePin -and $observed.videoeditor -eq $VideoEditor
        Add-Check "$Case.switcher" $valid $observed
    } finally {
        if ($switcher -ne 0 -and [ShellProbe]::Shown($switcher) -and [ShellProbe]::GetForegroundWindow() -eq $switcher) {
            [ShellProbe]::Chord($switcher, $shell, 27)
            Wait-Condition { ![ShellProbe]::IsWindowVisible($switcher) }
        }
    }
}
