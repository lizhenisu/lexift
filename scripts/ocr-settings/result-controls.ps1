using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Read-ResultControls {
    $active=[Desktop]::GetForegroundWindow()
    if (-not [Desktop]::Owned($app.Id,$resultWindow) -or $active -notin $resultWindow,$source.Window) {
        throw 'result window scope changed'
    }
    $rootNode=[AutomationElement]::FromHandle($resultWindow)
    if ($rootNode.Current.ProcessId -ne $app.Id) { throw 'result provider identity' }
    $request=$uiaCache.Activate()
    try { $nodes=$rootNode.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition) }
    finally { $request.Dispose() }
    $tree=@{}
    foreach ($node in $nodes) {
        $info=$node.Cached
        $id=$info.AutomationId
        if ($id -cnotmatch '^ocr-[a-z-]+$') { continue }
        if ($tree.ContainsKey($id)) { throw 'ambiguous control' }
        $tree[$id]=@{
            name=$info.Name; bounds=$info.BoundingRectangle
            enabled=$info.IsEnabled; visible=(-not $info.IsOffscreen); focus=$info.HasKeyboardFocus
        }
    }
    $script:observed=@($tree.Keys|Sort-Object)
    return $tree
}

function Wait-ResultControls {
    param([string[]]$Controls,[string[]]$Gone=@())
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $tree=Read-ResultControls
            $ready=$true
            foreach ($id in $Controls) {
                if (-not $tree.ContainsKey($id) -or $tree[$id].bounds.IsEmpty -or -not $tree[$id].visible) {
                    $ready=$false
                }
            }
            foreach ($id in $Gone) { if ($tree.ContainsKey($id)) {$ready=$false} }
            if ($ready) { return $tree }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(30)
    } while ($timer.ElapsedMilliseconds -lt 4200)
    throw 'missing OCR result control'
}

function Invoke-ResultControl {
    param([string]$Id)
    $script:stage="$tag/click-$Id"
    $target=(Wait-ResultControls @($Id))[$Id]
    $rect=$target.bounds
    $client=[Desktop]::Client($app.Id,$resultWindow)
    if (-not $target.enabled -or $rect.Left -lt $client.Left -or $rect.Right -gt $client.Right+1 -or
        $rect.Top -lt $client.Top -or $rect.Bottom -gt $client.Bottom+1) { throw 'control outside result view' }
    [Desktop]::Click($app.Id,$resultWindow,[int]($rect.Left+$rect.Width/2),[int]($rect.Top+$rect.Height/2))
    [Threading.Thread]::Sleep(145)
}

function Save-Result {
    param([string]$Name)
    $script:stage="$tag/capture-$Name"
    if ([IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) { throw 'marker changed' }
    [Threading.Thread]::Sleep(135)
    $frame=[Desktop]::Client($app.Id,$resultWindow)
    $scale=[Desktop]::GetDpiForWindow($resultWindow)
    if ($scale -ne $requestedDpi -or -not $origin.Work.Contains($frame)) { throw 'unexpected work area' }
    Save-Client $resultWindow "$tag-$Name" | Out-Null
    Write-Record 'checks.jsonl' @{test=$Name; case=$tag; dpi=$scale; width=$frame.Width; height=$frame.Height}
}

function Test-ResultCopy {
    param([string]$Expected,[string]$Id='keyboard')
    $script:stage="$tag/copy-$Id"
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Expected))).ToLowerInvariant()
    $file=Join-Path $directory 'ocr-copy.sha256'
    $previous=[IO.File]::GetLastWriteTimeUtc($file)
    if ($Id -eq 'keyboard') { Send-Key $resultWindow 67 17 }
    elseif ($Id -eq 'enter') { Send-Key $resultWindow 13 }
    else { Invoke-ResultControl $Id }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ([IO.File]::Exists($file) -and [IO.File]::GetLastWriteTimeUtc($file) -gt $previous) {
            Assert-OcrPath $file $directory
            try { $actual=[IO.File]::ReadAllText($file) } catch [IO.IOException] { $actual='' }
            if ($actual -cmatch '^[0-9a-f]{64}$') {
                if ($actual -cne $digest) { throw 'unexpected copy digest' }
                $tree=Wait-ResultControls @('ocr-feedback')
                if ($tree['ocr-feedback'].name -cnotin 'Copied','已复制') { throw 'copy status' }
                Write-Record 'checks.jsonl' @{test='copy'; case=$tag; action=$Id; sha256_match=$true; actual_clipboard=$false}
                return
            }
        }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 3100)
    throw 'missing controlled copy'
}

function Select-ResultPrefix {
    param([int]$Length)
    if ($Length -lt 1 -or $Length -gt 32) { throw 'unexpected prefix length' }
    $script:stage="$tag/keyboard-selection"
    [Lexift.OcrTests.Navigation]::Press($app.Id,$resultWindow,36,17)
    for ($i=0;$i -lt $Length;++$i) {
        [Lexift.OcrTests.Navigation]::Press($app.Id,$resultWindow,39,16)
        [Threading.Thread]::Sleep(20)
    }
    Save-Result 'shift-selection'
    Wait-ResultControls @('ocr-copy-selection') | Out-Null
}

function Wait-ResultWindow {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'fixture closed' }
        $found=[Desktop]::Find($app.Id,$resultTitle)
        if ($found -ne [IntPtr]::Zero) { return $found }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 5500)
    throw 'missing OCR view'
}
