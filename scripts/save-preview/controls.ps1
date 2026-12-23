using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace Lexift.Installation
using namespace Lexift.PictureTests
using namespace System.Windows.Automation

function Initialize-OutputProfile {
    $script:stage="$tag/identity"
    Confirm-PictureFixture
    if ($identity -cnotmatch '^p(en|zh)(96|120)-[a-f0-9]{32}$' -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity")) {throw 'profile mismatch'}
    $script:editor=Wait-Window $editorTitle
    $script:dialog=[IntPtr]::Zero
    [void](Wait-PictureReady $editor '400 × 240 px')
    $script:art=@{}
    foreach ($name in 'exports','exports 2'){
        $target=Join-Path $directory $name
        if ([Lexift.Installation.Native]::Inspect($target,$true)) {throw 'unexpected output location'}
        New-Item -ItemType Directory -Path $target|Out-Null
        $art[$name]=[Lexift.Installation.Native]::Inspect($target,$true)
        if (-not $art[$name]) {throw 'incorrect folder identity'}
    }
    $script:markers=@{}
    foreach ($marker in 'save-picker','save-paste','save-fault') {
        $path=Join-Path $directory $marker
        $stream=[IO.File]::Open($path,'CreateNew','Write','None')
        try { $stream.WriteByte(48) } finally {$stream.Dispose()}
        $markers[$marker]=[Lexift.Installation.Native]::Inspect($path,$false)
        if (-not $markers[$marker]) {throw 'marker unavailable'}
    }
}

function Confirm-OutputProfile {
    Confirm-PictureFixture
    foreach ($item in $art.Keys) {
        if ([Lexift.Installation.Native]::Inspect((Join-Path $directory $item),$true) -cne $art[$item]) {throw 'folder changed'}
    }
    foreach ($item in $markers.Keys) {
        if ([Lexift.Installation.Native]::Inspect((Join-Path $directory $item),$false) -cne $markers[$item]) {throw 'marker changed'}
    }
}

function Set-OutputMarker {
    param([ValidateSet('save-picker','save-paste','save-fault')][string]$Name,
          [ValidateSet('first','second','cancel','network','invalid','slash','file','url','quoted','plain','multiple','missing','publish','hold','normal')][string]$Value)
    Confirm-OutputProfile
    $path=Join-Path $directory $Name
    $stream=[IO.File]::Open($path,'Open','Write','Read')
    try {
        $stream.SetLength(0)
        $bytes=[Text.Encoding]::ASCII.GetBytes($Value)
        $stream.Write($bytes,0,$bytes.Length)
    } finally {$stream.Dispose()}
    Confirm-OutputProfile
}

function Get-PreviewControls {
    param([IntPtr]$Window)
    Confirm-OutputProfile
    if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $Window -or -not [Lexift.Appearance.Desktop]::Owned($app.Id,$Window)) {throw 'owner lost'}
    $node=[AutomationElement]::FromHandle($Window)
    if ($node.Current.ProcessId -ne $app.Id){throw 'unexpected provider'}
    $request=$uiaCache.Activate()
    try {$items=$node.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)}finally{$request.Dispose()}
    $map=@{}
    foreach ($item in $items) {
        $info=$item.Cached
        $id=$info.AutomationId
        if ($info.ControlType -in [ControlType]::ComboBox,[ControlType]::Button) {
            if ($info.Name -in 'Saved folders','常用目录') {$id='picture-save-tags'}
            if ($info.Name -in 'Choose a size preset','选择尺寸预设') {$id='picture-save-sizes'}
            if ($info.Name -in 'Capture delay','截图延迟') {$id='preset-delay'}
        }
        if ($id -cnotmatch '^(?:(?:preset|picture|dialog|images)-[a-z0-9-]+|anno-delete)$') {continue}
        if ($map.ContainsKey($id)){throw 'duplicate identity'}
        $map[$id]=@{name=$info.Name;bounds=$info.BoundingRectangle;visible=(-not $info.IsOffscreen);enabled=$info.IsEnabled;focused=$info.HasKeyboardFocus}
        if ($id -in 'picture-save-jpeg','picture-save-png','picture-save-pixels','picture-save-percent','picture-save-ratio','preset-ratio' -or $id -like 'preset-row-*'){
            $state=$item.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
            $map[$id].toggle=if ($state -is [ToggleState]){$state.ToString()}else{'Unavailable'}
        }
    }
    $script:lastTree=$map
    return $map
}

function Wait-Preview {
    param([string]$Id,[IntPtr]$Window=$dialog,[switch]$Enabled,[switch]$Disabled,[switch]$Focused,
          [string]$Name,[switch]$Gone)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $tree=Get-PreviewControls $Window
            if ($Gone) {
                if (!$tree.ContainsKey($Id)) {return $tree}
            } elseif ($tree.ContainsKey($Id)) {
                $item=$tree[$Id]
                if ($item.visible -and !$item.bounds.IsEmpty -and (!$Enabled -or $item.enabled) -and
                    (!$Disabled -or !$item.enabled) -and (!$Focused -or $item.focused) -and
                    (!$PSBoundParameters.ContainsKey('Name') -or $item.name -ceq $Name)) {return $tree}
            }
        }catch [ElementNotAvailableException] {}
        [Threading.Thread]::Sleep(35)
    }while($timer.ElapsedMilliseconds -lt 4500)
    $state=@{stage=$stage;expect=$Id;gone=[bool]$Gone;must_focus=[bool]$Focused;must_enable=[bool]$Enabled;must_disable=[bool]$Disabled}
    if ($lastTree.ContainsKey($Id)) {
        $last=$lastTree[$Id]
        $state.enabled=$last.enabled
        $state.focused=$last.focused
        $state.visible=$last.visible
        $state.label_match=(!$PSBoundParameters.ContainsKey('Name') -or $last.name -ceq $Name)
    }
    Write-Record 'wait.json' $state
    throw 'preview state not observed'
}

function Invoke-Preview {
    param([string]$Id,[IntPtr]$Window=$dialog)
    $script:stage="$tag/$scenario/click-$Id"
    if ($Id -in 'picture-tag-confirm','picture-tag-reject','preset-accept','preset-reject') {
        [void](Wait-Preview $Id $Window)
        [Threading.Thread]::Sleep(270)
    }
    $button=(Wait-Preview $Id $Window -Enabled)[$Id]
    $r=$button.bounds
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$Window)
    if ($r.Left -lt $client.Left -or $r.Right -gt $client.Right+1 -or $r.Top -lt $client.Top -or $r.Bottom -gt $client.Bottom+1){throw 'button clipped'}
    [Lexift.Appearance.Desktop]::Click($app.Id,$Window,[int]($r.Left+$r.Width/2),[int]($r.Top+$r.Height/2))
    [Threading.Thread]::Sleep(96)
}

function Set-PreviewInput {
    param([string]$Id,[string]$Value,[IntPtr]$Window=$dialog)
    Invoke-Preview $Id $Window
    [void](Wait-Preview $Id $Window -Enabled -Focused)
    Send-Key $Window 65 17
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$Window,$Value)
    [Threading.Thread]::Sleep(95)
}

function Open-Preview([switch]$Existing) {
    $script:stage="$tag/$scenario/open"
    Confirm-OutputProfile
    if ((Wait-Window $editorTitle) -ne $editor) {throw 'editor replaced'}
    [void](Wait-PictureReady $editor '400 × 240 px')
    [Lexift.Appearance.Desktop]::Move(($display.Work.Left+96),($display.Work.Top+92))
    if ($Existing) {Send-Key $editor 83 17}else{[Lexift.PictureTests.Pin]::SaveAs($app.Id,$editor)}
    $script:dialog=Wait-Window $saveTitle
    [void](Wait-Preview 'picture-save-dimensions' -Name '400 × 240 px')
    [void](Wait-Preview 'picture-save-submit' -Enabled)
    if ([Lexift.Appearance.Desktop]::GetDpiForWindow($dialog) -ne $dpiValue) {throw 'wrong preview display'}
}

function Wait-Editor {
    $script:stage="$tag/$scenario/return"
    Wait-Window $saveTitle -Closed
    if ([Lexift.Appearance.Desktop]::Owned($app.Id,$dialog)) {throw 'preview hidden'}
    if ((Wait-Window $editorTitle) -ne $editor) {throw 'editor not restored'}
    [void](Wait-PictureReady $editor '400 × 240 px')
    Assert-FixturePixels 'fixture' 'source'
}

function Close-OutputProfile {
    Confirm-OutputProfile
    if ((Wait-Window $editorTitle) -ne $editor){throw 'editor changed'}
    [Lexift.Appearance.Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Quit-FromPanel
    foreach ($code in $bindings.required) {Wait-KeyState $code $true}
    Assert-ExternalBindings $bindings
    if ($null -ne $app) {throw 'fixture running'}
}

function Restart-OutputProfile {
    Close-OutputProfile
    $script:stage="$tag/$scenario/restart"
    if ([Lexift.Installation.Native]::Hash($executable) -cne $digest -or [Lexift.Installation.Native]::Inspect($directory,$true) -cne $key -or
        -not [Lexift.Background.Source]::Free(1,65) -or
        -not [Lexift.Background.Source]::Free(1,32)) {throw 'restart guard failed'}
    Set-TestFocus
    [Lexift.Appearance.Desktop]::Move(($display.Work.Left+96),($display.Work.Top+92))
    $script:app=New-Launch @("--$locale",'--open-image')
    $script:editor=Wait-Window $editorTitle
    Wait-KeyState 32 $false
    Wait-KeyState 65 $true
    [void](Wait-PictureReady $editor '400 × 240 px')
    Confirm-OutputProfile
}

function Assert-OutputPng([string]$Kind) {
    $script:stage="$tag/$scenario/decode-$Kind"
    Confirm-OutputProfile
    $result=python -I -B $proof $Kind $identity |ConvertFrom-Json
    if ($LASTEXITCODE -or $result.rgba -cne $references.$Kind.rgba){throw 'pixel mismatch'}
    Write-Record 'checks.jsonl' @{test=$stage;rgba=$result.rgba;width=$result.width;height=$result.height}
}

function Assert-OutputJpeg([string]$Leaf) {
    $script:stage="$tag/$scenario/jpeg"
    Confirm-OutputProfile
    $path=Join-Path $directory "exports/$Leaf"
    if (-not [Lexift.Installation.Native]::Inspect($path,$false) -or [IO.FileInfo]::new($path).Length -gt 2000000){throw 'missing JPEG'}
    if ((Get-QuantizationTables ([IO.File]::ReadAllBytes($path))) -cne $quality95){throw 'wrong JPEG quality'}
    $bitmap=[Drawing.Bitmap]::new($path)
    try {
        if ($bitmap.RawFormat.Guid -ne [Drawing.Imaging.ImageFormat]::Jpeg.Guid -or
            $bitmap.Width -ne 400 -or $bitmap.Height -ne 240) {throw 'JPEG header'}
        $max=0
        foreach ($sample in @(@(52,40,59,107,216),@(200,120,255,255,255),@(338,108,31,166,136),@(322,20,244,178,69),@(8,100,255,127,255))) {
            $pixel=$bitmap.GetPixel($sample[0],$sample[1])
            $max=[Math]::Max($max,[Math]::Abs($sample[2]-$pixel.R))
            $max=[Math]::Max($max,[Math]::Abs($sample[3]-$pixel.G))
            $max=[Math]::Max($max,[Math]::Abs($sample[4]-$pixel.B))
        }
        if($max -gt 4) {throw 'JPEG composite colour'}
        Write-Record 'checks.jsonl' @{test=$stage;jpeg=$true;white_background=$true;max_channel_error=$max;quantizers_match_quality=95}
    } finally { $bitmap.Dispose() }
}
