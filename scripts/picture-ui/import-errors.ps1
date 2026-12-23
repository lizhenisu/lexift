#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function New-ImportFailureFixture {
    if ($identity -cnotmatch '^p(en|zh)(96|120)-[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        !$key -or [Native]::Inspect($directory,$true) -cne $key) {throw 'unverified import fixture'}
    if ($suite -eq 'importInvalid') {
        $entry='fixture.png'
        $bytes=[byte[]](137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82)
    } elseif ($suite -eq 'importEmpty') {
        $entry='picture-fault'
        $bytes=[Text.Encoding]::ASCII.GetBytes('empty-clipboard')
    } elseif ($suite -eq 'importReveal') {
        $entry='picture-fault'
        $bytes=[Text.Encoding]::ASCII.GetBytes('lexift-pin-reveal')
    } else {throw 'unverified import fixture'}
    $file=Join-Path $directory $entry
    $stream=[IO.File]::Open($file,'CreateNew','ReadWrite','Read')
    try {
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush($true)
        $script:failedImportIdentity=[Native]::FileIdentity($stream.SafeFileHandle)
    } finally {$stream.Dispose()}
    if (!$failedImportIdentity -or [Native]::Inspect($file,$false) -cne $failedImportIdentity) {
        throw 'unverified import fixture'
    }
    $script:failedImportHash=[Native]::Hash($file)
}

function Restore-ImportFixture {
    Confirm-PictureFixture
    $entry=switch ($suite) {
        importInvalid {'fixture.png'}
        importEmpty {'picture-fault'}
        importReveal {'picture-fault'}
        default {throw 'unverified import fixture'}
    }
    $file=Join-Path $directory $entry
    $kept=Join-Path $directory "retired-$entry"
    if ($directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        [IO.Path]::GetDirectoryName($file) -cne $directory -or [IO.Path]::GetDirectoryName($kept) -cne $directory -or
        [Native]::Inspect($kept,$false) -or [Native]::Inspect($file,$false) -cne $failedImportIdentity -or
        [Native]::Hash($file) -cne $failedImportHash) {throw 'unverified import fixture'}
    Move-Item -LiteralPath $file -Destination $kept
    if ([Native]::Inspect($kept,$false) -cne $failedImportIdentity -or
        [Native]::Hash($kept) -cne $failedImportHash) {throw 'unverified import fixture'}
    if ($suite -eq 'importInvalid') {
        $seed=python -I -B $decoder $identity seed source | ConvertFrom-Json
        if ($LASTEXITCODE -or $seed.rgba -cne $expected.source){throw 'unverified import fixture'}
    }
}

function Test-PictureImportFailure {
    $script:stage="$tag/prepare"
    $pinCommand=$suite -ne 'importInvalid'
    $id=if ($pinCommand){'pin.image'}else{'image.open'}
    $query=if ($pinCommand){'pin image'}else{'dktp'}
    $required=switch ($suite) {
        importInvalid {
            if ($zh){'无法打开图片，请检查格式和文件。'}else{"Couldn’t open the image. Check the file and format."}
        }
        importBusy {
            if ($zh){'请先完成当前编辑或操作。'}else{'Finish the current edit or operation first.'}
        }
        importEmpty {
            if ($zh){'剪贴板中没有图片。'}else{'No image in the clipboard.'}
        }
        default {throw 'unverified import fixture'}
    }
    $initial=[IntPtr]::Zero
    if ($suite -eq 'importBusy') {
        $initial=Wait-Window $editorTitle
        [void](Wait-PictureReady $initial '400 × 240 px')
        Invoke-Control $initial 'picture-zoom-in'
        [Threading.Thread]::Sleep(150)
        $scaleBefore=(Wait-Controls $initial @('picture-zoom-reset'))['picture-zoom-reset'].name
    }
    $script:stage="$tag/feedback"
    Confirm-PictureFixture
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel $query $id
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ([Desktop]::Alive($app.Id,$panel)) {
        if ($watch.ElapsedMilliseconds -gt 2500){throw 'import action remained pending'}
        [Threading.Thread]::Sleep(15)
    }
    $tip=Wait-VisiblePin 'Lexift Next'
    $tree=Wait-Controls $tip @('tip-status')
    $correct=$tree['tip-status'].name -ceq $required
    $generic=$tree['tip-status'].name -cin '无法完成操作，请重试。',"Couldn’t finish the action. Try again."
    $preserved=[Desktop]::Find($app.Id,$editorTitle) -eq $initial -and
        [Desktop]::Find($app.Id,$pinTitle) -eq [IntPtr]::Zero
    $passive=[Desktop]::GetForegroundWindow() -eq $source.Window -and [Pin]::Passive($app.Id,$tip)
    Write-Record 'checks.jsonl' @{test=$stage;matching=$correct;generic=$generic;unchanged=$preserved;
        passive=$passive;clipboard=$false}
    if (!$preserved) {throw 'failed import replaced a window'}
    if (!$passive) {throw 'failed import took focus'}
    [void](Save-Client $tip "$tag-receipt")
    Wait-Window 'Lexift Next' -Closed
    $watch.Restart()
    while ([Desktop]::Alive($app.Id,$tip)) {
        if ($watch.ElapsedMilliseconds -gt 1200){throw 'stale import failure notice'}
        [Threading.Thread]::Sleep(20)
    }
    $script:stage="$tag/retry"
    if ($suite -eq 'importBusy') {
        $scaleAfter=(Wait-Controls $initial @('picture-zoom-reset'))['picture-zoom-reset'].name
        if ($scaleAfter -cne $scaleBefore) {throw 'failed import replaced a window'}
        [Desktop]::Close($app.Id,$initial)
        Wait-Window $editorTitle -Closed
    } else {Restore-ImportFixture}
    Invoke-PictureAction $id $query
    if ($pinCommand) {
        $pin=Wait-ImagePin 400 240
        Wait-TestFocus
        Save-PictureFrame $pin 'retried' -Colors
        Invoke-PinChoice @('close')
        Wait-Window $pinTitle -Closed
    } else {
        $editor=Wait-Window $editorTitle
        [void](Wait-PictureReady $editor '400 × 240 px')
        Save-PictureFrame $editor 'retried' -Colors
        Send-Key $editor 27
        Wait-Window $editorTitle -Closed
    }
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test=$stage;retry=$true;explicit=$correct;clipboard=$false}
    if (!$correct){throw 'import failure was not explained'}
}
