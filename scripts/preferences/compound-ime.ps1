using namespace Lexift.Appearance
using namespace System.Windows.Forms

function Start-CompoundPeer([switch]$Handoff) {
    $process=[Diagnostics.Process]::new()
    $info=$process.StartInfo
    $info.FileName=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    $peerFile=if ($Handoff) {'handoff_peer.py'} else {'../translator/fixture.py'}
    foreach ($arg in '-I','-B',(Join-Path $PSScriptRoot $peerFile)) {$info.ArgumentList.Add($arg)}
    if ($Handoff) {$info.ArgumentList.Add('--handoff')}
    $info.WorkingDirectory=$evidence
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.WindowStyle='Hidden'
    $info.RedirectStandardInput=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    if (!$process.Start()) {$process.Dispose();throw 'local translator unavailable'}
    $script:server=$process
    $portLine=$server.StandardOutput.ReadLineAsync()
    if (!$portLine.Wait(4500) -or $portLine.Result -notmatch '^[1-9][0-9]{2,4}$' -or
        [int]$portLine.Result -gt 65535) {throw 'invalid local translator port'}
    $script:port=[int]$portLine.Result
    $script:requests=Join-Path $evidence 'requests.jsonl'
}

function Stop-CompoundPeer([switch]$Aborted) {
    try {
        if (!$server.HasExited) {
            $server.StandardInput.Close()
            if (!$server.WaitForExit(3200)) {throw 'local peer did not stop'}
        }
        if ($server.ExitCode -and !$Aborted) {throw 'local peer failed'}
    } finally {
        if (!$server.HasExited) {$server.Kill();[void]$server.WaitForExit(2000)}
        $server.Dispose()
        $script:server=$null
    }
}

# The blur behavior of preedit is IME-dependent. Use an owned native EDIT
# and a second form on the other screen, without touching system preferences.
function Get-CompoundReference([ValidateSet('blur','ctrl-enter')][string]$Gesture,[switch]$RightEdge) {
    $script:stage="reference/$Gesture"
    $editor=[Form]::new()
    $otherWindow=[Form]::new()
    $field=[TextBox]::new()
    try {
        foreach ($form in $editor,$otherWindow) {
            $form.ShowInTaskbar=$false
            $form.StartPosition=[FormStartPosition]::Manual
            $form.FormBorderStyle=[FormBorderStyle]::FixedToolWindow
            $form.Text='Lexift controlled IME reference'
        }
        $field.Multiline=$true
        $field.Dock=[DockStyle]::Fill
        $field.Text='Seed-'
        $editor.Controls.Add($field)
        $launch=[Desktop]::PrepareLaunch()
        try {
            [void][Desktop]::UsePhysicalCoordinates()
            $otherWindow.Show()
            [Desktop]::Place($PID,$otherWindow.Handle,$other,360,130)
            $editor.Show()
            [Desktop]::Place($PID,$editor.Handle,$origin,460,140)
            if ($RightEdge) {
                $editor.Left=$origin.Work.Right-$editor.Width-$origin.Scale(12)
                Wait-Edit 100
            }
            $editor.Activate()
            [void]$field.Focus()
            $field.Select($field.Text.Length,0)
            Wait-Edit 190
        } finally {[Desktop]::Release($launch)}
        if (!$field.Focused -or [ShellProbe]::Language($editor.Handle) -ne 0x804 -or
            [Desktop]::GetDpiForWindow($editor.Handle) -ne $scale) {throw 'Chinese EDIT baseline unavailable'}
        $before=[ShellProbe]::Visible()
        foreach ($key in 'SHEZHI'.ToCharArray()) {
            [ShellProbe]::Chord($editor.Handle,$PID,[int]$key)
            Wait-Edit 45
        }
        Wait-Edit 280
        $candidate=Find-Candidate $before
        if ($null -eq $candidate) {throw 'no native reference candidate'}
        $provider=[ShellProbe]::ClassName($candidate)
        $reference=$null
        if ($RightEdge) {
            $box=[ShellProbe]::Rect($candidate)
            $area=[Desktop]::Client($PID,$editor.Handle)
            $reference=@{dpi=$scale;width=($box.Right-$box.Left);height=($box.Bottom-$box.Top)
                room=($origin.Work.Right-$box.Right);inside=$origin.Work.Contains($area)
                left_overhang=($area.Left-$box.Left);client_width=$area.Width}
            Write-Record 'reference-edge.jsonl' $reference
        }
        if ($Gesture -eq 'blur') {
            $otherWindow.Activate()
            Wait-Edit 340
            if ([Desktop]::GetForegroundWindow() -ne $otherWindow.Handle -or [ShellProbe]::Shown($candidate)) {
                throw 'native reference did not transfer focus'
            }
            $editor.Activate()
            [void]$field.Focus()
            Wait-Edit 210
        } else {
            [ShellProbe]::Chord($editor.Handle,$PID,17,13)
            Wait-Edit 290
        }
        $kept=[ShellProbe]::Shown($candidate)
        if ($kept) {
            [ShellProbe]::Chord($editor.Handle,$PID,27)
            Wait-Edit 230
        }
        $value=$field.Text.Replace("`r`n","`n")
        if (!$field.Focused -or [ShellProbe]::Shown($candidate) -or
            $value -cnotmatch '^Seed-(?:shezhi|设置)?\n?\z') {throw 'reference produced an unexpected sample'}
        Write-Record 'native-edit.jsonl' @{dpi=$scale; action=$Gesture; candidate=$true; retained=$kept
            dismissed=$true; value_sha256=(Get-TextDigest $value)}
        return @{value=$value; provider=$provider; retained=$kept; edge=$reference}
    } finally {
        $editor.Close()
        $otherWindow.Close()
        $editor.Dispose()
        $otherWindow.Dispose()
        $field.Dispose()
    }
}

function Start-CompoundPreedit([IntPtr]$Window,[string]$Provider,[object]$Display,$EdgeReference=$null) {
    if ([ShellProbe]::Language($Window) -ne 0x804) {throw 'Chinese IME unavailable on target'}
    $before=[ShellProbe]::Visible()
    foreach ($key in 'SHEZHI'.ToCharArray()) {
        [ShellProbe]::Chord($Window,$app.Id,[int]$key)
        [Threading.Thread]::Sleep(45)
    }
    [Threading.Thread]::Sleep(285)
    $candidate=Find-Candidate $before
    if ($null -eq $candidate -or [ShellProbe]::ClassName($candidate) -cne $Provider) {
        throw 'candidate provider differs from reference'
    }
    $box=[ShellProbe]::Rect($candidate)
    $client=[Desktop]::Client($app.Id,$Window)
    # Only relative geometry. The candidate belongs to the input method,
    # so neither its content nor its screen coordinates enter the evidence.
    $placement=@{stage=$stage;dpi=[Desktop]::GetDpiForWindow($Window)
        expected=$Display.Dpi;inside=$Display.Work.Contains($client)
        size=@($client.Width,$client.Height);anchor=@(($box.Left-$client.Left),($box.Top-$client.Top))
        span=@(($box.Right-$box.Left),($box.Bottom-$box.Top))
        room=@(($Display.Work.Right-$box.Right),($Display.Work.Bottom-$box.Bottom))}
    $clamped=Test-CompoundClamp $placement $EdgeReference
    $placement.native_clamp=$clamped
    Write-Record 'candidate.jsonl' $placement
    if ((!$clamped -and $box.Left -lt $client.Left) -or $box.Left -ge $client.Right -or $box.Top -lt $client.Top -or
        $box.Left -lt $Display.Work.Left -or $box.Top -lt $Display.Work.Top -or
        [Desktop]::GetDpiForWindow($Window) -ne $Display.Dpi -or
        $box.Top -ge $client.Bottom -or $box.Right -gt $Display.Work.Right -or $box.Bottom -gt $Display.Work.Bottom) {
        throw 'candidate outside active editor display'
    }
    return $candidate
}

function Assert-CompoundOrigin([IntPtr]$Window,[int]$Count,[switch]$Focused) {
    if (!$server -or $server.HasExited -or $app.HasExited -or ![Desktop]::Owned($app.Id,$Window) -or
        [Desktop]::GetDpiForWindow($Window) -ne $scale -or !$origin.Work.Contains([Desktop]::Client($app.Id,$Window))) {
        throw 'original pinned translator unavailable'
    }
    $tree=Wait-Controls $Window @('translator-pin','translation-input','copy-source','copy-output') @('translator-pin')
    $names=@((Get-CompoundText '复制原文' 'Copy source'),(Get-CompoundText '已复制' 'Copied'))
    if ($tree['translation-input'].name -cne (Get-CompoundText '原文' 'Source text') -or
        $tree['copy-source'].name -cnotin $names) {throw 'stale translator labels'}
    if ($Focused -and ([Desktop]::GetForegroundWindow() -ne $Window -or !$tree['translation-input'].focused)) {
        throw 'composition lost input focus'
    }
    if ($tree.ContainsKey('translation-pending') -or $tree.ContainsKey('translation-error') -or
        (Get-RequestCount) -ne $Count) {throw 'unexpected translation submission or error'}
}

function Test-CompoundIme {
    $ref=@{}
    try {
        foreach ($gesture in 'enter','space','escape') {
            $ref[$gesture]=Test-ReferenceEdit $origin $gesture
            if (!$ref[$gesture].dismissed -or $ref[$gesture].dpi -ne $scale) {throw 'invalid native EDIT baseline'}
        }
        $ref['blur']=Get-CompoundReference blur
        $ref['ctrl-enter']=Get-CompoundReference ctrl-enter
        $promptRef=Test-ReferenceEdit $other 'escape'
        if (!$promptRef.empty -or !$promptRef.dismissed -or $promptRef.dpi -ne $other.Dpi) {throw 'settings IME baseline'}
    } catch {
        $reason=$_.Exception.GetBaseException().Message
        $environment=$reason -match '(Chinese IME unavailable|EDIT baseline unavailable|candidate unavailable|no native reference candidate|Caps Lock is on)'
        $status=if ($environment) {'environment-not-covered'} else {'reference-failed'}
        Write-Record 'coverage.json' @{status=$status; precondition='native IME reference'; stage=$stage}
        throw
    }
    Start-CompoundPeer
    Start-CompoundHost -Translator
    $initial=$locale
    $next=if ($initial -eq 'zh') {'en'} else {'zh'}
    $title=Get-CompoundText 'Lexift Next · 翻译' 'Lexift Next · Translation'
    Invoke-Control $settings 'nav-general'
    [void](Wait-Controls $settings @('zh-CN','en') @('nav-general'))
    $config=Get-CompoundHash 'translation.toml'
    if ($config -eq 'absent') {throw 'missing synthetic translation settings'}
    Set-TestFocus
    [Desktop]::Move(($origin.Work.Left+48),($origin.Work.Top+80))
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel 'translator' 'translate.open'
    $w=Wait-Translator
    Invoke-Control $w 'translator-pin'
    [void](Wait-Controls $w @('translator-pin') @('translator-pin'))
    $script:stage='ime/initial-submit'
    Set-TranslationInput $w 'Ready'
    Send-Key $w 13 17
    Assert-Request 1 'Ready'
    Wait-TranslationResult $w
    Set-CompoundLanguage $next -OnGeneral
    Assert-CompoundOrigin $w 1
    Test-CompoundPanelReturn
    Invoke-Control $w 'translation-input'
    Assert-TranslationCopy $w source 'Ready'
    Assert-TranslationCopy $w output '准备就绪'
    foreach ($gesture in 'enter','escape','space','ctrl-enter','blur') {
        $script:stage="ime/$gesture"
        $native=$ref[$gesture]
        if ($gesture -in 'ctrl-enter','blur') {
            Set-TranslationInput $w 'Seed-'
        } else {
            Invoke-Control $w 'translation-input'
            Send-Key $w 65 17
            Send-Key $w 8
        }
        Wait-TranslationResult $w -Empty
        Assert-CompoundOrigin $w 1 -Focused
        $candidate=Start-CompoundPreedit $w $native.provider $origin
        Assert-CompoundOrigin $w 1 -Focused
        if ($gesture -eq 'blur') {
            Set-CompoundLanguage $initial -OnGeneral
            if ([ShellProbe]::Shown($candidate) -or [Desktop]::GetForegroundWindow() -ne $settings) {
                throw 'IME candidate stayed attached to inactive translator'
            }
            Assert-CompoundOrigin $w 1
            Test-CompoundPanelReturn
            Invoke-Control $w 'translation-input'
            $expected=$native.value
        } elseif ($gesture -eq 'ctrl-enter') {
            [ShellProbe]::Chord($w,$app.Id,17,13)
            [Threading.Thread]::Sleep(290)
            if ([ShellProbe]::Shown($candidate) -ne $native.retained) {throw 'Ctrl+Enter missed the IME'}
            if ($native.retained) {[ShellProbe]::Chord($w,$app.Id,27)}
            $expected=$native.value
        } else {
            $key=@{enter=13;space=32;escape=27}[$gesture]
            [ShellProbe]::Chord($w,$app.Id,$key)
            $expected=if ($native.chinese) {'设置'} elseif ($native.pinyin) {'shezhi'}
                elseif ($gesture -eq 'escape' -and $native.empty) {''} else {throw 'unsupported EDIT outcome'}
            if ($gesture -eq 'space' -and !$native.chinese) {throw 'space did not commit a Chinese candidate'}
        }
        [Threading.Thread]::Sleep(285)
        if ([ShellProbe]::Shown($candidate)) {throw 'candidate still shown after resolution'}
        Assert-CompoundOrigin $w 1 -Focused
        if ($expected) {Assert-TranslationCopy $w source $expected}
        else {
            $tree=Wait-Controls $w @('translate-submit','copy-source')
            if ($tree['translate-submit'].enabled -or $tree['copy-source'].enabled) {throw 'preedit not cancelled'}
        }
        Write-Record 'ime.jsonl' @{gesture=$gesture; dpi=$scale; language=$locale; matched_edit=$true
            same_window=$true; candidate_placed=$true; requests=(Get-RequestCount); input_sha256=(Get-TextDigest $expected)}
    }
    $script:stage='ime/explicit-after-blur'
    Invoke-Control $w 'translation-input'
    Send-Key $w 13 17
    Assert-Request 2 $ref.blur.value
    Wait-TranslationResult $w
    Assert-TranslationCopy $w output '已完成'
    Save-Translation $w 'confirmed'
    $script:stage='ime/prompt-escape'
    Invoke-Control $settings 'nav-translation'
    [void](Wait-Services @('services-select') -Idle)
    Click-Service 'services-prompt'
    $draft='Keep {target_language}'
    Enter-Service 'services-prompt-input' $draft
    $candidate=Start-CompoundPreedit $settings $promptRef.provider $other
    [ShellProbe]::Chord($settings,$app.Id,27)
    [Threading.Thread]::Sleep(280)
    if ([ShellProbe]::Shown($candidate)) {throw 'prompt candidate remained open'}
    $form=Wait-Services @('services-prompt-input') -Idle
    if (!$form['services-prompt-input'].focused -or $form['services-prompt-input'].value -cne $draft) {
        throw 'composition escape dismissed or changed the prompt draft'
    }
    Send-Key $settings 115 18
    Wait-Dialog $settings (Get-CompoundText '放弃更改' 'Discard changes')
    Send-Key $settings 27
    Wait-Absent $settings @('dialog-ok','dialog-cancel')
    Assert-CompoundValue $settings 'services-prompt-input' $draft
    Set-CompoundLanguage $next
    Test-CompoundPanelReturn
    Invoke-Control $settings 'nav-translation'
    Assert-CompoundValue $settings 'services-prompt-input' $draft
    Set-CompoundLanguage $initial
    Invoke-Control $settings 'nav-translation'
    Assert-CompoundValue $settings 'services-prompt-input' $draft
    Click-Service 'services-prompt-cancel'
    [void](Wait-Services @('services-select') -Idle)
    if ((Get-CompoundHash 'translation.toml') -cne $config) {throw 'composition changed global language or prompt'}
    Assert-CompoundOrigin $w 2
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    Close-PreferenceProcess $settings
    if ((Get-RequestCount) -ne 2) {throw 'late submission'}
    Write-Record 'checks.jsonl' @{test='ime-roundtrip'; explicit=2; accidental=0; independent_prompt=$true; same_hwnd=$true}
}
