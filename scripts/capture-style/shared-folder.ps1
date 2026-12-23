using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Start-SharedSource {
    $binary=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/desktop_probe.exe'))
    Assert-OcrPath ([IO.Path]::GetDirectoryName($binary)) (Join-Path $root 'target/platform-check') -Directory
    if ([IO.File]::GetAttributes($binary) -band [IO.FileAttributes]::ReparsePoint){throw 'unexpected desktop probe'}
    $digest=(Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash
    $script:desktopSource=Start-CaptureSource -Dpi $scale
    if ($desktopSource.Process.MainModule.FileName -ine $binary -or
        (Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -cne $digest){throw 'desktop probe changed'}
    foreach($card in $desktopSource.Displays) {
        $bounds=[Desktop]::Client($desktopSource.Pid,[IntPtr]$card.Hwnd)
        Add-Member -InputObject $card -NotePropertyMembers @{
            X=$bounds.Left;Y=$bounds.Top;Width=$bounds.Width;Height=$bounds.Height
        }
    }
    Write-Record 'checks.jsonl' @{test="$scale-controlled-desktop";sha256=$digest;displays=2}
}

function Confirm-SharedResult([string]$Folder,[int]$From,[int]$To){
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-OcrProfile
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6000){throw 'new quick save did not appear'}
        $known=0
        $next=$null
        $writing=$false
        foreach($name in 'exports','exports 2'){
            $place=Join-Path $directory $name
            if ([Lexift.Installation.Native]::Inspect($place,$true) -cne $places[$name]){throw 'destination changed'}
            foreach($file in [IO.Directory]::GetFileSystemEntries($place)){
                $leaf=[IO.Path]::GetFileName($file)
                if ($leaf -cmatch '^\.lexift-next-[a-zA-Z0-9]+\.part$'){$writing=$true;continue}
                if ($leaf -cnotmatch '^文档 2\.0-[0-9]{8}-[0-9]{6}-[0-9]{3}(?:-[2-9])?\.png$'){throw 'unexpected file'}
                if ($published.ContainsKey($file)){
                    if ([Lexift.Installation.Native]::Hash($file) -cne $published[$file]){throw 'earlier image modified'}
                    ++$known
                } else {
                    if ($name -cne $Folder -or $null -ne $next){throw 'unexpected directory or duplicate output'}
                    $next=$file
                }
            }
        }
        if ($known -ne $published.Count){throw 'missing earlier result'}
        if ($next -and !$writing){break}
        [Threading.Thread]::Sleep(33)
    }while($true)
    $hash=[Lexift.Installation.Native]::Hash($next)
    $leaf=[IO.Path]::GetFileName($next)
    $checked=python -I -B $sharedDecoder $identity $Folder $leaf $axis $From $To $hash|ConvertFrom-Json
    if ($LASTEXITCODE -or !$checked.rgba){throw 'invalid quick-save pixels'}
    if ([Lexift.Installation.Native]::Hash($next) -cne $hash){throw 'image changed during readback'}
    $published[$next]=$hash
    if ($LongCrop -and $published.Count -eq 5){
        if ($From -ne 240 -or $To -ne 361){throw 'wrong long image reference'}
        $script:longOriginal=$next
    }
    Write-Record 'checks.jsonl' @{test=$stage;position=$published.Count;first_folder=($Folder -ceq 'exports')
        axis=$axis;offset=$From;last=$To;pixels=$checked.pixels;rgba=$checked.rgba}
}

function Save-SharedRectangle([int]$Offset,[string]$Folder) {
    $script:stage="$scale-static-$Offset"
    Show-Document $Offset
    $pair=Open-Screen $scale
    Select-Block $pair 600 340 450 380
    [Desktop]::QuickSave($app.Id,$pair.main)
    Wait-RegionClosed $pair
    Confirm-SharedResult $Folder $Offset $Offset
}

function Open-SharedScroll([int]$Last) {
    $script:stage="$scale-shared-scroll-$Last"
    Show-Document 240
    $pair=Open-Screen $scale
    Select-Block $pair 600 340 450 380
    Send-Key $pair.main 76
    $script:bar=Wait-Window $scrollTitle
    Wait-ScrollSize 0
    foreach ($window in $pair.main,$pair.second) {
        $timer=[Diagnostics.Stopwatch]::StartNew()
        while ([Desktop]::Alive($app.Id,$window)){
            if ($timer.ElapsedMilliseconds -gt 2800){throw 'frozen owner retained'}
            [Threading.Thread]::Sleep(25)
        }
    }
    Show-Document $Last
    Wait-ScrollSize ($Last-240)
}

function Set-SharedEditorFolder {
    $target=if($Language -eq 'zh'){'更改快速保存目录'}else{'Change quick save folder'}
    $query=[PropertyCondition]::new([AutomationElement]::NameProperty,$target)
    $before=[Lexift.Installation.Native]::Hash($prefs)
    Set-StylePicker 'first'
    Invoke-Control $editor 'picture-quick-options'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($timer.ElapsedMilliseconds -gt 2750 -or [Desktop]::GetForegroundWindow() -ne $editor -or
            ![Desktop]::Owned($app.Id,$editor)){throw 'editor menu unavailable'}
        $nodes=[AutomationElement]::FromHandle($editor).FindAll([TreeScope]::Descendants,$query)
        $items=@($nodes|Where-Object{
            $_.Current.ProcessId -eq $app.Id -and $_.Current.IsEnabled -and ! $_.Current.IsOffscreen -and
            $_.Current.ControlType -in [ControlType]::Button,[ControlType]::MenuItem
        })
        if ($items.Count -gt 1){throw 'ambiguous directory action'}
        if ($items.Count -eq 1){break}
        [Threading.Thread]::Sleep(31)
    }while($true)
    $rect=$items[0].Current.BoundingRectangle
    $client=[Desktop]::Client($app.Id,$editor)
    if ($rect.IsEmpty -or $rect.Left -lt $client.Left -or $rect.Top -lt $client.Top -or
        $rect.Right -gt $client.Right+1 -or $rect.Bottom -gt $client.Bottom+1){throw 'unverified menu bounds'}
    [Desktop]::Click($app.Id,$editor,[int]($rect.Left+$rect.Width/2),[int]($rect.Top+$rect.Height/2))
    [Threading.Thread]::Sleep(180)
    Wait-SharedEditor
    $timer.Restart()
    while ([Lexift.Installation.Native]::Hash($prefs) -ceq $before) {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 3000){throw 'editor did not change the shared destination'}
        [Threading.Thread]::Sleep(32)
    }
    Set-StylePicker 'cancel'
    [Threading.Thread]::Sleep(155)
}

function Wait-SharedEditor {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-OcrProfile
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 4800 -or
            [Desktop]::GetForegroundWindow() -ne $editor){throw 'editor not ready for quick save'}
        $view=Wait-Controls $editor @('picture-dimensions','picture-quick-options','picture-undo')
        if ($view['picture-dimensions'].name -cne $dims -or $view['picture-undo'].enabled){
            throw 'editor changed the captured pixels'
        }
        if ($view['picture-quick-options'].enabled -and !$view.ContainsKey('picture-output-cancel')){return}
        [Threading.Thread]::Sleep(26)
    }while($true)
}

function Assert-SharedHistory {
    $historyTitle=if($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $staticName=if ($Language -eq 'zh'){'截图'}else{'Screenshot'}
    $scrollName=if ($Language -eq 'zh'){'长截图'}else{'Scrolling capture'}
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'seeded history'}
    Set-TestFocus
    [Desktop]::Move(($display.Work.Left+230),($display.Work.Top+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:hw=Wait-Window $historyTitle
    [void](Wait-Style 'images-edit')
    if ($TrayHistory){Place-SharedHistory}
    $items=@($lastTree.Keys|Where-Object {$_ -cmatch '^images-row-\d+$'}|ForEach-Object {$lastTree[$_].name})
    $barSize=if($horizontal){'589 × 380'}else{'450 × 519'}
    $editedSize=if($horizontal){'571 × 380'}else{'450 × 501'}
    if ($items.Count -ne 4 -or
        @($items|Where-Object {$_.StartsWith("$staticName · 450 × 380 · ")}).Count -ne 2 -or
        @($items|Where-Object {$_.StartsWith("$scrollName · $barSize · ")}).Count -ne 1 -or
        @($items|Where-Object {$_.StartsWith("$scrollName · $editedSize · ")}).Count -ne 1){
        throw 'wrong origins after cross-entry saves'
    }
    $client=[Desktop]::Client($app.Id,$hw)
    $area=$lastTree['images-preview'].bounds
    $pixels=Save-Client $hw "$scale-shared-origins"
    $w,$h=if($horizontal){571,380}else{450,501}
    $fit=Measure-HistoryPreview $pixels ($area.Left-$client.Left) ($area.Top-$client.Top) `
        $area.Width $area.Height $w $h $scale $mode
    Write-Record 'checks.jsonl' @{test="$stage/fit";source=@($w,$h);fit=$fit}
    if ($TrayHistory){
        $expected=@("$scrollName · $editedSize","$staticName · 450 × 380",
            "$scrollName · $barSize","$staticName · 450 × 380")
        $reference=Read-TrayHistoryDigest $expected
        Write-Record 'checks.jsonl' @{test="$stage/ordered";ordered=$reference;origins=4}
    }
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    Write-Record 'checks.jsonl' @{test=$stage;actual_origins=4;captures=2;long_images=2;outputs=5}
    if ($TrayHistory){Test-SharedTrayHistory $expected $reference $w $h}
}

function Test-SharedFolder {
    $horizontal=$scale -eq 120
    $axis=if ($horizontal){'Horizontal'}else{'Vertical'}
    $display=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
    $scrollTitle=if($Language -eq 'zh'){'Lexift Next · 长截图'}else{'Lexift Next · Scrolling capture'}
    $editorTitle=if($Language -eq 'zh'){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
    $session=$app.Id
    Set-StylePicker 'first'
    Save-SharedRectangle 97 'exports'
    Open-SharedScroll 313
    foreach ($answer in 'cancel','second'){
        $script:stage="$scale-scroll-folder-$answer"
        Set-StylePicker $answer
        $old=[Lexift.Installation.Native]::Hash($prefs)
        Invoke-Control $bar 'capture-scroll-options'
        Invoke-Control $bar 'capture-scroll-directory'
        [Threading.Thread]::Sleep(430)
        if ((Wait-Window $scrollTitle) -ne $bar){throw 'toolbar changed on picker return'}
        Wait-ScrollSize 73
        if (([Lexift.Installation.Native]::Hash($prefs) -ceq $old) -ne ($answer -ceq 'cancel')){
            throw 'directory commit disagrees with picker'
        }
    }
    Set-StylePicker 'cancel'
    Show-Document 379
    Wait-ScrollSize 139
    [Desktop]::QuickSave($app.Id,$bar)
    Wait-Window $scrollTitle -Closed
    Confirm-SharedResult 'exports 2' 240 379
    Save-SharedRectangle 482 'exports 2'
    Open-SharedScroll 361
    Send-Key $bar 69
    $editor=Wait-Window $editorTitle
    Wait-Window $scrollTitle -Closed
    Stop-OcrSource $desktopSource
    $dims=if($horizontal){'571 × 380 px'}else{'450 × 501 px'}
    foreach ($folder in 'exports 2','exports') {
        $script:stage="$scale-editor-folder-$($published.Count)"
        Wait-SharedEditor
        if ($folder -ceq 'exports'){Set-SharedEditorFolder}
        if ((Wait-Window $editorTitle) -ne $editor){throw 'editor replaced'}
        Wait-SharedEditor
        [Desktop]::QuickSave($app.Id,$editor)
        Confirm-SharedResult $folder 240 361
        Wait-SharedEditor
    }
    if ($app.Id -ne $session -or $published.Count -ne 5){throw 'expected a single host'}
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    $script:stage="$scale-shared-origins"
    Assert-SharedHistory
    if ($LongCrop){Test-LongHistoryCrop}
    Stop-Style
    Start-Style
    Save-SharedRectangle 537 'exports'
    if ($published.Count -ne 6){throw 'missing shared output after restart'}
    if ($TrayHistory) {
        Stop-OcrSource $desktopSource
        $name=if ($Language -eq 'zh'){'截图'}else{'Screenshot'}
        Test-SharedTrayHistory @("$name · 450 × 380") '' 450 380
    }
    foreach($name in 'capture-copy.png','scroll-copy.png','copied.png','output.png'){
        if ([IO.Path]::Exists((Join-Path $directory $name))){throw 'quick action copied or opened a manual output'}
    }
    Write-Record 'checks.jsonl' @{test="$scale-shared-folder";one_host=5;total=6;editor_changed=$true;restart=$true}
}
