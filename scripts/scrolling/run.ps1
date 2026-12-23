#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.ScrollTests
using namespace Lexift.PictureTests
[CmdletBinding()]
param(
    [string]$Binary='target/m10/scroll-proof-6.exe',
    [string]$Archives,
    [ValidateSet('zh','en')][string]$Language='en',
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateSet('Vertical','Horizontal')][string[]]$Axes=@('Vertical','Horizontal'),
    [ValidateSet('Bidirectional','Auto','Session','Move','Input','Quick','Save','Editor','Pin','Keys','Loop','Ocr','OcrEditor','FirstQuick','Across','Reject','Control','Lost','Uncertain','Clip','Remember','SaveCancel','EditorQuick','AxisLimit','BufferLimit','SaveOnCopy','SaveOnEditor','SaveOnPin','SaveOnEditorPin','InkAccept','InkReject','InkAbort','InkExclude','SaveFault','InputEscape','InputRaw','InputImeRecover','InputImeSettle','InputSource','InputCovered','AutoFocus','AutoSwap','AutoReturn','AutoPause','AutoPrior','AutoMismatch','AutoTimeout','AutoCut','AutoTail','AutoClear','AutoFinish','AutoStop','FixedChange','Transient','Periodic','ShapeStart','ShapeAbort','ShapeReject','FreeStart','FreeAbort','FreeReject','FreePin','LostTrim','CoveredTrim','CoveredReview','ResetCycles','CancelPending','PublishCancel','PublishFocus',
        'MountEditCancel','MountPinCancel','MountEditFocus','MountPinFocus',
        'FromEditorCancel','FromEditorFocus','FromEditorClose','ControlNarrow','InputHosted')][string[]]$Cases=@('Bidirectional','Auto','Session','Move','InputSource','InputRaw','InputEscape','Quick','Save','Editor','Pin','Keys'),
    [ValidateRange(1,100)][int]$Cycles=10,
    [switch]$Settle,
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$hostedTrial='InputHosted' -in $Cases
if ($hostedTrial -and ($Cases.Count -ne 1 -or $Cases[0] -cne 'InputHosted')) {
    throw 'run InputHosted alone with its dedicated source'
}
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')
. (Join-Path $PSScriptRoot '../ocr-settings/integrity.ps1')
Add-Type -Path (Join-Path $PSScriptRoot '../picture-ui/Pin.cs')
Add-Type -Path (Join-Path $PSScriptRoot 'Wheel.cs')
. (Join-Path $PSScriptRoot '../desktop-capture/source.ps1')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot '../screenshot/client.ps1')
. (Join-Path $PSScriptRoot '../screenshot/masks.ps1')
. (Join-Path $PSScriptRoot '../picture-ui/common.ps1')
. (Join-Path $PSScriptRoot '../picture-ui/pin.ps1')
. (Join-Path $PSScriptRoot '../picture-ui/ocr.ps1')
. (Join-Path $PSScriptRoot '../picture-ui/large.ps1')
. (Join-Path $PSScriptRoot 'workflow.ps1')
. (Join-Path $PSScriptRoot 'interaction.ps1')
. (Join-Path $PSScriptRoot 'hosted.ps1')
. (Join-Path $PSScriptRoot 'automatic.ps1')
. (Join-Path $PSScriptRoot 'unstable.ps1')
. (Join-Path $PSScriptRoot 'marked.ps1')
. (Join-Path $PSScriptRoot 'shape.ps1')
. (Join-Path $PSScriptRoot 'recovery.ps1')
. (Join-Path $PSScriptRoot 'publication.ps1')
. (Join-Path $PSScriptRoot 'limit.ps1')
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$decoder=Join-Path $PSScriptRoot 'check.py'
$leases=[Collections.Generic.List[IO.Stream]]::new()
$catalogs=@{}
$needsModels=('Ocr' -in $Cases -or 'OcrEditor' -in $Cases)
if ($needsModels -and !$Archives){throw 'verified M9 archive folder required for OCR'}
if ($Check) {
    Test-HostedControls
    if ((Resolve-ScrollLoss -Names @()) -cne 'not-reported' -or
        (Resolve-ScrollLoss -Names @('selection')) -cne 'selection' -or
        (Resolve-ScrollLoss -Names @('elsewhere','selection')) -cne 'multiple' -or
        (Resolve-ScrollLoss -Names @('unknown')) -cne 'invalid'){throw 'scroll diagnostic control'}
    [Lexift.ScrollTests.Wheel]::CheckCutout()
    if($Archives) {
        try { Open-OcrArchives } finally { foreach($lease in $leases){$lease.Dispose()} }
    }
    python -I -B $decoder --check
    if ($LASTEXITCODE){throw 'pixel oracle self-test'}
    return
}
$executable=[IO.Path]::GetFullPath($Binary,$root)
if (!$executable.StartsWith((Join-Path $root 'target/'),[StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($executable) -ine '.exe'){throw 'native-tests release under target required'}
$digest=[Lexift.Installation.Native]::Hash($executable)
$stamp=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $root "target/m10/scrolling/$stamp"
if ([Lexift.Installation.Native]::Inspect($evidence,$true)){throw 'evidence collision'}
New-Item -ItemType Directory -Path $evidence|Out-Null
Write-Host "Evidence target/m10/scrolling/$stamp"
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
$source=$app=$desktopSource=$cursor=$null
$zh=$Language -eq 'zh'
$settingsTitle=if($zh){'Lexift Next · 设置'}else{'Lexift Next · Settings'}
$overlayTitle=if($zh){'Lexift Next · 截图'}else{'Lexift Next · Screenshot'}
$scrollTitle=if($zh){'Lexift Next · 长截图'}else{'Lexift Next · Scrolling capture'}
$previewTitle=if($zh){'Lexift Next · 长图预览'}else{'Lexift Next · Scrolling preview'}
$guideTitle=if($zh){'Lexift Next · 长截图范围'}else{'Lexift Next · Scroll area'}
$pinTitle=if($zh){'Lexift Next · 图片贴图'}else{'Lexift Next · Image pin'}
$popupTitle=if($zh){'Lexift Next · 贴图菜单'}else{'Lexift Next · Pin menu'}
$editorTitle=if($zh){'Lexift Next · 图片编辑器'}else{'Lexift Next · Image editor'}
$saveTitle=if($zh){'Lexift Next · 保存图片'}else{'Lexift Next · Save image'}
$stage='preflight'
$lossToken=$null
$lastTree=@{}
$passed=0
$bar=[IntPtr]::Zero
try {
    Write-Record 'session.json' @{sha256=$digest;dpi=$Dpi;locale=$Language;axes=$Axes;scenarios=$Cases;clipboard=$false;fixture=$true}
    if($needsModels){Open-OcrArchives}
    $uiaCache=New-Cache
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    if($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'two controlled displays required'}
    foreach($hotkey in 32,83,87){if(![Lexift.Background.Source]::Free(1,$hotkey)){throw 'required key unavailable'}}
    $source=[Lexift.Background.Source]::new()
    $desktopSource=Start-CaptureSource -Dpi $Dpi[0] -Hosted:$hostedTrial
    foreach($screen in $desktopSource.Displays) {
        $rect=[Lexift.Appearance.Desktop]::Client($desktopSource.Pid,[IntPtr]$screen.Hwnd)
        Add-Member -InputObject $screen -NotePropertyMembers @{X=$rect.Left;Y=$rect.Top;Width=$rect.Width;Height=$rect.Height}
    }
    foreach($scale in $Dpi){
        $display=$displays|Where-Object Dpi -eq $scale|Select-Object -First 1
        foreach($axis in $Axes) {
            $horizontal=$axis -eq 'Horizontal'
            foreach($case in $Cases){
                $lossToken=$null
                if($desktopSource.Closed){
                    $desktopSource=Start-CaptureSource -Dpi $scale -Hosted:$hostedTrial
                    foreach($screen in $desktopSource.Displays){
                        $rect=[Lexift.Appearance.Desktop]::Client($desktopSource.Pid,[IntPtr]$screen.Hwnd)
                        Add-Member -InputObject $screen -NotePropertyMembers @{X=$rect.Left;Y=$rect.Top;Width=$rect.Width;Height=$rect.Height}
                    }
                }
                $tag="$Language-$scale-$axis-$case"
                $stage="$tag/fixture"
                $identity=[Guid]::NewGuid().ToString('N')
                if($case -in 'Ocr','OcrEditor'){$identity="o${Language}$scale-$identity"}
                $directory=Join-Path $root "target/m3/profiles/$identity"
                $configuration=Join-Path $directory 'config.toml'
                Write-Record 'profiles.jsonl' @{name=$tag;id=$identity}
                if ([Lexift.Installation.Native]::Inspect($directory,$true)){throw 'identity collision'}
                New-Item -ItemType Directory -Path $directory|Out-Null
                $key=[Lexift.Installation.Native]::Inspect($directory,$true)
                if($case -in 'Ocr','OcrEditor'){
                    $profileKey=$key
                    $ocrRoot=Join-Path $directory 'ocr'
                    Install-RecognitionInput
                }
                $exports=Join-Path $directory 'exports'
                New-Item -ItemType Directory -Path $exports,(Join-Path $directory 'exports 2')|Out-Null
                [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
                if($case -in 'SaveOnCopy','SaveOnEditor'){
                    [IO.File]::WriteAllText((Join-Path $directory 'auto-delay'),'hold')
                }
                $lang=if($zh){'zh-CN'}else{'en'}
                $theme=if($zh){'dark'}else{'light'}
                [IO.File]::WriteAllText($configuration,@"
version=1
language="$lang"
theme="$theme"
accent="lavender"
hotkey="Alt+Space"
first_tip_shown=true
show_recent=true
recent_limit=5
"@)
                $manual=$case -in 'Move','Session','Remember','Across','Reject','InkAccept','InkReject','InkAbort','InkExclude' -or
                    $case -like 'Shape*' -or $case -like 'Free*'
                $entry=if($manual){'manual'}elseif($case -eq 'Keys'){'start_stop_button'}else{$axis.ToLowerInvariant()}
                $keys=if($case -eq 'Keys'){'false'}else{'true'}
                $automatic=if($case -like 'SaveOn*'){'true'}else{'false'}
                $pinCopy=if($case -in 'SaveOnPin','SaveOnEditorPin','MountPinCancel','MountPinFocus' -or
                    $case -like 'FromEditor*'){'true'}else{'false'}
                $folderOption=if($case -in 'FirstQuick','EditorQuick'){''}else{"directory='$exports'"}
                [IO.File]::WriteAllText((Join-Path $directory 'capture.toml'),@"
version=1
entry="$entry"
ask_mode=false
auto_save=$automatic
pin_copy=$pinCopy
$folderOption
prefix='Frame'
shortcuts=$keys
"@)
                if([Lexift.Installation.Native]::Hash($executable) -cne $digest){throw 'changed executable'}
                if($case -in 'InkExclude','SaveFault'){
                    $fault=if($case -eq 'InkExclude'){'exclude'}else{'preview'}
                    [IO.File]::WriteAllText((Join-Path $directory 'picture-fault'),$fault)
                }
                if ($case -like 'Input*'){$lossToken=New-ScrollLossProbe}
                Start-ScrollingApp
                if($case -eq 'Loop'){Write-ImageResources 'baseline'}
                $passes=switch($case){
                    Loop {$Cycles}
                    {$_ -in 'CancelPending','PublishCancel','MountEditCancel','MountPinCancel'} {$Cycles+1}
                    default {1}
                }
                for ($iteration=1; $iteration -le $passes; ++$iteration) {
                    Test-Scrolling
                }
                if ($lossToken) {
                    $diagnostic=Read-ScrollLoss $lossToken
                    Write-Record 'checks.jsonl' @{stage="$tag/diagnostic";sample_loss=$diagnostic}
                    if ($hostedTrial -and $diagnostic -cne 'not-reported') {throw 'hosted sampling lost'}
                }
                if($case -eq 'Loop' -and $Settle) {
                    [Threading.Thread]::Sleep(5700)
                    Write-ImageResources 'after-5s'
                    [Threading.Thread]::Sleep(56600)
                    Write-ImageResources 'after-62s'
                }
                if($case -eq 'Remember'){ Test-RestartedPreferences }
                $stage="$tag/shutdown"
                Quit-FromPanel
                ++$passed
                Write-Host "Passed $tag"
            }
        }
    }
    Write-Record 'result.json' @{status='passed';cases=$passed;clipboard=$false}
} catch {
    $sites=@($_.ScriptStackTrace -split '\r?\n'|ForEach-Object{
        if($_ -match '([a-z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}
    })
    $report=@{status='failed';stage=$stage;sites=$sites;line=$_.InvocationInfo.ScriptLineNumber;kind=$_.Exception.GetBaseException().GetType().Name}
    $reason=$_.Exception.GetBaseException().Message
    if ($hostedTrial -and $reason -cin 'hosted sampling lost','unexpected hosted source',
        'hosted input not armed','invalid hosted receipt','hosted source rejected input',
        'hosted composition incomplete','hosted cancellation refused','hosted start lost focus',
        'hosted key blocked','hosted source changed'){ $report.cause=$reason }
    if ($reason -cin 'invalid scroll test root','existing scroll loss marker','missing scroll loss marker'){$report.cause=$reason}
    if($reason -ceq 'retired scroll controls returned'){$report.cause=$reason}
    if($reason -cin 'cutout changed','unexpected cutout coverage','pin shape was not preserved',
       'trim target not inside both ends','lost source changed frozen result',
       'blocked command became an output','stale capture survived clear','reset released the wrong frame',
       'active axis unexpectedly changed','copy completed before busy was observed',
       'pending copy outlived its controls','retired capture altered the next result',
       'pending scroll command did not retire','unexpected scroll receipt','scroll receipt timeout',
       'scroll receipt was reused','held copy was not staged','held scroll lost the keyboard',
       'old scroll result still reserved','stale publication stole focus','unexpected handoff owner',
       'stale pause frame','protected control readback unavailable','empty protected control readback',
       'window appeared before handoff','retired handoff showed a window','live scroll survived handoff'){$report.cause=$reason}
    if($reason -cin 'wrong polygon extent','polygon mask changed','nonempty transparent polygon','polygon content changed',
       'unexpected polygon coverage','stale polygon output','missing polygon output','unexpected polygon size',
       'polygon ownership changed','polygon selection not restored','polygon result mismatch'){$report.cause=$reason}
    if ($reason -cin 'pin occluded','focus or activation changed','operator input active','unowned window','target changed','failed wheel event','pointer target changed','lost drag owner','noncanonical path','changed executable','native foreground window timeout','UIA controls or expected selection unavailable','unexpected stitched dimensions','native toolbar drag failed','unexpected app window','missing PNG','picker','two-line OCR mismatch','missing source command','input composition was unavailable','missing protected pause','cover source unavailable','invalid cover location','another window obscures the capture','wheel did not advance','guide intercepted click','lost drag focus','text result timeout','picture recognition timeout','recognition proof mismatch','long editor output mismatch','long editor history changed','wrong automatic state','second fixture unavailable','second fixture is too small','could not transfer to the controlled fixture','unexpected scroll after stop','incorrect target timeout','unexpected automatic step count','automatic scroll changed foreground','trim unlocked the axis','copied during confirmation','reset retained a ready image','invalid registration feedback','unstable pattern not presented','periodic output mismatch','periodic source locked axis'){
        $report.cause=$reason
    }
    if ($app -and !$app.HasExited) {
        if ($lossToken){$report.sample_loss=Read-ScrollLoss $lossToken}
        $report.focus=[Lexift.Appearance.Desktop]::Owned($app.Id,[Lexift.Appearance.Desktop]::GetForegroundWindow())
        $report.control=[Lexift.Appearance.Desktop]::Find($app.Id,$scrollTitle) -ne [IntPtr]::Zero
        $report.frame=[Lexift.ScrollTests.Wheel]::Visible($app.Id,$overlayTitle,$false)
        if ($bar -ne [IntPtr]::Zero -and [Lexift.Appearance.Desktop]::Owned($app.Id,$bar)) {
            $tree=Read-Controls $bar
            $report.items=@($tree.Keys|Where-Object {$_ -like 'capture-scroll-*'})
            if ($tree.ContainsKey('capture-scroll-size') -and $tree['capture-scroll-size'].name -match '^\d+ × \d+$') {
                $report.size=$tree['capture-scroll-size'].name
            }
            if ($tree.ContainsKey('capture-scroll-status')){$report.status_id=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($tree['capture-scroll-status'].name)))}
        }
    }
    Write-Record 'result.json' $report
    throw "Scrolling failed at $stage"
} finally {
    try {
        if ($null -ne $app) {
            if (!$app.HasExited){$app.Kill();[void]$app.WaitForExit(3500)}
            $app.Dispose()
        }
        if ($null -ne $desktopSource -and !$desktopSource.Closed){Stop-OcrSource $desktopSource}
    } finally {
        foreach($lease in $leases){$lease.Dispose()}
        if ($null -ne $source){$source.Dispose()}
        if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
        [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
    }
}
