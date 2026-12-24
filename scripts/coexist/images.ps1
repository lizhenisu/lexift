#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^source-[0-9a-f]{12}$')][string]$Archive,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$Sha256,
    [ValidateSet('en','zh')][string[]]$Languages=@('en','zh'),
    [ValidateSet(96,120)][int[]]$Dpi=@(96,120),
    [ValidateSet('pin','editor','rotate')][string[]]$Cases=@('pin','editor'),
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'load.ps1')
. (Join-Path $PSScriptRoot 'image-proof.ps1')
Add-Type -Path (Join-Path $PSScriptRoot '../picture-ui/Pin.cs')
$companion=Join-Path $base 'build/release/lexift-image-rc18.exe'
$stamp=Confirm-LegacyImageBuild $Archive $Sha256
$validator=Join-Path $PSScriptRoot 'image_output.py'
$test=python -I -B $validator --check | ConvertFrom-Json
if ($LASTEXITCODE -or $test.negative -ne 6){throw 'independent image checks failed'}
if ($Check) {
    [void][Lexift.Background.Source].Assembly
    [void][Lexift.Appearance.Desktop].Assembly
    [void][Lexift.Coexist.LegacyTray].Assembly
    [void][Lexift.PictureTests.Pin].Assembly
    Write-Output 'Verified offline image fixture, private input and RGBA controls'
    return
}

function Assert-ImageOwner {
    if (!$legacy -or $legacy.HasExited -or $legacyHost -eq [IntPtr]::Zero -or
        [Lexift.Coexist.LegacyTray]::Host($legacy.Id) -ne $legacyHost) {throw 'image owner changed'}
    Assert-LocalArtifact $oldDirectory
    if ([IO.File]::ReadAllText((Join-Path $oldDirectory 'permit')) -cne $pairId) {throw 'permit changed'}
}

function Wait-LegacyImageWindow([string]$Caption,[switch]$Closed) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-ImageOwner
        $found=[Lexift.Appearance.Desktop]::Find($legacy.Id,$Caption)
        if ($Closed) {
            if ($found -eq [IntPtr]::Zero){return}
        } elseif ($found -ne [IntPtr]::Zero) {
            $bounds=[Lexift.Appearance.Desktop]::Client($legacy.Id,$found)
            if ($bounds.Width -gt 150 -and $bounds.Height -gt 80) {
                [Threading.Thread]::Sleep(230)
                if ([Lexift.Appearance.Desktop]::Owned($legacy.Id,$found)){return $found}
            }
        }
        [Threading.Thread]::Sleep(28)
    } while ($watch.ElapsedMilliseconds -lt 6600)
    throw 'image window timeout'
}

function Save-ImageClient([IntPtr]$Window,[string]$Sample) {
    Assert-ImageOwner
    $app=$legacy
    $client=[Lexift.Appearance.Desktop]::Client($legacy.Id,$Window)
    $dpiValue=[Lexift.Appearance.Desktop]::GetDpiForWindow($Window)
    $fg=[Lexift.Appearance.Desktop]::GetForegroundWindow()
    $focus=if ($fg -eq $source.Window){'source'}elseif ($fg -eq $Window){'image'}
        elseif ([Lexift.Appearance.Desktop]::Owned($legacy.Id,$fg)){'legacy'}else{'outside'}
    Write-Step $Sample @{width=$client.Width;height=$client.Height;dpi=$dpiValue;focus=$focus}
    if ($focus -eq 'outside' -or $client.Width -gt $display.Work.Width -or $client.Height -gt $display.Work.Height) {
        throw 'image focus or size'
    }
    if ($dpiValue -ne $dpiCase){throw 'image monitor'}
    $pixels=Save-Client $Window "$order-$Sample"
    $blue=$pixels.Count('3B6BD8',4)
    $green=$pixels.Count('1FA688',4)
    $orange=$pixels.Count('F4B245',4)
    Write-Step 'raster' @{blue=$blue;green=$green;orange=$orange}
    if ($Sample -in 'half','right') {
        if ($blue -lt 9500 -or $green -lt 9650 -or $orange -lt 875) {throw 'scaled colors missing'}
        return
    }
    if ($blue -lt 39500 -or $green -lt 40300 -or $orange -lt 3750) {throw 'image colors missing'}
}

function Open-ImageComparison {
    $script:stage='image-input'
    if (![Lexift.Background.Source]::Free(1,65)) {throw 'Alt+A unavailable'}
    $script:pairId=[Guid]::NewGuid().ToString('N')
    $script:oldDirectory=Join-Path $base "runs/$pairId"
    Assert-LocalArtifact $oldDirectory
    if (Test-Path -LiteralPath $oldDirectory){throw 'duplicate image test'}
    New-Item -ItemType Directory -Path $oldDirectory |Out-Null
    New-Item -ItemType Directory -Path (Join-Path $oldDirectory 'pixels') |Out-Null
    Assert-LocalArtifact $oldDirectory
    $script:oldProgram=Join-Path $oldDirectory $stamp.binary
    [IO.File]::Copy($companion,$oldProgram,$false)
    if ((Get-PairHash $oldProgram) -ine $stamp.legacy_sha256){throw 'image fixture copy'}
    [IO.File]::WriteAllText((Join-Path $oldDirectory 'permit'),$pairId)
    $theme=if (($lang -eq 'en') -eq ($dpiCase -eq 96)){'light'}else{'dark'}
    $x=[int]($display.Work.Left+$display.Work.Width/2)
    $y=[int]($display.Work.Top+$display.Work.Height/2)
    $entryMode=if ($mode -eq 'rotate'){'pin'}else{$mode}
    [IO.File]::WriteAllText((Join-Path $oldDirectory 'image-mode'),"$entryMode $lang $theme $x $y")
    Write-Step 'source' @{id=$pairId;target=$mode;lang=$lang;dpi=$dpiCase;theme=$theme}
    [Lexift.Appearance.Desktop]::Move($x,$y)
    $script:legacy=New-PairProcess legacy
    $script:stage='image-ready'
    $ready=Join-Path $oldDirectory "$($legacy.Id).ready"
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($legacy.HasExited) {throw 'early exit'}
        $script:legacyHost=[Lexift.Coexist.LegacyTray]::Host($legacy.Id)
        if ($legacyHost -ne [IntPtr]::Zero -and [IO.File]::Exists($ready)) {
            Assert-LocalArtifact $ready
            $flag=[IO.File]::ReadAllText($ready)
            if ($flag -ceq 'registered') {return}
            if ($flag) {throw 'test registration failure'}
        }
        [Threading.Thread]::Sleep(36)
    } while ($watch.ElapsedMilliseconds -lt 8000)
    throw 'image ready timeout'
}

function Wait-ImageProduct {
    $script:stage='image-pixels'
    $size=if ($operation -eq 'rotate'){'240-400'}else{'400-240'}
    $file=Join-Path $oldDirectory "pixels/00-copy-$size.rgba"
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do{
        Assert-ImageOwner
        Assert-LocalArtifact $file
        if ([IO.File]::Exists($file) -and [IO.FileInfo]::new($file).Length -eq 384000) {
            $proof=python -I -B $validator --session $pairId --channel copy --operation $operation |ConvertFrom-Json
            if ($LASTEXITCODE -or $proof.pixels -ne 96000) {throw 'pixel check'}
            Write-Step 'copied' @{pixels=$proof.pixels;rgba=$proof.premultiplied_sha256}
            return
        }
        [Threading.Thread]::Sleep(25)
    }while ($watch.ElapsedMilliseconds -lt 4700)
    throw 'copy receipt timeout'
}

function Open-LegacyPinActions([IntPtr]$Window) {
    $script:stage='image-pin-menu'
    Assert-ImageOwner
    Wait-TestFocus
    $bounds=[Lexift.Appearance.Desktop]::Client($legacy.Id,$Window)
    $x=$bounds.Left+[int]($bounds.Width*0.27)
    $y=$bounds.Top+[int]($bounds.Height*0.29)
    # Unlike the passive Next pin, an interactive rc.18 tool window can
    # activate on click. Record the policy and target the exact HWND twice.
    $passive=[Lexift.PictureTests.Pin]::Passive($legacy.Id,$Window)
    Write-Step 'policy' @{passive=$passive}
    if ($passive) {
        [Lexift.PictureTests.Pin]::Pointer($legacy.Id,$Window,$source.Window,$x,$y,'right')
    } else {
        Wait-TestFocus
        [Lexift.Appearance.Desktop]::Click($legacy.Id,$Window,$x,$y)
        [Threading.Thread]::Sleep(180)
        if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $Window -or
            ![Lexift.Appearance.Desktop]::Client($legacy.Id,$Window).Equals($bounds)) {throw 'pin did not activate'}
        [Lexift.Appearance.Desktop]::RightClick($legacy.Id,$Window,$x,$y)
    }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-ImageOwner
        $menu=[Lexift.Appearance.Desktop]::GetForegroundWindow()
        if ($menu -ne $Window -and [Lexift.Appearance.Desktop]::Owned($legacy.Id,$menu)) {
            $area=[Lexift.Appearance.Desktop]::Client($legacy.Id,$menu)
            if ($area.Width -ge $display.Scale(135) -and $area.Width -le $display.Scale(485) -and
                $area.Height -ge $display.Scale(370) -and $display.Work.Contains($area)) {
                if (![Lexift.Coexist.LegacyTray]::IsImageMenu($legacy.Id,$Window,$menu)){throw 'unexpected menu identity'}
                return $menu
            }
        }
        [Threading.Thread]::Sleep(26)
    }while ($watch.ElapsedMilliseconds -lt 3300)
    throw 'pin menu unavailable'
}

function Invoke-LegacyPinChoice([IntPtr]$Window,[string]$Action) {
    $menu=Open-LegacyPinActions $Window
    [Threading.Thread]::Sleep(200)
    $affinity=[Lexift.Coexist.LegacyTray]::MenuExclusion($legacy.Id,$Window,$menu)
    $receipt=@{excluded=$affinity;observed_by_input=$true}
    if ($mode -eq 'rotate'){$receipt['choice']=$Action}
    Write-Step 'menu' $receipt
    if ($affinity -ne 17){throw 'menu exclusion'}
    $script:stage="pin-menu-$Action"
    # In rc.18 a static pin ends with contrast, brightness, invert,
    # grayscale and close after the rotation group. Navigate from End
    # so availability of language recognition above cannot shift the target.
    $keys=switch ($Action) {
        'copy' {36,13}
        'half' {35,38,38,38,38,38,38,39,36,40,40,13}
        'right' {35,38,38,38,38,38,39,36,40,40,13}
        default {throw 'unsupported pin action'}
    }
    foreach ($code in $keys) {
        Assert-ImageOwner
        if (![Lexift.Coexist.LegacyTray]::IsImageMenu($legacy.Id,$Window,$menu)){throw 'pin menu changed'}
        [Lexift.Appearance.Desktop]::Key($legacy.Id,$menu,$code,0)
        [Threading.Thread]::Sleep(65)
    }
    if ($Action -eq 'copy'){return}
    $script:stage="pin-result-$Action"
    $border=$display.Scale(8)
    $w=if ($Action -eq 'half'){200}else{120}
    $h=if ($Action -eq 'half'){120}else{200}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-ImageOwner
        if (![Lexift.Appearance.Desktop]::Owned($legacy.Id,$Window)){throw 'pin ownership changed'}
        $measured=[Lexift.Appearance.Desktop]::Client($legacy.Id,$Window)
        $valid=($measured.Width -eq ($w+2*$border) -and $measured.Height -eq ($h+2*$border))
        if ($valid -and ![Lexift.Appearance.Desktop]::Owned($legacy.Id,$menu)){break}
        [Threading.Thread]::Sleep(30)
    }while ($watch.ElapsedMilliseconds -lt 4000)
    Write-Step 'bounds' @{action=$Action;w=$measured.Width;h=$measured.Height;border=$border}
    if (!$valid -or [Lexift.Appearance.Desktop]::Owned($legacy.Id,$menu)){throw 'pin transform size'}
    $fg=[Lexift.Appearance.Desktop]::GetForegroundWindow()
    if ($fg -eq $Window){Set-TestFocus}
    Wait-TestFocus
    [Lexift.Appearance.Desktop]::Move(($display.Work.Left+16),($display.Work.Top+16))
    [Threading.Thread]::Sleep(250)
    Save-ImageClient $Window $Action
}

function Invoke-ImportCopy([IntPtr]$Window) {
    $script:stage='editor-toolbar'
    $title=if ($lang -eq 'en'){'Lexift Annotation Preview'}else{'Lexift — 标注预览'}
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Assert-ImageOwner
        $bar=[Lexift.Appearance.Desktop]::Find($legacy.Id,$title)
        if ($bar -ne [IntPtr]::Zero) {break}
        [Threading.Thread]::Sleep(30)
    }while ($watch.ElapsedMilliseconds -lt 3800)
    if ($bar -eq [IntPtr]::Zero){throw 'editor toolbar missing'}
    $b=[Lexift.Appearance.Desktop]::Client($legacy.Id,$bar)
    $dpiValue=[Lexift.Appearance.Desktop]::GetDpiForWindow($bar)
    Write-Step 'toolbar' @{width=$b.Width;height=$b.Height;dpi=$dpiValue}
    # rc.18 annotation.slint uses the 993 x 54 logical history image
    # toolbar. Five 38 DIP actions follow Copy. The final control sits
    # in its own trailing strip, outside the 7 DIP-spaced row.
    if ($dpiValue -ne $dpiCase -or ![Lexift.Coexist.LegacyTray]::IsOwnedRole($legacy.Id,$bar,$false) -or
        [Math]::Abs($b.Width-$display.Scale(993)) -gt 2 -or
        [Math]::Abs($b.Height-$display.Scale(54)) -gt 1 -or !$display.Work.Contains($b)){
        throw 'editor toolbar geometry'
    }
    $script:stage='editor-copy'
    $fg=[Lexift.Appearance.Desktop]::GetForegroundWindow()
    if ($fg -ne $source.Window -and $fg -ne $Window -and $fg -ne $bar){throw 'editor focus changed'}
    $x=$b.Right-$display.Scale((51+5*45+19))
    $y=[int]($b.Top+$b.Height/2)
    [Lexift.Appearance.Desktop]::Click($legacy.Id,$bar,$x,$y)
}

function Test-ImageComparison {
    Open-ImageComparison
    $script:stage='image-window'
    $operation=if ($mode -eq 'rotate'){'rotate'}else{'source'}
    $caption=if ($mode -in 'pin','rotate'){
        if ($lang -eq 'en'){'Pinned screenshot'}else{'贴图'}
    } else {
        if ($lang -eq 'en'){'Imported image'}else{'导入图片'}
    }
    $imageWindow=Wait-LegacyImageWindow $caption
    [Lexift.Appearance.Desktop]::Move(($display.Work.Left+16),($display.Work.Top+16))
    if ($mode -in 'pin','rotate') {
        Save-ImageClient $imageWindow 'pin'
        if ($mode -eq 'rotate') {
            Invoke-LegacyPinChoice $imageWindow 'half'
            Invoke-LegacyPinChoice $imageWindow 'right'
        }
        Invoke-LegacyPinChoice $imageWindow 'copy'
    } else {
        Save-ImageClient $imageWindow 'editor'
        Invoke-ImportCopy $imageWindow
    }
    Wait-ImageProduct
    $script:stage='close-image'
    if ([Lexift.Appearance.Desktop]::Owned($legacy.Id,$imageWindow)) {
        [Lexift.Appearance.Desktop]::Close($legacy.Id,$imageWindow)
        Wait-LegacyImageWindow $caption -Closed
    }
    [Threading.Thread]::Sleep(250)
    Assert-ImageOwner
    Invoke-LegacyMenu Quit
    $script:stage='image-retirement'
    if (!$legacy.WaitForExit(7000) -or $legacy.ExitCode -ne 0 -or ![Lexift.Background.Source]::Free(1,65)) {
        throw 'image retirement'
    }
    $result=python -I -B $validator --session $pairId --channel copy --operation $operation |ConvertFrom-Json
    if ($LASTEXITCODE -or $result.pixels -ne 96000){throw 'late product'}
    Write-Step $stage @{released=$true;clip_access=$false;legacy_exited=$true}
}

$run=[DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
$evidence=Join-Path $base "images/$run"
Assert-LocalArtifact $evidence
New-Item -ItemType Directory -Path $evidence |Out-Null
Write-Output "Evidence target/m7/legacy/images/$run"
Write-Record 'session.json' @{source=$Archive;revision=$stamp.commit;legacy_sha256=$stamp.legacy_sha256
    languages=$Languages;dpis=$Dpi;cases=$Cases;installed=$false;real_clipboard=$false;real_capture=$false}
$previous=[Lexift.Appearance.Desktop]::UsePhysicalCoordinates()
$cursor=$null
$source=$null
$legacy=$null
$legacyHost=[IntPtr]::Zero
$stage='initial'
$order='first'
$completed=0
$clock=[Diagnostics.Stopwatch]::StartNew()
try {
    $cursor=[Lexift.Appearance.Desktop]::Cursor()
    $displays=@([Lexift.Appearance.Desktop]::Displays())
    $source=[Lexift.Background.Source]::new()
    foreach ($lang in $Languages) {
        foreach ($dpiCase in $Dpi) {
            $display=$displays|Where-Object Dpi -eq $dpiCase|Select-Object -First 1
            if (!$display){throw 'required image display missing'}
            foreach ($mode in $Cases) {
                $order="$lang-$dpiCase-$mode"
                try {
                    Test-ImageComparison
                    ++$completed
                    Write-Host "Passed $order"
                } finally {
                    try {Close-PairChild $legacy}
                    finally {$legacy=$null; $legacyHost=[IntPtr]::Zero; Close-PairOverflow}
                }
            }
        }
    }
    Write-Record 'result.json' @{status='passed';completed=$completed}
} catch {
    $reason=$_.Exception.GetBaseException().Message
    if ($reason -cnotmatch '^[a-zA-Z0-9+ _-]{1,85}$'){$reason=$_.Exception.GetBaseException().GetType().Name}
    $sites=@($_.ScriptStackTrace -split '\r?\n'|ForEach-Object {
        if ($_ -match '([a-z0-9-]+\.ps1): line ([0-9]+)'){"$($Matches[1])@$($Matches[2])"}
    })
    Write-Record 'result.json' @{status='failed';stage=$stage;case=$order;completed=$completed;reason=$reason;sites=$sites}
    throw "Legacy image comparison failed at $stage"
} finally {
    if ($source){$source.Dispose()}
    if ($null -ne $cursor){[Lexift.Appearance.Desktop]::Move($cursor.X,$cursor.Y)}
    [Lexift.Appearance.Desktop]::RestoreCoordinates($previous)
}
