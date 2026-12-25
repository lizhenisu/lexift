#Requires -Version 7.4
# A terminal profile with a fixed local document. Never start an interactive
# shell, evaluate input, access the clipboard or print machine details.
[CmdletBinding()]
param([Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{32}\z')][string]$Id)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$ready=$null
$stop=$null
try {
    $ready=[Threading.EventWaitHandle]::OpenExisting("Local\LexiftTerminalReady-$Id")
    $stop=[Threading.EventWaitHandle]::OpenExisting("Local\LexiftTerminalStop-$Id")
    [Console]::Write('LexiftTerminal314')
    [Console]::Out.Flush()
    [void]$ready.Set()
    if (!$stop.WaitOne(45000)) { exit 2 }
} catch {
    exit 1
} finally {
    if ($ready) { $ready.Dispose() }
    if ($stop) { $stop.Dispose() }
}
