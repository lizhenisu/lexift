using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Assert-CopyDirectory([switch]$Published) {
    if([Native]::Inspect($directory,$true) -cne $key){throw 'changed image fixture'}
    $allowed=@('fixture.png')
    if($Published){$allowed+='copied.png'}
    foreach($name in $allowed){
        if(![Native]::Inspect((Join-Path $directory $name),$false)){throw 'expected output missing'}
    }
    $unexpected=@(Get-ChildItem -LiteralPath $directory -File -Force | Where-Object {
        $_.Extension -in '.part','.tmp','.png','.jpeg','.jpg' -and $_.Name -notin $allowed
    })
    if($unexpected.Count){throw 'unexpected staged picture'}
}

function Assert-CancelledCopy([int]$Limit=320) {
    Confirm-PictureFixture
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        if($app.HasExited -or [Desktop]::Find($app.Id,'Lexift Next') -ne [IntPtr]::Zero){
            throw 'late copy notification'
        }
        [Threading.Thread]::Sleep(15)
    }while($watch.ElapsedMilliseconds -lt $Limit)
    Assert-CopyDirectory
    if([Native]::Inspect((Join-Path $directory 'picture-copy-timeout'),$false)){throw 'copy delayed desktop command'}
}

function Save-CopySignal([string]$Name,[int]$Ordinal){
    Confirm-PictureFixture
    if($Name -notin 'picture-copy-ready','picture-copy-cancelled' -or $Ordinal -lt 1 -or $Ordinal -gt 100){
        throw 'invalid copy signal'
    }
    $file=Join-Path $directory $Name
    $retired=Join-Path $directory "$Name-$Ordinal"
    $identity=[Native]::Inspect($file,$false)
    if(!$identity -or [Native]::Inspect($retired,$false) -or [IO.FileInfo]::new($file).Length -ne 0 -or
       [IO.Path]::GetDirectoryName($file) -cne $directory -or [IO.Path]::GetDirectoryName($retired) -cne $directory){
        throw 'invalid copy signal'
    }
    Move-Item -LiteralPath $file -Destination $retired
    if([Native]::Inspect($retired,$false) -cne $identity){throw 'invalid copy signal'}
}

function Open-ActiveCopyMenu([switch]$Capture) {
    $expected=if($zh){'正在复制图片…'}else{'Copying image…'}
    $cancel=if($zh){'取消复制'}else{'Cancel copy'}
    $read=Wait-Controls $pin @('picture-pin-copying')
    if($read['picture-pin-copying'].name -cne $expected){throw 'pending copy label'}
    if($Capture){Save-PictureFrame $pin 'copying'}
    Wait-TestFocus
    Invoke-PinPointer 'right'
    $window=Wait-Window $popupTitle
    $tree=Wait-Controls $window @('picture-menu-cancel-copy','picture-menu-close')
    $actions=@($tree.Keys|Where-Object {$_ -like 'picture-menu-*'})
    if($actions.Count -ne 2 -or $tree['picture-menu-cancel-copy'].name -cne $cancel -or
       !$tree['picture-menu-cancel-copy'].enabled -or !$tree['picture-menu-close'].enabled){
        throw 'invalid active copy menu'
    }
    if($Capture){Save-Client $window "$tag-copying-menu"|Out-Null}
    return $window
}

function Test-PinCopyMenu {
    $script:stage="$tag/pending"
    $pin=Wait-ImagePin 400 240
    Wait-TestFocus
    Set-HeldCopy
    Invoke-PinChoice @('copy')
    Wait-PinMark 'picture-copy-ready'
    $menu=Open-ActiveCopyMenu -Capture
    if($suite -eq 'copyCancel'){
        $script:stage="$tag/cancel"
        if($zh){Invoke-Control $menu 'picture-menu-cancel-copy'}else{Send-Key $menu 13}
        Wait-Window $popupTitle -Closed
        Wait-PinMark 'picture-copy-cancelled'
        Wait-Absent $pin @('picture-pin-copying')
        Assert-CancelledCopy
    } else {
        $script:stage="$tag/failure"
        # Keep the menu open while the test receiver deliberately times out.
        # The old first row must disappear instead of turning into Edit.
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $deadline=Join-Path $directory 'picture-copy-timeout'
        while(![Native]::Inspect($deadline,$false)){
            Confirm-PictureFixture
            if($clock.ElapsedMilliseconds -gt 6900){throw 'missing test timeout'}
            if(![Desktop]::Owned($app.Id,$menu) -and ![Native]::Inspect($deadline,$false)){
                throw 'active copy menu closed before timeout'
            }
            [Threading.Thread]::Sleep(16)
        }
        Write-Record 'checks.jsonl' @{test=$stage;menu_until_timeout=$true;observed_ms=$clock.ElapsedMilliseconds}
        Wait-Window $popupTitle -Closed
        Wait-PinMark 'picture-copy-timeout'
        Wait-Absent $pin @('picture-pin-copying')
        $watch=[Diagnostics.Stopwatch]::StartNew()
        do{
            $tip=[Desktop]::Find($app.Id,'Lexift Next')
            if($tip -ne [IntPtr]::Zero){break}
            if($watch.ElapsedMilliseconds -gt 1300){throw 'missing copy notification'}
            [Threading.Thread]::Sleep(18)
        }while($true)
        $text=if($zh){'剪贴板正忙，请稍后重试。'}else{'The clipboard is busy. Try again shortly.'}
        $state=Wait-Controls $tip @('tip-status')
        if($state['tip-status'].name -cne $text -or [Desktop]::GetForegroundWindow() -eq $tip){
            throw 'wrong copy failure'
        }
        Save-Client $tip "$tag-busy"|Out-Null
        Wait-Window 'Lexift Next' -Closed
        Assert-CopyDirectory
    }
    Wait-TestFocus
    if([Desktop]::Alive($app.Id,$menu) -or (Wait-ImagePin 400 240) -ne $pin){throw 'copy command changed identity'}
    Enable-FreshCopy
    $script:stage="$tag/after-menu"
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'source'
    Wait-Window 'Lexift Next' -Closed
    Assert-CopyDirectory -Published
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Write-Record 'checks.jsonl' @{test=$stage;menu_retired=$true;owner_retained=$true;new_copy=$true}
}

function Test-EditorCopyError {
    $script:stage="$tag/conflict"
    $editor=Wait-Window $editorTitle
    [void](Wait-PictureReady $editor '400 × 240 px')
    Confirm-PictureFixture
    $path=Join-Path $directory 'copied.png'
    $held=Join-Path $directory 'copy-collision'
    if([Native]::Inspect($path,$false) -or [Native]::Inspect($held,$false)){throw 'copy marker collision'}
    $owner=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite,[IO.FileShare]::Read)
    try{
        $owner.WriteByte(165)
        $owner.Flush($true)
        $original=[Native]::FileIdentity($owner.SafeFileHandle)
        Send-Key $editor 67 17
        $tree=Wait-Controls $editor @('picture-feedback','picture-retry')
        $message=if($zh){'剪贴板或焦点已更改，请重试'}else{'Clipboard or focus changed. Try again.'}
        Write-Record 'checks.jsonl' @{test=$stage;correct_error=$tree['picture-feedback'].name -ceq $message;
            owner_retained=[Desktop]::GetForegroundWindow() -eq $editor}
        Save-PictureFrame $editor 'collision'
        if($tree['picture-feedback'].name -cne $message){throw 'wrong copy failure'}
        $owner.Position=0
        if($owner.Length -ne 1 -or $owner.ReadByte() -ne 165){throw 'competing output changed'}
    } finally {$owner.Dispose()}
    Confirm-PictureFixture
    if([Native]::Inspect($path,$false) -cne $original -or [Native]::Inspect($held,$false) -or
       [IO.Path]::GetDirectoryName($path) -cne $directory -or [IO.Path]::GetDirectoryName($held) -cne $directory){
        throw 'competing output changed'
    }
    Move-Item -LiteralPath $path -Destination $held
    if([Native]::Inspect($held,$false) -cne $original){throw 'competing output changed'}
    $script:stage="$tag/retry"
    Invoke-Control $editor 'picture-retry'
    Assert-FixturePixels 'copied' 'source'
    Wait-Absent $editor @('picture-output-cancel','dialog-cancel','picture-retry','picture-feedback')
    Wait-Window 'Lexift Next' -Closed
    $ready=Wait-PictureReady $editor '400 × 240 px'
    if($ready['picture-undo'].enabled -or $ready['picture-redo'].enabled -or
       [Desktop]::GetForegroundWindow() -ne $editor -or [IO.File]::ReadAllBytes($held)[0] -ne 165){
        throw 'competing output changed'
    }
    Assert-CopyDirectory -Published
    Save-PictureFrame $editor 'after-retry' -Colors
    Write-Record 'checks.jsonl' @{test=$stage;owner_retained=$true;collision_preserved=$true;retry=$true}
    Send-Key $editor 27
    Wait-Window $editorTitle -Closed
}
