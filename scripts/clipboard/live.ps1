#Requires -Version 7.4
#Requires -PSEdition Core
# No clipboard calls in this file. The child alone keeps the originals.
# Do not start the Live suite without express permission and an exclusive desktop.

function Assert-LexiftLiveBinary {
    param([Parameter(Mandatory)][string]$File)
    $target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../target')) + '\'
    $path = [IO.Path]::GetFullPath($File)
    if (-not $path.StartsWith($target,[StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetExtension($path) -ine '.exe' -or -not [IO.File]::Exists($path) -or
        ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Supply the native test executable from the workspace target directory.'
    }
    # Catch accidental production or stale builds before opening the clipboard.
    # The separate runtime checks still require this run's mapping and owner.
    $token = 'LexiftNext.Clipboard.Handoff.v2.'
    $stream = [IO.File]::OpenRead($path)
    try {
        $buffer = [byte[]]::new(65536)
        $tail = ''
        while (($n = $stream.Read($buffer,0,$buffer.Length)) -gt 0) {
            $probe = $tail + [Text.Encoding]::ASCII.GetString($buffer,0,$n)
            if ($probe.Contains($token,[StringComparison]::Ordinal)) { return }
            $tail = $probe.Substring([Math]::Max(0,$probe.Length - $token.Length))
        }
        throw 'The test executable does not match the guarded handoff protocol.'
    } finally { $stream.Dispose() }
}

function Get-LexiftLiveController {
    $workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
    $destination = Join-Path $workspace 'target/platform-check'
    $flags = @('test','--locked','--offline','--release','-p','lexift-platform',
        '--features','native-tests','--lib','--target-dir',$destination,
        '--no-run','--message-format=json')
    Push-Location -LiteralPath $workspace
    try {
        $artifacts = @(cargo @flags 2>$null | ForEach-Object {
            $entry = $_ | ConvertFrom-Json -Depth 64
            if ($entry.reason -eq 'compiler-artifact' -and $entry.target.name -eq 'lexift_platform' -and
                $entry.profile.test -and $entry.executable) { [string]$entry.executable }
        })
        if ($LASTEXITCODE -ne 0 -or $artifacts.Count -ne 1) { throw 'Guard build failed.' }
        $controller = [IO.Path]::GetFullPath($artifacts[0])
        if (-not $controller.StartsWith($destination + '\', [StringComparison]::OrdinalIgnoreCase) -or
            -not [IO.File]::Exists($controller)) { throw 'Unverified controller artifact.' }
        return $controller
    } finally {
        Pop-Location
    }
}

function Get-LexiftLiveState {
    param([Parameter(Mandatory)]$Guard)
    $entry = Get-Variable -Name LexiftLiveState -Scope Script -ErrorAction SilentlyContinue
    if ($null -eq $entry -or $null -eq $entry.Value -or
        -not [object]::ReferenceEquals($Guard,$entry.Value.Token)) { throw 'No matching Live session.' }
    return $entry.Value
}

function Set-LexiftLiveEnvironment {
    param([Parameter(Mandatory)]$Guard,[Parameter(Mandatory)][Diagnostics.ProcessStartInfo]$Info)
    $session = Get-LexiftLiveState $Guard
    if (-not $session.Ready -or $session.Terminal -or $Info.UseShellExecute) { throw 'Inactive Live session.' }
    [void]$Info.Environment.Remove('LEXIFT_CLIPBOARD_GUARD')
    $Info.Environment['LEXIFT_TEST_CLIPBOARD_NONCE'] = $session.Nonce
}

function Read-LexiftLiveStatus {
    param($Session,[ValidateSet('ready','ok','final')]$Expected)
    # Ignore test-harness chatter. Never forward child stdout, stderr or input
    # to the console, the evidence directory or an exception.
    for ($i=0; $i -lt 48; $i++) {
        if ($null -eq $Session.Pending) { $Session.Pending = $Session.Child.StandardOutput.ReadLineAsync() }
        if (-not $Session.Pending.Wait(30000)) { throw 'Timed out awaiting the clipboard guard.' }
        $line = $Session.Pending.GetAwaiter().GetResult()
        $Session.Pending = $null
        if ($null -eq $line) { throw 'Clipboard guard ended before acknowledgement.' }
        if ($line -cnotmatch 'LEXIFT-GUARD (blocked|backed-up|tested|ready|ok|final|failed|scenario) ([a-zA-Z-]+) ([0-9]{1,10})$') { continue }
        $kind, $tag, $count = $Matches[1], $Matches[2], [uint32]$Matches[3]
        switch -CaseSensitive ($kind) {
            'backed-up' {
                if ($Expected -ne 'ready' -or $tag -ne 'formats' -or $null -ne $Session.Report.formats) {
                    throw 'Unexpected backup acknowledgement.'
                }
                $Session.Report.formats = $count
                $Session.Report.recovery = 'pending'
            }
            'tested' {
                $expectedTests = [ordered]@{'rich-restore'=1; 'opaque-rejected'=1; 'competing-owner'=1;
                    'image-restored'=1; 'conditional-unicode'=3}
                $n = $Session.Report.tested.Count
                if ($Expected -ne 'ready' -or $n -ge $expectedTests.Count -or
                    $tag -cne @($expectedTests.Keys)[$n] -or $count -ne $expectedTests[$tag]) {
                    throw 'Unexpected native self-test acknowledgement.'
                }
                $Session.Report.tested[$tag] = $count
            }
            { $_ -in @('ready','ok') } {
                if ($Expected -cne $kind -or $tag -cne 'verified' -or $count -eq 0 -or
                    $null -eq $Session.Report.formats -or $Session.Report.tested.Count -ne 5) {
                    throw 'Incomplete live-test handshake.'
                }
                $Session.Ready = $true
                return $count
            }
            'final' {
                $Session.Terminal = $true
                if ($tag -ceq 'untouched') {
                    $Session.Report.recovery = 'untouched'
                    throw 'Clipboard guard stopped before publishing samples.'
                }
                if ($tag -cne 'restored' -or $null -eq $Session.Report.formats -or $count -ne $Session.Report.formats) {
                    throw 'Missing complete restoration acknowledgement.'
                }
                $Session.Report.recovery = 'restored'
                if ($Expected -ne 'final') { throw 'The native scenario failed before its expected acknowledgement.' }
                return
            }
            { $_ -in @('blocked','failed','scenario') } {
                if ($tag -cnotin @('Busy','Changed','Unsupported','TooLarge','Invalid','Sensitive','Unavailable',
                    'WriteFailed','RestoreFailed','preserved-newer','restore-failed','verification-failed')) {
                    $tag = 'unknown'
                }
                $Session.Report.failure = $tag
                if ($kind -eq 'scenario') { continue }
                $Session.Terminal = $true
                $Session.Report.recovery = if ($kind -eq 'blocked') { 'untouched' } else { $tag }
                throw 'Clipboard guard declined the scenario.'
            }
        }
    }
    throw 'Clipboard guard protocol limit exceeded.'
}

function Invoke-LexiftClipboardStep {
    param([Parameter(Mandatory)]$Guard,[Parameter(Mandatory)][string]$Command)
    $session = Get-LexiftLiveState $Guard
    if (-not $session.Ready -or $session.Terminal -or $session.Finishing -or
        $Command -cnotmatch '\A(?:(?:seed|verify) (?:text|image)|arm-copy [1-9][0-9]{0,9} -?[1-9][0-9]{0,18} [1-9][0-9]{0,9}|verify-restored|arm-write [1-9][0-9]{0,9} (?:text|trim|selection)|verify-write (?:text|trim|selection)|release-app [1-9][0-9]{0,9})\z') {
        throw 'Command refused outside the live-test protocol.'
    }
    $label = $Command -creplace ' -?[0-9]+',''
    $session.Report.stage = $label
    $session.Child.StandardInput.WriteLine($Command)
    $stamp = Read-LexiftLiveStatus $session ok
    $session.Report.completed.Add($label)
    return [uint32]$stamp
}

function Stop-LexiftLiveClipboard {
    param([Parameter(Mandatory)]$Guard)
    $session = Get-LexiftLiveState $Guard
    if ($session.Finishing) { return }
    $session.Finishing = $true
    try {
        if (-not $session.Terminal) {
            try { $session.Child.StandardInput.WriteLine('finish') }
            catch { $session.Child.StandardInput.Close() }
            Read-LexiftLiveStatus $session final
        }
    } finally {
        # EOF gives the guardian a second way to reach the same finalizer.
        # Never kill the process holding the only trusted original.
        try { $session.Child.StandardInput.Close() } catch {}
        if (-not $session.Child.WaitForExit(30000)) { throw 'No guardian exit confirmation.' }
        $session.Report.exited = $true
        $session.Report.clean_exit = $session.Child.ExitCode -eq 0
    }
    if (-not $session.Report.clean_exit -or $session.Report.recovery -ne 'restored') {
        throw 'Live session did not finish successfully.'
    }
}

function Invoke-LexiftLiveClipboard {
    [CmdletBinding()]
    param([Parameter(Mandatory)][scriptblock]$Action)
    if (-not $IsWindows) { throw 'Live clipboard tests require Windows.' }
    if (Get-Variable -Name LexiftLiveState -Scope Script -ErrorAction SilentlyContinue) {
        throw 'The live-test wrapper is single use.'
    }
    $controller = Get-LexiftLiveController
    $stamp = [DateTime]::UtcNow.ToString("yyyyMMdd'T'HHmmss.fffffff'Z'")
    $relative = "target/m6/clipboard-live-$stamp"
    $outputDir = Join-Path ([IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))) $relative
    New-Item -ItemType Directory -Path $outputDir -ErrorAction Stop | Out-Null
    Write-Host "Evidence $relative"
    $child = [Diagnostics.Process]::new()
    $script:LexiftLiveState = $session = @{
        Token=[object]::new(); Nonce=[guid]::NewGuid().ToString('N'); Child=$child
        Ready=$false; Terminal=$false; Finishing=$false; Pending=$null
        Report=[ordered]@{
            status='failed'; stage='preflight'; formats=$null; recovery='unconfirmed'
            tested=[ordered]@{}; completed=[Collections.Generic.List[string]]::new()
            failure=$null; exited=$false; clean_exit=$false
        }
    }
    $started = $false
    try {
        $info = $child.StartInfo
        $info.FileName = $controller
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
        $info.RedirectStandardInput = $true
        $info.RedirectStandardOutput = $true
        $info.RedirectStandardError = $true
        $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
        $info.Environment['LEXIFT_TEST_CLIPBOARD_NONCE'] = $session.Nonce
        $info.Environment['LEXIFT_CLIPBOARD_GUARD'] = 'single-live-session'
        foreach ($item in @('clipboard::windows::live::guardian::authorized_live',
            '--ignored','--exact','--test-threads=1','--nocapture')) { $info.ArgumentList.Add($item) }
        $started = $child.Start()
        if (-not $started) { throw 'Clipboard guard failed to start.' }
        [void]$child.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $child.StandardInput.AutoFlush = $true
        $child.StandardInput.WriteLine('begin')
        [void](Read-LexiftLiveStatus $session ready)
        $session.Report.stage = 'panel'
        & $Action $session.Token
        if ($session.Finishing) { throw 'Scenario terminated by the test fixture.' }
        Stop-LexiftLiveClipboard $session.Token
        $session.Report.stage = 'complete'
        $session.Report.status = 'passed'
    } catch {
        if ($started -and -not $session.Finishing) {
            try { Stop-LexiftLiveClipboard $session.Token } catch {}
        }
        $failure = $session.Report.failure
        $recovery = $session.Report.recovery
        throw "Live clipboard scenario failed. Recovery $recovery. Reason $failure. Inspect the stage-only report."
    } finally {
        if ($started -and -not $session.Finishing) {
            try { Stop-LexiftLiveClipboard $session.Token } catch {}
        }
        $session.Nonce = $null
        $script:LexiftLiveState = $null
        $child.Dispose()
        $session.Report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $outputDir 'result.json')
    }
    Write-Host 'Live clipboard checks and verified recovery passed.'
}
