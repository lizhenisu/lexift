using namespace Lexift.Appearance
using namespace Lexift.PictureTests

function Wait-ImageSet([int]$Expected){
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        Confirm-PictureFixture
        $all=@([Pin]::VisiblePins($app.Id,$pinTitle))
        if($all.Count -eq $Expected){return ,$all}
        [Threading.Thread]::Sleep(22)
    } while($watch.ElapsedMilliseconds -lt 3300)
    Write-Record 'checks.jsonl' @{test=$stage;expected=$Expected;found=$all.Count}
    throw 'unexpected image pin count'
}

function Wait-Sibling([IntPtr]$Handle,[int]$Width,[int]$Height) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        Confirm-PictureFixture
        if(![Pin]::Passive($app.Id,$Handle)){throw 'passive sibling unexpectedly entered edit'}
        $shape=[Desktop]::Client($app.Id,$Handle)
        if($shape.Width -eq $Width -and $shape.Height -eq $Height){return $shape}
        [Threading.Thread]::Sleep(22)
    }while($watch.ElapsedMilliseconds -lt 3200)
    throw 'wrong sibling dimensions'
}

function Test-PinSiblings {
    $script:stage="$tag/first"
    $primaryDisplay=$display
    $secondaryDisplay=@($displays|Where-Object Dpi -ne $dpiValue)
    if($secondaryDisplay.Count -ne 1){throw 'one other display required'}
    $secondaryDisplay=$secondaryDisplay[0]
    $first=$pin=Wait-ImagePin 400 240
    Wait-TestFocus
    $initial=Wait-Sibling $first 400 240
    Assert-PinEdges
    $firstEdges=$heldEdges
    Invoke-PinChoice @('window','opacity','opacity-80')
    Invoke-PinChoice @('window','lock')
    Invoke-PinChoice @('window','passthrough')
    Wait-Window 'Lexift Next' -Closed
    if(![Pin]::Transparent($app.Id,$first)){throw 'first pin did not become transparent'}

    $script:stage="$tag/second"
    $display=$secondaryDisplay
    [Desktop]::Move(($display.Work.Left+144),($display.Work.Top+215))
    Invoke-PictureAction 'pin.image' 'pin image'
    $all=Wait-ImageSet 2
    Wait-TestFocus
    if($first -notin $all){throw 'creating a second pin replaced the first'}
    $other=$pin=@($all|Where-Object {$_ -ne $first})[0]
    $shape=Wait-Sibling $other 400 240
    if([Desktop]::GetDpiForWindow($other) -ne $display.Dpi){
        $toX=$display.Work.Left+[int]($display.Work.Width/2)-80
        $toY=$display.Work.Top+[int]($display.Work.Height/2)-44
        [Pin]::Across($app.Id,$other,$source.Window,($shape.Left+120),($shape.Top+76),$toX,$toY)
    }
    if([Desktop]::GetDpiForWindow($other) -ne $display.Dpi){throw 'second pin on wrong display'}
    Assert-PinAlpha 100
    Invoke-PinChoice @('direction','right')
    $before=Wait-Sibling $other 240 400
    Invoke-PinPointer 'drag'
    $after=Wait-Sibling $other 240 400
    if([Math]::Abs($after.Left-$before.Left-48) -gt 3 -or [Math]::Abs($after.Top-$before.Top-36) -gt 3){throw 'wrong sibling moved'}
    Invoke-PinChoice @('window','shadow')
    Invoke-PinChoice @('window','topmost')
    Assert-PinEdges -Off
    if([Pin]::Topmost($app.Id,$other) -or ![Pin]::Topmost($app.Id,$first) -or
       !$initial.Equals([Desktop]::Client($app.Id,$first))){throw 'sibling policy crossed identities'}
    Invoke-PinChoice @('window','passthrough')
    Wait-Window 'Lexift Next' -Closed
    if(![Pin]::Transparent($app.Id,$first) -or ![Pin]::Transparent($app.Id,$other)){throw 'pass-through did not cover both owners'}
    Write-Record 'checks.jsonl' @{test=$stage;display_a=$primaryDisplay.Dpi;display_b=$secondaryDisplay.Dpi;unchanged=$true;through=2}
    if($suite -eq 'recoverFault'){
        Test-RecoverFailure $first $other
        return
    }

    $script:stage="$tag/selective"
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    $tree=Wait-Controls $manager @('picture-manager','picture-manager-close')
    $rows=@($tree.Keys|Where-Object {$_ -match '^picture-row-[0-9]+$'}|Sort-Object {$tree[$_].y})
    if($rows.Count -ne 2){throw 'wrong number of managed images'}
    $a,$b=$rows
    [void](Wait-Controls $manager @("$a-recover","$b-recover") @($a))
    Save-PictureFrame $manager 'dual'
    Invoke-Control $manager "$a-visible"
    $visible=Wait-ImageSet 1
    if($visible[0] -ne $other){throw 'wrong pin hidden'}
    $pin=$first
    Assert-PinEdges -Hidden
    Invoke-Control $manager "$a-recover"
    Wait-Absent $manager @("$a-recover")
    [void](Wait-Controls $manager @("$b-recover"))
    $visible=Wait-ImageSet 1
    if($visible[0] -ne $other -or [Pin]::Transparent($app.Id,$first) -or
        ![Pin]::Transparent($app.Id,$other)){throw 'individual recovery revealed or replaced a hidden pin'}
    if([Desktop]::GetForegroundWindow() -ne $manager){throw 'manager lost focus'}
    Invoke-Control $manager "$a-visible"
    $visible=Wait-ImageSet 2
    if($first -notin $visible -or $other -notin $visible){throw 'managed images replaced'}
    Assert-PinEdges
    Save-PictureFrame $manager 'single'
    Send-Key $manager 27
    Wait-Window $managerTitle -Closed
    Write-Record 'checks.jsonl' @{test=$stage;hidden_stayed_hidden=$true;through=1;activated=$false}

    $script:stage="$tag/global"
    Invoke-PictureAction 'pin.recover-input' 'click through'
    Wait-TestFocus
    [Threading.Thread]::Sleep(190)
    if([Pin]::Transparent($app.Id,$first) -or [Pin]::Transparent($app.Id,$other)){throw 'global recovery lost an image'}
    $display=$primaryDisplay
    Invoke-PinPointer 'drag'
    if(!$initial.Equals([Desktop]::Client($app.Id,$first))){throw 'first lost position lock'}
    Assert-PinAlpha 80
    Assert-PinEdges
    $script:stage="$tag/independent-close"
    Invoke-PinChoice @('close')
    $remaining=Wait-ImageSet 1
    if($remaining[0] -ne $other -or [Desktop]::Alive($app.Id,$first)){throw 'closing image did not isolate siblings'}
    foreach($edge in $firstEdges){if([Desktop]::Alive($app.Id,$edge)){throw 'first retained a shadow'}}
    $pin=$other
    $display=$secondaryDisplay
    if([Pin]::Topmost($app.Id,$other) -or !$after.Equals([Desktop]::Client($app.Id,$other))){throw 'closing first altered second'}
    Assert-PinEdges -Off
    Invoke-PinChoice @('copy')
    Assert-FixturePixels 'copied' 'rotate'
    Wait-Window 'Lexift Next' -Closed
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    if([Desktop]::Alive($app.Id,$other)){throw 'second pin not retired'}
    $script:stage="$tag/last"
    Invoke-PictureAction 'pin.restore' 'reopen pin'
    Wait-TestFocus
    $pin=Wait-ImagePin 240 400
    if($pin -in $first,$other -or [Pin]::Topmost($app.Id,$pin) -or [Pin]::Transparent($app.Id,$pin) -or
        !$after.Equals([Desktop]::Client($app.Id,$pin))){throw 'reopening did not use last closed pin'}
    Assert-PinEdges -Off
    Save-PictureFrame $pin 'last' -Colors -Turned
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    Assert-FixturePixels 'fixture' 'source'
    Write-Record 'checks.jsonl' @{test=$stage;restored_second=$true;old_handles_gone=$true;through=0}
}

function Test-RecoverFailure([IntPtr]$First,[IntPtr]$Other){
    $script:stage="$tag/partial"
    Confirm-PictureFixture
    $marker=Join-Path $directory 'picture-fault'
    if([IO.Path]::Exists($marker)){throw 'existing proof fault'}
    [IO.File]::WriteAllText($marker,'recover')
    Invoke-PictureAction 'pin.recover-input' 'click through' -ExpectRecoveryFault
    Wait-TestFocus
    if(![Pin]::Transparent($app.Id,$First) -or [Pin]::Transparent($app.Id,$Other)){throw 'failed transition was not isolated'}
    $remaining=Wait-ImageSet 2
    if($First -notin $remaining -or $Other -notin $remaining){throw 'recovery replaced a pin'}
    Write-Record 'checks.jsonl' @{test=$stage;through=1;successful=1;failed=1;feedback=$true}
    $script:stage="$tag/retry"
    if(![Lexift.Installation.Native]::Inspect($marker,$false) -or [IO.File]::ReadAllText($marker) -cne 'recover'){throw 'changed proof fault'}
    [IO.File]::WriteAllText($marker,'clear')
    Invoke-PictureAction 'pin.recover-input' 'click through'
    Wait-TestFocus
    [Threading.Thread]::Sleep(150)
    if([Pin]::Transparent($app.Id,$First) -or [Pin]::Transparent($app.Id,$Other)){throw 'retry failed'}
    $display=$primaryDisplay
    $pin=$First
    Assert-PinEdges
    Assert-PinAlpha 80
    Invoke-PinPointer 'drag'
    if(!$initial.Equals([Desktop]::Client($app.Id,$First))){throw 'retry dropped position lock'}
    Invoke-PinChoice @('close')
    $last=Wait-ImageSet 1
    if($last[0] -ne $Other){throw 'wrong sibling closed'}
    $display=$secondaryDisplay
    $pin=$Other
    Assert-PinEdges -Off
    if([Pin]::Topmost($app.Id,$Other) -or !$after.Equals([Desktop]::Client($app.Id,$Other))){throw 'unrelated policy changed'}
    Invoke-PinChoice @('close')
    Wait-Window $pinTitle -Closed
    if([Desktop]::Alive($app.Id,$First) -or [Desktop]::Alive($app.Id,$Other)){throw 'failed recovery left an owner alive'}
    Write-Record 'checks.jsonl' @{test=$stage;through=0;attempt=2;retired=2}
}
