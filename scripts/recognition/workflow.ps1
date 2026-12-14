using namespace Lexift.Appearance
using namespace Lexift.Background

function Show-InitialOcr([int]$Key) {
    Set-TestFocus
    $display=$displays|Where-Object Dpi -eq 120
    [Desktop]::Move(($display.Work.Left+118),($display.Work.Top+111))
    [Desktop]::Key($PID,$source.Window,$Key,18)
    $window=Wait-Window $settingsTitle
    Wait-Controls $window @('ocr-language','ocr-enabled','ocr-refresh') @('nav-ocr') | Out-Null
    if ([Desktop]::Find($app.Id,$overlayTitle) -ne [IntPtr]::Zero -or (Get-RequestCount) -ne 0) {throw 'user content accessed during setup'}
    Assert-OcrPackages
    return $window
}

function Test-SetupAndKeys {
    $script:stage='guided-missing-models'
    $settings=Show-InitialOcr 84
    Save-Client $settings 'no-pack'|Out-Null
    Invoke-Control $settings 'ocr-enabled'
    Wait-TestValue 'ocr_enabled\s*=\s*false'
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    $script:stage='disabled-service'
    $settings=Show-InitialOcr 84
    $tree=Wait-Controls $settings @('ocr-enabled')
    if ($tree['ocr-enabled'].selected -ne $false) {throw 'disabled state lost'}
    Invoke-Control $settings 'ocr-enabled'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ([IO.File]::ReadAllText($configuration) -match 'ocr_enabled\s*=\s*false'){
        if ($timer.ElapsedMilliseconds -gt 3200) {throw 'service did not re-enable'}
        [Threading.Thread]::Sleep(18)
    }
    $script:stage='rebind-review'
    Invoke-Control $settings 'nav-shortcuts'
    if (-not [Source]::Free(1,119)) {throw 'controlled test key unavailable'}
    Invoke-Control $settings 'ocr-shortcut-record'
    Wait-Controls $settings @('ocr-shortcut-listening')|Out-Null
    Send-Key $settings 119 18
    Wait-Controls $settings @('ocr-shortcut-apply','ocr-shortcut-cancel','ocr-shortcut-candidate')|Out-Null
    $script:stage='occupied-rebind'
    $hash=(Get-FileHash -LiteralPath $configuration).Hash
    $reserved=[Source]::new(1,119)
    try {
        Invoke-Control $settings 'ocr-shortcut-apply'
        Wait-Controls $settings @('ocr-shortcut-error','ocr-shortcut-candidate')|Out-Null
        if ((Get-FileHash -LiteralPath $configuration).Hash -cne $hash){throw 'conflict persisted'}
        Wait-KeyState 84 $false
        Save-Client $settings 'collision'|Out-Null
    } finally {$reserved.Dispose()}
    $script:stage='rebind-restore'
    Invoke-Control $settings 'ocr-shortcut-apply'
    Wait-KeyState 119 $false
    Wait-KeyState 84 $true
    Wait-TestValue 'ocr_hotkey\s*=\s*"Alt\+F8"'
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    $settings=Show-InitialOcr 119
    Invoke-Control $settings 'nav-shortcuts'
    Invoke-Control $settings 'ocr-shortcut-record'
    Wait-Controls $settings @('ocr-shortcut-listening')|Out-Null
    Send-Key $settings 84 18
    Invoke-Control $settings 'ocr-shortcut-apply'
    Wait-KeyState 84 $false
    Wait-KeyState 119 $true
    Wait-Absent $settings @('ocr-shortcut-candidate','ocr-shortcut-apply')
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Assert-OcrPackages
    Write-Record 'checks.jsonl' @{setup='passed'; conflict='preserved'; rebound=$true; missing=$true; disabled=$true}
}

function Test-RegionFromPanel {
    $script:stage='from-panel'
    Set-OcrSourceForeground $desktopSource -Dpi 120
    $card=$desktopSource.Current
    [Desktop]::Move(($card.X+118),($card.Y+111))
    [Desktop]::Key($desktopSource.Pid,$desktopSource.Foreground,32,18)
    $panel=Wait-Window 'Lexift Next'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-PanelCommand $panel 'kxfy' 'ocr.translate'
    $pair=Wait-Region 120 $timer
    if ([Desktop]::Owned($app.Id,$panel)) {throw 'panel remained in capture'}
    Send-Key $pair.main 27
    Wait-RegionClosed $pair
    if ((Get-RequestCount) -ne 0) {throw 'panel dismissal triggered network'}
    Write-Record 'checks.jsonl' @{panel='passed'; service_requests=0}
}
