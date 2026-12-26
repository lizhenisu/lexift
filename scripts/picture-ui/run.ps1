#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.PictureTests
[CmdletBinding()]
param(
    [string]$Binary='target/m10/lexift-next-native.exe',
    [string]$Archives,
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateSet('editor','pin','text','textRetry','textLink','textBlur','textClose','textEdges','large','center','halfOutput','renderCancel','siblings','recoverFault','recoverAll','policy','alpha','through','geometry','across','cycles','reopen','stack','bytes','appearance','gesture','viewport','cropPin','pinSequence','sourcePin','sourceEditor','turnPin','colors','navigation','inkPin','inkScale','inkCustom','inkRetained','dimensions','dimensionPaste','exif','enlarge','glyph','glyphTurn','glyphIme','glyphImeTurn','glyphLimit','glyphLimitTurn','glyphPin','glyphPinIme','glyphPinLimit','glyphDefault','glyphPinDefault','ocrEditor','ocrPin','ocrPair','ocrFocus','ocrMenuClose','ocrExit','ocrView','ocrLines','ocrInput','ocrBlank','ocrFault','ocrMissing','copyExit','copyClose','copyRetry','saveFocusEditor','saveFocusPin','saveFocusEdit','saveFocusCancel','previewExit','copyConflict','copyCancel','copyTimeout','copyCycles','copyVisibility','historyEnter','historyTab','historyFault','historyClipboard','historyOrigin','importInvalid','importBusy','importEmpty','importFocus','sequence')][string[]]$Cases=@('editor','pin','text'),
    [ValidateSet('1000x1000','4000x2000','5000x4000','8000x5000','600x16000','600x32768')]
    [string[]]$Sizes=@('1000x1000','4000x2000','5000x4000','8000x5000','600x16000','600x32768'),
    [ValidateRange(1,100)][int]$Cycles=10,
    [switch]$Settle,
    [switch]$Timing,
    [switch]$ExpectThroughTip,
    [switch]$Deep,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/result-controls.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'Pin.cs')
if ($Check -or 'importFocus' -in $Cases) {
    Add-Type -Path (Join-Path $PSScriptRoot 'ImportMeter.cs')
    . (Join-Path $PSScriptRoot 'slow-import.ps1')
}
if ($Check -or 'glyphIme' -in $Cases -or 'glyphImeTurn' -in $Cases -or 'glyphPinIme' -in $Cases){
    Add-Type -Path (Join-Path $PSScriptRoot '../native/ShellProbe.cs')
}
. (Join-Path $PSScriptRoot 'common.ps1')
. (Join-Path $PSScriptRoot 'editor.ps1')
. (Join-Path $PSScriptRoot 'pin.ps1')
. (Join-Path $PSScriptRoot 'text.ps1')
. (Join-Path $PSScriptRoot 'limits.ps1')
. (Join-Path $PSScriptRoot 'siblings.ps1')
. (Join-Path $PSScriptRoot 'interaction.ps1')
. (Join-Path $PSScriptRoot 'colors.ps1')
. (Join-Path $PSScriptRoot 'navigation.ps1')
. (Join-Path $PSScriptRoot 'ink.ps1')
. (Join-Path $PSScriptRoot 'exif.ps1')
. (Join-Path $PSScriptRoot 'glyph.ps1')
. (Join-Path $PSScriptRoot 'dimensions.ps1')
. (Join-Path $PSScriptRoot 'advanced.ps1')
. (Join-Path $PSScriptRoot 'sequence.ps1')
. (Join-Path $PSScriptRoot 'pin-sequence.ps1')
. (Join-Path $PSScriptRoot 'source-copy.ps1')
$oracle=Join-Path $PSScriptRoot 'sequence.py'
. (Join-Path $PSScriptRoot 'large.ps1')
. (Join-Path $PSScriptRoot 'policy.ps1')
. (Join-Path $PSScriptRoot 'history.ps1')
. (Join-Path $PSScriptRoot 'history-keys.ps1')
. (Join-Path $PSScriptRoot 'history-origin.ps1')
. (Join-Path $PSScriptRoot 'import-errors.ps1')
. (Join-Path $PSScriptRoot 'ocr.ps1')
. (Join-Path $PSScriptRoot 'timing.ps1')
. (Join-Path $PSScriptRoot 'publication.ps1')
. (Join-Path $PSScriptRoot 'save-focus.ps1')
. (Join-Path $PSScriptRoot 'retirement.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$needsModels=@($Cases|Where-Object {$_ -like 'ocr*' -and $_ -ne 'ocrMissing'}).Count -gt 0
if ($needsModels -and !$Archives){throw 'verified M9 archive folder required for OCR'}
$generator=Join-Path $PSScriptRoot 'large.py'
$decoder=Join-Path $PSScriptRoot 'pixels.py'
$expected=python -I -B $decoder --check | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $expected.source -cne '6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943') {
    throw 'independent image decoder failed'
}
if ($Check) {
    if($Archives){
        try { Open-OcrArchives } finally { foreach($lease in $leases){$lease.Dispose()} }
    }
    Confirm-TextSample
    Confirm-LinkSample
    Confirm-ExifSample
    $model=python -I -B $oracle --check | ConvertFrom-Json
    if ($LASTEXITCODE -or $model.frames -ne 16 -or $model.checks -ne 5 -or
        $model.pin_frames -ne 10 -or $model.pin_controls -ne 6){throw 'sequence model failed'}
    python -I -B (Join-Path $PSScriptRoot 'performance.py') --check
    if($LASTEXITCODE){throw 'invalid timing self-check'}
    $largeSeed=python -I -B $generator --check | ConvertFrom-Json
    if ($LASTEXITCODE -or $largeSeed.bytes -le 0){throw 'invalid large image generator'}
    Write-Host 'Checked helpers and independent RGBA references'; return
}

$executable=[IO.Path]::GetFullPath($Binary,$root)
if (-not $executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($executable) -ine '.exe') {throw 'native-tests binary under target required'}
$digest=[Lexift.Installation.Native]::Hash($executable)
$run=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m12/ui/$run"
if ([Lexift.Installation.Native]::Inspect($evidence,$true)) { throw 'evidence collision' }
New-Item -ItemType Directory -Path $evidence | Out-Null
if (-not [Lexift.Installation.Native]::Inspect($evidence,$true)) {throw 'evidence folder unavailable'}
Write-Host "Evidence target/m12/ui/$run"
Write-Record 'session.json' @{release_sha256=$digest;cases=$Cases;languages=$Languages;dpis=$Dpi;synthetic=$true;clipboard=$false}
$stage='preflight'
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
$cursor=$null
$app=$null
$source=$null
$lastTree=@{}
$profiles=0
try {
    if($needsModels){Open-OcrArchives}
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $uiaCache=New-Cache
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    foreach ($value in $Dpi) {if ($value -notin $displays.Dpi){throw 'required display unavailable'}}
    if (-not [Lexift.Background.Source]::Free(1,32)) {throw 'Alt+Space was already registered'}
    $source=[Lexift.Background.Source]::new()
    foreach ($locale in $Languages) {
        $zh=$locale -eq 'zh'
        $editorTitle=if ($zh){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
        $pinTitle=if ($zh){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
        $textTitle=if ($zh){'Lexift Next · 文字贴图'}else{'Lexift Next · Text pin'}
        $managerTitle=if ($zh){'Lexift Next · 管理贴图'}else{'Lexift Next · Manage pins'}
        $popupTitle=if ($zh){'Lexift Next · 贴图菜单'}else{'Lexift Next · Pin menu'}
        $saveTitle=if ($zh){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
        foreach ($dpiValue in $Dpi){
            $display=$displays|Where-Object Dpi -eq $dpiValue|Select-Object -First 1
            $theme=if (($dpiValue -eq 96) -eq (!$zh)){'light'}else{'dark'}
            $matrixTheme=$theme
            foreach ($suite in $Cases) {
                $theme=$matrixTheme
                $accent='lavender'
                if($suite -eq 'exif'){
                    foreach($rotation in 1..8) {
                        $tag="$locale-$dpiValue-exif-$rotation"
                        $lastTree=@{}
                        Start-PictureFixture
                        Test-ExifImage
                        $stage="$tag/shutdown"
                        Quit-FromPanel
                        ++$profiles
                        Write-Host "Passed $tag"
                    }
                    continue
                }
                if ($suite -eq 'appearance'){
                    foreach($mode in 'lavender','lake','teal','amber','rose','graphite','system'){
                        $accent=if($mode -eq 'system'){'lavender'}else{$mode}
                        $theme=if($mode -eq 'system'){'system'}else{$matrixTheme}
                        $tag="$locale-$dpiValue-$theme-$accent"
                        $lastTree=@{}
                        Start-PictureFixture
                        Test-PictureAppearance
                        $stage="$tag/shutdown"
                        Quit-FromPanel
                        ++$profiles
                        Write-Host "Passed $tag"
                    }
                    continue
                }
                if ($suite -in 'large','center','halfOutput','renderCancel'){
                    foreach ($dimension in $Sizes) {
                        $tag="$locale-$dpiValue-$dimension"
                        $wide,$tall=$dimension.Split('x')|ForEach-Object {[int]$_}
                        Start-PictureFixture
                        switch($suite){
                            'renderCancel' { Test-RenderCancellation }
                            'center'       { Test-CenterAnchor }
                            'halfOutput'   { Test-HalfOutput }
                            default        { Test-LargeImage }
                        }
                        $stage="$tag/shutdown"
                        Quit-FromPanel
                        ++$profiles
                        Write-Record 'checks.jsonl' @{test=$stage;closed=$true}
                        Write-Host "Passed $tag"
                    }
                    continue
                }
                $tag="$locale-$dpiValue-$suite"
                $lastTree=@{}
                Start-PictureFixture
                switch($suite){
                    editor     { Test-Editor }
                    pin        { Test-Pin }
                    text       { Test-TextPin }
                    textRetry  { Test-TextRetry }
                    textLink   { Test-TextLink }
                    textEdges  { Test-TextEdges }
                    {$_ -in 'textBlur','textClose'} { Test-TextRetirement }
                    cycles     { Test-PinCycles }
                    stack      { Test-PinStack }
                    {$_ -in 'siblings','recoverFault'} { Test-PinSiblings }
                    bytes      { Test-TextBytes }
                    gesture    { Test-PinGesture }
                    viewport   { Test-PinViewport }
                    cropPin    { Test-PinCrop }
                    colors     { Test-PinColors }
                    navigation { Test-EditorNavigation }
                    enlarge    { Test-EditorEnlarge }
                    reopen     { Test-HistoryPin }
                    {$_ -in 'historyEnter','historyTab','historyFault'} { Test-ImageHistoryKeyboard }
                    historyClipboard { Test-ClipboardPinHistory }
                    historyOrigin { Test-RepeatedImageHistory }
                    {$_ -in 'importInvalid','importBusy','importEmpty'} { Test-PictureImportFailure }
                    importFocus { Test-SlowImageImport }
                    sequence { Test-EditSequence }
                    pinSequence { Test-PinEditSequence }
                    {$_ -in 'sourcePin','sourceEditor','turnPin'} { Test-SourceCopy }
                    {$_ -in 'inkPin','inkScale','inkCustom'} { Test-PinInk }
                    inkRetained    { Test-RetainedInk }
                    dimensions     { Test-Dimensions }
                    dimensionPaste { Test-DimensionPaste }
                    ocrEditor { Test-PictureRecognitionEditor }
                    ocrPin    { Test-PictureRecognitionPin }
                    ocrPair   { Test-PictureRecognitionPair }
                    {$_ -in 'ocrFocus','ocrMenuClose'} { Test-PictureRecognitionOwnership }
                    ocrExit   { Test-PictureRecognitionExit }
                    copyRetry { Test-FreshCopy }
                    {$_ -in 'saveFocusEditor','saveFocusPin','saveFocusEdit','saveFocusCancel'} { Test-SaveFocus }
                    copyConflict { Test-EditorCopyError }
                    copyCycles { Test-PinCycles }
                    {$_ -in 'copyCancel','copyTimeout'} { Test-PinCopyMenu }
                    {$_ -in 'copyExit','copyClose','previewExit','copyVisibility'} { Test-PicturePublicationExit }
                    {$_ -in 'ocrView','ocrLines'} { Test-PictureRecognitionView }
                    ocrInput  { Test-PictureRecognitionInput }
                    {$_ -in 'ocrBlank','ocrFault','ocrMissing'} { Test-PictureRecognitionFailure }
                    {$_ -in 'glyph','glyphTurn','glyphIme','glyphImeTurn','glyphLimit','glyphLimitTurn','glyphPin','glyphPinIme','glyphPinLimit','glyphDefault','glyphPinDefault'} { Test-PictureGlyph }
                    {$_ -in 'policy','alpha','through','geometry','across','recoverAll'} { Test-PinPolicy }
                    default { throw 'unknown picture scenario' }
                }
                $stage="$tag/shutdown"
                if($suite -notin 'ocrExit','copyExit','copyClose','previewExit'){Quit-FromPanel}
                ++$profiles
                Write-Record 'checks.jsonl' @{test=$stage;closed=$true}
                Write-Host "Passed $tag ($theme)"
            }
        }
    }
    Write-Record 'result.json' @{status='passed';profiles=$profiles;clipboard=$false}
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n' | ForEach-Object {
        if ($_ -match '([a-z0-9_-]+\.ps1): line (\d+)') { "$($Matches[1])@$($Matches[2])" }
    })
    $controls=@($lastTree.Keys|Where-Object {$_ -match '^(picture-|pin-menu|anno-|dialog-)'})
    $reason=$_.Exception.GetBaseException().Message
    $safe=if ($reason -cin 'controlled focus','unexpected foreground or policy','wrong receiver band','lost passthrough policy','receiver not active','passthrough target changed','missing controlled mouse message','operator input active','pin origin unavailable','pin capture lost','pin movement failed','pin no longer present','pin state','cross-display physical placement','pin occluded','pointer target changed','focus or activation changed','panel unavailable','picture command unavailable','native foreground window timeout','initial foreground changed','unstable fixture before launch','menu bounds','long output wait','missing image output','pin, menu or edge survived close'){$reason}else{'other'}
    $known=@('boundary value rejected','boundary controls','lost invalid draft','lost edit role','boundary placement',
        'unexpected glyph position or output size','text field lost its original anchor',
        'invalid zoom display','initial zoom mismatch','initial image does not fit',
        'text copy outcome not presented','selection expanded during retry','menu escape closed the text pin','text pin remained hidden after escape',
        'text resize mismatch','minimum tracking mismatch','link did not wrap','deferred text committed','retry after blur unavailable',
        'unexpected manager viewport','manager row padding changed',
        'invalid copy signal','pending copy label','invalid active copy menu','late copy notification',
        'invalid edge policy','missing cancel action',
        'history keyboard target lost','history tab stop missing','history copy changed selection',
        'history receipt did not settle','history retry did not clear the error','history fixture scope',
        'history Enter repeated copy','history Enter changed selection','history Enter did not open editor',
        'history Enter opened an unexpected editor',
        'unexpected image history count','wrong imported dimensions','history recorded without output',
        'clipboard image origin lost','clipboard import wrote output','other import replaced the first',
        'successful origin did not move first','unpublished change altered history','history origin action unavailable',
        'import failure was not explained','failed import replaced a window','failed import took focus',
        'unverified import fixture','stale import failure notice','import action remained pending',
        'import counters unavailable','decode handoff unobserved','import focus fixture changed',
        'import did not respect focus','unexpected import retry state',
        'save focus fixture changed','save preview took focus','save owner changed',
        'save preview outlived release','save retry changed state','unexpected save signal',
        'second save display unavailable',
        'sequence ink dimensions','sequence fixture changed','sequence undo state','sequence output missing',
        'sequence copy changed history','sequence crop changed height','sequence crop missed the edge',
        'sequence transformed hit failed','sequence pixels changed',
        'pin edit ended early','pin edit state changed','pin tool toggle failed','pin handles or toolbar overlap',
        'source copy focus','source copy repeated','source copy changed owner','source copy retirement',
        'missing test timeout','active copy menu closed before timeout',
        'busy visibility moved a pin','busy visibility replaced an edge','busy visibility changed owners',
        'panel did not release visibility command','wrong blocked visibility feedback','visibility retry did not hide the group',
        'unexpected staged picture','copy command changed identity','competing output changed',
        'missing copy notification','wrong copy failure','missing worker acknowledgement',
        'copy marker collision','changed copy marker','another copy remained enabled','copy delayed desktop command',
        'mixed picture owner mismatch','copy source survived close','copy completed after close','old picture reused',
        'preview released before shutdown','owned picture survived shutdown','fixed synthetic selection not verified',
        'text selection owner lost','text marker identity changed','editor context action unavailable',
        'native text menu verification failed','ambiguous native text menu','text menu owner changed',
        'incorrect 1:1 anchor','missing center transition','unexpected center history','wrong scale after refit',
        'text copy not busy','another window obscures the capture','fitted image did not settle',
        'render references did not retire','invalid timing sequence','missing retirement signal','missing first presentation','sampled viewport not presented',
        'cancelled computation leaked','image calculation failed','no in-flight cancellation observed','final image missing a quadrant',
        'first wheel did not advance','unable to present latest viewport','busy operation accepted another edit','hidden renderer retained',
        'text input not focused','text outcome changed after redo','custom width changed after resize',
        'existing stroke did not scale with the picture','existing width is not focused',
        'integer field confirmation changed a fractional stroke','visible pin obscured its active manager',
        'rectangle no longer selectable after resizing','missing glyph baseline','stroke discontinuity',
        'picture recognition did not start','picture recognition timeout','recognition proof mismatch','incorrect recognition feedback',
        'OCR owner changed','OCR menu did not release','OCR placeholder changed','OCR retry did not settle',
        'zoom did not change','browsing state not preserved','undo order changed','late result after close',
        'orientation changed crop axis','wrong confirmed crop','failure stole focus','failure changed document',
        'ambiguous fixture edge','missing physical corner',
        'ink strip covers image','ink strip active color','ink strip selection',
        'Chinese keyboard layout unavailable','unexpected composition','unexpected suffix','layout changed')
    if($reason -cin $known){$safe=$reason}
    $status=if($safe -cin 'Chinese keyboard layout unavailable','decode handoff unobserved','import counters unavailable','second save display unavailable'){'environment-uncovered'}else{'failed'}
    Write-Record 'result.json' @{status=$status;stage=$stage;sites=$sites;controls=$controls;kind=$_.Exception.GetBaseException().GetType().Name;cause=$safe}
    throw "Picture controls failed at $stage"
} finally {
    try {
        if ($null -ne $app) {
            if (-not $app.HasExited) {$app.Kill(); [void]$app.WaitForExit(3000)}
            $app.Dispose()
        }
    } finally {
        foreach($lease in $leases){$lease.Dispose()}
        if ($null -ne $source) {$source.Dispose()}
        if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
        [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
    }
}
