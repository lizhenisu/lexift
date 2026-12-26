#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

[CmdletBinding()]
param(
    [string]$Binary,
    [ValidateSet(96,120)][int]$Dpi=120,
    [ValidateSet(30,60)][int]$FrameRate=60,
    [switch]$Standard,
    [ValidateSet('1x','1.5x','2x')][string]$PlaybackRate='1x',
    [ValidateSet('Original','Half','Remove')][string]$OutputSound='Original',
    [switch]$Replay,
    [switch]$KeepPlaying,
    [switch]$PlaybackProbe,
    [ValidateRange(0,5)][int]$VisiblePasses=0,
    [ValidateSet(0,12,600)][int]$VisibleSeconds=0,
    [ValidatePattern('^[A-F0-9]{64}$')][string]$ClockSha256,
    [switch]$PublishOne,
    [switch]$TimelineProbe,
    [switch]$CropProbe,
    [switch]$CaptureLoss,
    [switch]$HelperExitProbe,
    [switch]$MissingMedia,
    [switch]$DeviceProof,
    [ValidateSet('None','Lazy','Linked')][string]$MediaModules='None',
    [ValidateSet('None','Retry','Direct')][string]$PreviewReadLock='None',
    [switch]$SlowPreview,
    [switch]$ExportReadLock,
    [ValidateSet('None','Capture','Choosing')][string]$AbortHost='None',
    [switch]$OverwriteProbe,
    [switch]$UnicodeName,
    [switch]$WrongExtension,
    [switch]$ReplacementRace,
    [switch]$InPlaceRace,
    [ValidateSet('None','Colors','Encoding','Both')][string]$CancelGif='None',
    [switch]$CloseEncoding,
    [switch]$KeyboardProbe,
    [switch]$OptionsProbe,
    [switch]$OptionKeys,
    [switch]$MeasureIdle,
    [switch]$TimingMatrix,
    [switch]$SoundLabels,
    [ValidateSet('zh','en')][string]$Language='zh',
    [ValidateSet('light','dark','system')][string]$Theme,
    [ValidateSet('lavender','lake','teal','amber','rose','graphite')][string]$Accent='lavender',
    [switch]$Desktop,
    [switch]$Audio,
    [switch]$AudioProof,
    [ValidateSet('Mixed','System','Microphone')][string]$SyntheticInput='Mixed',
    [switch]$FinishPaused,
    [switch]$Edited,
    [switch]$Gif,
    [switch]$OverlongGif,
    [switch]$Delay,
    [ValidateSet(3,5,10)][int]$DelaySeconds=3,
    [switch]$Drawing,
    [switch]$OddSelection,
    [switch]$ShapedSelection,
    [switch]$SaveMinimum,
    [switch]$TinyRecord,
    [switch]$FineLines,
    [ValidateSet('Moving','Still','Hold')][string]$ContentMotion='Moving',
    [ValidateSet('Button','Escape','AltF4')][string]$CancelWith='Button',
    [switch]$MoveBars,
    [switch]$CrossBar,
    [switch]$WindowProbe,
    [switch]$PointerProbe,
    [ValidateSet('None','Pause','Finish','Both')][string]$Conflict='None',
    [switch]$Hotkeys,
    [switch]$SwapHotkeys,
    [switch]$ExternalFocus,
    [switch]$InputProbe,
    [ValidateSet('None','Commit','Cancel')][string]$InkProbe='None',
    [switch]$SwitchProof,
    [switch]$RepeatDrawing,
    [switch]$RejectSwitch,
    [ValidateRange(0,100)][int]$Cycles=0,
    [switch]$CycleInterruptions,
    [switch]$DecisionKeys,
    [ValidateSet('None','Recording','Playing','Export')][string]$QuitDuring='None',
    [switch]$BusyBindings,
    [switch]$BusyAnnotation,
    [switch]$HistoryProof,
    [switch]$ShellProof,
    [switch]$ReadOnlyScene,
    [switch]$DynamicInk,
    [ValidateSet('Finish','PreviewRetry','SourceClosed')][string]$SceneEnd='Finish',
    [switch]$SceneProof
)
$hostOptionNames=@($PSBoundParameters.Keys)
if ($SoundLabels -and @($hostOptionNames | Where-Object {
    $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','Audio','OutputSound','SoundLabels','BusyAnnotation'
}).Count) {throw 'use a dedicated preview audio layout check'}
if ($DeviceProof -and ($FrameRate -ne 60 -or @($hostOptionNames | Where-Object {
    $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','FrameRate','BusyAnnotation','DeviceProof'
}).Count)) {throw 'use a dedicated silent device timeout test'}
if ($AudioProof -and (!$Audio -or !$SceneProof -or $SyntheticInput -ne 'Mixed' -or
    @($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','FrameRate','Standard','Language','Theme','Accent','Audio',
            'AudioProof','SyntheticInput','SceneProof','BusyAnnotation'
    }).Count)) {
    throw 'Audio proof requires its own mixed-source recording with -Audio and -SceneProof'
}
if (!$ReadOnlyScene -and 'SceneEnd' -in $hostOptionNames){throw 'SceneEnd requires the dedicated read-only scene'}
if ($DecisionKeys -and ($Cycles -ne 1 -or !$Hotkeys -or @($hostOptionNames | Where-Object {
    $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','Hotkeys','Cycles','DecisionKeys'
}).Count)){throw 'use one isolated recording cycle with the controlled preview keys'}
if ($SlowPreview -and @($hostOptionNames | Where-Object {
    $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','FrameRate','BusyBindings','BusyAnnotation','SlowPreview'
}).Count) {throw 'use the isolated silent preview timeout run'}
$timedBindings=$TimingMatrix -and $Cycles -in 4,40 -and $Audio -and $SyntheticInput -eq 'System' -and
    !@($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','Language','Cycles','TimingMatrix','Audio','SyntheticInput','BusyAnnotation'
    }).Count
if ($BusyAnnotation -and ($BusyBindings -or (!$DeviceProof -and !$AudioProof -and !$SlowPreview -and !$timedBindings -and !$SoundLabels -and ($PreviewReadLock -eq 'None' -or
    !$ExportReadLock -or !$Hotkeys -or @($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','FrameRate','BusyAnnotation',
            'Hotkeys','PreviewReadLock','ExportReadLock','KeyboardProbe'
    }).Count)))) {throw 'single annotation conflict requires an isolated preview or timing case'}
if ($BusyBindings -and !$ShapedSelection -and $QuitDuring -eq 'None' -and !$ShellProof -and !$ReadOnlyScene -and !$DynamicInk -and !$SlowPreview) {
    throw 'busy bindings require a dedicated recording, rollback or shell test'
}
# Without -Desktop this only checks script loading and the two C# fixtures.
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1') -WithTrayProbe:($QuitDuring -ne 'None')
. (Join-Path $PSScriptRoot '../recognition/session.ps1')
. (Join-Path $PSScriptRoot '../screenshot/client.ps1')
. (Join-Path $PSScriptRoot 'host-controls.ps1')
if ($SoundLabels) { . (Join-Path $PSScriptRoot 'host-sound.ps1') }
if ($SlowPreview) {. (Join-Path $PSScriptRoot 'host-delay.ps1')}
. (Join-Path $PSScriptRoot 'host-recovery.ps1')
. (Join-Path $PSScriptRoot 'host-cases.ps1')
. (Join-Path $PSScriptRoot 'host-options.ps1')
. (Join-Path $PSScriptRoot 'host-cycles.ps1')
if ($DecisionKeys) {. (Join-Path $PSScriptRoot 'host-confirmation.ps1')}
. (Join-Path $PSScriptRoot 'host-timing.ps1')
. (Join-Path $PSScriptRoot 'host-visible.ps1')
. (Join-Path $PSScriptRoot 'host-timeline.ps1')
. (Join-Path $PSScriptRoot 'host-publication.ps1')
. (Join-Path $PSScriptRoot 'host-input.ps1')
. (Join-Path $PSScriptRoot 'host-ink.ps1')
if ($DynamicInk) {
    if (@($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','BusyBindings','DynamicInk','FrameRate','FinishPaused'
    }).Count){throw 'use a dedicated silent effect trial with a generated source'}
    . (Join-Path $PSScriptRoot 'host-effects.ps1')
}
if ($ReadOnlyScene) {
    if (@($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','Language','Theme','Accent','BusyBindings','ReadOnlyScene','SceneEnd'
    }).Count){throw 'use a separate silent synthetic scene trial'}
    $FrameRate=30
    . (Join-Path $PSScriptRoot 'host-scene.ps1')
}
if ($ShapedSelection) {
    if (!$Drawing -or @($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','FrameRate','Language','Theme','Accent','Drawing',
            'CancelWith','ShapedSelection','Audio','BusyBindings'
    }).Count) {throw 'use one shaped recording rollback with a drawing trial'}
    . (Join-Path $PSScriptRoot 'host-shape.ps1')
}
if ($QuitDuring -ne 'None') {
    if ($QuitDuring -cnotin 'Recording','Playing','Export' -or @($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','FrameRate','Language','Theme','Accent','QuitDuring',
            'Audio','Gif','CancelGif','CloseEncoding','BusyBindings'
    }).Count) {throw 'use a dedicated quit trial on the synthetic source'}
    if ($QuitDuring -eq 'Export') {
        $publish=$Gif -and $CancelGif -eq 'None' -and !$CloseEncoding
        $cancel=!$Gif -and $CancelGif -eq 'Encoding' -and $CloseEncoding
        if (!$publish -and !$cancel){throw 'choose a GIF or close an encoding GIF before saving the MP4'}
    } elseif ($Gif -or $CancelGif -ne 'None' -or $CloseEncoding) {
        throw 'reserve GIF activity for the export quit trial'
    }
    . (Join-Path $PSScriptRoot 'host-quit.ps1')
}
if ($ShellProof) {
    if ($Language -ne 'en' -or @($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','FrameRate','Language','ShellProof','Edited','Theme','Accent','BusyBindings'
    }).Count) { throw 'use a separate English shell trial' }
    . (Join-Path $PSScriptRoot '../native/product.ps1')
}
if ($HistoryProof) {
    if (@($hostOptionNames | Where-Object {
        $_ -notin 'Binary','Desktop','Dpi','FrameRate','Language','HistoryProof','Edited','Theme','Accent'
    }).Count) {throw 'use an independent recording history check'}
    . (Join-Path $PSScriptRoot '../capture-style/recording-history.ps1')
}
if ($TimingMatrix -and ($Cycles -notin 4,40 -or $CycleInterruptions -or $MeasureIdle -or $SceneProof)){throw 'choose four smoke or forty timing cycles'}
if ($InkProbe -ne 'None' -and (!$SceneProof -or !$InputProbe -or !$Hotkeys -or @($hostOptionNames | Where-Object {
    $_ -notin 'Binary','Desktop','Dpi','FrameRate','Language','Theme','Accent','Standard','Audio','Hotkeys',
        'InputProbe','InkProbe','SceneProof','FinishPaused','KeyboardProbe','SwapHotkeys','SyntheticInput',
        'SwitchProof','RepeatDrawing','RejectSwitch'
}).Count)){
    throw 'ink requires recording-images, a full MP4 and a dedicated synthetic stroke and text test'
}
if (($SwitchProof -and $InkProbe -eq 'None') -or ($RepeatDrawing -and !$SwitchProof)){
    throw 'use a known ink test before exercising protected recording window changes'
}
if ($RejectSwitch -and (!$SwitchProof -or $RepeatDrawing -or !$FinishPaused -or $InkProbe -ne 'Commit')){
    throw 'reject only the final paused ink transition on the controlled recording fixture'
}
if ($OptionsProbe -and ($ShellProof -or $Cycles -or $Drawing -or $VisiblePasses -or $MissingMedia -or $AbortHost -ne 'None' -or !$SceneProof)){
    throw 'use all three option menus on a single recording-images session'
}
if ($OptionKeys -and !$OptionsProbe){throw 'exercise keyboard focus within an isolated menu probe'}
if ($PublishOne -and ($Cycles -or $FinishPaused -or $TimelineProbe -or $PlaybackProbe -or $CancelGif -ne 'None' -or $OutputSound -eq 'Half')){throw 'a one-frame output needs a separate edit'}
if ($OverlongGif -and ($Gif -or $Cycles -or $PublishOne -or $Edited -or $Replay -or $PlaybackProbe -or $TimelineProbe -or $PlaybackRate -ne '1x' -or $CancelGif -ne 'None')){
    throw 'use a full untrimmed real-time MP4 after the GIF limit warning'
}
if ($PlaybackProbe -and ($Edited -or $Cycles -or $TinyRecord -or $CropProbe)){throw 'measure playback from the unmodified full image'}
if ($VisiblePasses -and (!$ClockSha256 -or $Edited -or $Cycles -or $TinyRecord -or $CropProbe -or
    $OverlongGif -or $Gif -or $PublishOne -or $OutputSound -ne 'Original' -or $PlaybackRate -ne '1x' -or
    $FinishPaused -or $ContentMotion -ne 'Moving' -or $PreviewReadLock -ne 'None' -or $ExternalFocus -or
    $CancelGif -ne 'None' -or $InputProbe -or $Drawing)) {
    throw 'visible presentation needs a verified helper and an unmodified 1x fixture'
}
if ($VisibleSeconds -and ($VisiblePasses -ne 1 -or $FrameRate -ne 60 -or !$Audio -or
    $SyntheticInput -ne 'Mixed' -or $Standard -or $Delay -or $PlaybackProbe -or $TimelineProbe -or
    $KeepPlaying -or $Replay -or $MissingMedia -or $SceneProof -or $AbortHost -ne 'None' -or
    $ExportReadLock -or $OverwriteProbe -or $HelperExitProbe -or $Conflict -ne 'None')) {
    throw 'run the continuous preview with one 60 fps High mixed-tone test and no other fault'
}
if ($KeepPlaying -and $Cycles){throw 'reserve the close decision for a single preview'}
if ($Cycles -and $SceneProof){throw 'use a regular native-tests build for lifetime measurements'}
if ($AbortHost -ne 'None' -and ($Cycles -or $SceneProof -or $Drawing -or $Conflict -ne 'None')){throw 'use a separate fixture for abrupt termination'}
if ($MissingMedia -and ($Cycles -or $SceneProof -or $Drawing -or $TinyRecord -or $OddSelection -or
    $AbortHost -ne 'None' -or $Conflict -ne 'None' -or $TimingMatrix -or $PreviewReadLock -ne 'None' -or
    $MediaModules -eq 'Linked')){
    throw 'exercise missing Media Foundation on the first isolated recording request'
}
if ($MissingMedia){$MediaModules='Lazy'}
if ($MediaModules -ne 'None' -and ($Cycles -or $Drawing -or $AbortHost -ne 'None')){
    throw 'compare media module presence during one recording, save and retirement'
}
if ($PreviewReadLock -ne 'None' -and (-not $Hotkeys -or $Cycles -or $TinyRecord -or $Drawing -or $ExternalFocus -or $InputProbe)){
    throw 'read-lock the header of a standard native fixture immediately after the finish hotkey'
}
if ($PreviewReadLock -eq 'Direct' -and ($Edited -or $Gif -or $Replay -or $TimelineProbe -or $CropProbe -or
    $CaptureLoss -or $WindowProbe -or $PlaybackRate -ne '1x' -or $OutputSound -ne 'Original' -or
    $CancelGif -ne 'None' -or $KeepPlaying -or $PlaybackProbe -or $PublishOne -or $OverlongGif)){
    throw 'use the untouched MP4 when bypassing preview after a real decoder read error'
}
if ($MeasureIdle -and -not $Cycles){throw 'idle measurement requires a retired recording cycle'}
if ($CycleInterruptions -and $Cycles -lt 3){throw 'exercise all three interruption types before repeating'}
if ($PointerProbe -and -not $Drawing){throw 'use the isolated drawing pass before pointer testing'}
if ($SaveMinimum -and (-not $Edited -or $Cycles)){throw 'minimum saves need an edited clip'}
if ($FineLines -and ($Edited -or $Gif -or $TinyRecord -or $Cycles -or $OddSelection)){throw 'use an untrimmed full-sized MP4 for the resolution chart'}
if ($ContentMotion -ne 'Moving' -and ($Edited -or $Gif -or $TinyRecord -or $Cycles -or $OddSelection -or
    $PlaybackRate -ne '1x' -or $PublishOne -or $TimelineProbe -or $OverlongGif -or $FinishPaused -or
    $CancelGif -ne 'None' -or $PreviewReadLock -ne 'None' -or $InputProbe -or $ExternalFocus -or $Delay)){
    throw 'use a separate full-length 1x MP4 to check stationary frame handling'
}
if ($TinyRecord -and ($Edited -or $CropProbe -or $Drawing -or $Cycles -or $InputProbe)){throw 'tiny recording needs a separate unedited source'}
if ($OddSelection -and (-not $Drawing -or $Cycles)){throw 'use the drawing cancellation pass to verify the original odd selection'}
if ($CancelWith -ne 'Button' -and (-not $Drawing -or $PointerProbe)){throw 'cancel keys require an active drawing toolbar'}
if ($MoveBars -and -not $Drawing){throw 'use the two independent toolbars in the drawing pass'}
if ($CrossBar -and -not $MoveBars){throw 'test the initial motion before crossing a monitor edge'}
if ($CaptureLoss -and -not ($CropProbe -or $TimelineProbe)){throw 'use an editor drag for capture loss'}
if ($PointerProbe) {Add-Type -Path (Join-Path $PSScriptRoot '../scrolling/Wheel.cs')}
Add-Type -Path (Join-Path $PSScriptRoot 'Host.cs')
if ($PreviewReadLock -ne 'None' -or $ExportReadLock){
    Add-Type -Path (Join-Path $PSScriptRoot 'RecordingReadLock.cs')
}
Add-Type -Path (Join-Path $PSScriptRoot 'Surface.cs') -CompilerOptions /unsafe
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if (-not $Desktop){Write-Host 'Recording scripts loaded. Desktop disabled.';return}
if ($Conflict -ne 'None' -and ($Hotkeys -or $Delay)){throw 'Use controls only for conflict tests'}
if (($SwapHotkeys -or $ExternalFocus) -and -not $Hotkeys){throw 'Use -Hotkeys with remapping or the generated external input surface'}
if ($InputProbe -and (-not $Hotkeys -or $ExternalFocus)){throw 'Use -Hotkeys and the owned annotation window for active input'}
if ($OutputSound -ne 'Original' -and (-not $Audio -or $Gif)){throw 'Use an audio MP4 to assert output volume'}
if ($SyntheticInput -ne 'Mixed' -and -not $Audio){throw 'Single synthetic input requires -Audio'}
if ($TimelineProbe -and ($Gif -or $PlaybackRate -ne '1x')){throw 'Use 1x MP4 to verify every seek against source frames'}
if ($ReplacementRace -and -not $OverwriteProbe){throw 'Use a generated overwrite sentinel for concurrent replacement'}
if ($UnicodeName -and $OverwriteProbe){throw 'use a fresh generated long name or an existing sentinel'}
if ($InPlaceRace -and (-not $OverwriteProbe -or $ReplacementRace)){throw 'use one overwrite race per generated target'}
if ($CloseEncoding -and $CancelGif -notin 'Encoding','Both'){throw 'Use the GIF encoding pass for a close request'}
$executable=[IO.Path]::GetFullPath($Binary,$root)
$allowed=[IO.Path]::GetFullPath((Join-Path $root 'target'))
if (-not $executable.StartsWith($allowed+'\',[StringComparison]::OrdinalIgnoreCase) -or
    -not [IO.File]::Exists($executable)){throw 'use a native test binary under target'}
function New-OwnedRoot([string]$Path){
    $absolute=[IO.Path]::GetFullPath($Path)
    if (-not $absolute.StartsWith($allowed+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'fixture path'}
    $directoryInfo=[IO.DirectoryInfo]::new($allowed)
    if (($directoryInfo.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0){throw 'target link'}
    foreach($component in [IO.Path]::GetRelativePath($allowed,$absolute).Split('\')){
        if ($component -cnotmatch '^[A-Za-z0-9._-]+$'){throw 'path component'}
        $directoryInfo=[IO.Directory]::CreateDirectory([IO.Path]::Combine($directoryInfo.FullName,$component))
        if (($directoryInfo.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0){throw 'directory link'}
    }
}
$identity=[guid]::NewGuid().ToString('N')
$directory=Join-Path $root "target/m3/profiles/$identity"
$exports=Join-Path $root "target/m15/dialog/$identity"
$stamp=[DateTime]::UtcNow.ToString('yyyyMMddTHHmmss.fffffffZ')
$evidence=Join-Path $root "target/m14/host/$stamp"
foreach($path in $directory,$exports,$evidence){
    if (Test-Path -LiteralPath $path){throw 'fixture collision'}
    New-OwnedRoot $path
}
$timingFolder=Join-Path $directory 'record-timing'
if ($TimingMatrix){New-OwnedRoot $timingFolder}
if ($InkProbe -ne 'None' -or $DynamicInk){New-OwnedRoot (Join-Path $directory 'record-ink')}
if ($RejectSwitch){
    [IO.File]::Open((Join-Path $directory 'record-ink/reject-ink-confirmation'),
        [IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None).Dispose()
}
if ($MissingMedia){New-OwnedRoot (Join-Path $directory 'record-missing-media')}
if ($DeviceProof){New-OwnedRoot (Join-Path $directory 'record-device-timeout')}
if ($AudioProof){New-OwnedRoot (Join-Path $directory 'record-audio-proof')}
if ($VisibleSeconds){New-OwnedRoot (Join-Path $directory "observe-$VisibleSeconds")}
$executableHash=(Get-FileHash -LiteralPath $executable).Hash
if ($SlowPreview) {Confirm-DelayedBinary}
if ($ReadOnlyScene) {Confirm-SceneBinary}
if ($DynamicInk) {Confirm-EffectBinary}
$configuration=Join-Path $directory 'config.toml'
$tag=if($Language -ceq 'zh'){'zh-CN'}else{'en'}
$mode=if($Theme){$Theme.ToLowerInvariant()}elseif($Language -ceq 'zh'){'light'}else{'dark'}
$Accent=$Accent.ToLowerInvariant()
$settingsTitle=if($Language -ceq 'zh'){'Lexift Next · 设置'}else{'Lexift Next · Settings'}
$overlayTitle=if($Language -ceq 'zh'){'Lexift Next · 截图'}else{'Lexift Next · Screenshot'}
$recordTitle=if($Language -ceq 'zh'){'Lexift Next · 录制'}else{'Lexift Next · Recording'}
$previewTitle=if($Language -ceq 'zh'){'Lexift Next · 录制预览'}else{'Lexift Next · Recording preview'}
$delayTitle=if($Language -ceq 'zh'){'录制倒计时'}else{'Recording countdown'}
$inkTitle=if($Language -ceq 'zh'){'录制标注'}else{'Recording annotations'}
[IO.File]::WriteAllText($configuration,@"
version = 1
language = "$tag"
theme = "$mode"
accent = "$Accent"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
if ($SwapHotkeys) {
    [IO.File]::AppendAllText($configuration,[Environment]::NewLine+@"
record_pause_hotkey = "Ctrl+Alt+F10"
record_stop_hotkey = "Ctrl+Alt+F9"
"@)
}
[IO.File]::WriteAllText((Join-Path $directory 'capture.toml'),@"
version = 1
ask_mode = false
directory = '$exports'
prefix = 'Record'
"@)
$contextMode=if ($ReadOnlyScene){'text'}else{'empty'}
[IO.File]::WriteAllText((Join-Path $directory 'context'),$contextMode)
if ($ReadOnlyScene -or $DynamicInk) {[IO.File]::AppendAllText((Join-Path $directory 'capture.toml'),[Environment]::NewLine+'pin_copy = false')}
if ($ShapedSelection){
    # A sharp right triangle has a known 640 x 360 physical bounding box.
    [IO.File]::AppendAllText((Join-Path $directory 'capture.toml'),[Environment]::NewLine+'polygon_radius = 0')
}
$source=$app=$cards=$desktopSource=$cursor=$previous=$null
$leases=[Collections.Generic.List[IDisposable]]::new()
$lastButtons=$lastTree=@{}
$lastRequest=$null
$bindings=New-TestBindings -BusyBindings:$BusyBindings -BusyAnnotation:$BusyAnnotation
$recordingHostKeys=$bindings.required
$externalBindings=$bindings.external
if ($BusyBindings -or $BusyAnnotation) {
    [IO.File]::AppendAllText($configuration,[Environment]::NewLine+"annotation_hotkey = `"$($bindings.chord)`"")
}
$stage='init'
Write-Host "Evidence target/m14/host/$stamp"
try{
    $previous=[Desktop]::UsePhysicalCoordinates()
    $cursor=[Desktop]::Cursor()
    $displays=@([Desktop]::Displays())
    if ($displays.Count -ne 2 -or 96 -notin $displays.Dpi -or 120 -notin $displays.Dpi){throw 'paired display missing'}
    Assert-ExternalBindings $bindings
    foreach($key in $recordingHostKeys){if (-not [Lexift.Background.Source]::Free(1,$key)){$stage="held-$key";throw 'shortcut in use'}}
    foreach($key in 120,121){if (-not [Lexift.Background.Source]::Free(3,$key)){throw 'recording shortcut in use'}}
    $source=[Lexift.Background.Source]::new(0,0,[bool]$HelperExitProbe)
    $uiaCache=New-Cache
    $stage='source'
    Start-RecordCards
    $stage='launch'
    Start-GuardedHost
    Assert-ExternalBindings $bindings
    if ($QuitDuring -ne 'None'){Start-RecordingQuitProof}
    if ($HistoryProof){Test-HistoryAfterRecording 'before'}
    if ($ShellProof) {
        $shellWatch=[ShellProbe+Appearance]::new($app.Id)
        $leases.Add($shellWatch)
        Test-ProductShell 'before-record' 'absent'
    }
    $setup=@{sha256=$executableHash;language=$Language;theme=$mode;accent=$Accent;dpi=$Dpi;profile=$identity;
        busy_bindings=[bool]$BusyBindings;busy_annotation=[bool]$BusyAnnotation;external_keys=$externalBindings;host_keys=$recordingHostKeys;
        source='guarded synthetic rear HWND';fixture_version=2;audio=[bool]$Audio;audio_proof=[bool]$AudioProof;countdown=[bool]$Delay;delay_seconds=$DelaySeconds;edited=[bool]$Edited;gif=[bool]$Gif;keys=[bool]$Hotkeys;conflict=$Conflict;
        shell=[bool]$ShellProof;history=[bool]$HistoryProof;quit_during=$QuitDuring;drawing=[bool]$Drawing;cancel_with=$CancelWith;check_locks=$true;pointer_probe=[bool]$PointerProbe;scene_proof=[bool]$SceneProof;cycles=$Cycles;fps=$FrameRate;
        odd_selection=[bool]$OddSelection;shaped=[bool]$ShapedSelection;save_minimum=[bool]$SaveMinimum;tiny_record=[bool]$TinyRecord;fine_lines=[bool]$FineLines;
        cycle_interruptions=[bool]$CycleInterruptions;decision_keys=[bool]$DecisionKeys;timing_matrix=[bool]$TimingMatrix;
        speed=$PlaybackRate;sound=$OutputSound;replay=[bool]$Replay;measure_idle=[bool]$MeasureIdle;idle_transition=[int][bool]$MeasureIdle;
        keep_playing=[bool]$KeepPlaying;playback_probe=[bool]$PlaybackProbe;publish_one=[bool]$PublishOne;
        timeline=[bool]$TimelineProbe;crop_probe=[bool]$CropProbe;capture_loss=[bool]$CaptureLoss;helper_exit=[bool]$HelperExitProbe;
        helper_focus=[bool]$HelperExitProbe;abort_host=$AbortHost;
        swap_keys=[bool]$SwapHotkeys;external_focus=[bool]$ExternalFocus;input_probe=[bool]$InputProbe;standard=[bool]$Standard;
        move_bars=[bool]$MoveBars;cross_bar=[bool]$CrossBar;window_probe=[bool]$WindowProbe;
        synthetic_input=$SyntheticInput;finish_paused=[bool]$FinishPaused;
        overwrite=[bool]$OverwriteProbe;replacement_race=($ReplacementRace -or $InPlaceRace);in_place_race=[bool]$InPlaceRace;cancel_gif=$CancelGif;
        close_encoding=[bool]$CloseEncoding;keyboard_probe=[bool]$KeyboardProbe;unicode_name=[bool]$UnicodeName;
        wrong_extension=[bool]$WrongExtension;overlong_gif=[bool]$OverlongGif;
        recovery_layout=($PreviewReadLock -ne 'None');preview_lock=$PreviewReadLock;export_lock=[bool]$ExportReadLock;motion=$ContentMotion;
        visible_passes=$VisiblePasses;visible_seconds=$VisibleSeconds;options_probe=[bool]$OptionsProbe;option_keys=[bool]$OptionKeys;
        clock_sha256=$ClockSha256;missing_media=[bool]$MissingMedia;feedback_geometry=[bool]$MissingMedia;
        media_modules=$MediaModules;ink_probe=$InkProbe;device_proof=[bool]$DeviceProof;
        switch_proof=[bool]$SwitchProof;repeat_drawing=[bool]$RepeatDrawing;reject_switch=[bool]$RejectSwitch}
    if ($SoundLabels) {$setup.sound_layout=$true}
    if ($ReadOnlyScene -or $InkProbe -ne 'None'){$setup.ink_affinity=17}
    if ($ExportReadLock -and $PreviewReadLock -in 'Direct','Retry' -and !$Gif -and !$Edited -and
        !$CropProbe -and $PlaybackRate -eq '1x' -and $OutputSound -eq 'Original') {
        $setup.source_read_hint=$true
    }
    if ($SlowPreview) {
        $setup.slow_preview=$true
        $setup.preview_notice_revision=2
    }
    if ($DynamicInk){
        $setup.fixture_version=3
        $setup.dynamic_ink=$true
        $setup.card_sha256=$effectCardHash
        $setup.ink_affinity=17
    }
    Write-Record 'setup.json' $setup
    if ($MediaModules -ne 'None'){Write-MediaPresence 'startup'}
    if ($AbortHost -ne 'None'){Test-HostTermination}
    if ($Cycles){Test-RecordCycles $Cycles}
    if ($ReadOnlyScene) {Invoke-ReadOnlyRecordingScene;return}
    if ($DynamicInk) {Invoke-DynamicInk;return}
    if ($SlowPreview) {Test-DelayedDiscard}
    $controls=Open-RecordToolbar
    if ($OptionsProbe){Test-RecordingOptions $controls}
    if ($Drawing){$controls=Test-InkCancel $controls}
    Test-Delay $controls
    $preview=Start-Recording $controls
    if ($AudioProof){Assert-InterruptedPreview $preview}
    if ($QuitDuring -ne 'None'){Confirm-QuitRecordingSeal}
    if ($ShellProof) {
        $stage='shell-preview'
        Test-ProductShell "preview-$Dpi" 'recordingpreview' $preview $shellWatch
    }
    if ($PreviewReadLock -eq 'Direct'){Test-DirectSave $preview}
    else{Test-Preview $preview}
    if ($InkProbe -ne 'None'){Write-InkEvidence}
    Save-Recording $preview
    if ($SlowPreview) {Confirm-DelayedRetirement}
    if ($HistoryProof){Test-HistoryAfterRecording 'after'}
    if ($ShellProof) {
        $stage='shell-retired'
        Wait-Condition { ![Desktop]::Alive($app.Id,$preview) }
        Test-ProductShell "after-preview-$Dpi" 'absent'
    }
    if ($MediaModules -ne 'None'){
        $stage='media-retirement'
        Wait-RecorderHotkeys $true
        Assert-RecordReleased
        Write-MediaPresence 'retired'
    }
    $stage='close'
    Stop-RecordCards
    if ($QuitDuring -ne 'None'){Confirm-QuitRecordingRelease}
    Quit-FromPanel
    foreach($key in $recordingHostKeys){Wait-KeyState $key $true}
    Wait-RecorderHotkeys $true
    Assert-ExternalBindings $bindings
    if ($QuitDuring -ne 'None'){Confirm-RecordingProcessExit}
    if ($SceneProof) {
        $stage='scene-proof'
        if ($OptionsProbe){
            foreach($choice in 1,2,3){
                if(!(Test-Path -LiteralPath (Join-Path $directory "record-1-menu-$choice.png") -PathType Leaf)){
                    throw 'missing recording options image'
                }
            }
        }
        foreach($name in 'ready','menu-1','countdown','active','pause'){
            $index=if($Drawing){2}else{1}
            if (-not (Test-Path -LiteralPath (Join-Path $directory "record-$index-$name.png") -PathType Leaf)){throw 'missing GPU scene'}
        }
    }
    Write-Record 'result.json' @{status='passed';native_interaction=$true;independent_decode='separate';
        host_keys_released=$recordingHostKeys.Count;record_keys_released=2;
        released_keys=$recordingHostKeys;external_keys_preserved=$externalBindings}
    Write-Host "Passed $Language $Dpi"
} catch {
    $row=@{status='failed';stage=$stage;request=$lastRequest;controls=@($lastButtons.Keys|Sort-Object);kind=$_.Exception.GetBaseException().GetType().Name;
        sites=@($_.ScriptStackTrace -split [Environment]::NewLine |ForEach-Object{if($_ -match '([a-zA-Z0-9_-]+\.ps1): line (\d+)'){"$($Matches[1])@$($Matches[2])"}})}
    $detail=$_.Exception.GetBaseException().Message
    if ($detail -cin 'operator input active','pointer target changed','app window closed',
        'native input rejected','pointer unavailable','pointer movement failed','external shortcut changed',
        'lost drag owner','lost drag origin','lost drag focus','lost drag after motion','invalid hotkey focus',
        'modifier already held','could not invoke shortcut'){
        # Persist only allowlisted reasons. Never include a raw UIA or path error.
        $row.input=$detail
        if ($detail -ceq 'pointer target changed') {
            $guard=$_.Exception.GetBaseException().Data['pointer-check']
            if ($guard -cin 'position','hit-test') {$row.pointer_check=$guard}
        }
        Write-Host $detail
    }
    if ($null -ne $app -and $app.HasExited){
        $row.exit=$app.ExitCode
        if ($app.FixtureError.Result -match '([a-z_0-9]+\.rs:\d+:\d+)'){$row.panic=$Matches[1]}
    }
    Write-Record 'result.json' $row
    throw "Recording test failed at $stage ($($row.sites))"
}finally{
    try{
        if($null -ne $app){
            if (-not $app.HasExited){$app.Kill();[void]$app.WaitForExit(4000)}
            $app.Dispose()
        }
        Stop-RecordCards
    }finally{
        if ($null -ne $source){$source.Dispose()}
        foreach($item in $leases){$item.Dispose()}
        if ($null -ne $cursor){[Desktop]::Move($cursor.X,$cursor.Y)}
        if ($null -ne $previous){[Desktop]::RestoreCoordinates($previous)}
        foreach ($image in Get-ChildItem -LiteralPath $directory -Filter 'record-*.png' -File){
            if (!$ReadOnlyScene -and !$DynamicInk -and $image.Name -cmatch '^record-[12]-(?:ready|pause|active|countdown|menu-[1-4]|audio-denied|audio-timeout|audio-preview|device-timeout)\.png$' -and
               -not ($image.Attributes -band [IO.FileAttributes]::ReparsePoint)){
                Copy-Item -LiteralPath $image.FullName -Destination (Join-Path $evidence $image.Name)
            }
        }
    }
}
