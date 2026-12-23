using namespace Lexift.Appearance

# During menu expansion Windows may leave the synthetic card or an
# annotation tool as the active window. Never send input to another owner.
function Assert-AnnotationOwner($Ink) {
    Assert-OcrProfile
    $front=[Lexift.Appearance.Desktop]::GetForegroundWindow()
    $card=$front -eq $desktopSource.Foreground
    $layer=$front -in $Ink.bar,$Ink.main,$Ink.second -and [Lexift.Appearance.Desktop]::Owned($app.Id,$front)
    Write-Record 'checks.jsonl' @{test=$stage;card_foreground=$card;layer_foreground=$layer}
    if ($app.HasExited -or $desktopSource.Process.HasExited -or (!$card -and !$layer) -or
        ![Lexift.Appearance.Desktop]::Owned($app.Id,$Ink.bar)){throw 'lost controlled annotation owner'}
}

function Test-HistoryEntry {
    $scenario='toolbar'
    $SceneProof=$false
    $historyTitle=if($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $origin=if($Language -eq 'zh'){'截图'}else{'Screenshot'}
    if ([IO.Path]::Exists((Join-Path $directory 'history-fixture'))){throw 'seeded fixture'}
    Open-Style
    Copy-Style 'plain'
    $ink=Open-DesktopInk $scale $bindings.annotation
    if ($Case -eq 'history-ink-edit') {
        $receipt=Start-HistoryInk
    }
    Invoke-Control $ink.bar 'anno-capture-options'
    $script:stage="$scale-toolbar-open-history"
    $menu=Wait-Controls $ink.bar @('anno-history','anno-multiple','anno-regions')
    if (!$menu['anno-history'].enabled -or !$menu['anno-history'].name){throw 'history action unavailable'}
    Assert-AnnotationOwner $ink
    Invoke-Control $ink.bar 'anno-history'
    $script:hw=Wait-Window $historyTitle
    [void](Wait-Style 'images-edit')
    $rows=@($lastTree.Keys|Where-Object {$_ -match '^images-row-[0-9]+$'})
    if ($rows.Count -ne 1 -or !$lastTree[$rows[0]].name.StartsWith("$origin · 360 × 184 · ",[StringComparison]::Ordinal)){
        throw 'history did not retain the real capture'
    }
    if ($Case -eq 'history-mouse'){
        $script:stage="$scale-toolbar-history-visible"
        [Threading.Thread]::Sleep(180)
        $sample=Save-Client $hw $stage
        if ($sample.Count($desktopSource.Current.Color.TrimStart('#'),3) -lt 10000){
            throw 'visible preview does not contain the verified image'
        }
    }
    if ($Case -eq 'history-ink-edit'){
        Test-HistoryInkEditor $receipt $rows[0]
    }
    Send-Key $hw 27
    Wait-Window $historyTitle -Closed
    $script:stage="$scale-toolbar-exit"
    if ((Wait-InkWindow $ink.title) -ne $ink.bar){throw 'toolbar replaced'}
    [void](Wait-Controls $ink.bar @('anno-pointer','anno-close') @('anno-pointer'))
    Assert-AnnotationOwner $ink
    if ($Case -eq 'history-ink-edit'){
        Test-ResumedInk $receipt
    }
    Close-DesktopInk $ink -ByKey:($Case -eq 'history-entry')
    $script:stage="$scale-toolbar-exit"
    Write-Record 'checks.jsonl' @{test=$stage;via='anno-history';actual_capture=$true;records=1;source_restored=$true;mouse_exit=($Case -eq 'history-mouse')}
}
