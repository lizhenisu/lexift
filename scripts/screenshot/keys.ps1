using namespace Lexift.Appearance
using namespace Lexift.Background

function Open-Bindings([int]$Dpi) {
    Set-TestFocus
    $display=$displays|Where-Object Dpi -eq $Dpi |Select-Object -First 1
    [Desktop]::Move(($display.Work.Left+135),($display.Work.Top+153))
    $script:app=New-Launch @("--$Language",'--settings','--test-selection-source',[string]$PID)
    $window=Wait-Window $settingsTitle
    [Desktop]::Place($app.Id,$window,$display,942,776)
    [Threading.Thread]::Sleep(190)
    Invoke-Control $window 'nav-shortcuts'
    $items=Wait-Controls $window @('annotate-shortcut-current','annotate-shortcut-record','capture-shortcut-current','custom-shortcut-current')
    if($items.ContainsKey('custom-shortcut-record')){throw 'fixed shortcut is editable'}
    foreach($key in 32,49,83,84,88){Wait-KeyState $key $false}
    return $window
}

function Request-Binding([IntPtr]$Window,[int]$Candidate) {
    Invoke-Control $Window 'annotate-shortcut-record'
    [void](Wait-Controls $Window @('annotate-shortcut-listening'))
    Send-Key $Window $Candidate 18
    [void](Wait-Controls $Window @('annotate-shortcut-apply','annotate-shortcut-cancel','annotate-shortcut-candidate'))
}

function Assert-ExitKeys([IntPtr]$Window){
    [Desktop]::Close($app.Id,$Window)
    Wait-Window $settingsTitle -Closed
    Quit-FromPanel
    foreach($key in 32,49,65,83,84,88,119) {Wait-KeyState $key $true}
}

function Assert-GuideKeys([IntPtr]$Window,[string]$Expected){
    Invoke-Control $Window 'nav-guide'
    [void](Wait-Controls $Window @('guide-type') @('nav-guide'))
    $b=[Desktop]::Client($app.Id,$Window)
    [Desktop]::Wheel($app.Id,$Window,($b.Right-124),($b.Bottom-156),-8)
    [Threading.Thread]::Sleep(220)
    $expectedKeys=@{annotation=$Expected;translation='Alt+X';ocr='Alt+T';capture='Alt+S';custom='Alt+1'}
    $guide=Wait-Controls $Window (@('guide-translation','guide-ocr','guide-capture','guide-scroll','guide-images')+@($expectedKeys.Keys|ForEach-Object{"guide-key-$_"}))
    foreach($entry in $expectedKeys.Keys){
        $label=$guide["guide-key-$entry"].name
        if(!$label.Contains($expectedKeys[$entry])){throw 'guide shows a draft or inactive key'}
    }
    if($guide['guide-key-annotation'].name.Contains($(if($Expected -eq 'Alt+F8'){'Alt+A'}else{'Alt+F8'}))){throw 'stale annotation key'}
    Save-Client $Window "$stage-guide"|Out-Null
    [Desktop]::Wheel($app.Id,$Window,($b.Right-124),($b.Bottom-156),8)
    [Threading.Thread]::Sleep(160)
    Invoke-Control $Window 'nav-shortcuts'
    [void](Wait-Controls $Window @('annotate-shortcut-current') @('nav-shortcuts'))
}

function Test-InkKeys {
    $script:stage='annotation-initial-keys'
    if(![Source]::Free(1,119)){throw 'reserved candidate'}
    $w=Open-Bindings 120
    Wait-KeyState 65 $false
    Wait-KeyState 119 $true
    Save-Client $w $stage|Out-Null
    $before=(Get-FileHash -LiteralPath $configuration).Hash
    $script:stage='annotation-escape'
    Invoke-Control $w 'annotate-shortcut-record'
    [void](Wait-Controls $w @('annotate-shortcut-listening'))
    Send-Key $w 27
    Wait-Absent $w @('annotate-shortcut-listening','annotate-shortcut-candidate')
    if((Get-FileHash -LiteralPath $configuration).Hash -ne $before){throw 'cancel changed shortcut'}
    $script:stage='annotation-occupied'
    Request-Binding $w 119
    $holder=[Source]::new(1,119)
    try {
        Invoke-Control $w 'annotate-shortcut-apply'
        [void](Wait-Controls $w @('annotate-shortcut-error','annotate-shortcut-candidate'))
        Wait-KeyState 65 $false
        if((Get-FileHash -LiteralPath $configuration).Hash -ne $before){throw 'persisted conflict'}
        Save-Client $w $stage|Out-Null
        Assert-GuideKeys $w 'Alt+A'
    }finally{$holder.Dispose()}
    Wait-KeyState 119 $true
    $script:stage='annotation-lock'
    Invoke-Control $w 'annotate-shortcut-cancel'
    Wait-Absent $w @('annotate-shortcut-candidate','annotate-shortcut-error')
    Request-Binding $w 119
    $lock=[IO.File]::Open($configuration,'Open','Read','Read')
    try{
        Invoke-Control $w 'annotate-shortcut-apply'
        [void](Wait-Controls $w @('annotate-shortcut-error','annotate-shortcut-candidate'))
        Wait-KeyState 65 $false
        Wait-KeyState 119 $true
        if((Get-FileHash -LiteralPath $configuration).Hash -ne $before){throw 'partial write'}
        Save-Client $w $stage|Out-Null
    }finally{$lock.Dispose()}
    $script:stage='annotation-retry'
    Invoke-Control $w 'annotate-shortcut-apply'
    Wait-KeyState 119 $false
    Wait-KeyState 65 $true
    Wait-TestValue 'annotation_hotkey\s*=\s*"Alt\+F8"'
    Wait-Absent $w @('annotate-shortcut-candidate','annotate-shortcut-error')
    Assert-ExitKeys $w
    $script:stage='annotation-restart'
    $w=Open-Bindings 96
    Wait-KeyState 119 $false
    Wait-KeyState 65 $true
    Save-Client $w $stage|Out-Null
    Assert-GuideKeys $w 'Alt+F8'
    Request-Binding $w 65
    Invoke-Control $w 'annotate-shortcut-apply'
    Wait-KeyState 65 $false
    Wait-KeyState 119 $true
    Wait-Absent $w @('annotate-shortcut-apply','annotate-shortcut-error')
    if([IO.File]::ReadAllText($configuration) -match 'annotation_hotkey'){throw 'restored default persisted unnecessarily'}
    Assert-ExitKeys $w
    Write-Record 'result.json' @{suite='InkKeys';status='passed';dpi=@(120,96);released=7;conflict='kept';locked='rolled back'}
    Write-Host "Passed $Language InkKeys"
}

function Start-GripDrag([IntPtr]$Bar,[int]$Dx,[int]$Dy,[switch]$Cancel) {
    $b=[Desktop]::Client($app.Id,$Bar)
    $node=(Wait-Controls $Bar @('anno-move'))['anno-move']
    $x=[int]($b.Left+$node.x+$node.width/2)
    $y=[int]($b.Top+$node.y+$node.height/2)
    if([Desktop]::GetForegroundWindow() -ne $Bar){throw 'grip requires active toolbar'}
    if($Cancel){
        [Desktop]::DragWithCheck($app.Id,$Bar,$x,$y,$Dx,$Dy,[Action]{
            [Desktop]::AbortCapturedDrag($app.Id,$Bar)
            [Threading.Thread]::Sleep(90)
        })
    }else{
        [Desktop]::Drag($app.Id,$Bar,$x,$y,$Dx,$Dy)
    }
    $after=[Desktop]::Client($app.Id,$Bar)
    Write-Record 'grips.jsonl' @{stage=$stage;dpi=[Desktop]::GetDpiForWindow($Bar);dx=($after.Left-$b.Left);dy=($after.Top-$b.Top);width=$after.Width;height=$after.Height}
    return $after
}

function Test-InkGrip([int]$Scale) {
    $pair=Open-DesktopInk $Scale
    $script:stage="$Scale-grip-move"
    $bar=$pair.bar
    Invoke-Control $bar 'anno-collapse'
    [Threading.Thread]::Sleep(200)
    $start=[Desktop]::Client($app.Id,$bar)
    $next=Start-GripDrag $bar 97 112
    if($next.Left-$start.Left -ne 97 -or $next.Top-$start.Top -ne 112){throw 'drag displacement'}
    $script:stage="$Scale-grip-escape"
    $back=Start-GripDrag $bar -47 82 -Cancel
    if(!$back.Equals($next)){throw 'Escape failed to roll back'}
    $script:stage="$Scale-grip-cross"
    $other=$displays|Where-Object Dpi -ne $Scale|Select-Object -First 1
    $dx=$other.Work.Left+200-$back.Left
    $dy=$other.Work.Top+158-$back.Top
    $placed=Start-GripDrag $bar $dx $dy
    if([Desktop]::GetDpiForWindow($bar) -ne $other.Dpi -or !$other.Work.Contains($placed)){throw 'did not cross to other work area'}
    Invoke-Control $bar 'anno-collapse'
    [Threading.Thread]::Sleep(200)
    $expanded=[Desktop]::Client($app.Id,$bar)
    if(!$other.Work.Contains($expanded) -or [Math]::Abs($expanded.Width-$other.Scale(956)) -gt 1){throw 'wrong expanded scale'}
    [void](Wait-Controls $bar @('anno-close','anno-pointer','anno-capture'))
    Close-DesktopInk $pair
}
