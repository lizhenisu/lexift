using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Start-PictureFixture {
    $script:stage="$tag/fixture"
    if($suite -like 'ocr*'){Set-TestProfile "o$locale$dpiValue"}else{Set-TestProfile "p$locale$dpiValue"}
    if ([Native]::Inspect($directory,$true)) {throw 'test profile collision'}
    New-Item -ItemType Directory -Path $directory | Out-Null
    $script:key=[Native]::Inspect($directory,$true)
    if (-not $key) {throw 'profile identity'}
    $language=if ($zh){'zh-CN'}else{'en'}
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "$language"
theme = "$theme"
accent = "$accent"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    $marker=switch($suite){stack{'text'}bytes{'pin-exact'}default{'empty'}}
    [IO.File]::WriteAllText((Join-Path $directory 'context'),$marker)
    if($suite -eq 'textLink'){[IO.File]::WriteAllText((Join-Path $directory 'text-source'),'wrap')}
    if($suite -in 'textBlur','textClose'){
        $defer=if($suite -eq 'textBlur'){'blur'}else{'close'}
        [IO.File]::WriteAllText((Join-Path $directory 'text-copy-delay'),$defer)
    }
    if($suite -eq 'viewport'){$script:wide=3000;$script:tall=1600}
    if($suite -eq 'importFocus'){$script:wide=8000;$script:tall=5000}
    if($suite -like 'ocr*'){
        $script:profileKey=$key
        $script:ocrRoot=Join-Path $directory 'ocr'
        if($suite -ne 'ocrMissing'){Install-RecognitionInput}
        New-PictureRecognitionFixture
    } elseif($suite -eq 'exif'){
        New-ExifFixture
    } elseif($suite -eq 'importInvalid'){
        New-ImportFailureFixture
    } elseif($suite -in 'large','viewport','renderCancel','center','halfOutput','importFocus'){
        if($suite -eq 'renderCancel' -or ($suite -eq 'large' -and $Timing)){
            $sampleMode=if($suite -eq 'renderCancel'){'cancel'}else{'enabled'}
            [IO.File]::WriteAllText((Join-Path $directory 'picture-timing'),$sampleMode)
        }
        $script:seed=python -I -B $generator $identity $wide $tall | ConvertFrom-Json
        if($LASTEXITCODE -or [Native]::Hash((Join-Path $directory 'fixture.png')) -ine $seed.sha){throw 'generated image verification'}
    } else {
        $seed=python -I -B $decoder $identity seed source | ConvertFrom-Json
        if ($LASTEXITCODE -or $seed.rgba -cne $expected.source) {throw 'fixture verification'}
        if ($suite -eq 'importEmpty') {New-ImportFailureFixture}
    }
    if ([Native]::Hash($executable) -ne $digest -or [Native]::Inspect($directory,$true) -cne $key) {throw 'fixture replaced'}
    $script:stage="$tag/start"
    if (-not [Lexift.Background.Source]::Free(1,32)){throw 'hotkey not available'}
    Set-TestFocus
    [Desktop]::Move(($display.Work.Left+105),($display.Work.Top+90))
    $entry=switch($suite){
        {$_ -in 'appearance','exif','navigation','enlarge','large','renderCancel','center','halfOutput','reopen','historyEnter','historyTab','historyFault','historyOrigin','sequence','sourceEditor','importBusy','editor','glyph','glyphTurn','glyphIme','glyphImeTurn','glyphLimit','glyphLimitTurn','glyphDefault','inkRetained','dimensions','dimensionPaste','ocrEditor','ocrInput','ocrBlank','ocrFault','ocrMissing','copyRetry','saveFocusEditor','saveFocusCancel','copyConflict'}{'--open-image'}
        {$_ -in 'text','stack','textRetry','textLink','textBlur','textClose','textEdges'}{'--pin-text'}
        bytes{'--background'}
        historyClipboard {if ($zh){'--background'}else{'--pin-image'}}
        {$_ -in 'importInvalid','importEmpty','importFocus'} {'--background'}
        {$_ -in 'pin','policy','alpha','through','geometry','cycles','across','gesture','viewport','cropPin','pinSequence','glyphPin','glyphPinIme','glyphPinLimit','glyphPinDefault','sourcePin','turnPin','colors','inkPin','inkScale','inkCustom','siblings','recoverFault','recoverAll','ocrPin','ocrPair','ocrFocus','ocrMenuClose','ocrExit','ocrView','ocrLines','saveFocusPin','saveFocusEdit','copyExit','copyClose','previewExit','copyCancel','copyTimeout','copyCycles','copyVisibility'}{'--pin-image'}
        default { throw 'unknown test entry' }
    }
    if($entry -in '--pin-image','--pin-text') {
        [Threading.Thread]::Sleep(220)
        $before=[Desktop]::GetForegroundWindow()
        Write-Record 'checks.jsonl' @{stage=$stage;source_before_launch=$before -eq $source.Window;empty_before_launch=$before -eq [IntPtr]::Zero}
        if ($before -ne $source.Window){throw 'unstable fixture before launch'}
    }
    $script:timer=[Diagnostics.Stopwatch]::StartNew()
    $script:app=New-Launch @("--$locale",$entry)
    $ready=Join-Path $directory 'ready'
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6000){throw 'profile not ready'}
        [Threading.Thread]::Sleep(16)
    } until ([Native]::Inspect($ready,$false) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    Wait-KeyState 32 $false
    Confirm-PictureFixture
}

function Confirm-PictureFixture {
    if ($null -eq $app -or $app.HasExited -or
        [Native]::Inspect($directory,$true) -cne $key -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) {
        throw 'fixture identity lost'
    }
}

function Assert-ManagerSpacing([IntPtr]$Window,$Tree,[string[]]$Rows) {
    Confirm-PictureFixture
    $box=[Desktop]::Client($app.Id,$Window)
    $screenDpi=[Desktop]::GetDpiForWindow($Window)
    if($screenDpi -notin 96,120 -or $Rows.Count -notin 2,7){throw 'unexpected manager viewport'}
    $factor=$screenDpi/96.0
    $top=$Tree[$Rows[0]].y
    $bottom=$box.Height-$Tree[$Rows[-1]].y-$Tree[$Rows[-1]].height
    # At 125% a 62 DIP row spans 77.5 physical pixels. The native
    # renderer snaps each track; allow accumulation only along this axis.
    $slack=if($screenDpi -eq 120){[Math]::Ceiling($Rows.Count/2.0)+1}else{1}
    $valid=[Math]::Abs($top-57*$factor) -le $slack -and [Math]::Abs($bottom-9*$factor) -le $slack
    for($slot=0;$slot -lt $Rows.Count;++$slot){
        $row=$Tree[$Rows[$slot]]
        if($row.offscreen -or [Math]::Abs($row.height-62*$factor) -gt 1){$valid=$false}
        if($slot -and [Math]::Abs($row.y-$Tree[$Rows[$slot-1]].y-66*$factor) -gt 1){$valid=$false}
    }
    Write-Record 'checks.jsonl' @{test=$stage;rows=$Rows.Count;spacing_valid=$valid;first_top=$top;
        bottom_padding=$bottom;manager_dpi=$screenDpi}
    if(!$valid){throw 'manager row padding changed'}
}

function Wait-PictureReady {
    param([IntPtr]$Window,[string]$Readout)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Window @('picture-stage','picture-dimensions','picture-undo','picture-redo')
        if ($tree['picture-dimensions'].name -ceq $Readout -and !$tree.ContainsKey('picture-output-cancel') -and
            !($tree.ContainsKey('dialog-cancel') -and $tree.ContainsKey('picture-feedback'))) {return $tree}
        [Threading.Thread]::Sleep(25)
    } while ($clock.ElapsedMilliseconds -lt 3800)
    $shown=$tree['picture-dimensions'].name
    if ($shown -match '^\d+ × \d+ px$'){
        Write-Record 'checks.jsonl' @{test=$stage;expected=$Readout;found=$shown;undo=$tree['picture-undo'].enabled}
        Save-PictureFrame $Window 'dimensions-failed'
    }
    throw 'unexpected physical image dimensions'
}

function Save-PictureFrame {
    param([IntPtr]$Window,[string]$Name,[switch]$Colors,[switch]$Turned,[int]$GlyphHeight=0)
    Confirm-PictureFixture
    [Threading.Thread]::Sleep(175)
    $stem="$tag-$Name"
    $sample=Save-Client $Window $stem
    if($GlyphHeight -gt 0){Assert-InkStripClear $Window $sample $GlyphHeight}
    $blue=$sample.Count('3B6BD8',5)
    $green=$sample.Count('1FA688',5)
    if ($Colors) {
        if ($blue -lt 34500 -or $green -lt 34500){throw 'synthetic content missing'}
        if ($Turned) {
            $front=$sample.CountRegion('3B6BD8',5,0,0,$sample.Width,[int]($sample.Height/2))
        } else {
            $front=$sample.CountRegion('3B6BD8',5,0,0,[int]($sample.Width/2),$sample.Height)
        }
        if ($front -lt 0.95*$blue){throw 'rendered orientation'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;capture=$stem;blue=$blue;green=$green;width=$sample.Width;height=$sample.Height}
}

function Assert-FixturePixels {
    param([string]$File,[string]$Tone)
    Confirm-PictureFixture
    $path=Join-Path $directory "$File.png"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while (-not [Native]::Inspect($path,$false)) {
        if ($clock.ElapsedMilliseconds -gt 4100){throw 'missing image output'}
        [Threading.Thread]::Sleep(24)
    }
    $result=python -I -B $decoder $identity $File $Tone | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $result.rgba -cne $expected.$Tone){throw 'pixel mismatch'}
    Write-Record 'checks.jsonl' @{test=$stage;file=$File;operation=$Tone;full_rgba=$result.rgba}
}
