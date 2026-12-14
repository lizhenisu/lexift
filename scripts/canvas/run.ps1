#Requires -Version 7.4
# Real desktop test. Do not run alongside other tests that need the foreground.
[CmdletBinding()]
param([ValidateSet('both','primary','secondary')][string]$Display = 'both')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.Windows.Forms
Add-Type -Path "$PSScriptRoot/Desktop.cs"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$folder = Join-Path $root ('target/canvas/' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
New-Item -ItemType Directory -Path $folder | Out-Null
$checks = [Collections.Generic.List[object]]::new()
$executable = Join-Path $root 'target/release/lexift-next-probe.exe'
$report = [ordered]@{ passed=$false; checks=$checks; os=[Environment]::OSVersion.VersionString; sha256=(Get-FileHash -LiteralPath $executable).Hash }
$originalDpi = [Desktop]::SetThreadDpiAwarenessContext([IntPtr](-4))
$cursor = [Desktop]::Cursor()
$fixture = [Windows.Forms.Form]::new()
$fixture.Text = 'Lexift Next · Calibration field'
$fixture.StartPosition = 'Manual'
$fixture.FormBorderStyle = 'None'
$fixture.AutoScaleMode = 'None'
$fixture.BackColor = [Drawing.Color]::FromArgb(36,90,148)
$events = @{ down=0; up=0; drag=0; wheel=0 }
$fixture.add_MouseDown({ $events.down++ })
$fixture.add_MouseUp({ $events.up++ })
$fixture.add_MouseMove({ if ($_.Button -eq [Windows.Forms.MouseButtons]::Left) { $events.drag++ } })
$fixture.add_MouseWheel({ $events.wheel++ })

function Wait-Frames([int]$Milliseconds) {
    $time = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 4
    } until ($time.ElapsedMilliseconds -ge $Milliseconds)
}

function Confirm-Result([string]$Name, [bool]$Passed, $Evidence = $null) {
    $checks.Add([ordered]@{name=$Name;passed=$Passed;evidence=$Evidence})
    if (!$Passed) { throw "Failed check $Name" }
}

function Read-Answer {
    $result = $probe.StandardOutput.ReadLineAsync()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!$result.IsCompleted) {
        if ($clock.ElapsedMilliseconds -ge 8000) { throw 'Timeout waiting for probe' }
        Wait-Frames 4
    }
    if (!$result.Result) { throw 'Probe exited without a reply' }
    return ($result.Result | ConvertFrom-Json)
}

function Send-Request([string]$Line) {
    $probe.StandardInput.WriteLine($Line)
    $response = Read-Answer
    if (!$response.ok) { throw "Request $Line failed. $($response.error)" }
    return $response
}

function Read-Surface([string]$Name) {
    # Only save frames inside the opaque synthetic field during controlled tests.
    $null = [Desktop]::DwmFlush()
    foreach ($x in 2,[int]($width/2),($width-3)) {
        foreach ($y in 2,[int]($height/2),($height-3)) {
            if ([Desktop]::At(($left+$x),($top+$y)) -notin $PID,$probe.Id) {
                throw 'Test surface obstructed'
            }
        }
    }
    $bitmap = [Drawing.Bitmap]::new($width,$height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($left,$top,0,0,$bitmap.Size)
        $bitmap.Save((Join-Path $folder "$Name.png"),[Drawing.Imaging.ImageFormat]::Png)
    } catch {
        $bitmap.Dispose()
        throw
    } finally { $graphics.Dispose() }
    return $bitmap
}

function Test-Pixel($Image,[double]$X,[double]$Y,[int[]]$Expected,[string]$Name,[int]$Tolerance = 3) {
    $color = $Image.GetPixel([int]($X*$scale),[int]($Y*$scale))
    $sample = @($color.R,$color.G,$color.B)
    $largest = (0..2 | ForEach-Object { [Math]::Abs($sample[$_] - $Expected[$_]) } | Measure-Object -Maximum).Maximum
    Confirm-Result $Name ($largest -le $Tolerance) @{sample=$sample;expected=$Expected;maxError=$largest}
}

function Invoke-Stroke([int]$Owner) {
    $x = $left + [int](80*$scale)
    $y = $top + [int](240*$scale)
    [Desktop]::Move($x,$y,$Owner)
    Wait-Frames 30
    [Desktop]::Send(2,$Owner)
    try {
        Wait-Frames 30
        for ($step=1; $step -le 20; $step++) {
            [Desktop]::Move(($x+[int]($step*16*$scale)),$y,$Owner)
            Wait-Frames 9
        }
    } finally { [Desktop]::Send(4,$Owner) }
    Wait-Frames 40
    [Desktop]::Send(0x800,$Owner,120)
    Wait-Frames 120
}

function Test-Move([string]$Screen) {
    $other = if ($Screen -eq 'primary') { 'secondary' } else { 'primary' }
    $work = ([Windows.Forms.Screen]::AllScreens | Where-Object { $_.Primary -eq ($other -eq 'primary') } | Select-Object -First 1).WorkingArea
    $second = [Windows.Forms.Form]::new()
    $second.FormBorderStyle='None'
    $second.StartPosition='Manual'
    $second.AutoScaleMode='None'
    $second.BackColor=$fixture.BackColor
    $scale=if ($other -eq 'primary'){1.25}else{1.0}
    $width=[int](640*$scale)
    $height=[int](400*$scale)
    $left=[int][Math]::Floor($work.X+($work.Width-$width)/2)
    $top=[int][Math]::Round($work.Y+($work.Height-$height)/2,[MidpointRounding]::AwayFromZero)
    try {
        $second.Bounds=[Drawing.Rectangle]::new($left-20,$top-20,$width+40,$height+40)
        $second.Show()
        Wait-Frames 100
        $null=Send-Request "move overlay $other"
        Wait-Frames 240
        $moved=Send-Request 'status overlay'
        Confirm-Result "$Screen.move.$other" ($moved.dpi -eq 96*$scale -and $moved.scale -eq $scale -and ($moved.bounds -join ',') -eq (@($left,$top,$width,$height) -join ',') -and $moved.ink.number -eq 120) $moved.bounds
        $image=Read-Surface "$Screen-to-$other"
        try {
            Test-Pixel $image 240 240 @(217,31,68) "$Screen.movedInk"
            Test-Pixel $image 340 200 @(36,90,148) "$Screen.movedTransparent"
            Test-Pixel $image 256 310 @(240,180,42) "$Screen.movedRaster"
        } finally { $image.Dispose() }
        $null=Send-Request "move overlay $Screen"
        Wait-Frames 210
    } finally { $second.Dispose() }
}

function Start-Field($Screen) {
    $fixture.Bounds = [Drawing.Rectangle]::new($left-24,$top-24,$width+48,$height+48)
    $fixture.TopMost=$true
    $fixture.Show()
    $fixture.Activate()
    Wait-Frames 110
    if ([Desktop]::GetForegroundWindow() -ne $fixture.Handle) {
        [Desktop]::Move(($left+12),($top+12),$PID)
        [Desktop]::Send(2,$PID)
        [Desktop]::Send(4,$PID)
        Wait-Frames 100
    }
    $fixture.TopMost=$false
    Wait-Frames 100
    Confirm-Result "$Screen.source" ([Desktop]::GetForegroundWindow() -eq $fixture.Handle)
    foreach ($key in @($events.Keys)) { $events[$key]=0 }
    $background = Read-Surface "$Screen-source"
    try { Test-Pixel $background 40 40 @(36,90,148) "$Screen.sourcePixel" } finally { $background.Dispose() }
}

function Test-Screen([string]$Screen) {
    $displayInfo = [Windows.Forms.Screen]::AllScreens | Where-Object { $_.Primary -eq ($Screen -eq 'primary') } | Select-Object -First 1
    if (!$displayInfo) { throw "Missing $Screen display" }
    $work = $displayInfo.WorkingArea
    $scale = if ($Screen -eq 'primary') {1.25} else {1.0}
    $width = [int](640*$scale)
    $height = [int](400*$scale)
    $left = [int][Math]::Floor($work.X+($work.Width-$width)/2)
    $top = [int][Math]::Round($work.Y+($work.Height-$height)/2,[MidpointRounding]::AwayFromZero)
    Start-Field $Screen
    Confirm-Result "$Screen.grant" ([Desktop]::AllowSetForegroundWindow($probe.Id))
    $null = Send-Request "open overlay $Screen"
    Wait-Frames 300
    $current = Send-Request 'status overlay'
    $expected = @($left,$top,$width,$height)
    Confirm-Result "$Screen.physicalBounds" (($current.bounds -join ',') -eq ($expected -join ',') -and $current.scale -eq $scale -and $current.dpi -eq 96*$scale) $current
    Confirm-Result "$Screen.gpu" ($null -ne $current.software -and !$current.software) $current.gpu
    $first = Read-Surface "$Screen-visible"
    try {
        Test-Pixel $first 40 40 @(154,51,221) "$Screen.solid"
        Test-Pixel $first 120 40 @(137,96,91) "$Screen.halfAlpha" 4
        Test-Pixel $first 340 200 @(36,90,148) "$Screen.transparent"
    } finally { $first.Dispose() }

    $null = Send-Request 'exclude overlay on'
    Wait-Frames 220
    $hidden = Read-Surface "$Screen-excluded"
    try {
        Test-Pixel $hidden 40 40 @(36,90,148) "$Screen.excludedSolid"
        Test-Pixel $hidden 120 40 @(36,90,148) "$Screen.excludedAlpha"
        Test-Pixel $hidden 196 48 @(36,90,148) "$Screen.excludedControl"
    } finally { $hidden.Dispose() }
    $null = Send-Request 'exclude overlay off'
    Wait-Frames 170
    $null = Send-Request "open hint $Screen"
    $null = Send-Request "place hint $($left+10) $($top+10) $([int](300*$scale)) $([int](82*$scale))"
    Wait-Frames 210
    $hint = Read-Surface "$Screen-hint"
    try {
        $covered = $hint.GetPixel([int](70*$scale),[int](28*$scale))
        Confirm-Result "$Screen.hintCovers" ($covered.R -ne 154 -or $covered.G -ne 51 -or $covered.B -ne 221)
    } finally { $hint.Dispose() }
    $null = Send-Request 'exclude hint on'
    Wait-Frames 170
    $clear = Read-Surface "$Screen-hint-excluded"
    try {
        Test-Pixel $clear 70 28 @(154,51,221) "$Screen.excludedHint"
        Test-Pixel $clear 120 40 @(137,96,91) "$Screen.underHintAlpha" 4
    } finally { $clear.Dispose() }
    $null = Send-Request 'close hint'
    $null = Send-Request 'pass overlay on'
    Wait-Frames 170
    $passthrough = Read-Surface "$Screen-passthrough"
    try {
        Test-Pixel $passthrough 40 40 @(154,51,221) "$Screen.passVisible"
        Test-Pixel $passthrough 340 200 @(36,90,148) "$Screen.passTransparent"
    } finally { $passthrough.Dispose() }
    Invoke-Stroke $PID
    $afterPass = (Send-Request 'status overlay').ink
    Confirm-Result "$Screen.underlying" ($events.down -eq 1 -and $events.drag -gt 0 -and $events.up -eq 1 -and $events.wheel -eq 1) $events.Clone()
    Confirm-Result "$Screen.ignored" ($afterPass.down -eq 0 -and $afterPass.up -eq 0 -and $afterPass.wheel -eq 0) $afterPass

    $null = Send-Request 'pass overlay off'
    Wait-Frames 150
    Invoke-Stroke $probe.Id
    $draw = (Send-Request 'status overlay').ink
    Confirm-Result "$Screen.received" ($draw.down -eq 1 -and $draw.up -eq 1 -and $draw.wheel -eq 1 -and $draw.points -gt 10 -and $events.down -eq 1 -and $events.wheel -eq 1) $draw
    Confirm-Result "$Screen.coordinates" ([Math]::Abs($draw.first[0]-80)*$scale -le 1 -and [Math]::Abs($draw.first[1]-240)*$scale -le 1 -and [Math]::Abs($draw.last[0]-400)*$scale -le 1 -and [Math]::Abs($draw.last[1]-240)*$scale -le 1) $draw
    $stroke = Read-Surface "$Screen-stroke"
    try {
        foreach ($column in 82,160,240,320,398) { Test-Pixel $stroke $column 240 @(217,31,68) "$Screen.stroke.$column" }
        Test-Pixel $stroke 240 232 @(36,90,148) "$Screen.strokeBoundary"
    } finally { $stroke.Dispose() }

    $null = Send-Request 'animate overlay 120'
    $observed = [Desktop]::Watch($left,$top,$scale,$probe.Id,120,6000)
    $completed = Send-Request 'status overlay'
    $track = $completed.ink.times_us
    $ordered = $true
    for ($ix=1; $ix -lt $observed.Count; $ix++) {
        if ($observed[$ix][1] -le $observed[$ix-1][1]) { $ordered=$false }
    }
    $timeline = @{samples=$observed;callback_us=$track}
    if ($track.Count -gt 1) {
        $deltas=1..($track.Count-1) | ForEach-Object { ($track[$_]-$track[$_-1])/1000 } | Sort-Object
        $timeline.callbackMedianMs = $deltas[[Math]::Floor($deltas.Count/2)]
        $timeline.callbackP95Ms = $deltas[[Math]::Ceiling($deltas.Count*0.95)-1]
    }
    Confirm-Result "$Screen.frameSequence" ($completed.ink.number -eq 120 -and $track.Count -eq 120 -and $observed.Count -gt 30 -and $ordered -and $observed[-1][1] -eq 120) $timeline
    $last = Read-Surface "$Screen-final"
    try {
        Test-Pixel $last 256 310 @(240,180,42) "$Screen.frameBar"
        Test-Pixel $last 180 310 @(24,50,90) "$Screen.frameBackdrop"
        Test-Pixel $last 116 (120+20*[Math]::Sin(84*0.15)) @(22,188,140) "$Screen.continuousStroke"
        foreach ($bit in 0..7) {
            $level = if ((120 -band (1 -shl $bit)) -ne 0) {255} else {0}
            Test-Pixel $last (196+28*$bit) 48 @($level,$level,$level) "$Screen.bit.$bit"
        }
    } finally { $last.Dispose() }
    $null = Send-Request "place overlay $left $top $($width-64) $($height-64)"
    Wait-Frames 180
    $resized = Send-Request 'status overlay'
    Confirm-Result "$Screen.resize" ($resized.bounds[2] -eq $width-64 -and $resized.bounds[3] -eq $height-64 -and $resized.frames -gt $completed.frames) $resized.bounds
    $image = Read-Surface "$Screen-resized"
    try { Test-Pixel $image 40 40 @(154,51,221) "$Screen.resizeSolid" } finally { $image.Dispose() }
    if ($Display -eq 'both') {
        Test-Move $Screen
        $returned=Send-Request 'status overlay'
        Confirm-Result "$Screen.return" ($returned.dpi -eq 96*$scale -and $returned.scale -eq $scale -and ($returned.bounds -join ',') -eq ($expected -join ',')) $returned.bounds
        $restored=Read-Surface "$Screen-return"
        try { Test-Pixel $restored 240 240 @(217,31,68) "$Screen.returnInk" } finally { $restored.Dispose() }
    }
    $null = Send-Request 'animate overlay 240'
    Wait-Frames 70
    $null = Send-Request 'close overlay'
    Wait-Frames 200
    $stats = Send-Request 'stats'
    Confirm-Result "$Screen.retired" ($stats.windows -eq 0 -and $stats.created -eq $stats.released -and $stats.callbacks -eq 0) $stats
    $fixture.Hide()
}

$start = [Diagnostics.ProcessStartInfo]::new($executable,'--probe')
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.CreateNoWindow = $true
$probe = [Diagnostics.Process]::Start($start)
try {
    Confirm-Result 'ready' (Read-Answer).ready
    if ($Display -ne 'secondary') { Test-Screen 'primary' }
    if ($Display -ne 'primary') { Test-Screen 'secondary' }
    $null = Send-Request 'quit'
    Confirm-Result 'exit' ($probe.WaitForExit(4500) -and $probe.ExitCode -eq 0)
    $report.passed = $true
} catch {
    $report.error = $_.Exception.GetType().Name
    $report.line = $_.InvocationInfo.ScriptLineNumber
    throw
} finally {
    if (!$probe.HasExited) {
        $probe.StandardInput.Close()
        if (!$probe.WaitForExit(3500)) { $probe.Kill() }
    }
    $probe.Dispose()
    $fixture.Dispose()
    $null = [Desktop]::SetCursorPos($cursor.X,$cursor.Y)
    $null = [Desktop]::SetThreadDpiAwarenessContext($originalDpi)
    $report | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $folder 'report.json')
    Write-Host "canvas $([IO.Path]::GetFileName($folder)) passed=$($report.passed) checks=$($checks.Count)"
}
