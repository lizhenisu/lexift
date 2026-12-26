#Requires -Version 7.4
<#
.SYNOPSIS
    Run a specifically authorized online translation sample. No credentials
    are accepted as parameters. Use a separate manual entry directory.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$TestExecutable,
    [Parameter(Mandatory)][ValidatePattern('^[A-F0-9]{64}$')][string]$TestSha256,
    [Parameter(Mandatory)][ValidatePattern('^[A-F0-9]{64}$')][string]$EntrySha256,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$Session,
    [Parameter(Mandatory)][ValidateSet('DeepLAuto','DeepLPro','DeepLFree','DeepSeekFlash')][string]$Service,
    [Parameter(Mandatory)][ValidateRange(1,2)][int]$Translations,
    [ValidateRange(0,2)][int]$ModelLists=0,
    [ValidateRange(0,200)][int]$SourceCharacters=0,
    [ValidateRange(0,256)][int]$OutputTokens=0,
    [switch]$Authorized
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
if (!$IsWindows -or ![Environment]::Is64BitProcess -or !$Authorized) { throw 'Requires permission for a Windows online test' }
if ($Service -ceq 'DeepSeekFlash') {
    if ($ModelLists -ne $Translations -or $SourceCharacters -or !$OutputTokens) {throw 'Set the DeepSeek discovery and generation limits'}
} elseif ($Service -cnotmatch '^DeepL(Auto|Pro|Free)$' -or $ModelLists -or $OutputTokens -or !$SourceCharacters) {
    throw 'Specify DeepL and its source character limit'
}
$root=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$sessionRoot=Join-Path $root "target/translation-keys/$Session"
$test=[IO.Path]::GetFullPath($TestExecutable,$root)
$relative=[IO.Path]::GetRelativePath($root,$test).Replace([char]92,[char]47)
if ($relative -cnotmatch '^target/(?:build-only-next/release/build/lexift-translation/[0-9a-f]{16}/out|release/deps)/lexift_translation-[0-9a-f]{16}\.exe$'){
    throw 'Unexpected verification program'
}
function Confirm-VerifiedInput([string]$Name,[string]$Digest) {
    $file=Get-Item -LiteralPath $Name
    $dir=$file.Directory
    while($dir.FullName -ine $root){
        if(!$dir.FullName.StartsWith($root+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase) -or
           $dir.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Linked or external input'}
        $dir=$dir.Parent
    }
    if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        (Get-FileHash -LiteralPath $Name).Hash -cne $Digest) {throw 'Unexpected executable'}
}
foreach($provider in 'DeepL','DeepSeek'){
    Confirm-VerifiedInput (Join-Path $sessionRoot "Lexift-Next-$provider.exe") $EntrySha256
}
$lock=[IO.File]::Open($test,'Open','Read','Read')
try {
    Confirm-VerifiedInput $test $TestSha256
    if ($Session -cnotmatch '^[a-f0-9]{32}$') {throw 'Invalid test scope'}
    $start=[Diagnostics.ProcessStartInfo]::new($test)
    $start.CreateNoWindow=$true
    $start.WindowStyle='Hidden'
    $start.UseShellExecute=$false
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    $start.WorkingDirectory=$sessionRoot
    $start.Environment.Clear()
    $start.Environment['SystemRoot']=$env:SystemRoot
    $start.Environment['WINDIR']=$env:WINDIR
    $start.Environment['PATH']=[Environment]::SystemDirectory
    $start.Environment['LEXIFT_TEST_APPROVED_TRANSLATION']="$Service $Translations $ModelLists $SourceCharacters $OutputTokens"
    foreach($arg in '--exact','client::allowance::approved_online_translation','--ignored','--nocapture','--test-threads=1'){
        $start.ArgumentList.Add($arg)
    }
    $process=[Diagnostics.Process]::Start($start)
    try {
        $output=$process.StandardOutput.ReadToEndAsync()
        $errors=$process.StandardError.ReadToEndAsync()
        if(!$process.WaitForExit(280000)){
            $process.Kill()
            $process.WaitForExit()
            throw 'Acceptance process timed out'
        }
        $lines=$output.GetAwaiter().GetResult() -split '\r?\n'
        $results=0
        foreach ($line in $lines) {
            if ($line -cmatch '^(?:test client::allowance::approved_online_translation \.\.\. )?(Sample [12] calls [0-2] lists [0-2] scalars \d{1,3} progress \d+ ms \d+)$') {
                Write-Output $Matches[1]
            }
            if ($line -cmatch '^Format and anchors (passed|failed)$') {
                Write-Output $line
                if ($Matches[1] -ceq 'passed') { $results++ }
            }
        }
        if ($errors.GetAwaiter().GetResult() -cmatch 'Translation verification stopped: ([A-Za-z]{1,32})\b'){
            Write-Output ("Reason "+$Matches[1])
        }
        if ($process.ExitCode -ne 0 -or $results -ne $Translations -or
            !($lines -cmatch '^test result: ok\. 1 passed; 0 failed; 0 ignored;')){
            throw 'Incomplete verification. No automatic retry.'
        }
    } finally {$process.Dispose()}
} finally {$lock.Dispose()}
