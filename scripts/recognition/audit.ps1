using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

function Assert-RegionBinary {
    $script:stage='audit-native-build'
    if ([IO.Path]::GetExtension($executable) -ine '.exe') {throw 'native test binary required'}
    # A build without this test gate must never receive a foreground gesture.
    $stream=[IO.File]::OpenRead($executable)
    try {
        $marker='ocr-region-proof'
        $tail=''
        $block=[byte[]]::new(131072)
        while (($n=$stream.Read($block,0,$block.Length)) -gt 0) {
            $text=$tail+[Text.Encoding]::ASCII.GetString($block,0,$n)
            if ($text.Contains($marker,[StringComparison]::Ordinal)) {return}
            $tail=$text.Substring([Math]::Max(0,$text.Length-$marker.Length+1))
        }
        throw 'missing native audit marker'
    } finally {$stream.Dispose()}
}

# Operate only on the two freeze.exe cards already authorized by run.ps1.
# The file checker gets local clip rectangles, never desktop coordinates.
function New-RegionPlan([object[]]$Cards, [ValidateSet('Seam','Gap')][string]$Mode) {
    if ($Cards.Count -ne 2 -or 96 -notin $Cards.Dpi -or 120 -notin $Cards.Dpi) {throw 'two cards required'}
    foreach ($axis in 'x','y') {
        $sorted=@($Cards | Sort-Object $axis)
        $low,$high=$sorted
        $u,$du,$v,$dv=if ($axis -ceq 'x') {'X','Width','Y','Height'} else {'Y','Height','X','Width'}
        if ($low.$u+$low.$du -eq $high.$u) {break}
    }
    if ($low.$u+$low.$du -ne $high.$u) {throw [PlatformNotSupportedException]::new('adjacent displays required')}
    $first=[Math]::Max([int]$low.$v,[int]$high.$v)
    $last=[Math]::Min([int]($low.$v+$low.$dv),[int]($high.$v+$high.$dv))
    $missing='none'
    $reverseV=$false
    if ($Mode -eq 'Seam') {
        $left=$high.$u-160
        $wide,$tall=379,113
        if ($last-$first -lt 161) {throw [PlatformNotSupportedException]::new('seam too short')}
        $top=$first+24
    } else {
        $left=$high.$u-80
        $wide,$tall=160,112
        if ($last-$first -lt 80) {throw [PlatformNotSupportedException]::new('corner too short')}
        # Missing 80 x 40. A diagonal with two on-card endpoints crosses
        # the common edge 16 pixels inside the shorter display.
        if ([Math]::Abs([int]($low.$v-$high.$v)) -ge 48) {
            $top=$first-40
            $reverseV=$low.$v -gt $high.$v
            $missing=if ($reverseV) {'low-start'} else {'high-start'}
        } elseif ([Math]::Abs([int](($low.$v+$low.$dv)-($high.$v+$high.$dv))) -ge 48) {
            $top=$last-72
            $reverseV=$low.$v+$low.$dv -gt $high.$v+$high.$dv
            $missing=if ($reverseV) {'high-end'} else {'low-end'}
        } else {throw [PlatformNotSupportedException]::new('no qualifying physical gap')}
    }
    $x,$y,$width,$height=if ($axis -ceq 'x') {$left,$top,$wide,$tall} else {$top,$left,$tall,$wide}
    $v1,$v2=if ($reverseV) {($top+$tall),$top} else {$top,($top+$tall)}
    $startX,$startY,$endX,$endY=if ($axis -ceq 'x') {$left,$v1,($left+$wide),$v2} else {$v1,$left,$v2,($left+$wide)}
    $clips=@(foreach ($card in $sorted) {
        $r=$card.TextRect
        if ($null -eq $r -or ($x -lt $r.X+$r.Width -and $r.X -lt $x+$width -and
            $y -lt $r.Y+$r.Height -and $r.Y -lt $y+$height)) {throw 'not a blank card intersection'}
        $x1=[Math]::Max(0,[int]($card.X-$x))
        $y1=[Math]::Max(0,[int]($card.Y-$y))
        $x2=[Math]::Min([int]$width,[int]($card.X+$card.Width-$x))
        $y2=[Math]::Min([int]$height,[int]($card.Y+$card.Height-$y))
        if ($x2 -le $x1 -or $y2 -le $y1) {throw 'empty card intersection'}
        @{dpi=$card.Dpi;x=$x1;y=$y1;w=($x2-$x1);h=($y2-$y1)}
    })
    # Mirror the exact ten integer steps in Desktop.DragWithCheck, in both directions.
    foreach ($back in $false,$true) {
        $ax,$ay,$bx,$by=if ($back) {$endX,$endY,$startX,$startY} else {$startX,$startY,$endX,$endY}
        for ($i=0;$i -le 10;$i++) {
            $px=$ax+[Math]::Truncate(($bx-$ax)*$i/10.0)
            $py=$ay+[Math]::Truncate(($by-$ay)*$i/10.0)
            $hits=@($sorted | Where-Object {$_.X -le $px -and $px -lt $_.X+$_.Width -and $_.Y -le $py -and $py -lt $_.Y+$_.Height})
            if ($hits.Count -ne 1) {throw 'gesture exits fixture'}
        }
    }
    return @{
        x1=$startX;y1=$startY;x2=$endX;y2=$endY
        area=@{width=$width;height=$height;axis=$axis;missing=$missing;clips=$clips;negative=($x -lt 0 -or $y -lt 0)}
    }
}

function New-RegionAudit([hashtable]$Setup) {
    $script:stage='audit-init'
    Assert-OcrProfile
    Assert-OcrPath $evidence (Join-Path $root 'target/m9/recognition') -Directory
    if ($RegionAudit -ne 'Late') {
        try {$script:regionPlan=New-RegionPlan $desktopSource.Displays $RegionAudit}
        catch [PlatformNotSupportedException] {
            $script:stage='audit-topology-unavailable'
            throw
        }
    }
    $script:proof=Join-Path $directory 'ocr-region-proof'
    $script:progressTitle=if ($Language -eq 'zh') {'Lexift Next · 正在识别'} else {'Lexift Next · Recognizing text'}
    $Setup.audit=$RegionAudit.ToLowerInvariant()
    $Setup.dpi=if ($RegionAudit -eq 'Late') {$AuditDpi} else {0}
    $Setup.fixture=(Get-FileHash -LiteralPath $desktopSource.Process.StartInfo.FileName).Hash
    $count=if ($RegionAudit -eq 'Late') {3} else {2}
    New-Item -ItemType Directory -Path $proof -ErrorAction Stop | Out-Null
    Assert-OcrPath $proof $directory -Directory
    $script:slots=@{}
    foreach ($id in 1..$count) {
        $path=Join-Path $proof $id
        New-Item -ItemType Directory -Path $path -ErrorAction Stop | Out-Null
        $script:slots[$id]=[Native]::Inspect($path,$true)
        if (-not $slots[$id]) {throw 'missing proof directory'}
    }
    [IO.File]::Open((Join-Path $proof $Setup.audit),[IO.FileMode]::CreateNew).Dispose()
}

function Get-RegionSlot([int]$Id) {
    Assert-OcrProfile
    $path=Join-Path $proof $Id
    if (-not $slots.ContainsKey($Id) -or [Native]::Inspect($path,$true) -cne $slots[$Id]) {throw 'changed proof directory'}
    foreach ($marker in 'unexpected-pixels','mismatch','timeout') {
        if ([Native]::Inspect((Join-Path $path $marker),$false)) {
            $script:stage="audit-$Id-$marker"
            throw 'controlled observation failed'
        }
    }
    return $path
}

function Assert-RegionSource {
    if ($app.HasExited -or $server.HasExited -or $desktopSource.Closed -or $desktopSource.Process.HasExited -or
        $desktopSource.Process.Id -ne $desktopSource.Pid) {throw 'controlled fixture exited'}
    foreach ($card in $desktopSource.Displays) {
        $w=[IntPtr]$card.Hwnd
        if (-not [Desktop]::Owned($desktopSource.Pid,$w) -or [Desktop]::GetDpiForWindow($w) -ne $card.Dpi) {throw 'source owner changed'}
        $client=[Desktop]::Client($desktopSource.Pid,$w)
        if ($client.Left -ne $card.X -or $client.Top -ne $card.Y -or $client.Width -ne $card.Width -or
            $client.Height -ne $card.Height) {throw 'source area changed'}
    }
}

function Set-RegionPalette([ValidateSet(0,1)][int]$Index) {
    Assert-RegionSource
    $desktopSource.Process.StandardInput.WriteLine("palette $Index")
    $reply=Read-OcrSourceReply $desktopSource.Process
    if (-not $reply.Ok -or $reply.Displays.Count -ne 2) {throw 'palette change failed'}
    foreach ($c in $desktopSource.Displays) {
        $card=@($reply.Displays | Where-Object Hwnd -eq $c.Hwnd)
        if ($card.Count -ne 1) {throw 'invalid refreshed card'}
        $updated=$card[0]
        $expected=if ($c.Dpi -eq 96) {('#24465B','#C27334')[$Index]} else {('#584676','#57724F')[$Index]}
        if ($updated.Color -cne $expected -or $updated.Dpi -ne $c.Dpi) {throw 'wrong palette'}
        foreach ($field in 'X','Y','Width','Height') {
            if ($updated.$field -ne $c.$field -or $updated.TextRect.$field -ne $c.TextRect.$field) {throw 'card moved'}
        }
    }
    if ([Desktop]::DwmFlush() -lt 0) {throw 'source update stalled'}
    Assert-RegionSource
}

function Test-RegionPixels {
    $plan=$regionPlan
    $area=$plan.area
    foreach ($id in 1,2) {
        $script:stage="audit-$id-freeze"
        $from=$area.clips[$id-1].dpi
        $to=$area.clips[2-$id].dpi
        $sx,$sy,$ex,$ey=if ($id -eq 1) {$plan.x1,$plan.y1,$plan.x2,$plan.y2} else {$plan.x2,$plan.y2,$plan.x1,$plan.y1}
        Set-RegionPalette ($id-1)
        $pair=Open-Region $from
        Wait-Controls $pair.main @('region-hint') | Out-Null
        # Both authorized HWNDs repaint under the still-open frozen overlays.
        Set-RegionPalette (2-$id)
        if ([Desktop]::GetForegroundWindow() -ne $pair.main -or [Desktop]::GetDpiForWindow($pair.second) -ne $to) {throw 'overlay moved'}
        $script:stage="audit-$id-drag"
        [Desktop]::DragWithCheck($app.Id,$pair.main,$sx,$sy,($ex-$sx),($ey-$sy),[Action]{
            $nodes=Wait-Controls $pair.second @('region-dimensions')
            $cursorAtEnd=[Desktop]::Cursor()
            if ($nodes['region-dimensions'].name -cne "$($area.width) × $($area.height)" -or
                $cursorAtEnd.X -ne $ex -or $cursorAtEnd.Y -ne $ey) {throw 'physical drag changed'}
        })
        Wait-RegionClosed $pair
        $script:stage="audit-$id-empty"
        try {$result=Wait-ErrorResult} catch {
            $null=Get-RegionSlot $id
            throw
        }
        $tree=Wait-Controls $result @('ocr-error','ocr-retry')
        $empty=if ($Language -eq 'zh') {'未识别到文字，请选择文字更清晰的区域。'} else {'No text found. Select an area with clearer text.'}
        if ($tree['ocr-error'].name -cne $empty -or (Get-RequestCount) -ne 0 -or
            [Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero) {throw 'unexpected result for blank crop'}
        [Desktop]::Close($app.Id,$result)
        Wait-Window $resultsTitle -Closed
        $script:stage="audit-$id-png"
        $png=Join-Path (Get-RegionSlot $id) 'input.png'
        $copy=Join-Path $evidence "input-$id.png"
        Assert-OcrPath $png $proof
        Assert-OcrPath $evidence (Join-Path $root 'target/m9/recognition') -Directory
        if ([IO.FileInfo]::new($png).Length -gt 262144) {throw 'oversized observation'}
        $hash=[Native]::Hash($png)
        [IO.File]::Copy($png,$copy,$false)
        if ([Native]::Hash($copy) -cne $hash) {throw 'changed observation'}
        Write-Record 'region.jsonl' @{id=$id;from=$from;to=$to;before=($id-1);after=(2-$id);area=$area;empty=$true;requests=(Get-RequestCount);hash=$hash}
    }
}

function Wait-RegionMarker([int]$Id,[string]$Name,[int]$Limit=3000) {
    $script:stage="audit-$Id-$Name"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-RegionSource
        $file=Join-Path (Get-RegionSlot $Id) $Name
        if ([Native]::Inspect($file,$false)) {
            if ([IO.FileInfo]::new($file).Length -ne 0) {throw 'invalid marker'}
            return
        }
        if ($timer.ElapsedMilliseconds -gt $Limit) {throw 'missing worker observation'}
        [Threading.Thread]::Sleep(16)
    } while ($true)
}

function Assert-RegionQuiet([IntPtr]$Expected,[int]$Interval=0) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-RegionSource
        if ((Get-RequestCount) -ne 0 -or [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground -or
            [Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero -or [Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero -or
            [Desktop]::Find($app.Id,$progressTitle) -ne $Expected -or
            ($Expected -ne [IntPtr]::Zero -and [Desktop]::FindExcept($app.Id,$progressTitle,$Expected) -ne [IntPtr]::Zero)) {
            throw 'unexpected callback, projection or focus'
        }
        if ($timer.ElapsedMilliseconds -ge $Interval) {break}
        [Threading.Thread]::Sleep(20)
    } while ($true)
}

function Write-RegionStep([int]$Id,[string]$Step,[int]$Active) {
    if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'card lost foreground'}
    Write-Record 'region.jsonl' @{id=$Id;phase=$Step;active=$Active;requests=(Get-RequestCount);foreground=$true}
}

function Assert-RegionProgress([IntPtr]$Window) {
    # The shared appearance reader intentionally does not expose these IDs.
    # Restrict both queries to the previously confirmed passive progress HWND.
    $wanted=if ($Language -eq 'zh') {
        @{'ocr-pending'='正在识别文字…';'ocr-cancel'='取消识别'}
    } else {
        @{'ocr-pending'='Recognizing text…';'ocr-cancel'='Cancel recognition'}
    }
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-RegionQuiet $Window
        if (-not [Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetDpiForWindow($Window) -ne $AuditDpi) {throw 'wrong progress window'}
        $found=0
        try {
            $element=[AutomationElement]::FromHandle($Window)
            if ($element.Current.ProcessId -ne $app.Id) {throw 'wrong UIA root'}
            $request=$uiaCache.Activate()
            try {
                foreach ($key in $wanted.Keys) {
                    $filter=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$key)
                    $nodes=$element.FindAll([TreeScope]::Descendants,$filter)
                    if ($nodes.Count -gt 1) {throw 'duplicate progress control'}
                    if ($nodes.Count -eq 1) {
                        $item=$nodes[0].Cached
                        if ($item.Name -ceq $wanted[$key] -and -not $item.IsOffscreen -and
                            -not $item.BoundingRectangle.IsEmpty -and ($key -ne 'ocr-cancel' -or $item.IsEnabled)) {++$found}
                    }
                }
            } finally {$request.Dispose()}
        } catch [ElementNotAvailableException] {$found=0}
        if ($found -eq 2) {
            Assert-RegionQuiet $Window
            return
        }
        [Threading.Thread]::Sleep(20)
    } while ($clock.ElapsedMilliseconds -lt 2400)
    throw 'missing accessible progress'
}

function Open-HeldRegion([int]$Id) {
    $script:stage="audit-$Id-recognize"
    Assert-RegionQuiet ([IntPtr]::Zero)
    $pair=Open-Region $AuditDpi
    $line=$desktopSource.Current.TextRect
    if ($Id -eq 2) {
        [Desktop]::Drag($app.Id,$pair.main,($line.X+$line.Width),($line.Y+$line.Height),(-$line.Width),(-$line.Height))
    } else {
        [Desktop]::Drag($app.Id,$pair.main,$line.X,$line.Y,$line.Width,$line.Height)
    }
    Wait-RegionClosed $pair
    Wait-RegionMarker $Id 'held' 8500
    $script:stage="audit-$Id-progress"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $window=[Desktop]::Find($app.Id,$progressTitle)
        if ($window -ne [IntPtr]::Zero) {break}
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 2500) {throw 'missing passive progress'}
        [Threading.Thread]::Sleep(15)
    } while ($true)
    Assert-RegionProgress $window
    Write-RegionStep $Id 'held' $Id
    return $window
}

function Stop-HeldRegion([int]$Id,[IntPtr]$Window) {
    $script:stage="audit-$Id-stop"
    Assert-RegionQuiet $Window
    if ($Id -eq 1) {
        if ([Lexift.Background.Source]::Free(1,84)) {throw 'missing owned hotkey'}
        [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,84,18)
        $method='hotkey'
    } else {
        [Desktop]::Close($app.Id,$Window)
        $method='close'
    }
    Wait-Window $progressTitle -Closed
    Wait-RegionMarker $Id 'cancelled'
    if ([Desktop]::Alive($app.Id,$Window)) {throw 'old progress retained'}
    Assert-RegionQuiet ([IntPtr]::Zero)
    Write-RegionStep $Id $method 0
}

function Release-RegionAnswer([int]$Id,[IntPtr]$Expected,[int]$Active) {
    $script:stage="audit-$Id-release"
    Assert-RegionQuiet $Expected
    [IO.File]::Open((Join-Path (Get-RegionSlot $Id) 'release'),[IO.FileMode]::CreateNew).Dispose()
    if ($Id -eq 3) {
        Wait-RegionMarker $Id 'current-return'
        Write-Record 'region.jsonl' @{id=$Id;phase='current-return'}
    } else {
        Wait-RegionMarker $Id 'stale-return'
        Assert-RegionQuiet $Expected 450
        if ($Expected -ne [IntPtr]::Zero) {Assert-RegionProgress $Expected}
        Write-RegionStep $Id 'stale-return' $Active
    }
}

function Test-DelayedRegion {
    $scale=$AuditDpi
    $origin=$displays | Where-Object Dpi -eq $scale | Select-Object -First 1
    $first=Open-HeldRegion 1
    Stop-HeldRegion 1 $first
    Release-RegionAnswer 1 ([IntPtr]::Zero) 0
    $second=Open-HeldRegion 2
    Stop-HeldRegion 2 $second
    # Start the same successful selection before releasing the retired worker.
    $current=Open-HeldRegion 3
    Release-RegionAnswer 2 $current 3
    Release-RegionAnswer 3 $current 3
    $script:stage='audit-3-translation'
    $w=Wait-Translator -Passive
    Wait-TranslationResult $w
    Assert-Request 1 $desktopSource.Text
    Wait-Window $progressTitle -Closed
    if ([Desktop]::Alive($app.Id,$current) -or [Desktop]::Find($app.Id,$resultsTitle) -ne [IntPtr]::Zero -or
        [Desktop]::FindExcept($app.Id,$title,$w) -ne [IntPtr]::Zero) {throw 'multiple results'}
    Write-RegionStep 3 'translated' 0
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
}

function Test-RegionAudit {
    if ($RegionAudit -eq 'Late') {Test-DelayedRegion} else {Test-RegionPixels}
    $script:stage='audit-proof'
    foreach ($id in $slots.Keys) {
        $folder=Get-RegionSlot $id
        $names=if ($RegionAudit -ne 'Late') {'input.png'} elseif ($id -eq 3) {
            'current-return','held','release'
        } else {'cancelled','held','release','stale-return'}
        $actual=@([IO.Directory]::EnumerateFileSystemEntries($folder) | ForEach-Object {[IO.Path]::GetFileName($_)} | Sort-Object)
        if (($actual -join ',') -cne ($names -join ',')) {throw 'unexpected proof state'}
        foreach ($name in $actual) {
            if ($name -cne 'input.png') {Wait-RegionMarker $id $name}
        }
        Write-Record 'slots.jsonl' @{id=$id;files=$actual}
    }
}

function Confirm-RegionAudit {
    $script:stage='audit-replay'
    # Stop the local listener after the app exits, before counting final requests.
    if ($server.HasExited) {throw 'listener ended early'}
    $server.StandardInput.Close()
    if (-not $server.WaitForExit(3000) -or $server.ExitCode -ne 0) {throw 'listener shutdown failed'}
    $hash=(Get-FileHash -LiteralPath $executable).Hash
    if ($hash -cne $setup.hash) {throw 'tested binary changed'}
    $summary=& $server.StartInfo.FileName -B -I (Join-Path $PSScriptRoot 'audit.py') --measure $stamp $hash
    if ($LASTEXITCODE -ne 0) {throw 'region replay rejected'}
    Write-Record 'verified.json' ($summary | ConvertFrom-Json -Depth 6)
    Write-Host "Verified $RegionAudit $Language with independent evidence"
}
