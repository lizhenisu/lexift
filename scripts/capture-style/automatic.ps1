using namespace Lexift.Appearance
using namespace Lexift.Installation

Add-Type -Path (Join-Path $PSScriptRoot '../picture-ui/Pin.cs')

function Assert-StyleWarning([ValidateSet('auto','pin-auto','pin-copy','queue')][string]$Kind){
    $script:stage="$scale-$Kind-warning"
    $zh=$Language -eq 'zh'
    $expected=switch ($Kind) {
        'queue'{if($zh){'图片已复制。自动保存队列已满。'}else{'Image copied. The auto-save queue is full.'}}
        'auto'{if($zh){'图片已复制，自动保存失败。请检查目录。'}else{'Image copied. Auto-save failed. Check the save folder.'}}
        'pin-auto'{if($zh){'贴图已复制，自动保存失败。请检查目录。'}else{'Image pinned and copied. Auto-save failed. Check the save folder.'}}
        'pin-copy'{if($zh){'已贴图，复制失败。请右键单击贴图重试。'}else{'Image pinned. Copy failed. Right-click the pin to retry.'}}
    }
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $desktopSource.Process.HasExited -or
            [Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'passive notice stole focus'}
        $tip=[Lexift.Appearance.Desktop]::Find($app.Id,'Lexift Next')
        if ($tip -ne [IntPtr]::Zero){break}
        [Threading.Thread]::Sleep(25)
    }while($clock.ElapsedMilliseconds -lt 3000)
    if ($tip -eq [IntPtr]::Zero){throw 'no partial failure notice'}
    $tree=Wait-Controls $tip @('tip-status')
    $box=[Lexift.Appearance.Desktop]::Client($app.Id,$tip)
    $dpi=[Lexift.Appearance.Desktop]::GetDpiForWindow($tip)
    Save-Client $tip $stage|Out-Null
    $matchesText=$tree['tip-status'].name -ceq $expected
    Write-Record 'quick.jsonl' @{test=$stage;dpi=$dpi;width=$box.Width;height=$box.Height;wording=$matchesText}
    if (!$matchesText -or $box.Width -ne 352*$dpi/96 -or $box.Height -ne 96*$dpi/96){
        throw 'failure notice or dimensions incorrect'
    }
    Wait-Window 'Lexift Next' -Closed
    if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $desktopSource.Foreground){throw 'focus changed after notice'}
}

function Assert-StylePin([int]$Width=360,[int]$Height=184){
    $pin=[Lexift.Appearance.Desktop]::Find($app.Id,$pinTitle)
    $box=[Lexift.Appearance.Desktop]::Client($app.Id,$pin)
    if (![Lexift.PictureTests.Pin]::Passive($app.Id,$pin) -or $box.Width -ne $Width -or $box.Height -ne $Height){
        throw 'lost passive image pin'
    }
    $sample=Save-Client $pin "$scale-$scenario-pinned"
    $color=$desktopSource.Current.Color.TrimStart('#')
    if ($sample.CountRegion($color,2,24,24,120,60) -ne 7200){throw 'mounted pin differs from original'}
    return $pin
}

function Close-StylePin([IntPtr]$Pin){
    [Lexift.Appearance.Desktop]::Close($app.Id,$Pin)
    Wait-Window $pinTitle -Closed
}

function Test-StyleAutomatic {
    $scenario='auto-absent'
    Open-Style
    Invoke-Style 'style-radius'
    foreach ($step in 1..5){Send-Key $hw 39}
    Send-Key $hw 67 17
    Wait-RegionClosed $pair
    Assert-StyleWarning 'auto'
    Assert-StyleOutput 'rounded'
    Assert-StyleFiles
    New-StyleFolder 'exports'
    $scenario='auto-recovery'
    Open-Style
    Copy-Style 'plain'
    Assert-StyleFiles 'exports' -Copy
    $scenario='auto-shaped'
    $script:stage="$scale-$scenario"
    $script:pair=Open-Screen $scale
    $script:hw=$pair.main
    Invoke-Control $hw 'capture-polygon'
    [Threading.Thread]::Sleep(160)
    Add-StyleContour @(@(350,280),@(750,280),@(350,540))
    Invoke-Control $hw 'capture-remove'
    [Threading.Thread]::Sleep(160)
    Add-StyleContour @(@(395,330),@(475,330),@(395,405))
    if ((Wait-Style 'capture-size').name -notmatch '^(\d+) × (\d+)$'){throw 'invalid mask extent'}
    $w,$h=[int]$Matches[1],[int]$Matches[2]
    if ([Math]::Abs($w-400) -gt 10 -or [Math]::Abs($h-260) -gt 10){throw 'incorrect geometry'}
    Send-Key $hw 67 17
    Wait-RegionClosed $pair
    Assert-StyleFiles 'exports' -Copy -Triangle -Width $w -Height $h
    $scenario='auto-pin'
    Open-Style
    Send-Key $hw 84 17
    Wait-RegionClosed $pair
    $pin=Assert-StylePin
    Assert-StyleOutput 'plain'
    Assert-StyleFiles 'exports' -Copy
    Close-StylePin $pin
}

function Test-StylePinFailure {
    $scenario='pin-auto'
    Open-Style
    Send-Key $hw 84 17
    Wait-RegionClosed $pair
    Assert-StyleWarning 'pin-auto'
    $pin=Assert-StylePin
    Assert-StyleOutput 'plain'
    Assert-StyleFiles
    Close-StylePin $pin
    # Only the private capture-copy.png created by this exact session may
    # be locked. No system clipboard read, write or ownership operation.
    $scenario='pin-copy'
    $script:stage="$scale-$scenario-locked"
    New-StyleFolder 'exports'
    $copy=Join-Path $directory 'capture-copy.png'
    $digest=[Lexift.Installation.Native]::Hash($copy)
    $id=[Lexift.Installation.Native]::Inspect($copy,$false)
    $guard=[IO.File]::Open($copy,'Open','Read','Read')
    try {
        if ([Lexift.Installation.Native]::FileIdentity($guard.SafeFileHandle) -cne $id){throw 'changed synthetic copy'}
        $script:pair=Open-Screen $scale
        $script:hw=$pair.main
        Select-Block $pair 360 245 308 154
        Send-Key $hw 84 17
        Wait-RegionClosed $pair
        Assert-StyleWarning 'pin-copy'
        $pin=Assert-StylePin 308 154
        Assert-StyleFiles
    }finally{$guard.Dispose()}
    Assert-OcrProfile
    if ([Lexift.Installation.Native]::Hash($copy) -cne $digest -or
        [Lexift.Installation.Native]::Inspect($copy,$false) -cne $id){throw 'locked contents changed'}
    $script:stage="$scale-$scenario-retry"
    # Pin.Pointer requires a foreground source owned by this PowerShell
    # process. Retire the two synthetic screens before setting that source.
    Stop-OcrSource $desktopSource
    Set-TestFocus
    $box=[Lexift.Appearance.Desktop]::Client($app.Id,$pin)
    $popup=if($Language -eq 'zh'){'Lexift Next · 贴图菜单'}else{'Lexift Next · Pin menu'}
    [Lexift.PictureTests.Pin]::Pointer($app.Id,$pin,$source.Window,($box.Left+84),($box.Top+68),'right')
    $menu=Wait-Window $popup
    Invoke-Control $menu 'picture-menu-copy'
    Wait-Window $popup -Closed
    $target=Join-Path $directory 'copied.png'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while (![IO.Path]::Exists($target)){
        if ($timer.ElapsedMilliseconds -gt 3000 -or $app.HasExited){throw 'retry not published'}
        [Threading.Thread]::Sleep(25)
    }
    $image=Read-Frame 'copied.png' 308 154
    try{Assert-Frame $image $desktopSource.Current.Color}finally{$image.Dispose()}
    if ([Lexift.Installation.Native]::Hash($copy) -cne $digest){throw 'retry clobbered earlier output'}
    Write-Record 'quick.jsonl' @{test=$stage;retry=$true;protected=$true;original_pin=$true}
    Wait-Window 'Lexift Next' -Closed
    Close-StylePin $pin
}
