using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

# DragWithCheck holds the left button. The shared Desktop.Key correctly
# rejects all keys during that interval. Deliver only Escape to this same
# verified foreground client, never an untargeted system keystroke.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class StyleCancel {
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint id);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr key, IntPtr info);
    public static void CancelDrag(int pid, IntPtr hwnd) {
        if (hwnd == IntPtr.Zero || GetForegroundWindow() != hwnd ||
            GetWindowThreadProcessId(hwnd, out uint owner) == 0 || owner != pid ||
            GetAsyncKeyState(1) >= 0)
            throw new InvalidOperationException("Drag identity mismatch");
        if (!PostMessageW(hwnd, 0x100, (IntPtr)27, (IntPtr)0x10001) ||
            !PostMessageW(hwnd, 0x101, (IntPtr)27, (IntPtr)unchecked((int)0xC0010001)))
            throw new InvalidOperationException("Cancel not accepted");
    }
}
'@

function Start-Style {
    Assert-OcrProfile
    if ($null -ne $app -or [Lexift.Installation.Native]::Hash($executable) -cne $sha){throw 'application identity changed'}
    Assert-TestBindings $bindings
    if ($Case -eq 'shared-folder'){Start-SharedSource}
    elseif ($Case -in 'replay-shapes','replay-seam','history-static','history-ink-edit','history-reuse','manager-reuse','history-browse','history-ink-output'){Start-ReplaySource}
    else{$script:desktopSource=Start-OcrSource -Dpi $scale}
    if ($Case -eq 'parameters'){Initialize-StylePresets}
    $script:app=New-Launch @("--$Language",'--background','--test-ocr-source',$desktopSource.Argument)
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do{
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 7200){throw 'isolated launch failed'}
        [Threading.Thread]::Sleep(20)
    }until([Lexift.Installation.Native]::Inspect($ready,$false) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    foreach ($key in $bindings.required){Wait-KeyState $key $false}
    Assert-ExternalBindings $bindings
}

function Stop-Style {
    Stop-OcrSource $desktopSource
    $script:desktopSource=$null
    Quit-FromPanel
    foreach ($key in $bindings.required){Wait-KeyState $key $true}
    Assert-ExternalBindings $bindings
}

function Wait-Style([string]$Id,[switch]$Gone,[switch]$Disabled,[switch]$Focused) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-OcrProfile
        $sourceLost=if ($desktopSource.Closed){$Id -notlike 'images-*'}else{$desktopSource.Process.HasExited}
        if ($app.HasExited -or $sourceLost -or ![Lexift.Appearance.Desktop]::Owned($app.Id,$hw) -or
            [Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $hw){throw 'style owner changed'}
        $node=[AutomationElement]::FromHandle($hw)
        if ($node.Current.ProcessId -ne $app.Id){throw 'provider changed'}
        $request=$uiaCache.Activate()
        try{
            $nodes=$node.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)
        } catch [ElementNotAvailableException] {
            # A replaced control may disappear during FindAll. Retake only
            # the tree under the same verified foreground and time limit.
            [Threading.Thread]::Sleep(30)
            continue
        } finally {$request.Dispose()}
        $map=@{}
        foreach ($item in $nodes){
            $info=$item.Cached
            $name=$info.AutomationId
            if ($name -cnotmatch '^(?:style|capture|anno|images)-[a-z0-9-]+$'){continue}
            if ($map.ContainsKey($name)){throw 'duplicate control'}
            $map[$name]=@{name=$info.Name;bounds=$info.BoundingRectangle;focused=$info.HasKeyboardFocus;enabled=$info.IsEnabled}
            if ($Case -eq 'accessibility' -and $name.StartsWith('style-')){
                $toggle=$item.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
                $expand=$item.GetCachedPropertyValue([ExpandCollapsePattern]::ExpandCollapseStateProperty,$true)
                $map[$name].toggle=if($toggle -is [ToggleState]){$toggle.ToString()}else{'Unavailable'}
                $map[$name].expand=if($expand -is [ExpandCollapseState]){$expand.ToString()}else{'Unavailable'}
            }
        }
        $script:lastTree=$map
        if ($Gone){
            if (!$map.ContainsKey($Id)){return}
        } elseif ($map.ContainsKey($Id) -and !$map[$Id].bounds.IsEmpty -and
            ($map[$Id].enabled -ne $Disabled.IsPresent) -and (!$Focused -or $map[$Id].focused)){
            return $map[$Id]
        }
        [Threading.Thread]::Sleep(35)
    }while($timer.ElapsedMilliseconds -lt 4200)
    throw 'style control unavailable'
}

function Invoke-Style([string]$Id,[switch]$Hover) {
    $script:stage="$scale-$scenario-$Id"
    $r=(Wait-Style $Id).bounds
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$hw)
    if ($r.Left -lt $client.Left -or $r.Right -gt $client.Right+1 -or $r.Top -lt $client.Top -or $r.Bottom -gt $client.Bottom+1){throw 'clipped control'}
    $x=[int]$r.Left+[int]($r.Width/2)
    $y=[int]$r.Top+[int]($r.Height/2)
    if ($Hover){[Lexift.Appearance.Desktop]::Move($x,$y)}else{[Lexift.Appearance.Desktop]::Click($app.Id,$hw,$x,$y)}
    [Threading.Thread]::Sleep(125)
}

function Open-Style {
    $script:stage="$scale-$scenario-open"
    $script:pair=Open-Screen $scale
    $script:hw=$pair.main
    Select-Block $pair 338 232 360 184
    $end=0
    foreach ($id in 'style-radius','style-lock','style-toggle','style-refresh'){
        $r=(Wait-Style $id).bounds
        if ($r.Top -lt $end){throw 'rail overlap'}
        $end=$r.Bottom
    }
}

function Save-Style([string]$Kind,[switch]$Border) {
    $script:stage="$scale-$scenario-$Kind"
    [Threading.Thread]::Sleep(200)
    $pixels=Save-Client $hw $stage
    if ($Kind -notin 'invalid','palette' -and (Wait-Style 'capture-size').name -cne '360 × 184'){
        throw 'styling changed the reported physical selection'
    }
    if ($Border) {
        $match=$pixels.CountRegion('30A3D5',3,298,254,26,100)
        if ($match -lt 2550){throw 'preview border missing'}
    }
}

function Assert-StyleOutput([string]$Mode,[string]$File='capture-copy.png') {
    $script:stage="$scale-$scenario-decode-$Mode"
    Assert-OcrProfile
    $result=python -I -B $decoder $identity $File $Mode $desktopSource.Current.Color|ConvertFrom-Json
    if ($LASTEXITCODE -or !$result.count){throw 'invalid result pixels'}
    $script:checks++
    Write-Record 'pixels.jsonl' @{test=$stage;channels=4;count=$result.count;rgba=$result.rgba}
}

function Copy-Style([string]$Mode) {
    $script:stage="$scale-$scenario-copy"
    Send-Key $hw 67 17
    Wait-RegionClosed $pair
    Assert-StyleOutput $Mode
}

function Set-StyleHex([string]$Color) {
    Invoke-Style 'style-hex'
    [void](Wait-Style 'style-hex' -Focused)
    Send-Key $hw 65 17
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$hw,$Color)
    [Threading.Thread]::Sleep(90)
}

function Wait-RememberedStyle([bool]$Enabled) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $value=if ($Enabled){'true'}else{'false'}
    do {
        Assert-OcrProfile
        Assert-OcrPath $prefs $directory
        $content=[IO.File]::ReadAllText($prefs)
        if ($content -match '(?m)^\[decoration\]\s*$' -and
            $content -match '(?m)^automatic\s*=\s*true\s*$' -and
            $content -match "(?m)^enabled\s*=\s*$value\s*$" -and
            $content -match '(?m)^strength\s*=\s*49\s*$'){return}
        [Threading.Thread]::Sleep(30)
    }while($clock.ElapsedMilliseconds -lt 2400)
    throw 'preference not persisted'
}
