#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

function Export-MarkDocument($Pair,[int]$Width,[int]$Height) {
    Assert-OcrProfile
    Assert-ExternalBindings $bindings
    $png=Join-Path $directory 'capture-copy.png'
    $before=[Native]::Inspect($png,$false)
    Invoke-Control $Pair.main 'anno-copy'
    Wait-RegionClosed $Pair
    Assert-OcrProfile
    Assert-OcrPath $evidence (Join-Path $root 'target/m10/screen') -Directory
    $key=[Native]::Inspect($png,$false)
    if (!$key -or $key -ceq $before -or [IO.FileInfo]::new($png).Length -gt 8MB -or
        $stage -cnotmatch '^(96|120)-watermark-(?:-1|[0-7]|clock|reference)$') {
        throw 'invalid watermark output'
    }
    $hash=[Native]::Hash($png)
    $copy=Join-Path $evidence "$stage-raw.png"
    [IO.File]::Copy($png,$copy,$false)
    if ([Native]::Hash($copy) -cne $hash -or [Native]::Inspect($png,$false) -cne $key) {
        throw 'watermark output changed'
    }
    Write-Record 'mark-images.jsonl' @{stage=$stage;sha=$hash;width=$Width;height=$Height;fresh=$true}
}

function Wait-MarkValue([IntPtr]$Window,[string]$Expected) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
            throw 'lost watermark source'
        }
        $element=[AutomationElement]::FromHandle($Window)
        if ($element.Current.ProcessId -ne $app.Id) {throw 'lost watermark owner'}
        $match=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'anno-value')
        $field=$element.FindFirst([TreeScope]::Descendants,$match)
        if ($null -ne $field -and $field.Current.HasKeyboardFocus) {
            $value=$field.GetCurrentPropertyValue([ValuePattern]::ValueProperty,$true)
            if ($value -isnot [string]) {$value=$field.GetCurrentPattern([TextPattern]::Pattern).DocumentRange.GetText(1024)}
            if (($value -replace "\r\n?","`n").TrimEnd([char]10) -ceq $Expected) {return}
        }
        [Threading.Thread]::Sleep(25)
    } while ($clock.ElapsedMilliseconds -lt 2200)
    throw 'watermark template did not match'
}

function Set-MarkTemplates([IntPtr]$Window) {
    $formats='yyyy/MM/dd','yyyy-MM-dd','yyyy.MM.dd','MM/dd','EEEE','HH:mm','HH:mm:ss',
        'hh:mm a','HH:mm:ss.SSS','yyyy/MM/dd HH:mm','yyyy-MM-dd HH:mm:ss'
    $expected=''
    for ($i=0;$i -lt $formats.Count;$i++) {
        $script:stage="$Scale-preset-$i"
        if ($i) {
            Send-Key $Window 13
            $expected+="`n"
        }
        $choice="anno-option-$i"
        $moved=$false
        $watch=[Diagnostics.Stopwatch]::StartNew()
        do {
            $items=Wait-Controls $Window @('anno-field-next','anno-value')
            $visible=@($items.Keys|Where-Object {$_ -cmatch '^anno-option-[0-9]+$'})
            $mapped=@($visible|ForEach-Object {
                [int]$_.Substring(12) -eq [Array]::IndexOf($formats,$items[$_].name)
            })
            if ($items.ContainsKey($choice) -and $false -notin $mapped -and $items[$choice].enabled) {break}
            if ($watch.ElapsedMilliseconds -gt 2100) {
                $mapping=@($visible|ForEach-Object {
                    [int]$_.Substring(12)*100+[Array]::IndexOf($formats,$items[$_].name)
                })
                Write-Record 'mark-failure.json' @{index=$i;page=$moved;map=$mapping;next=$items['anno-field-next'].enabled}
                [void](Save-Client $Window "$stage-failure")
                throw 'timestamp option not available'
            }
            if (!$moved -and !$items.ContainsKey($choice) -and $items['anno-field-next'].enabled -and
                $visible.Count -and $false -notin $mapped) {
                Invoke-Control $Window 'anno-field-next'
                $moved=$true
            }
            [Threading.Thread]::Sleep(25)
        } while ($true)
        $button=$items[$choice]
        $bar=$items['annotation-toolbar']
        if ($null -eq $bar -or $button.offscreen -or $button.x -lt $bar.x -or
            $button.x+$button.width -gt $bar.x+$bar.width+1 -or $button.y -lt $bar.y -or
            $button.y+$button.height -gt $bar.y+$bar.height+1 -or
            ($i -eq 10 -and $button.width -lt 134*$Scale/96)) {throw 'clipped timestamp option'}
        Invoke-Control $Window $choice
        $expected+='$'+$formats[$i]+'$'
        Wait-MarkValue $Window $expected
        Write-Record 'mark-options.jsonl' @{dpi=$Scale;index=$i;exact=$true;focus=$true
            inside=$true;width=$button.width}
    }
    [void](Save-Client $Window "$Scale-presets")
}

function Set-MarkReference([IntPtr]$Window,[datetime]$At) {
    # Independent literal rendering. A monospaced family and integral
    # baseline step put every example in exactly the same column.
    $lines=foreach ($format in 'yyyy/MM/dd','yyyy-MM-dd','yyyy.MM.dd','MM/dd','dddd','HH:mm',
        'HH:mm:ss','hh:mm tt','HH:mm:ss.000','yyyy/MM/dd HH:mm','yyyy-MM-dd HH:mm:ss') {
        $At.ToString($format,[Globalization.CultureInfo]::InvariantCulture)
    }
    foreach ($digit in 1..9) {$lines+=$lines[8].Substring(0,9)+([string]$digit)*3}
    for ($i=0;$i -lt $lines.Count;$i++) {
        if ($i) {Send-Key $Window 13}
        [Desktop]::Unicode($app.Id,$Window,$lines[$i])
    }
    Wait-MarkValue $Window ($lines -join "`n")
}

function Test-MarkClocks([int]$Scale) {
    foreach ($phase in 'clock','reference') {
        $label="$Scale-watermark-$phase"
        $script:stage=$label
        $pair=Open-Screen $Scale
        $card=$desktopSource.Current
        $x=[int][Math]::Floor(($card.Width-605)/2)
        $y=$card.Height-602
        if ($x -lt 8 -or $y -lt 8 -or $card.TextRect.Y-$card.Y+$card.TextRect.Height -ge $y) {
            throw 'no solid lower field'
        }
        Select-Block $pair $x $y 605 600
        $w=$pair.main
        Send-Key $w 189 16
        [void](Wait-Controls $w @('anno-value','anno-apply') @('anno-watermark'))
        Invoke-Control $w 'anno-value'
        Send-Key $w 65 17
        Send-Key $w 8
        if ($phase -eq 'clock') {
            Set-MarkTemplates $w
            $script:stage=$label
            $start=[datetime]::Now
            if ($start.Millisecond -gt 350) {[Threading.Thread]::Sleep(1030-$start.Millisecond)}
            $start=[datetime]::Now
            Send-Key $w 13 17
            Wait-Absent $w @('anno-value')
            $end=[datetime]::Now
            if ($end -lt $start -or ($start.Ticks-$start.Ticks%10000000) -ne ($end.Ticks-$end.Ticks%10000000)) {
                throw 'ambiguous application interval'
            }
            $elapsed=[Diagnostics.Stopwatch]::StartNew()
            [Threading.Thread]::Sleep(1250)
        } else {
            Set-MarkReference $w $start
            Send-Key $w 13 17
            Wait-Absent $w @('anno-value')
        }
        Select-InkFamily $w 'Consolas'
        Set-InkSwatch $w '256FE3'
        Find-InkProperty $w 'strength'
        Set-InkNumber $w 'strength' 100
        Find-InkProperty $w 'size'
        Set-InkNumber $w 'size' 16
        Find-InkProperty $w 'position'
        Set-InkChoice $w 'position' 6
        if ($phase -eq 'clock') {
            Write-Record 'mark-clock.jsonl' @{dpi=$Scale;low=$start.Millisecond;high=$end.Millisecond
                elapsed_ms=$elapsed.ElapsedMilliseconds;restyled=$true;literal_reference=$false}
        }
        Export-MarkDocument $pair 605 600
        $image=Read-Frame 'capture-copy.png' 605 600
        $image.Dispose()
    }
}
