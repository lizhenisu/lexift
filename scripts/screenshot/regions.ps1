using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Drawing
using namespace System.Windows.Automation

function Open-RegionList([int]$Scale) {
    Set-OcrSourceForeground $desktopSource -Dpi $Scale
    $card=$desktopSource.Current
    [Desktop]::Move(($card.X+118),($card.Y+188))
    [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,32,18)
    $panel=Wait-Window 'Lexift Next'
    Invoke-PanelCommand $panel 'qyys' 'capture.regions'
    $list=Wait-Window $regionTitle
    if ([Desktop]::GetDpiForWindow($list) -ne $Scale){throw 'saved regions on wrong display'}
    [void](Wait-Controls $list @('region-library','region-close'))
    return $list
}

function Wait-RegionItem([IntPtr]$Window,[string]$Name) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $rows=Read-Controls $Window
        foreach ($id in $rows.Keys){
            if ($id -match '^region-item-\d+$' -and $rows[$id].name.StartsWith($Name+' · ')){return $id}
        }
        [Threading.Thread]::Sleep(50)
    }while($timer.ElapsedMilliseconds -lt 3200)
    throw 'saved row not displayed'
}

function Test-Library([int]$Scale) {
    $script:stage="$Scale-presets-empty"
    $list=Open-RegionList $Scale
    [void](Wait-Controls $list @('region-add'))
    Save-Client $list $stage |Out-Null
    Send-Key $list 27
    Wait-Window $regionTitle -Closed
    $script:stage="$Scale-presets-create"
    $pair=Open-Screen $Scale
    Select-Block $pair 307 164 308 169
    Invoke-Control $pair.main 'anno-output-more'
    [void](Wait-Controls $pair.main @('capture-save-area','capture-quick-folder'))
    Save-Client $pair.main "$stage-options"|Out-Null
    Invoke-Control $pair.main 'capture-save-area'
    $list=Wait-Window $regionTitle
    [void](Wait-Controls $list @('region-name','region-commit'))
    $name="窗口 $Scale"
    [Desktop]::Unicode($app.Id,$list,$name)
    [Threading.Thread]::Sleep(140)
    Save-Client $list $stage | Out-Null
    Send-Key $list 13
    Wait-Window $regionTitle -Closed
    if ([Desktop]::GetForegroundWindow() -ne $pair.main){throw 'preset editor did not restore original board'}
    [void](Wait-Controls $pair.main @('anno-copy','capture-size'))
    Send-Key $pair.main 87 17
    Wait-RegionClosed $pair
    $script:stage="$Scale-presets-rename"
    $list=Open-RegionList $Scale
    $item=Wait-RegionItem $list $name
    Invoke-Control $list $item
    Send-Key $list 113
    [void](Wait-Controls $list @('region-name','region-commit'))
    $rename="Region $Scale"
    Send-Key $list 65 17
    [Desktop]::Unicode($app.Id,$list,$rename)
    [Threading.Thread]::Sleep(80)
    Invoke-Control $list 'region-commit'
    $item=Wait-RegionItem $list $rename
    Save-Client $list $stage |Out-Null
    $script:stage="$Scale-presets-fresh"
    Set-SourcePalette 1
    if ([Desktop]::GetForegroundWindow() -ne $list){throw 'palette changed focus'}
    Send-Key $list 13
    Wait-Window $regionTitle -Closed
    $pair=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    Wait-Switch $pair '308 × 169'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 308 169
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    $script:stage="$Scale-presets-update"
    $list=Open-RegionList $Scale
    Invoke-Control $list 'region-reselect'
    Wait-Window $regionTitle -Closed
    $pair=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    $c=$desktopSource.Current
    [Desktop]::Drag($app.Id,$pair.main,($c.X+222),($c.Y+165),223,177)
    $tree=Wait-Controls $pair.main @('capture-size','capture-region-save')
    if ($tree['capture-size'].name -cne '224 × 178'){throw 'incorrect replacement size'}
    Invoke-Control $pair.main 'capture-region-save'
    $list=Wait-Window $regionTitle
    [void](Wait-Controls $list @('region-commit'))
    Save-Client $list $stage |Out-Null
    Invoke-Control $list 'region-commit'
    Wait-Window $regionTitle -Closed
    Wait-RegionClosed $pair
    Set-SourcePalette 0
    $script:stage="$Scale-presets-check"
    $list=Open-RegionList $Scale
    if ((Wait-RegionItem $list $rename) -ne $item){throw 'update replaced stable identity'}
    Invoke-Control $list 'region-use'
    Wait-Window $regionTitle -Closed
    $pair=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    Wait-Switch $pair '224 × 178'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 224 178
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    $script:stage="$Scale-presets-delete"
    $list=Open-RegionList $Scale
    Send-Key $list 46
    [void](Wait-Controls $list @('region-commit'))
    Send-Key $list 27
    if((Wait-RegionItem $list $rename) -ne $item){throw 'cancel removed a preset'}
    Invoke-Control $list 'region-remove'
    [void](Wait-Controls $list @('region-commit'))
    Save-Client $list $stage|Out-Null
    Invoke-Control $list 'region-commit'
    [Threading.Thread]::Sleep(240)
    $rows=Wait-Controls $list @('region-add')
    if($rows.ContainsKey($item)){throw 'delete did not commit'}
    Invoke-Control $list 'region-close'
    Wait-Window $regionTitle -Closed
}

function Test-Delay([int]$Scale,[int]$Index,[switch]$Stop) {
    $ms=@(0,500,1000,3000,5000,10000,30000,60000)[$Index]
    $script:stage="$Scale-delay-$ms"+$(if($Stop){'-cancel'}else{''})
    $form=Open-CaptureForm $Scale
    $card=$desktopSource.Current
    $file=Join-Path $directory 'custom-capture.toml'
    if (!(Test-Path -LiteralPath $file)){
        Invoke-Control $form 'capture-fixed-size'
        Invoke-Control $form 'capture-fixed-position'
    }
    Set-NumberField $form 'capture-width' 310
    Set-NumberField $form 'capture-height' 143
    Set-NumberField $form 'capture-x' ($card.X+252)
    Set-NumberField $form 'capture-y' ($card.Y+171)
    Invoke-Control $form 'capture-delay'
    [Threading.Thread]::Sleep(110)
    $from=0
    if(Test-Path -LiteralPath $file) {
        Assert-OcrPath $file $directory
        if([IO.File]::ReadAllText($file) -notmatch '(?m)^delay_ms\s*=\s*(\d+)\s*$'){throw 'unknown starting delay'}
        $from=[Array]::IndexOf(@(0,500,1000,3000,5000,10000,30000,60000),[int]$Matches[1])
        if($from -lt 0){throw 'unexpected delay'}
    }
    $arrow=if($from -lt $Index){40}else{38}
    for($i=0;$i -lt [Math]::Abs($Index-$from);$i++){Send-Key $form $arrow}
    Send-Key $form 13
    [Threading.Thread]::Sleep(115)
    Save-Client $form "$stage-choice"|Out-Null
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-Control $form 'capture-form-apply'
    Wait-Window $customTitle -Closed
    Assert-OcrPath $file $directory
    if ([IO.File]::ReadAllText($file) -notmatch "(?m)^delay_ms\s*=\s*$ms\s*$") {throw 'wrong persisted delay'}
    if ($ms -gt 0) {
        do {
            $clock=[Desktop]::Find($app.Id,'Lexift Next')
            if($timer.Elapsed.TotalMilliseconds -gt 3200){throw 'missing countdown'}
        }while ($clock -eq [IntPtr]::Zero)
        if ([Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'clock activated'}
        if ($ms -ge 3000) {
            [void](Wait-Controls $clock @('capture-clock','capture-stop-delay'))
            Save-Client $clock "$stage-clock"|Out-Null
        }
        if ($Stop) {
            Invoke-Control $clock 'capture-stop-delay'
            Wait-Window 'Lexift Next' -Closed
            [Threading.Thread]::Sleep($ms+185)
            if ([Desktop]::Find($app.Id,$overlayTitle) -ne [IntPtr]::Zero -or [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'cancelled timer still captured'}
            return
        }
        Set-SourcePalette 1
        while ($timer.Elapsed.TotalMilliseconds -lt $ms-85){
            if ([Desktop]::Find($app.Id,$overlayTitle) -ne [IntPtr]::Zero -or [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'early screenshot'}
            if ($app.HasExited -or $desktopSource.Process.HasExited){throw 'source retired'}
            [Threading.Thread]::Sleep(27)
        }
    }
    $pair=Wait-Region $Scale ([Diagnostics.Stopwatch]::StartNew())
    $elapsed=$timer.Elapsed.TotalMilliseconds
    Write-Record 'delays.jsonl' @{dpi=$Scale;selected_ms=$ms;visible_ms=$elapsed}
    if($elapsed -lt $ms){throw 'timer fired early'}
    Wait-Switch $pair '310 × 143'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 310 143
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
    Set-SourcePalette 0
}
