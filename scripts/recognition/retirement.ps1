using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.Recognition

Add-Type -Path (Join-Path $PSScriptRoot 'Cards.cs'), (Join-Path $PSScriptRoot '../lifecycle/Counters.cs')

function Lock-RetirementInputs {
    # Cargo may hard-link its example into the cache. Copy only the
    # verified bytes from the read-locked build into this new evidence root.
    $compiled=Join-Path $root 'target/platform-check/release/examples/freeze.exe'
    $card=Join-Path $evidence 'freeze.exe'
    if (![Native]::Inspect([IO.Path]::GetDirectoryName($compiled),$true) -or
        ![Native]::Inspect($evidence,$true) -or [Native]::Inspect($card,$false) -or
        ([IO.File]::GetAttributes($compiled) -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'unexpected source paths'
    }
    $inputFile=[IO.File]::Open($compiled,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try {
        if ($inputFile.Length -gt 4MB -or
            [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($inputFile)) -cne $SourceSha256) {
            throw 'unexpected card image'
        }
        $inputFile.Position=0
        $dest=[IO.File]::Open($card,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try { $inputFile.CopyTo($dest) } finally { $dest.Dispose() }
    } finally { $inputFile.Dispose() }
    foreach ($pair in @(@($executable,$AppSha256),@($card,$SourceSha256))) {
        $path,$expected=$pair
        $id=[Native]::Inspect($path,$false)
        $pin=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        $leases.Add($pin)
        if (!$id -or [Native]::FileIdentity($pin.SafeFileHandle) -cne $id -or
            [Native]::Hash($path) -cne $expected) {throw 'retirement binary identity'}
    }
    Assert-RegionBinary
}

function Assert-QuietCards {
    if ($app.HasExited -or $desktopSource.Process.HasExited -or [Cards]::Tick() -ne $inputTick) {
        $script:cursor=$null
        throw 'retirement interrupted'
    }
}

function Set-CardVisibility([bool]$Show) {
    $screens=@([Desktop]::Displays())
    if ($screens.Count -ne 2) {throw 'display count changed'}
    foreach ($card in $desktopSource.Displays) {
        $now=@($screens|Where-Object Dpi -eq $card.Dpi)
        $original=@($displays|Where-Object Dpi -eq $card.Dpi)
        $window=[IntPtr]$card.Hwnd
        if ($now.Count -ne 1 -or $original.Count -ne 1 -or !$now[0].Work.Equals($original[0].Work) -or
            $now[0].Primary -ne $original[0].Primary -or ![Desktop]::Alive($desktopSource.Pid,$window) -or
            [Desktop]::GetDpiForWindow($window) -ne $card.Dpi) {throw 'card owner or display changed'}
        Assert-QuietCards
        [Cards]::Show($desktopSource.Process,$window,$Show,$inputTick)
        if ([Desktop]::Owned($desktopSource.Pid,$window) -ne $Show) {throw 'card visibility changed'}
    }
    if ([Desktop]::DwmFlush() -lt 0) {throw 'compositor'}
    Assert-QuietCards
}

function Save-RetirementPoint([string]$Label) {
    $app.Refresh()
    if ($app.HasExited) {throw 'host exited'}
    $gpu=$counters.Read($app.Id)
    $data=[ordered]@{
        label=$Label; at_ms=$clock.ElapsedMilliseconds; cpu_ticks=$app.TotalProcessorTime.Ticks
        private=$app.PrivateMemorySize64; working=$app.WorkingSet64; threads=$app.Threads.Count
        handles=$app.HandleCount; gpu_count=$gpu.MemoryInstances; gpu_dedicated=$gpu.DedicatedBytes
        gpu_shared=$gpu.SharedBytes; gpu_commit=$gpu.CommittedBytes; retry=$gpu.RetriedStatus
    }
    Write-Record 'usage.jsonl' $data
}

function Invoke-RecognitionPass([string]$Phase,[int]$Scale,[int]$Number) {
    $script:stage="retirement-$Phase"
    $origin=$displays|Where-Object Dpi -eq $Scale|Select-Object -First 1
    if ((Get-RequestCount) -ne $Number-1) {throw 'request before selection'}
    $start=$clock.ElapsedMilliseconds
    $pair=Open-Region $Scale
    $line=$desktopSource.Current.TextRect
    $drag=$clock.ElapsedMilliseconds
    [Desktop]::Drag($app.Id,$pair.main,$line.X,$line.Y,$line.Width,$line.Height)
    Wait-RegionClosed $pair
    $window=Wait-Translator -Passive
    Wait-TranslationResult $window
    $result=$clock.ElapsedMilliseconds
    Assert-Request $Number $desktopSource.Text
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground -or
        [Desktop]::FindExcept($app.Id,$title,$window) -ne [IntPtr]::Zero -or
        [Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero) {throw 'unexpected result window'}
    Invoke-Control $window 'translator-close'
    Wait-Window $title -Closed
    $entry=[ordered]@{phase=$Phase; dpi=$Scale; start_ms=$start; drag_ms=$drag
        result_ms=$result; closed_ms=$clock.ElapsedMilliseconds; requests=$Number; exact=$true}
    Write-Record 'passes.jsonl' $entry
    return $entry
}

function Wait-RecognitionRelease([long]$Until,[switch]$Final) {
    $last=$clock.ElapsedMilliseconds
    $index=0
    while ($true) {
        Assert-QuietCards
        $time=$clock.ElapsedMilliseconds
        if ([IO.Path]::Exists($marker)) {
            $seen=$clock.ElapsedMilliseconds
            $id=[Native]::Inspect($marker,$false)
            if (!$Final -or !$id -or $last -lt $second.drag_ms+120000 -or
                $seen -lt $second.drag_ms+120000 -or $seen -gt $Until -or
                [IO.FileInfo]::new($marker).Length -gt 16 -or
                [IO.File]::ReadAllText($marker) -cne [string]$app.Id) {throw 'invalid host release'}
            return @{absent_ms=$last; seen_ms=$seen; same_process=$true}
        }
        $last=$time
        if ($time -ge $Until) {
            if ($Final) {throw 'missing model release'}
            return
        }
        if ($Final -and $time -ge $second.closed_ms+5000+$index*15000 -and $index -lt 8) {
            Save-RetirementPoint "idle-$index"
            ++$index
        }
        # Sample on both sides of the actual deadline, including a
        # negative observation after 120 s from the start of the drag.
        if ($Final -and $time -ge $second.drag_ms+119600 -and $time -le $second.drag_ms+120500) {
            [Threading.Thread]::Sleep(12)
        } else { [Threading.Thread]::Sleep(250) }
    }
}

function Save-HeapReceipt {
    if ($HeapTrial -eq 'None') {return}
    Assert-QuietCards
    Assert-OcrProfile
    if ([Native]::Inspect($probe,$true) -cne $probeKey -or
        ![Native]::Inspect((Join-Path $probe 'started'),$false)) { throw 'heap marker changed' }
    $path=Join-Path $probe 'counts.json'
    $key=[Native]::Inspect($path,$false)
    if (!$key) { throw 'missing heap observation' }
    $stream=[IO.File]::Open($path,'Open','Read','Read')
    try {
        if ($stream.Length -lt 32 -or $stream.Length -gt 512 -or
            [Native]::FileIdentity($stream.SafeFileHandle) -cne $key) {throw 'heap observation identity'}
        $output=[IO.File]::Open((Join-Path $evidence 'heap.json'),'CreateNew','Write','None')
        try {$stream.CopyTo($output)} finally {$output.Dispose()}
    } finally {$stream.Dispose()}
}

function Test-RecognitionRetirement {
    $script:stage='retirement-initial'
    $counters=[Lexift.Lifecycle.GpuCounters]::new()
    try {
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $marker=Join-Path $directory 'ocr-released'
        Assert-OcrProfile
        if ([IO.Path]::Exists($marker)) {throw 'prior release marker'}
        Save-RetirementPoint 'initial'
        $first=Invoke-RecognitionPass 'cold' 120 1
        $inputTick=[Cards]::Tick()
        Set-CardVisibility $false
        Save-RetirementPoint 'loaded'
        Wait-RecognitionRelease ($first.closed_ms+18000)
        Set-CardVisibility $true
        $second=Invoke-RecognitionPass 'again' 96 2
        $inputTick=[Cards]::Tick()
        Set-CardVisibility $false
        $script:stage='retirement-deadline'
        Save-RetirementPoint 'extended'
        $range=Wait-RecognitionRelease ($second.result_ms+130000) -Final
        if ($range.absent_ms -lt $first.result_ms+125000 -or (Get-RequestCount) -ne 2) {
            throw 'first deadline not superseded'
        }
        Write-Record 'release.json' $range
        Save-RetirementPoint 'released'
        [Threading.Thread]::Sleep(3000)
        Assert-QuietCards
        Save-RetirementPoint 'settled'
        Save-HeapReceipt
        Assert-OcrPackages -Base
        Set-CardVisibility $true
        $third=Invoke-RecognitionPass 'reload' 120 3
        if ($third.start_ms -le $range.seen_ms -or (Get-RequestCount) -ne 3) {throw 'reload failed'}
        Save-RetirementPoint 'reloaded'
        $script:stage='retirement-complete'
    } catch {
        $script:cursor=$null
        throw
    } finally { $counters.Dispose() }
}
