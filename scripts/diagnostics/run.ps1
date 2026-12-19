#Requires -Version 7.4
using namespace Lexift.Appearance
using namespace Lexift.Background
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Binary,[Parameter(Mandatory)][string]$Sha256,[switch]$Check)
. (Join-Path $PSScriptRoot '../preferences/bootstrap.ps1')

$workspace=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$program=[IO.Path]::GetFullPath($Binary,$workspace)
$rootPrefix=Join-Path $workspace 'target/'
if(!$program.StartsWith($rootPrefix,[StringComparison]::OrdinalIgnoreCase) -or
   ![IO.File]::Exists($program) -or [IO.Path]::GetExtension($program) -ine '.exe' -or
   (Get-FileHash -LiteralPath $program).Hash -cne $Sha256){throw 'unexpected fixture binary'}
if($Check){Write-Host 'Checked diagnostic host and dependencies';return}

function Confirm-LocalProfile {
    if($identity -cnotmatch '^diags-[a-f0-9]{32}$' -or $directory -cne (Join-Path $workspace "target/m3/profiles/$identity")){
        throw 'unexpected profile'
    }
    $folder=[IO.DirectoryInfo]::new($directory)
    while($folder.FullName -ne $workspace) {
        if(!$folder.Exists -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'profile identity changed'}
        $folder=$folder.Parent
    }
}
function Test-DiagnosticRows([string]$Expected) {
    Confirm-LocalProfile
    $lines=[Collections.Generic.List[string]]::new()
    $files=@(Get-ChildItem -LiteralPath $directory -File -Force -Filter '*.log')
    if($files.Count -gt 5){throw 'unexpected extra diagnostics'}
    if(@(Get-ChildItem -LiteralPath $directory -File -Force -Filter '.lexift-next-*.part').Count){throw 'temporary record leaked'}
    $records=foreach($f in $files){
        if($f.Name -cnotmatch '^diagnostics-([0-4])\.log$' -or $f.Length -gt 16384 -or
            ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'unexpected record file'}
        $slot=[int]$Matches[1]
        $text=[IO.File]::ReadAllText($f.FullName,[Text.UTF8Encoding]::new($false,$true))
        $rows=$text.Split([char]10)
        if($rows.Count -lt 3 -or $rows.Count -gt 258 -or $rows[-1] -cne '' -or
            $rows[0] -cnotmatch '^LexiftNext/v1 day=([0-9]{1,10})$'){throw 'invalid record header'}
        $day=[uint32]$Matches[1]
        if($day%5 -ne $slot){throw 'wrong rotation slot'}
        for($i=1;$i -lt $rows.Count-1;$i++){
            $line=$rows[$i]
            if($line -cnotmatch '^([0-9]{1,10}) (startup|shell|preferences|dispatch|panic|exit) ([0-9]{1,10}) ([0-9]{1,10}) ([0-9]{1,10})$'){
                throw 'untyped data in diagnostic'
            }
            [pscustomobject]@{day=$day;index=$i;kind=$Matches[2];failures=[uint32]$Matches[4];skipped=[uint32]$Matches[5]}
        }
    }
    $ordered=@($records|Where-Object { $null -ne $_ }|Sort-Object day,index)
    foreach($record in $ordered){$lines.Add($record.kind)}
    if(($lines -join ',') -cne $Expected){throw 'unexpected diagnostic sequence'}
    if($Expected -and ($ordered[-1].failures -ne 1 -or $ordered[-1].skipped -ne 0)){throw 'diagnostic count mismatch'}
    Write-Record 'checks.jsonl' @{test=$stage;slots=$files.Count;events=$lines.ToArray()}
}
function Invoke-HostRecovery {
    Start-Background -NoHost -Language en
    $w=Wait-Window $settingsTitle
    [void](Wait-Controls $w @('shortcut-error','tray-error','shortcut-quit','shortcut-retry'))
    Wait-KeyState 32 $true
    Invoke-Control $w 'shortcut-retry'
    Wait-Absent $w @('shortcut-error','tray-error','shortcut-quit','shortcut-retry')
    Wait-KeyState 32 $false
    $panel=Open-HotPanel 32 $w
    Send-Key $panel 27
    Wait-Window 'Lexift Next' -Closed
    if ((Wait-Window $settingsTitle) -ne $w){throw 'settings window changed during recovery'}
    Close-PreferenceProcess $w
}
function New-DiagnosticProfile {
    if(Test-Path -LiteralPath $directory){throw 'profile collision'}
    New-Item -ItemType Directory -Path $directory |Out-Null
    Confirm-LocalProfile
    [IO.File]::WriteAllText($configuration,@"
version = 1
language = "en"
theme = "light"
accent = "lavender"
hotkey = "Alt+Space"
first_tip_shown = true
show_recent = true
recent_limit = 5
"@)
}
Invoke-PreferenceSuite 'diags' $program {
    $script:stage='normal'
    New-DiagnosticProfile
    Start-PreferenceProcess -Language en -Background
    Close-PreferenceProcess
    Test-DiagnosticRows ''

    $script:stage='shell'
    Invoke-HostRecovery
    Test-DiagnosticRows 'shell,exit'

    $script:stage='foreign'
    foreach($lock in $false,$true){
        $script:stage=if($lock){'locked'}else{'foreign'}
        Set-TestProfile 'diags'
        New-DiagnosticProfile
        $other=[Text.Encoding]::UTF8.GetBytes('Reserved for the synthetic fixture')
        $leases=[Collections.Generic.List[IO.FileStream]]::new()
        try{
            foreach($slot in 0..4){
                $file=Join-Path $directory "diagnostics-$slot.log"
                $stream=[IO.File]::Open($file,'CreateNew','Write','None')
                $leases.Add($stream)
                $stream.Write($other)
                $stream.Flush()
                if(!$lock){$stream.Dispose()}
            }
            Invoke-HostRecovery
        }finally{foreach($lease in $leases){$lease.Dispose()}}
        Confirm-LocalProfile
        foreach($slot in 0..4){
            $file=Join-Path $directory "diagnostics-$slot.log"
            if([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint){throw 'profile record replaced'}
            if(![Linq.Enumerable]::SequenceEqual([IO.File]::ReadAllBytes($file),$other)){throw 'changed an unrelated file'}
        }
        if(@(Get-ChildItem -LiteralPath $directory -File -Force -Filter '.lexift-next-*.part').Count){throw 'staging file left behind'}
        Write-Record 'checks.jsonl' @{test=$stage;retained=5;recovered=$true}
    }
}
