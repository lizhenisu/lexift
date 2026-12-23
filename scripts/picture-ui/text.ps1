using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

function Invoke-PictureAction {
    param([string]$Id,[string]$Query,[switch]$ExpectLimit,[switch]$ExpectBytes,[switch]$ExpectRecoveryFault)
    Confirm-PictureFixture
    Set-TestFocus
    $palette=Open-HotPanel
    [Desktop]::Unicode($app.Id,$palette,$Query)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (![Desktop]::Owned($app.Id,$palette)){throw 'panel unavailable'}
        $rootElement=[AutomationElement]::FromHandle($palette)
        $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,$Id)
        $target=$rootElement.FindFirst([TreeScope]::Descendants,$condition)
        if ($target -and $target.Current.IsEnabled -and !$target.Current.IsOffscreen) {break}
        if ($clock.ElapsedMilliseconds -gt 3300) {throw 'picture command unavailable'}
        [Threading.Thread]::Sleep(30)
    } while ($true)
    [Threading.Thread]::Sleep(160)
    if ($target.Current.IsOffscreen -or !$target.Current.IsEnabled){throw 'command no longer available'}
    Send-Key $palette 13
    if($ExpectRecoveryFault){
        $watch=[Diagnostics.Stopwatch]::StartNew()
        while([Desktop]::Alive($app.Id,$palette)){
            if($watch.ElapsedMilliseconds -gt 2500){throw 'palette did not yield to recovery receipt'}
            [Threading.Thread]::Sleep(15)
        }
        $tip=Wait-VisiblePin 'Lexift Next'
        $state=Wait-Controls $tip @('tip-status')
        $expected=if($suite -eq 'recoverFault'){
            if($zh){'部分贴图仍在穿透，请重试。'}else{'Some pins still use click-through.'}
        }else{
            if($zh){'无法完成操作，请重试。'}else{"Couldn’t finish the action. Try again."}
        }
        if($state['tip-status'].name -cne $expected){throw 'missing partial recovery feedback'}
        Save-PictureFrame $tip 'recovery-failure'
    }
    if($ExpectLimit -or $ExpectBytes){
        # A rejected command leaves the current query and panel intact.
        $state=Wait-Controls $palette @('panel-search','panel-feedback',$Id)
        $feedback=$state['panel-feedback'].name
        $expectedMessage=if($ExpectLimit) {
            if($zh){'已达 20 张文字贴图上限，请先关闭一张'}else{'Close one of the 20 text pins first.'}
        } else {
            if($zh){'单张文字贴图最多支持 64 KiB'}else{'Text pins support up to 64 KiB.'}
        }
        Write-Record 'checks.jsonl' @{test=$stage;feedback=$true;explicit_limit=$feedback -ceq $expectedMessage}
        if($feedback -cne $expectedMessage){
            Save-PictureFrame $palette 'feedback-failure'
            throw 'missing text limit feedback'
        }
        Save-PictureFrame $palette 'quota'
        Send-Key $palette 27
        if([Desktop]::Owned($app.Id,$palette) -and [Desktop]::GetForegroundWindow() -eq $palette){Send-Key $palette 27}
    }
    Wait-Window 'Lexift Next' -Closed
}

function Wait-VisiblePin {
    param([string]$Title)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $window=[Desktop]::Find($app.Id,$Title)
        if ($window -ne [IntPtr]::Zero){return $window}
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 4400){throw 'no visible pin'}
        [Threading.Thread]::Sleep(24)
    } while ($true)
}

function Test-ManagePin {
    param([string]$Title)
    $script:stage="$tag/manager"
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    $rows=Wait-Controls $manager @('picture-manager','picture-manager-close')
    $ids=@($rows.Keys | Where-Object {$_ -match '^picture-row-[0-9]+$'})
    if ($ids.Count -ne 1) {throw 'unexpected pin count'}
    $row=$ids[0]
    Save-PictureFrame $manager 'manager'
    $script:stage="$tag/hide"
    Send-Key $manager 32
    Wait-Window $Title -Closed
    Invoke-Control $manager "$row-visible"
    [void](Wait-VisiblePin $Title)
    $script:stage="$tag/locate"
    Invoke-Control $manager "$row-locate"
    [void](Wait-VisiblePin 'Lexift Next')
    Wait-Window 'Lexift Next' -Closed
    if ([Desktop]::GetForegroundWindow() -ne $manager){throw 'locator took focus'}
    $script:stage="$tag/managed-close"
    Invoke-Control $manager "$row-close"
    Wait-Window $Title -Closed
    Wait-Absent $manager @($row)
    Send-Key $manager 27
    Wait-Window $managerTitle -Closed
}

function Test-TextPin {
    $script:stage="$tag/text-activation"
    $window=Wait-VisiblePin $textTitle
    Wait-TestFocus
    $form=Wait-Controls $window @('picture-text-pin','picture-text-value','picture-text-copy','picture-text-top')
    if ([Desktop]::GetDpiForWindow($window) -ne $dpiValue){throw 'initial monitor'}
    Save-PictureFrame $window 'text'
    $script:stage="$tag/selection-copy"
    Invoke-Control $window 'picture-text-value'
    [void](Wait-Window $textTitle)
    $bounds=[Desktop]::Client($app.Id,$window)
    [Desktop]::Drag($app.Id,$window,($bounds.Left+$display.Scale(28)),($bounds.Top+$display.Scale(70)),$display.Scale(35),0)
    Save-PictureFrame $window 'selection'
    Send-Key $window 67 17
    Save-PictureFrame $window 'copied'
    Wait-PinMark 'text-part'
    $script:stage="$tag/full-copy"
    Send-Key $window 65 17
    Send-Key $window 67 17
    Wait-PinMark 'text-full'
    $script:stage="$tag/text-topmost"
    Invoke-Control $window 'picture-text-top'
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $changed=Wait-Controls $window @('picture-text-top')
        if ($clock.ElapsedMilliseconds -gt 1500){throw 'pin toggle'}
        [Threading.Thread]::Sleep(25)
    } while ($changed['picture-text-top'].name -ceq $form['picture-text-top'].name)
    Test-ManagePin $textTitle
}
function Wait-PinMark {
    param([string]$Marker)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $file=Join-Path $directory $Marker
    while (-not [Native]::Inspect($file,$false)) {
        if ($clock.ElapsedMilliseconds -gt 2700){throw 'fixed synthetic selection not verified'}
        [Threading.Thread]::Sleep(25)
    }
    if ([IO.FileInfo]::new($file).Length -ne 0){throw 'unexpected content in marker'}
    Write-Record 'checks.jsonl' @{test=$stage;synthetic=$Marker;clipboard=$false}
}

function Confirm-TextWindows([int]$Number) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $found=@([Lexift.PictureTests.Pin]::VisiblePins($app.Id,$textTitle))
        if ($found.Count -eq $Number){return ,$found}
        if ($clock.ElapsedMilliseconds -gt 3900 -or $found.Count -gt $Number -and $Number -eq 20){
            Write-Record 'checks.jsonl' @{test=$stage;actual=$found.Count;expected=$Number}
            throw 'text pin inventory differs'
        }
        [Threading.Thread]::Sleep(35)
    }while($true)
}

function Test-PinStack {
    $script:stage="$tag/initial"
    $initial=Wait-VisiblePin $textTitle
    Wait-TestFocus
    $windows=Confirm-TextWindows 1
    for ($n=2;$n -le 20;++$n){
        $script:stage="$tag/pin-$n"
        Invoke-PictureAction 'clipboard-pin.text' 'wztt'
        $next=Confirm-TextWindows $n
        Wait-TestFocus
        foreach ($item in $windows){if($item -notin $next){throw 'old text pin replaced'}}
        $windows=$next
        if ($n%5 -eq 0){Write-ImageResources "after-$n"}
    }
    $script:stage="$tag/limit"
    Invoke-PictureAction 'clipboard-pin.text' 'wztt' -ExpectLimit
    [Threading.Thread]::Sleep(380)
    $retained=Confirm-TextWindows 20
    foreach ($item in $windows){if($item -notin $retained){throw 'text pin was evicted'}}
    Write-Record 'checks.jsonl' @{test=$stage;visible=$retained.Count;denied=21;initial_retained=$initial -in $retained}
    $script:stage="$tag/mixed"
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    [void](Confirm-TextWindows 0)
    Invoke-PictureAction 'pin.image' 'pin image'
    $pin=Wait-ImagePin 400 240
    [void](Confirm-TextWindows 0)
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    Wait-Window $pinTitle -Closed
    [void](Confirm-TextWindows 0)
    Invoke-PictureAction 'pin.toggle-visibility' 'toggle pins'
    if((Wait-ImagePin 400 240) -ne $pin){throw 'image instance replaced'}
    $retained=Confirm-TextWindows 20
    foreach ($item in $windows){if($item -notin $retained){throw 'restored wrong text instance'}}
    Wait-TestFocus
    Write-Record 'checks.jsonl' @{test=$stage;text=20;image=1;same_instances=$true}
    $script:stage="$tag/manager-contents"
    Invoke-PictureAction 'pin.manage' 'pin manager'
    $manager=Wait-Window $managerTitle
    [void](Wait-Controls $manager @('picture-manager','picture-manager-close'))
    Test-ManagerNavigation $manager $pin $windows $initial
    Send-Key $manager 27
    Wait-Window $managerTitle -Closed
    Write-ImageResources 'before-mixed-exit'
}

function Wait-TextReceipt([IntPtr]$Owner,[bool]$Success) {
    $expected=if($Success){
        if($zh){'已复制'}else{'Copied'}
    } else {
        if($zh){'未能复制，请重试'}else{'Copy failed. Try again.'}
    }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        if([Desktop]::GetForegroundWindow() -ne $Owner){throw 'text selection owner lost'}
        $state=Wait-Controls $Owner @('picture-text-status','picture-text-copy','picture-text-value')
        if($state['picture-text-copy'].enabled -and $state['picture-text-status'].name -ceq $expected){return}
        [Threading.Thread]::Sleep(20)
    } while($watch.ElapsedMilliseconds -lt 2400)
    throw 'text copy outcome not presented'
}

function Test-TextRetry {
    $script:stage="$tag/selection"
    $editor=Wait-VisiblePin $textTitle
    Wait-TestFocus
    [void](Wait-Controls $editor @('picture-text-pin','picture-text-value','picture-text-copy'))
    Invoke-Control $editor 'picture-text-value'
    [void](Wait-Window $textTitle)
    $bounds=[Desktop]::Client($app.Id,$editor)
    $x=$bounds.Left+$display.Scale(28)
    $y=$bounds.Top+$display.Scale(70)
    [Desktop]::Drag($app.Id,$editor,$x,$y,$display.Scale(35),0)
    Save-PictureFrame $editor 'selected'

    # The only destination is this run's isolated native-tests file.
    # Keep the intentional collision as separate evidence after the failure.
    $script:stage="$tag/block"
    Confirm-PictureFixture
    $slot=Join-Path $directory 'text-part'
    $before=Join-Path $directory 'text-part-held'
    if([Native]::Inspect($slot,$false) -or [Native]::Inspect($before,$false)){throw 'text marker collision'}
    $file=[IO.File]::Open($slot,[IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite,[IO.FileShare]::ReadWrite)
    try {
        $file.WriteByte(1)
        $file.Flush($true)
        $slotKey=[Native]::FileIdentity($file.SafeFileHandle)
        Send-Key $editor 67 17
        Wait-TextReceipt $editor $false
        Save-PictureFrame $editor 'blocked'
        if($file.Length -ne 1){throw 'text marker changed during failure'}
    } finally {$file.Dispose()}
    Confirm-PictureFixture
    if([Native]::Inspect($slot,$false) -cne $slotKey -or [Native]::Inspect($before,$false) -or
        [IO.Path]::GetDirectoryName($slot) -cne $directory -or [IO.Path]::GetDirectoryName($before) -cne $directory){
        throw 'text marker identity changed'
    }
    Move-Item -LiteralPath $slot -Destination $before
    if([Native]::Inspect($before,$false) -cne $slotKey){throw 'text failure evidence unavailable'}

    $script:stage="$tag/retry"
    Send-Key $editor 67 17
    Wait-PinMark 'text-part'
    Wait-TextReceipt $editor $true
    if([Native]::Inspect((Join-Path $directory 'text-full'),$false)){throw 'selection expanded during retry'}
    Save-PictureFrame $editor 'retried'
    Send-Key $editor 65 17
    Send-Key $editor 67 17
    Wait-PinMark 'text-full'
    Wait-TextReceipt $editor $true
    Write-Record 'checks.jsonl' @{test=$stage;failed_first=$true;retried_without_reselecting=$true;full_after_selection=$true}

    $script:stage="$tag/menu"
    $select=if($zh){'全选'}else{'Select all'}
    [Desktop]::RightClick($app.Id,$editor,($x+$display.Scale(17)),$y)
    $menu=Wait-TextMenu $editor $select
    Save-PictureFrame $menu 'menu'
    Send-Key $editor 27
    [void](Wait-TextMenu $editor $select -Absent)
    if([Desktop]::GetForegroundWindow() -ne $editor){throw 'menu escape closed the text pin'}
    [void](Wait-Controls $editor @('picture-text-pin','picture-text-value'))
    Send-Key $editor 27
    Wait-Window $textTitle -Closed
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while([Desktop]::Alive($app.Id,$editor)){
        if($watch.ElapsedMilliseconds -gt 3000){throw 'text pin remained hidden after escape'}
        [Threading.Thread]::Sleep(14)
    }
    [void](Confirm-TextWindows 0)
    Write-Record 'checks.jsonl' @{test=$stage;menu_then_pin=$true;destroyed=$true}
}

function Wait-TextMenu {
    param([IntPtr]$Owner,[string]$Expected,[switch]$Absent)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $count=0
    $accessible=$native=$false
    do {
        Confirm-PictureFixture
        $popup=[Lexift.PictureTests.Pin]::TextMenu($app.Id,$Owner)
        if($Absent -and $popup -eq [IntPtr]::Zero){return}
        if(!$Absent -and $popup -ne [IntPtr]::Zero){
            $native=[Lexift.PictureTests.Pin]::VerifyTextMenu($app.Id,$Owner,$popup,$zh)
            $popupTree=[AutomationElement]::FromHandle($popup)
            $items=$popupTree.FindAll([TreeScope]::Descendants,[PropertyCondition]::new(
                [AutomationElement]::ControlTypeProperty,[ControlType]::MenuItem))
            $count=$items.Count
            foreach($item in $items){
                $node=$item.Current
                if($node.ProcessId -eq $app.Id -and $node.Name -ceq $Expected -and $node.IsEnabled -and !$node.IsOffscreen){
                    $accessible=$true
                }
            }
            if($accessible -or ($native -and $count -eq 0)){
                Write-Record 'checks.jsonl' @{test=$stage;owned_menu=$true;uia=$accessible;native_labels=$native;menu_items=$count}
                return $popup
            }
        }
        [Threading.Thread]::Sleep(28)
    }while($clock.ElapsedMilliseconds -lt 2450)
    Write-Record 'checks.jsonl' @{test=$stage;owned_menu=$popup -ne [IntPtr]::Zero;
        uia=$accessible;native_labels=$native;menu_items=$count;expected_absent=[bool]$Absent}
    if($popup -ne [IntPtr]::Zero){Save-PictureFrame $popup 'native-menu-failure'}
    throw 'native text menu verification failed'
}
