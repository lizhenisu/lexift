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

$sample=Measure-SwitcherTiles @(
    @{role='imageeditor';x=42;y=73;h=10}
    @{role='imageeditor';x=50;y=110;h=9}
    @{role='imageeditor';x=460;y=73;h=10}
    @{role='imagepin';x=42;y=380;h=11}
    @{role='recordingpreview';x=461;y=380;h=11}
    @{role='recordingpreview';x=462;y=423;h=9}
    @{role='videoeditor';x=499;y=424;h=9}
)
if($sample.imageeditor -ne 2 -or $sample.recordingpreview -ne 1 -or
   $sample.imagepin -ne 1 -or $sample.videoeditor -ne 1 -or $sample.captions.Count -ne 7){
    throw 'Wrong thumbnail or product role grouping.'
}
Write-Output 'Product switcher evidence checks passed.'

foreach($h in 9,13,17,23){
    foreach($brandOnly in $true,$false) {
        $counts=Measure-SwitcherTiles @(@{role='fixture';x=391;y=516;h=13}) 1
        $row=Measure-CaptionSize $counts @(@{x=755;y=290;h=$h;brandOnly=$brandOnly})
        if ($row.ambiguous -ne [int]($h -ne 23 -or $brandOnly) -or $row.unresolved.Count -ne 1) {
            throw 'The fixture must not exclude a caption-sized unknown window'
        }
    }
}
