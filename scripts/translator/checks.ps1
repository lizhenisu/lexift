using namespace Lexift.Appearance
using namespace Lexift.Background
using namespace System.Windows.Automation

function Get-TextDigest([string]$Value) {
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Value)))
}

function Read-PeerLedger([string]$Path) {
    # The loopback peer can hold its append handle while a response is
    # pending. Share that writer and count only complete newline records.
    $file=[IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
    try {
        $length=$file.Length
        if ($length -gt 1MB) {throw 'unexpectedly large test ledger'}
        $data=[byte[]]::new([int]$length)
        $file.ReadExactly($data,0,$data.Length)
        $end=[Array]::LastIndexOf($data,[byte]10)
        if ($end -lt 0) {return ,([string[]]@())}
        $raw=[Text.UTF8Encoding]::new($false,$true).GetString($data,0,$end)
        return ,([string[]]($raw.TrimEnd([char]13) -split '\r?\n'))
    } finally {$file.Dispose()}
}

function Get-RequestCount {
    if (-not [IO.File]::Exists($requests)) { return 0 }
    return (Read-PeerLedger $requests).Length
}

function Assert-Request {
    param([int]$Count,[string]$InputText,[int]$Status=200,[string]$Target='ZH-HANS',[string]$From='AUTO')
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ((Get-RequestCount) -lt $Count -and $timer.ElapsedMilliseconds -lt 2500) {
        [Threading.Thread]::Sleep(12)
    }
    if ((Get-RequestCount) -ne $Count) { throw 'wrong number of requests' }
    $row = (Read-PeerLedger $requests)[-1] | ConvertFrom-Json
    if ($row.input -ne (Get-TextDigest $InputText) -or $row.status -ne $Status -or $row.source -ne $From -or $row.target -ne $Target) {
        throw 'request identity differs'
    }
    Write-Record 'checks.jsonl' @{stage=$stage; count=$Count; source=$From; target=$Target; code=$Status; input_match=$true}
}

function Start-TranslatorTest {
    param([string]$Name, [string]$Entry, [int]$External=0, [switch]$NoKey)
    $script:stage = "$tag-$Name-start"
    if ($null -ne $app -or -not [Lexift.Background.Source]::Free(1,32) -or (Get-FileHash -LiteralPath $executable).Hash -ne $digest) { throw 'launch guard' }
    Set-TestProfile "$Name$locale$scale"
    if (Test-Path -LiteralPath $directory) {throw 'new profile required'}
    New-Item -ItemType Directory -Path $directory | Out-Null
    $language = if ($locale -eq 'zh') {'zh-CN'} else {'en'}
    [IO.File]::WriteAllText($configuration, @"
version = 1
language = "$language"
theme = "$theme"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
    $options = @($Entry,"--$locale")
    if (-not $NoKey) { $options += @('--test-translation-port',[string]$port) }
    if ($External -ne 0) { $options += @('--test-selection-source',[string]$External) }
    Set-TestFocus
    [Desktop]::Move(($origin.Work.Left+45),($origin.Work.Top+45))
    $script:app = New-Launch $options
    $ready = Join-Path $directory 'ready'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (-not [IO.File]::Exists($ready) -or [IO.File]::ReadAllText($ready) -cne [string]$app.Id) {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6500) {throw 'isolated process not ready'}
        [Threading.Thread]::Sleep(20)
    }
    Wait-KeyState 32 $false
}

function Wait-Translator {
    param([switch]$Passive,[IntPtr]$Except=[IntPtr]::Zero)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) {throw 'translator exited'}
        $w = [Desktop]::FindExcept($app.Id,$title,$Except)
        if ($w -ne [IntPtr]::Zero -and $w -ne $Except -and ($Passive -or [Desktop]::GetForegroundWindow() -eq $w)) {
            Wait-Controls $w @('translator-pin','translator-close','translation-from','translation-into','translate-submit','copy-source','copy-output') | Out-Null
            $bounds = [Desktop]::Client($app.Id,$w)
            if ([Desktop]::GetDpiForWindow($w) -ne $scale -or -not $origin.Work.Contains($bounds)) {throw 'invalid translator bounds'}
            return $w
        }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 4800)
    throw 'translator never became ready'
}

function Wait-TranslationResult {
    param([IntPtr]$Window, [switch]$Empty)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $Window @('copy-output','translate-submit')
        if ($tree['copy-output'].enabled -eq (-not $Empty) -and -not $tree.ContainsKey('translation-pending') -and -not $tree.ContainsKey('translation-error')) {return}
        [Threading.Thread]::Sleep(20)
    } while ($timer.ElapsedMilliseconds -lt 4500)
    throw 'translation not in expected state'
}

function Assert-TranslationCopy {
    param([IntPtr]$Window, [ValidateSet('source','output')][string]$Side, [string]$Expected)
    $dest = Join-Path $directory 'translation-copy.sha256'
    if ([IO.File]::Exists($dest)) { [IO.File]::Delete($dest) }
    Invoke-Control $Window "copy-$Side"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ($timer.ElapsedMilliseconds -lt 2800) {
        try { $actual = if ([IO.File]::Exists($dest)) { [IO.File]::ReadAllText($dest) } else { '' } }
        catch [IO.IOException] { $actual = '' }
        if ($actual -eq (Get-TextDigest $Expected)) {
            Write-Record 'checks.jsonl' @{stage=$stage; copy=$Side; digest_match=$true; real_clipboard=$false}
            return
        }
        [Threading.Thread]::Sleep(20)
    }
    throw 'copy does not match complete text'
}

function Set-TranslationInput {
    param([IntPtr]$Window, [string]$Sample)
    Invoke-Control $Window 'translation-input'
    Send-Key $Window 65 17
    [Desktop]::Unicode($app.Id,$Window,$Sample)
    [Threading.Thread]::Sleep(90)
}

function Save-Translation {
    param([IntPtr]$Window, [string]$Name)
    [Threading.Thread]::Sleep(185)
    if ([IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) { throw 'unverified translation' }
    Save-Client $Window "$tag-$Name" | Out-Null
    $bounds = [Desktop]::Client($app.Id,$Window)
    Write-Record 'checks.jsonl' @{stage=$stage; capture=$Name; dpi=$scale; width=$bounds.Width; height=$bounds.Height}
}
