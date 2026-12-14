using namespace Lexift.Appearance
using namespace System.Windows.Automation

# Use the current process so that only the fixture's isolated vault is in use.
function Test-SavedTranslation {
    $title=if ($locale -eq 'en') {'Lexift Next · Translation'} else {'Lexift Next · 翻译'}
    $scale=$requestedDpi
    $tag="$locale-$scale"
    $origin=$displays | Where-Object Dpi -eq $scale | Select-Object -First 1
    $before=Invoke-Fixture stats
    foreach ($sample in 'Complete','Stream','Broken') {
        if ($sample -eq 'Stream') {
            Invoke-Control $settings 'nav-translation'
            Click-Service 'services-select'
            Wait-Services @('services-choose-ollama-local-two') | Out-Null
            Click-Service 'services-choose-ollama-local-two'
            Wait-Services @('services-select') -Idle | Out-Null
        }
        $script:stage="generation/$sample"
        Set-TestFocus
        [Desktop]::Move(($origin.Work.Left + 28),($origin.Work.Top + 28))
        $p=Open-HotPanel
        Invoke-PanelCommand $p 'translator' 'translate.open'
        $w=Wait-Translator
        Set-TranslationInput $w $sample
        Send-Key $w 13 17
        if ($sample -ne 'Complete') {
            $timer=[Diagnostics.Stopwatch]::StartNew()
            do {
                $tree=Read-Controls $w
                $active=$tree.ContainsKey('translate-submit') -and $tree['translate-submit'].name -in '停止','Stop'
                if ($active -and $tree.ContainsKey('translation-output') -and -not $tree['copy-output'].enabled) {break}
                [Threading.Thread]::Sleep(16)
            } while ($timer.ElapsedMilliseconds -lt 1900)
            if (-not $active -or -not $tree.ContainsKey('translation-output') -or $tree['copy-output'].enabled) {throw 'missing partial output'}
            Save-Translation $w "part-$sample"
        }
        if ($sample -eq 'Broken') {
            $tree=Wait-Controls $w @('translation-error')
            if ($tree['copy-output'].enabled) { throw 'partial result survived a broken stream' }
        } else {
            Wait-TranslationResult $w
            $expected=if ($sample -eq 'Complete') {'完整结果'} else {'一段完整的译文。'}
            Assert-TranslationCopy $w 'output' $expected
            Save-Translation $w "result-$sample"
        }
        Invoke-Control $w 'translator-close'
        Wait-Window $title -Closed
    }
    $after=Invoke-Fixture stats
    if ($after.translated -ne $before.translated+1 -or $after.streamed -ne $before.streamed+1 -or
        $after.interrupted -ne $before.interrupted+1 -or $after.rejected) {throw 'request totals'}
    Write-Record 'checks.jsonl' @{test='saved-options'; locale=$locale; dpi=$scale; complete=$true; streamed=$true; interrupted=$true}
}
