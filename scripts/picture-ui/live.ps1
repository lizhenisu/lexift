#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests
[CmdletBinding()]
param(
    [string]$Binary='target/m10/scroll-proof-6.exe',
    [ValidateSet('en','zh')][string]$Language='en',
    [ValidateSet('light','dark','system')][string]$Theme='light',
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateSet('client','frame','managed','closeLive','shutdown','freePending','polygonPending','polygonDraft',
        'multiHover','multiSelected','marked','menu','hidden','duplicate','lostBeforeStart',
        'edge','polygon','freehand','coexist','reusePins','reuseMenu','reuseManager','reuseHistory','reuseFrame',
        'mixedCopy','mixedEdit','mixedPreview','mixedDrain','mixedTrayEdit','mixedTrayPreview',
        'annotationPin','annotationEdit','annotationEmpty','annotationReveal')][string[]]$Cases=@('client','frame'),
    [ValidateSet('Alt+A','Alt+F7')][string]$AnnotationShortcut='Alt+A',
    [ValidateRange(1,10)][int]$Retained=10,
    [ValidateRange(1,40)][int]$ReopenCount=1,
    [switch]$Settle,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$retirementCases='mixedDrain','mixedTrayEdit','mixedTrayPreview'
$retirementTest=$Check -or @($Cases | Where-Object {$_ -in $retirementCases}).Count -gt 0
if ($Settle -and 'mixedDrain' -notin $Cases){throw 'settling requires mixedDrain'}
if ($ReopenCount -gt 1 -and ($Cases.Count -ne 1 -or $Cases[0] -ne 'mixedDrain' -or $Dpi.Count -ne 1)) {
    throw 'use one mixedDrain session and one screen for repeated reopening'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1') -WithTrayProbe:$retirementTest
Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
Add-Type -Path (Join-Path $PSScriptRoot 'Pin.cs')
Add-Type -Path (Join-Path $PSScriptRoot 'ChildFrame.cs')
. (Join-Path $PSScriptRoot 'live-child.ps1')
. (Join-Path $PSScriptRoot '../desktop-capture/source.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot '../screenshot/client.ps1')
. (Join-Path $PSScriptRoot '../screenshot/masks.ps1')
. (Join-Path $PSScriptRoot 'common.ps1')
. (Join-Path $PSScriptRoot 'pin.ps1')
. (Join-Path $PSScriptRoot 'policy.ps1')
. (Join-Path $PSScriptRoot 'publication.ps1')
. (Join-Path $PSScriptRoot 'siblings.ps1')
. (Join-Path $PSScriptRoot 'text.ps1')
. (Join-Path $PSScriptRoot 'navigation.ps1')
. (Join-Path $PSScriptRoot 'live-source.ps1')
. (Join-Path $PSScriptRoot 'live-manager.ps1')
. (Join-Path $PSScriptRoot 'mixed-exit.ps1')
if ($retirementTest) {
    Add-Type -Path (Join-Path $PSScriptRoot '../lifecycle/Counters.cs')
    Add-Type -Path (Join-Path $PSScriptRoot 'MixedProbe.cs')
    . (Join-Path $PSScriptRoot 'mixed-retirement.ps1')
}
. (Join-Path $PSScriptRoot 'retained-region.ps1')
$annotationCases='annotationPin','annotationEdit','annotationEmpty','annotationReveal'
$testInk=@($Cases|Where-Object {$_ -in $annotationCases}).Count -gt 0
$annotationKey=if($AnnotationShortcut -eq 'Alt+F7'){118}else{65}
if($Check -or $testInk){
    . (Join-Path $PSScriptRoot '../screenshot/desktop.ps1')
    . (Join-Path $PSScriptRoot 'history-keys.ps1')
    . (Join-Path $PSScriptRoot 'import-errors.ps1')
    . (Join-Path $PSScriptRoot 'annotation-entry.ps1')
    Initialize-AnnotationImport
}

if ($Check){
    Test-GroupComparison
    Write-Host 'Loaded live pin integration harness and checked child image comparison'
    return
}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$executable=[IO.Path]::GetFullPath($Binary,$root)
if (!$executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($executable) -ine '.exe'){throw 'native-tests release under target required'}
$digest=[Lexift.Installation.Native]::Hash($executable)
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m12/live-ui/$stamp"
if ([Lexift.Installation.Native]::Inspect($evidence,$true)){throw 'evidence collision'}
New-Item -ItemType Directory -Path $evidence|Out-Null
Write-Host "Evidence target/m12/live-ui/$stamp"
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
$source=$app=$desktopSource=$cursor=$null
$zh=$Language -eq 'zh'
$settingsTitle=if($zh){'Lexift Next · 设置'}else{'Lexift Next · Settings'}
$overlayTitle=if($zh){'Lexift Next · 截图'}else{'Lexift Next · Screenshot'}
$pinTitle=if($zh){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
$popupTitle=if($zh){'Lexift Next · 贴图菜单'}else{'Lexift Next · Pin menu'}
$saveTitle=if($zh){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
$textTitle=if($zh){'Lexift Next · 文字贴图'}else{'Lexift Next · Text pin'}
$managerTitle=if($zh){'Lexift Next · 管理贴图'}else{'Lexift Next · Manage pins'}
$stage='preflight'
$lastTree=@{}
$passed=0
try{
    Write-Record 'session.json' @{sha256=$digest;dpi=$Dpi;locale=$Language;theme=$Theme;scenarios=$Cases;
        clipboard=$false;fixture=$true;annotation=$AnnotationShortcut;reopen=$ReopenCount;settle=[bool]$Settle}
    $uiaCache=New-Cache
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    if($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'two controlled displays required'}
    foreach($hotkey in 32,83,87){if(![Lexift.Background.Source]::Free(1,$hotkey)){throw 'required key unavailable'}}
    if($testInk -and ![Lexift.Background.Source]::Free(1,$annotationKey)){throw 'required key unavailable'}
    $source=[Lexift.Background.Source]::new()
    foreach($scale in $Dpi){
        $display=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
        foreach($case in $Cases){
            $tag="$Language-$scale-$case"
            $stage="$tag/fixture"
            if ($case -in 'mixedTrayEdit','mixedTrayPreview') {
                # Menu hints reflect successfully registered shortcuts. Probe only,
                # never send the annotation or custom capture shortcut.
                $trayAnnotation=[Lexift.Background.Source]::Free(1,65)
                $trayCustom=[Lexift.Background.Source]::Free(1,49)
            }
            if ($case -in $annotationCases){Set-TestProfile "p$Language$scale"}else{Set-TestProfile "w$Language$scale"}
            if ([Lexift.Installation.Native]::Inspect($directory,$true)){throw 'identity collision'}
            New-Item -ItemType Directory -Path $directory|Out-Null
            $key=[Lexift.Installation.Native]::Inspect($directory,$true)
            $contextMode=if($case -in 'managed','closeLive' -or $case -like 'mixed*'){'text'}else{'empty'}
            [IO.File]::WriteAllText((Join-Path $directory 'context'),$contextMode)
            if ($case -in $retirementCases) {
                $arm=Join-Path $directory 'live-retirement-arm'
                if (![string]::Equals([Lexift.Installation.Native]::Inspect($directory,$true),$key,[StringComparison]::Ordinal)) {
                    throw 'mixed retirement lost permission'
                }
                $signal=[IO.File]::Open($arm,'CreateNew','Write','None')
                try {$signal.Write([Text.Encoding]::ASCII.GetBytes('mixed'));$signal.Flush($true)}
                finally {$signal.Dispose()}
                $retirementArm=[Lexift.Installation.Native]::Inspect($arm,$false)
                if (!$retirementArm){throw 'mixed retirement lost permission'}
            }
            $lang=if($zh){'zh-CN'}else{'en'}
            [IO.File]::WriteAllText($configuration,@"
version=1
language="$lang"
theme="$Theme"
accent="lavender"
hotkey="Alt+Space"
first_tip_shown=true
show_recent=true
recent_limit=5
"@)
            if ($case -in $annotationCases){
                if (![Lexift.Background.Source]::Free(1,$annotationKey)){throw 'required key unavailable'}
                [IO.File]::AppendAllText($configuration,[Environment]::NewLine+"annotation_hotkey = `"$AnnotationShortcut`"")
                $desktopSource=Start-OcrSource -Dpi $scale
            }else{
                $desktopSource=if ($case -in 'mixedTrayEdit','mixedTrayPreview') {
                    Start-CaptureSource -Dpi $scale -TrayStamp $stamp
                } else {
                    Start-CaptureSource -Dpi $scale
                }
                foreach($screen in $desktopSource.Displays){
                    $rect=[Lexift.Appearance.Desktop]::Client($desktopSource.Pid,[IntPtr]$screen.Hwnd)
                    Add-Member -InputObject $screen -NotePropertyMembers @{X=$rect.Left;Y=$rect.Top;Width=$rect.Width;Height=$rect.Height}
                }
            }
            if([Lexift.Installation.Native]::Hash($executable) -cne $digest){throw 'changed executable'}
            $app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
            $ready=Join-Path $directory 'ready'
            $clock=[Diagnostics.Stopwatch]::StartNew()
            do{
                if($app.HasExited -or $clock.ElapsedMilliseconds -gt 8000){throw 'launch failure'}
                [Threading.Thread]::Sleep(28)
            }until([Lexift.Installation.Native]::Inspect($ready,$false) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
            Confirm-PictureFixture
            Wait-KeyState 83 $false
            if ($case -in $annotationCases){
                $restored=Test-AnnotationImageEntry
                Quit-FromPanel
                Wait-KeyState $annotationKey $true
                if ($restored -isnot [bool] -or !$restored){
                    $stage="$tag/empty"
                    throw 'annotation failure lost the active tool'
                }
                if ($case -in 'annotationPin','annotationEdit' -and !$entryPaused){
                    $stage="$tag/annotation-activity"
                    throw 'annotation remained visible while editing'
                }
                ++$passed
                Write-Host "Passed $tag"
                continue
            }
            $wholeWindow=$case -in 'frame','multiHover','multiSelected'
            $group=if ($wholeWindow) {Get-TestGroupReference} else {$null}
            $stage="$tag/select"
            if ($case -eq 'reuseFrame') {
                [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 149)
                [void][Desktop]::DwmFlush()
            }
            $pair=Open-Screen $scale
            $card=$desktopSource.Current
            if ($case -like 'reuse*') {
                Test-RetainedRegions
                Stop-OcrSource $desktopSource
                Quit-FromPanel
                ++$passed
                Write-Host "Passed $tag"
                continue
            }
            if($case -in 'freePending','polygonPending','polygonDraft','lostBeforeStart'){
                Test-LiveRefusal
                if(!$desktopSource.Closed){Stop-OcrSource $desktopSource}
                Quit-FromPanel
                ++$passed
                Write-Host "Passed $tag"
                continue
            }
            $crop=if($wholeWindow){
                @{left=0;top=0;width=$card.Width;height=$card.Height}
            }else{
                @{left=600;top=340;width=450;height=380}
            }
            if($case -in 'multiHover','multiSelected'){
                Invoke-Control $pair.main 'capture-windows'
                [void](Wait-Controls $pair.main @('capture-windows') @('capture-windows'))
                [Desktop]::Move(($card.X+818),($card.Y+310))
                [Threading.Thread]::Sleep(110)
                if($case -eq 'multiSelected'){
                    [Desktop]::Click($app.Id,$pair.main,($card.X+818),($card.Y+310))
                    $tree=Wait-Controls $pair.main @('capture-size','anno-copy','capture-remove')
                    if($tree['capture-size'].name -cne "$($card.Width) × $($card.Height)"){throw 'multi-window selection extent'}
                }
            }elseif($case -eq 'edge'){
                Select-EdgeSource
            }elseif($case -in 'polygon','freehand'){
                Select-ShapedSource
            }elseif(!$wholeWindow){Select-Block $pair 600 340 450 380}
            $stage="$tag/start"
            $age=[Diagnostics.Stopwatch]::StartNew()
            if($case -eq 'marked'){Start-MarkedLive}
            elseif($case -eq 'menu'){Start-LiveFromMenu}
            else{Send-Key $pair.main 87 18}
            $pin=Wait-ImagePin
            Wait-RegionClosed $pair
            $box=[Lexift.Appearance.Desktop]::Client($app.Id,$pin)
            if(!$wholeWindow -and ($box.Width -ne $crop.width -or $box.Height -ne $crop.height)){throw 'frame dimensions'}
            Write-Record 'checks.jsonl' @{test=$stage;start_ms=$age.ElapsedMilliseconds;width=$box.Width;height=$box.Height;passive=$true}
            $sample=Save-Client $pin "$tag-first"
            $initial=if ($sample.Count('29485F',3) -gt $sample.Count('55416E',3)){'29485F'}else{'55416E'}
            $baseline=$sample.Count($initial,3)
            if ($baseline -lt $box.Width*$box.Height*0.70){throw 'first frame content'}
            $stage="$tag/last-shown"
            # Ask only the registered fixture to redraw behind the live pin.
            # Require a visibly different image before testing either freeze.
            [void](Set-CaptureDocument $desktopSource -Axis Vertical -Dpi $scale -Offset 249)
            $card=$desktopSource.Current
            $refresh=[Diagnostics.Stopwatch]::StartNew()
            $index=0
            do {
                if ($refresh.ElapsedMilliseconds -gt 4100){throw 'changed frame not presented'}
                $sample=Save-Client $pin "$tag-changed-$index"
                ++$index
            } while ($baseline-$sample.Count($initial,3) -lt $box.Width*$box.Height*0.015)
            Write-Record 'checks.jsonl' @{test=$stage;updated=$true;ack_ms=$refresh.Elapsed.TotalMilliseconds}
            if ($case -like 'mixed*') {
                if ($case -in $retirementCases) {Test-MixedRetirement} else {Test-MixedPictureShutdown}
                Stop-OcrSource $desktopSource
                ++$passed
                Write-Host "Passed $tag"
                continue
            }
            if($case -eq 'shutdown'){
                Test-LiveShutdown
                Stop-OcrSource $desktopSource
                ++$passed
                Write-Host "Passed $tag"
                continue
            }
            if($case -eq 'hidden'){
                Test-HiddenFreeze
            }elseif($case -eq 'coexist'){
                Test-MixedLive
            }elseif($case -in 'managed','closeLive'){
                Test-LiveManager
                if($case -eq 'closeLive'){
                    Stop-OcrSource $desktopSource
                    Quit-FromPanel
                    ++$passed
                    Write-Host "Passed $tag"
                    continue
                }
            } else {
                if($case -eq 'duplicate'){Test-LiveConflict}
                Test-FreezeFromPin
            }
            if ((Wait-ImagePin) -ne $pin){throw 'freeze replaced the native surface'}
            $stage="$tag/static-copy"
            $popup=Open-ImageMenu
            Invoke-Control $popup 'picture-menu-copy'
            Wait-Window $popupTitle -Closed
            $output=Join-Path $directory 'copied.png'
            $clock=[Diagnostics.Stopwatch]::StartNew()
            while (![Lexift.Installation.Native]::Inspect($output,$false)){
                if($clock.ElapsedMilliseconds -gt 4800){throw 'no PNG output'}
                [Threading.Thread]::Sleep(25)
            }
            $bitmap=[Drawing.Bitmap]::new($output)
            try {
                if($bitmap.Width -ne $crop.width -or $bitmap.Height -ne $crop.height){throw 'frame dimensions'}
                $all=[Drawing.Rectangle]::new(0,0,$bitmap.Width,$bitmap.Height)
                $locked=$bitmap.LockBits($all,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
                try {
                    $blue=$desktopSource.Displays[0].Hwnd -eq $card.Hwnd
                    $exact=[Lexift.PictureTests.Pin]::Document($locked.Scan0,$locked.Stride,$bitmap.Width,$bitmap.Height,$crop.left,$crop.top,$blue)
                    $matched=if ($wholeWindow) {
                        $group.Compare($locked.Scan0,$locked.Stride,$bitmap.Width,$bitmap.Height)
                    } else {0}
                } finally {$bitmap.UnlockBits($locked)}
                $child=$bitmap.Width*$bitmap.Height-$exact
                if ($child -ne $(if($wholeWindow){125000}else{0})) {throw 'unexpected unverified area'}
                Write-Record 'checks.jsonl' @{test=$stage;decoder='GDI+';width=$bitmap.Width;height=$bitmap.Height;
                    exact=$exact;os_child=$child;child_exact=$matched}
                if ($matched -ne $child) {throw 'control group pixel mismatch'}
                $group=$null
            } finally {$bitmap.Dispose()}
            Wait-Window 'Lexift Next' -Closed
            $stage="$tag/shutdown"
            $popup=Open-ImageMenu
            Send-Key $popup 35
            Send-Key $popup 13
            Wait-Window $pinTitle -Closed
            Quit-FromPanel
            ++$passed
            Write-Host "Passed $tag"
        }
    }
    Write-Record 'result.json' @{status='passed';cases=$passed;clipboard=$false}
} catch{
    $sites=@($_.ScriptStackTrace -split '\r?\n'|ForEach-Object{
        if($_ -match '([a-z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}
    })
    $reason=$_.Exception.GetBaseException().Message
    $known='unexpected fixture group owner','unexpected fixture surface','unexpected fixture group thread',
        'fixture group moved or changed','incomplete control group','control group pixel mismatch',
        'unexpected live pin','unconfirmed capture retained','live source failure','multiple live pin owners',
        'live selection altered','hidden pin became visible','wrong live menu','hidden freeze timeout','live identity lost',
        'changed frame not presented','live pin shadow mismatch','frozen document mismatch','frame dimensions',
        'window background mismatch','unexpected unverified area','invalid readback bounds','incorrect live selection extent',
        'wrong mixed pin order','ordinary pin identity changed','restored an unrelated frame','mixed pin pixels differ',
        'unexpected manager viewport','manager row padding changed',
        'retained pin not ready','retained pin count changed','retained pin set changed',
        'retained edge identity changed','retained pin size changed','retired keyboard origin still alive',
        'Alt+S did not transfer focus','retained geometry unavailable','Ctrl+R entered edit',
        'historical command changed the source','wrong historical command feedback',
        'Escape dismissed historical selection','prior region survived current frame',
        'region output unavailable','held keyboard origin not available','outline took focus',
        'wrong active display','screen clients did not open','wrong screen bounds',
        'mixed owner did not survive capture','mixed editor could not acquire focus',
        'mixed edit request disappeared','mixed output was not cancelled','mixed preview lost its owner',
        'mixed process left a staged picture','mixed picture group count','mixed rows no longer visible',
        'mixed pin geometry changed','mixed pin policy changed','missing shadow','mixed pending owner released',
        'shutdown did not finish','owned window survived controlled shutdown',
        'wrong sibling dimensions','unexpected image pin count','wrong mixed pin screen','another window obscures the capture',
        'source monitors are not adjacent','unexpected live pin across seam','lost live capture focus',
        'multi-window selection extent','menu owner changed','UIA controls or expected selection unavailable',
        'editor context action unavailable','original focus not restored','pin state','lost keyboard target',
        'annotation image source lost','annotation image button missing','annotation image button unusable',
        'annotation undo stack changed','annotation changed output','annotation history mismatch',
        'unexpected annotation import','wrong annotation monitor','editor cancellation changed undo',
        'annotation pin not interactive','unexpected annotation fixture','pin occluded','focus or activation changed',
        'annotation failure lost the active tool','annotation remained visible while editing',
        'annotation import failure not isolated','annotation pin replaced','missing image output',
        'wrong history layer','wrong history signal','pixel mismatch','input leaked Down','input leaked Up',
        'input leaked Drag','input leaked Wheel','missing passive window','annotation close failed to restore',
        'no visible pin','native foreground window timeout','pointer target changed','unexpected physical image dimensions'
    $safe=if($reason -cin $known){$reason}else{'other'}
    $knownRetirement='unavailable mixed GPU observation','changed mixed shell host',
        'ambiguous live pin worker','unverified live pin worker','missing mixed tray icon',
        'mixed owner not retained','mixed publication changed','mixed worker did not retire',
        'mixed active GPU instances remained','mixed process remnants','wrong dynamic pin menu',
        'mixed worker not replaced','mixed retirement lost permission','unexpected mixed callbacks',
        'live source did not update again','mixed notification changed','mixed tray route not available',
        'mixed retirement proof missing','mixed retirement was forced','mixed manager identity changed','wrong mixed shell host',
        'notification area unavailable','no supported overflow control','notification changed',
        'tray menu lost ownership','menu label or role mismatch','menu item clipped or overlapping',
        'unexpected hidden or duplicate command','inaccessible menu item'
    if ($reason -cin $knownRetirement){$safe=$reason}
    $status=if ($safe -ceq 'unavailable mixed GPU observation') {'environment-uncovered'}else{'failed'}
    Write-Record 'result.json' @{status=$status;stage=$stage;sites=$sites;kind=$_.Exception.GetBaseException().GetType().Name;cause=$safe}
    throw "Live pin failed at $stage"
} finally {
    try {
        if ($null -ne $app){
            if (!$app.HasExited){$app.Kill();[void]$app.WaitForExit(3500)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource -and !$desktopSource.Closed){Stop-OcrSource $desktopSource}
    } finally {
        if ($null -ne $source){$source.Dispose()}
        if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
        [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
    }
}
