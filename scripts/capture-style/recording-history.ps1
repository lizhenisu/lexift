#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Installation

. (Join-Path $PSScriptRoot 'empty-history.ps1')
if (-not ('Lexift.Installation.Native' -as [type])) {
    Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')
}
$script:recordHistoryHost=$null

function Test-HistoryAfterRecording([ValidateSet('before','after')][string]$Phase) {
    $script:stage="recording-history-$Phase"
    if (!$HistoryProof -or $identity -cnotmatch '^[a-f0-9]{32}$' -or $app.HasExited -or
        $directory -cne (Join-Path $root "target/m3/profiles/$identity") -or
        $exports -cne (Join-Path $root "target/m15/dialog/$identity")) {
        throw 'invalid recording history scope'
    }
    if ($app.MainModule.FileName -ine $executable) {throw 'host module mismatch'}
    if ([Lexift.Installation.Native]::Hash($executable) -cne $executableHash){throw 'host digest mismatch'}
    $ready=Join-Path $directory 'ready'
    $folderKey=[Lexift.Installation.Native]::Inspect($directory,$true)
    $ownerKey=[Lexift.Installation.Native]::Inspect($ready,$false)
    $destinationKey=[Lexift.Installation.Native]::Inspect($exports,$true)
    if (!$folderKey -or !$ownerKey -or !$destinationKey -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture')) -or
        [IO.File]::ReadAllText($ready) -cne [string]$app.Id) {throw 'unknown history owner'}
    $output=Join-Path $exports 'Lexift Next.mp4'
    $count=[IO.Directory]::GetFileSystemEntries($exports).Count
    $digest=$null
    if ($Phase -ceq 'before') {
        if ($null -ne $recordHistoryHost -or $count -ne 0){throw 'expected a fresh recording'}
        $script:recordHistoryHost=@{instance=$app;root=$folderKey;ready=$ownerKey;destination=$destinationKey}
    } else {
        if ($null -eq $recordHistoryHost -or
            ![object]::ReferenceEquals($recordHistoryHost.instance,$app) -or
            $folderKey -cne $recordHistoryHost.root -or $ownerKey -cne $recordHistoryHost.ready -or
            $destinationKey -cne $recordHistoryHost.destination -or $count -ne 1 -or
            [Desktop]::Find($app.Id,$previewTitle) -ne [IntPtr]::Zero){
            throw 'different session or no committed recording'
        }
        $digest=[Lexift.Installation.Native]::Hash($output)
        if (![IO.FileInfo]::new($output).Length){throw 'empty recording'}
    }
    Confirm-EmptyImageHistory $Dpi
    if ($app.HasExited -or [Lexift.Installation.Native]::Inspect($directory,$true) -cne $folderKey -or
        [Lexift.Installation.Native]::Inspect($ready,$false) -cne $ownerKey -or
        [Lexift.Installation.Native]::Inspect($exports,$true) -cne $destinationKey -or
        [IO.Directory]::GetFileSystemEntries($exports).Count -ne $count -or
        ($digest -and [Lexift.Installation.Native]::Hash($output) -cne $digest)){
        throw 'history check changed the recording'
    }
    Write-Record 'history.jsonl' @{step=$Phase;observations=4;origins=0;files=$count
        same_host=$true;retired=$true;sha256=$digest;clipboard=$false}
}
