# Invoked only from the signed-in test user's console and the dedicated A
# medium. The editor and all document contents are created in this round.
using namespace Lexift.Appearance
using namespace Lexift.Coexist
using namespace System.Windows.Automation

function Assert-NoteClipboard {
    if ([GuestNotepad]::Signature() -ne $signature) {throw 'clipboard changed'}
}

function Wait-NoteSelection([string]$Expected) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($editor.HasExited -or ![Desktop]::Owned($editor.Id,$note)) {throw 'source lost'}
        if ([Desktop]::GetForegroundWindow() -eq $note) {
            try {
                $focus=[AutomationElement]::FocusedElement
                $reader=$null
                if ($focus -and $focus.Current.ProcessId -eq $editor.Id -and !$focus.Current.IsPassword -and
                    $focus.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$reader)) {
                    $text=$reader.DocumentRange.GetText($document.Length+4)
                    $body=($text -replace '\r\n?', [char]10).TrimEnd([char]10)
                    $ranges=@($reader.GetSelection())
                    if ($body -ceq ($firstLine+[char]10+$secondLine) -and $ranges.Count -eq 1 -and
                        $ranges[0].GetText($document.Length+4) -ceq $Expected) {
                        if ($Expected.Length) {
                            $area=[Desktop]::Client($editor.Id,$note)
                            $boxes=@($ranges[0].GetBoundingRectangles())
                            if ($boxes.Count -lt 1) {throw 'missing text geometry'}
                            foreach ($b in $boxes) {
                                if ($b.IsEmpty -or $b.Width -le 0 -or $b.Height -le 0 -or
                                    $b.Left -lt $area.Left -or $b.Top -lt $area.Top -or
                                    $b.Right -gt $area.Right -or $b.Bottom -gt $area.Bottom) {
                                    throw 'invalid text geometry'
                                }
                            }
                        }
                        Assert-NoteClipboard
                        return
                    }
                }
            } catch [ElementNotAvailableException] {}
        }
        [Threading.Thread]::Sleep(60)
    } while ($clock.ElapsedMilliseconds -lt 4400)
    throw 'selection not confirmed'
}

function Test-NotePanel([bool]$Selected) {
    $value=if ($Selected){$firstLine}else{''}
    Wait-NoteSelection $value
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [Desktop]::Key($editor.Id,$note,32,18)
    $panel=Wait-Window 'Lexift Next'
    $action='selection-context.preview'
    if ($Selected) {
        $script:stage='notepad-preview'
        $tree=Wait-Controls $panel @('panel-search',$action,'selection-text.count')
        if (!$tree['panel-search'].focused -or !$tree[$action].enabled -or
            $tree[$action].name -cne 'Preview content · Selection' -or $tree.ContainsKey('panel-preview')) {
            throw 'selection command missing'
        }
        foreach ($item in $tree.Values) {
            if ($item.name -and ($item.name.Contains($firstLine) -or $item.name.Contains($secondLine))) {
                throw 'selection shown before preview'
            }
        }
        Assert-NoteClipboard
        Send-Key $panel 9
        $tree=Wait-Controls $panel @('panel-search','panel-preview')
        $preview=$tree['panel-preview'].name
        if (!$tree['panel-search'].focused -or !$preview.EndsWith("  $firstLine",[StringComparison]::Ordinal) -or
            $preview.Contains($secondLine)) {throw 'wrong selected range'}
        Assert-NoteClipboard
        Send-Key $panel 27
        $tree=Wait-Controls $panel @('panel-search',$action)
        if ($tree.ContainsKey('panel-preview')) {throw 'preview not closed'}
    } else {
        $script:stage='notepad-empty'
        $tree=Wait-Controls $panel @('panel-search','app.settings','context.acquire')
        $quiet=[Diagnostics.Stopwatch]::StartNew()
        do {
            if (!$tree['panel-search'].focused -or $tree.ContainsKey($action) -or
                $tree.ContainsKey('panel-preview') -or $tree.ContainsKey('selection-text.count')) {
                throw 'unexpected selection'
            }
            Assert-NoteClipboard
            [Threading.Thread]::Sleep(75)
            $tree=Wait-Controls $panel @('panel-search','context.acquire')
        } while ($quiet.ElapsedMilliseconds -lt 1200)
    }
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    Wait-NoteSelection $value
    $label=if ($Selected){'notepad-preview'}else{'notepad-empty'}
    Write-Step $label @{focused=$true;sequence=$true;formats=$true;returned=$true;exact=$Selected;
        geometry=$Selected;preview=$Selected;elapsed_ms=$clock.ElapsedMilliseconds}
}

function Test-GuestNotepad {
    $script:stage='notepad-guard'
    if (!$noteProbe -or $Scenario -cne 'A' -or ($binding.scenarios -join '') -cne 'A' -or
        $env:COMPUTERNAME -ine "LX$RunId" -or $env:USERNAME -cne "LxGuest-$RunId" -or
        $evidence -ine "$local\QA-$RunId-A\target\pair" -or
        (Get-CimInstance Win32_ComputerSystem).Model -ine 'Virtual Machine' -or
        @(Get-CimInstance Win32_NetworkAdapter|Where-Object {$_.PhysicalAdapter -or $_.NetEnabled}).Count -or
        @(Get-Process -Name notepad -ErrorAction SilentlyContinue).Count) {throw 'not a blank editor guest'}
    Assert-ProcessState $app.Id
    Set-TestFocus
    $firstLine='Lexift demo 中文 4827'
    $secondLine='Outside the selected range'
    $document=$firstLine+[char]13+[char]10+$secondLine
    $stem="LexiftProbe-$RunId"
    $file=Join-Path $evidence ($stem+'.txt')
    $stream=[IO.File]::Open($file,'CreateNew','Write','None')
    try {$stream.Write([Text.Encoding]::UTF8.GetBytes($document))} finally {$stream.Dispose()}
    $digest=(Get-FileHash -LiteralPath $file).Hash
    $windows=[Environment]::GetFolderPath('Windows','DoNotVerify')
    $binary=Join-Path $windows 'System32\notepad.exe'
    $script:stage='notepad-identity'
    $image=Get-Item -LiteralPath $binary
    $publisher=Get-AuthenticodeSignature -LiteralPath $binary
    if ($image.PSIsContainer -or ($image.Attributes -band 1024) -or $publisher.Status -ne 'Valid' -or
        $publisher.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation,') {throw 'untrusted editor'}
    $signature=[GuestNotepad]::Signature()
    $launch=[Diagnostics.Process]::new()
    $editor=$null
    try {
        $launch.StartInfo.FileName=$binary
        $launch.StartInfo.UseShellExecute=$false
        $launch.StartInfo.ArgumentList.Add($file)
        if (!$launch.Start()) {throw 'editor launch'}
        $script:stage='notepad-window'
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do {
            $note=[Desktop]::GetForegroundWindow()
            $editors=@(Get-Process -Name notepad -ErrorAction SilentlyContinue | Where-Object {
                $_.SessionId -eq $sessionId -and [Desktop]::Owned($_.Id,$note) -and
                $_.MainWindowTitle.Contains($stem)
            })
            if ($editors.Count -eq 1) {
                $editor=$editors[0]
                break
            }
            if ($clock.ElapsedMilliseconds -gt 15000) {throw 'no editor window'}
            [Threading.Thread]::Sleep(100)
        } while ($true)
        $packaged=[GuestNotepad]::Packaged($editor)
        if (!$packaged -and ($editor.Id -ne $launch.Id -or $editor.MainModule.FileName -ine $binary)) {
            throw 'unknown editor'
        }
        $script:stage='notepad-target'
        Wait-NoteSelection ''
        Write-Step 'notepad-target' @{packaged=$packaged;classic=!$packaged;editor=$true;known_file=$true}
        [Desktop]::Key($editor.Id,$note,36,17)
        [Threading.Thread]::Sleep(100)
        [Desktop]::Key($editor.Id,$note,35,16)
        $script:stage='notepad-select'
        Test-NotePanel $true
        [Desktop]::Key($editor.Id,$note,35,0)
        $script:stage='notepad-collapse'
        Test-NotePanel $false
        $script:stage='notepad-retired'
        [Desktop]::Close($editor.Id,$note)
        $clock.Restart()
        while ([Desktop]::Alive($editor.Id,$note)) {
            if ($clock.ElapsedMilliseconds -gt 4000) {throw 'editor did not close'}
            [Threading.Thread]::Sleep(40)
        }
        Assert-NoteClipboard
        if ((Get-FileHash -LiteralPath $file).Hash -cne $digest) {throw 'source changed'}
        Set-TestFocus
        Assert-ProcessState $app.Id
        Write-Step 'notepad-retired' @{window_closed=$true;file_unchanged=$true;next_alive=$true}
    } finally {
        if ($null -ne $editor) {$editor.Dispose()}
        $launch.Dispose()
    }
}
