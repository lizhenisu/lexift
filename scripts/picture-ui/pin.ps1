using namespace Lexift.Appearance
using namespace Lexift.PictureTests

function Wait-ImagePin {
    param([int]$Width=0,[int]$Height=0)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $window=[Desktop]::Find($app.Id,$pinTitle)
        if ($window -ne [IntPtr]::Zero -and [Pin]::Passive($app.Id,$window)) {
            $bounds=[Desktop]::Client($app.Id,$window)
            if (!$Width -or ([Math]::Abs($bounds.Width-$Width) -le 1 -and [Math]::Abs($bounds.Height-$Height) -le 1)) {
                return $window
            }
        }
        [Threading.Thread]::Sleep(25)
    } while ($clock.ElapsedMilliseconds -lt 4300)
    throw 'pin state'
}

function Invoke-PinPointer {
    param([string]$Operation)
    Confirm-PictureFixture
    $bounds=[Desktop]::Client($app.Id,$pin)
    $x=[int]($bounds.Left+$bounds.Width*0.28)
    $y=[int]($bounds.Top+$bounds.Height*0.34)
    [Pin]::Pointer($app.Id,$pin,$source.Window,$x,$y,$Operation)
}

function Open-ImageMenu {
    if ([Desktop]::GetForegroundWindow() -ne $source.Window) {Set-TestFocus}
    Invoke-PinPointer 'right'
    $popup=Wait-Window $popupTitle
    [void](Wait-Controls $popup @('picture-menu-edit','picture-menu-direction','picture-menu-zoom'))
    if (!$display.Work.Contains([Desktop]::Client($app.Id,$popup))){throw 'menu bounds'}
    return $popup
}

function Test-Pin {
    $script:stage="$tag/passive"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    $bounds=[Desktop]::Client($app.Id,$pin)
    if ([Desktop]::GetDpiForWindow($pin) -ne $dpiValue -or !$display.Work.Contains($bounds)){throw 'initial monitor'}
    Write-Record 'checks.jsonl' @{test=$stage;opened_ms=$timer.ElapsedMilliseconds;passive=$true;dpi=$dpiValue}
    [void](Wait-Controls $pin @('picture-stage'))
    Save-PictureFrame $pin 'passive' -Colors
    $script:stage="$tag/move"
    Invoke-PinPointer 'drag'
    $next=[Desktop]::Client($app.Id,$pin)
    $dx=$next.Left-$bounds.Left
    $dy=$next.Top-$bounds.Top
    Write-Record 'checks.jsonl' @{test=$stage;dx=$dx;dy=$dy}
    if ([Math]::Abs($dx-48) -gt 3 -or [Math]::Abs($dy-36) -gt 3){throw 'physical drag position'}
    $script:stage="$tag/menu"
    $popup=Open-ImageMenu
    Save-PictureFrame $popup 'menu'
    Invoke-Control $popup 'picture-menu-zoom'
    [void](Wait-Controls $popup @('picture-menu-zoom-50'))
    Save-PictureFrame $popup 'zoom'
    Send-Key $popup 27
    [void](Wait-Controls $popup @('picture-menu-edit'))
    Send-Key $popup 27
    Wait-Window $popupTitle -Closed
    Wait-TestFocus
    $script:stage="$tag/zoom"
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-zoom'
    Invoke-Control $popup 'picture-menu-zoom-50'
    Wait-Window $popupTitle -Closed
    [void](Wait-ImagePin 200 120)
    Wait-TestFocus
    $script:stage="$tag/orientation"
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-direction'
    Invoke-Control $popup 'picture-menu-right'
    Wait-Window $popupTitle -Closed
    [void](Wait-ImagePin 120 200)
    $script:stage="$tag/edit"
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-edit'
    Wait-Window $popupTitle -Closed
    if ((Wait-Window $pinTitle) -ne $pin -or [Pin]::Passive($app.Id,$pin)){throw 'active edit must preserve owner'}
    [void](Wait-PictureReady $pin '240 × 400 px')
    [void](Wait-Controls $pin @('picture-done','anno-pencil'))
    Save-PictureFrame $pin 'editing'
    Invoke-Control $pin 'picture-done'
    [void](Wait-ImagePin 120 200)
    $script:stage="$tag/pin-copy"
    $popup=Open-ImageMenu
    Invoke-Control $popup 'picture-menu-copy'
    Wait-Window $popupTitle -Closed
    Assert-FixturePixels 'copied' 'rotate'
    Wait-Window 'Lexift Next' -Closed
    $script:stage="$tag/pin-close"
    $popup=Open-ImageMenu
    Send-Key $popup 35
    Send-Key $popup 13
    Wait-Window $popupTitle -Closed
    Wait-Window $pinTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
    $script:stage="$tag/restore"
    Invoke-PictureAction 'pin.restore' 'reopen pin'
    $restored=Wait-ImagePin 120 200
    Wait-TestFocus
    Save-PictureFrame $restored 'restored'
    Test-ManagePin $pinTitle
}
