# Regression checks for evidence interpretation. These never touch the desktop.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/switcher.ps1"

# Original 125% failure: the same native title appeared within its own thumbnail.
$captions = @(
    @{ role = 'fixture'; x = 631; y = 327; h = 12 }
    @{ role = 'settings'; x = 1361; y = 327; h = 12 }
    @{ role = 'settings'; x = 1353; y = 372; h = 11 }
)
$sample = Measure-SwitcherTiles $captions
if ($sample.settings -ne 1 -or $sample.fixture -ne 1 -or $sample.captions.Count -ne 3) {
    throw 'Thumbnail title counted twice.'
}

$captions += @(
    @{ role = 'settings'; x = 2161; y = 327; h = 12 }
    @{ role = 'settings'; x = 1361; y = 631; h = 12 }
    @{ role = 'panel'; x = 631; y = 630; h = 12 }
    @{ role = 'hint'; x = 631; y = 675; h = 12 }
)
$sample = Measure-SwitcherTiles $captions 1
if ($sample.settings -ne 3 -or $sample.panel -ne 1 -or $sample.hint -ne 1 -or $sample.ambiguous -ne 1) {
    throw 'Distinct or ambiguous entries were lost.'
}
Write-Output 'Switcher evidence checks passed.'
