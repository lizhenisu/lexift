#Requires -Version 7.4
# Deterministic in-memory protocol checks only. Never create a process.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'live.ps1')

function New-ProtocolFixture {
    param([string[]]$Lines)
    $bytes = [Text.Encoding]::UTF8.GetBytes($Lines -join [Environment]::NewLine)
    $reader = [IO.StreamReader]::new([IO.MemoryStream]::new($bytes))
    $script:LexiftLiveState = @{
        Token=[object]::new(); Nonce=[guid]::NewGuid().ToString('N'); Ready=$false
        Child=@{ StandardOutput=$reader; StandardInput=[IO.StringWriter]::new() }
        Terminal=$false; Finishing=$false; Pending=$null
        Report=[ordered]@{
            formats=$null; recovery='unconfirmed'; tested=[ordered]@{}; stage='preflight'
            completed=[Collections.Generic.List[string]]::new(); failure=$null
        }
    }
    return $script:LexiftLiveState
}

function Assert-ProtocolRefused {
    param([scriptblock]$Action)
    $failed = $false
    try { [void](& $Action) } catch { $failed = $true }
    if (-not $failed) { throw 'Unexpected protocol acceptance.' }
}

$handshake = @(
    'running 1 test',
    'test clipboard::windows::live::guardian::authorized_live ... LEXIFT-GUARD backed-up formats 3',
    'LEXIFT-GUARD tested rich-restore 1',
    'LEXIFT-GUARD tested opaque-rejected 1',
    'LEXIFT-GUARD tested competing-owner 1',
    'LEXIFT-GUARD tested image-restored 1',
    'LEXIFT-GUARD tested conditional-unicode 3',
    'LEXIFT-GUARD ready verified 4294967281'
)
$fixture = New-ProtocolFixture ($handshake + @('LEXIFT-GUARD ok verified 4294967282','LEXIFT-GUARD final restored 3'))
$guard = $fixture.Token
$info = [Diagnostics.ProcessStartInfo]::new()
$info.UseShellExecute = $false
$info.Environment['LEXIFT_CLIPBOARD_GUARD'] = 'not-delegated'
Assert-ProtocolRefused { Set-LexiftLiveEnvironment $guard $info }
if ((Read-LexiftLiveStatus $fixture ready) -ne 4294967281) { throw 'Wrong initial stamp.' }
Assert-ProtocolRefused { Set-LexiftLiveEnvironment ([object]::new()) $info }
Set-LexiftLiveEnvironment $guard $info
if ($info.Environment.ContainsKey('LEXIFT_CLIPBOARD_GUARD') -or
    $info.Environment['LEXIFT_TEST_CLIPBOARD_NONCE'] -cne $fixture.Nonce) { throw 'Wrong capability scope.' }
Assert-ProtocolRefused { Invoke-LexiftClipboardStep $guard ('seed text' + [Environment]::NewLine) }
Assert-ProtocolRefused { Invoke-LexiftClipboardStep $guard 'arm-copy 0 20 50' }
$stamp = Invoke-LexiftClipboardStep $guard 'arm-copy 20 23456 50'
if ($stamp -ne 4294967282 -or $fixture.Report.completed[0] -ne 'arm-copy') { throw 'Wrong command acknowledgement.' }
Read-LexiftLiveStatus $fixture final
if ($fixture.Report.recovery -cne 'restored' -or ($fixture.Report | ConvertTo-Json) -match '23456|4294967') {
    throw 'Unsanitized stage report or missing restoration.'
}
Assert-ProtocolRefused { Invoke-LexiftClipboardStep $guard 'verify-restored' }
$fixture = New-ProtocolFixture @('LEXIFT-GUARD blocked Unsupported 0')
Assert-ProtocolRefused { Read-LexiftLiveStatus $fixture ready }
if (-not $fixture.Terminal -or $fixture.Report.recovery -ne 'untouched') { throw 'Blocked result lost.' }
$fixture = New-ProtocolFixture @('LEXIFT-GUARD failed preserved-newer 0')
Assert-ProtocolRefused { Read-LexiftLiveStatus $fixture final }
if ($fixture.Report.recovery -ne 'preserved-newer') { throw 'Competing writer not preserved.' }
$fixture = New-ProtocolFixture ($handshake + @('LEXIFT-GUARD scenario Invalid 0','LEXIFT-GUARD final restored 3'))
[void](Read-LexiftLiveStatus $fixture ready)
Assert-ProtocolRefused { Read-LexiftLiveStatus $fixture ok }
if ($fixture.Report.recovery -ne 'restored' -or $fixture.Report.failure -ne 'Invalid') {
    throw 'Scenario failure confused with recovery failure.'
}
$fixture = New-ProtocolFixture ($handshake + @('LEXIFT-GUARD final restored 2'))
[void](Read-LexiftLiveStatus $fixture ready)
Assert-ProtocolRefused { Read-LexiftLiveStatus $fixture final }
if ($fixture.Report.recovery -eq 'restored') { throw 'Wrong count accepted.' }
$fixture = New-ProtocolFixture @('LEXIFT-GUARD ready verified 23')
Assert-ProtocolRefused { Read-LexiftLiveStatus $fixture ready }
if ($fixture.Ready) { throw 'Unverified session accepted.' }
Write-Output 'In-memory guard protocol passed.'
