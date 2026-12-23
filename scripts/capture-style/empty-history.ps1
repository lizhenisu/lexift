#Requires -Version 7.4
using namespace Lexift.Appearance

# UIA only. No image of Explorer, the desktop or recording controls is read.
function Confirm-EmptyImageHistory([int]$Scale) {
    if ($Scale -notin 96,120 -or $app.HasExited) {throw 'invalid empty history trial'}
    $title=if ($Language -eq 'zh'){'Lexift Next · 图片历史'}else{'Lexift Next · Image history'}
    $label=if ($Language -eq 'zh'){'图片历史'}else{'Image history'}
    if ([Desktop]::Find($app.Id,$title) -ne [IntPtr]::Zero){throw 'history already present'}
    $screen=@($displays | Where-Object Dpi -eq $Scale)
    if ($screen.Count -ne 1){throw 'ambiguous display'}
    Set-TestFocus
    [Desktop]::Move(($screen[0].Work.Left+204),($screen[0].Work.Top+160))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'tpls' 'history.images'
    $view=Wait-Window $title
    foreach ($round in 1..4) {
        [Threading.Thread]::Sleep(140)
        $tree=Wait-Controls $view @('images-close','images-title')
        if ($tree['images-title'].name -cne $label -or !$tree['images-close'].enabled -or
            [Desktop]::GetForegroundWindow() -ne $view -or ![Desktop]::Owned($app.Id,$view) -or
            [Desktop]::GetDpiForWindow($view) -ne $Scale) {throw 'history identity changed'}
        $unexpected=@($tree.Keys | Where-Object {
            $_ -cmatch '^images-(?:row-[0-9]+|clear|list|preview|edit|copy|save|pin|delete|error)$'
        })
        if ($unexpected.Count) {throw 'unexpected recorded image'}
    }
    Send-Key $view 27
    Wait-Window $title -Closed
    $retirement=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$view)) {
        if ($retirement.ElapsedMilliseconds -gt 1800){throw 'history not retired'}
        [Threading.Thread]::Sleep(20)
    }
    if ($app.HasExited) {throw 'owner retired alongside history'}
}
