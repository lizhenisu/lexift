using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Assert-VisibleHistoryRow([int]$Index){
    $script:stage="$tag/selected-$Index"
    $id="images-row-$Index"
    $name=if($locale -eq 'zh'){@('导入图片','长截图','截图')}else{@('Imported image','Scrolling capture','Screenshot')}
    $dimensions=@('360 × 320','250 × 730','480 × 286')
    $kindIndex=($Index-1)%3
    $expected="$($name[$kindIndex]) · $($dimensions[$kindIndex]) · "
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $tree=Read-HistoryTree
            if ($tree.ContainsKey($id) -and $tree.ContainsKey('images-list') -and $tree[$id].selected){
                $row=$tree[$id]
                $viewport=$tree['images-list'].bounds
                $others=@($tree.Keys|Where-Object {$_ -like 'images-row-*' -and $_ -ne $id -and $tree[$_].selected})
                if ($others.Count){throw 'more than one item selected'}
                if (!$row.name.StartsWith($expected,[StringComparison]::Ordinal)){throw 'row identity or dimensions changed'}
                if ($row.visible -and !$row.bounds.IsEmpty -and
                    $row.bounds.Top -ge $viewport.Top-1 -and $row.bounds.Bottom -le $viewport.Bottom+1){
                    return
                }
            }
        }catch [ElementNotAvailableException] {}
        [Threading.Thread]::Sleep(20)
    }while($clock.ElapsedMilliseconds -lt 1800)
    Save-HistoryView "missing-$Index"
    throw 'selected history item was clipped or lost'
}

function Test-ImageList {
    Start-HistoryWindow 'images'
    [void](Wait-HistoryTree @('images-row-23','images-list') @('images-row-1','images-row-2','images-row-3'))
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$display,448,332)
    Assert-VisibleHistoryRow 23
    Save-HistoryView 'recent'
    foreach($index in 22..4){
        Send-Key $window 40
        Assert-VisibleHistoryRow $index
    }
    Send-Key $window 40
    Assert-VisibleHistoryRow 4
    Save-HistoryView 'oldest'
    foreach($index in 5..23){
        Send-Key $window 38
        Assert-VisibleHistoryRow $index
    }
    Send-Key $window 38
    Assert-VisibleHistoryRow 23
    Click-History 'images-delete'
    [void](Wait-HistoryTree @('images-row-22') @('images-row-23'))
    Assert-VisibleHistoryRow 22
    Save-HistoryView 'remaining'
    Send-Key $window 27
    Wait-Window $title -Closed
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $script:window=Wait-Window $title
    [void](Wait-HistoryTree @('images-row-22') @('images-row-23'))
    Assert-VisibleHistoryRow 22
    Send-Key $window 27
    Wait-Window $title -Closed
    Stop-HistorySession
    Write-Record 'checks.jsonl' @{test="$tag/capacity";submitted=23;retained=20;after_delete=19;traversal_keys=40;reopened=$true}
}
