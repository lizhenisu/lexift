using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Drawing
using namespace System.Windows.Automation

function Open-CaptureForm([int]$Scale) {
    Set-OcrSourceForeground $desktopSource -Dpi $Scale
    $card=$desktopSource.Current
    [Desktop]::Move(($card.X+216),($card.Y+193))
    [void][Desktop]::DwmFlush()
    if ($app.HasExited -or [Lexift.Background.Source]::Free(1,49)){throw 'custom capture hotkey missing'}
    [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,49,18)
    $dialog=Wait-Window $customTitle
    if ([Desktop]::GetDpiForWindow($dialog) -ne $Scale){throw 'form on wrong display'}
    [void](Wait-Controls $dialog @('capture-parameters','capture-width','capture-height','capture-x','capture-y',
        'capture-form-apply','capture-fixed-size','capture-fixed-position','capture-delay','capture-form-manage'))
    return $dialog
}

function Set-NumberField([IntPtr]$Window,[string]$Id,[int]$Value) {
    Invoke-Control $Window $Id
    Send-Key $Window 65 17
    foreach($key in ([string]$Value).ToCharArray()){
        if($key -eq '-') {Send-Key $Window 189}
        elseif ($key -ge '0' -and $key -le '9'){Send-Key $Window ([int]$key)}
        else {throw 'numeric fixture only'}
    }
}

function Test-Adjust([int]$Scale) {
    $script:stage="$Scale-adjust-start"
    $pair=Open-Screen $Scale
    Select-Block $pair 320 220 300 150
    Invoke-Control $pair.main 'capture-size'
    $dialog=Wait-Window $adjustTitle
    [void](Wait-Controls $dialog @('capture-parameters','capture-width','capture-height','capture-form-apply','capture-form-swap'))
    Save-Client $dialog $stage |Out-Null
    $script:stage="$Scale-adjust-invalid"
    Set-NumberField $dialog 'capture-width' 0
    $state=Wait-Controls $dialog @('capture-form-error','capture-form-apply')
    if ($state['capture-form-apply'].enabled){throw 'zero width might be submitted'}
    Save-Client $dialog $stage |Out-Null
    Send-Key $dialog 27
    Wait-Window $adjustTitle -Closed
    Wait-Switch $pair '300 × 150'
    $script:stage="$Scale-adjust-locked"
    Send-Key $pair.main 73 17
    $dialog=Wait-Window $adjustTitle
    Invoke-Control $dialog 'capture-form-lock'
    Set-NumberField $dialog 'capture-width' 240
    Save-Client $dialog $stage |Out-Null
    Invoke-Control $dialog 'capture-form-apply'
    Wait-Window $adjustTitle -Closed
    Wait-Switch $pair '240 × 120'
    $script:stage="$Scale-adjust-swap"
    Invoke-Control $pair.main 'capture-size'
    $dialog=Wait-Window $adjustTitle
    Invoke-Control $dialog 'capture-form-swap'
    Invoke-Control $dialog 'capture-form-apply'
    Wait-Window $adjustTitle -Closed
    Wait-Switch $pair '120 × 240'
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 120 240
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
}

function Test-Custom([int]$Scale) {
    $config=Join-Path $directory 'custom-capture.toml'
    $script:stage="$Scale-custom-cancel"
    $before=if (Test-Path -LiteralPath $config) { (Get-FileHash -LiteralPath $config).Hash } else { '' }
    $form=Open-CaptureForm $Scale
    Set-NumberField $form 'capture-width' 928
    Send-Key $form 27
    Wait-Window $customTitle -Closed
    $after=if (Test-Path -LiteralPath $config) { (Get-FileHash -LiteralPath $config).Hash } else { '' }
    if($before -cne $after -or [Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground) {throw 'cancel committed a draft or lost the source'}
    $script:stage="$Scale-custom-start"
    $form=Open-CaptureForm $Scale
    $card=$desktopSource.Current
    if(!$before){
        Invoke-Control $form 'capture-fixed-size'
        Invoke-Control $form 'capture-fixed-position'
    }
    Set-NumberField $form 'capture-width' 278
    Set-NumberField $form 'capture-height' 156
    Set-NumberField $form 'capture-x' ($card.X+222)
    Set-NumberField $form 'capture-y' ($card.Y+182)
    Save-Client $form $stage |Out-Null
    Invoke-Control $form 'capture-form-apply'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    Wait-Window $customTitle -Closed
    $pair=Wait-Region $Scale $clock
    Wait-Switch $pair '278 × 156'
    $script:stage="$Scale-custom-exact"
    Assert-OcrPath $config $directory
    $values=[IO.File]::ReadAllText($config)
    if ($values -notmatch 'fixed_size\s*=\s*true' -or $values -notmatch 'fixed_position\s*=\s*true') {throw 'parameters not saved'}
    Send-Key $pair.main 13
    Wait-RegionClosed $pair
    $image=Read-Frame 'capture-copy.png' 278 156
    try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
}

function Test-FirstFolder([int]$Scale) {
    $script:stage="$Scale-quick-first"
    $file=Join-Path $directory 'save-picker'
    if($Scale -eq 120){
        Assert-OcrProfile
        $stream=[IO.File]::Open($file,'CreateNew','Write','None')
        try {$stream.Write([Text.Encoding]::ASCII.GetBytes('cancel'))}finally{$stream.Dispose()}
        Assert-OcrPath $file $directory
        $marker=[Lexift.Installation.Native]::Inspect($file,$false)
        $pair=Open-Screen $Scale
        Select-Block $pair 339 211 368 165
        [Desktop]::QuickSave($app.Id,$pair.main)
        [Threading.Thread]::Sleep(285)
        Wait-Switch $pair '368 × 165'
        if (@(Get-ChildItem -LiteralPath $exports -File).Count){throw 'folder cancellation created an export'}
        if (!$marker -or [Lexift.Installation.Native]::Inspect($file,$false) -cne $marker){throw 'fixture marker changed'}
        [IO.File]::WriteAllText($file,'first')
        [Desktop]::QuickSave($app.Id,$pair.main)
        Wait-RegionClosed $pair
        $files=@(Get-ChildItem -LiteralPath $exports -File)
        if ($files.Count -ne 1) {throw 'missing initial quick save'}
        $image=Read-Frame ('exports/'+$files[0].Name) 368 165
        try {Assert-Frame $image $desktopSource.Current.Color} finally {$image.Dispose()}
        [IO.File]::WriteAllText($file,'cancel')
    }else{
        Test-Quick $Scale
    }
}
