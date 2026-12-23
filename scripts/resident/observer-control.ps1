#Requires -Version 7.4
# This script is independent of run.ps1. No desktop or Lexift fixture is loaded.
using namespace Lexift.ObserverControl
using namespace System.Windows.Automation

[CmdletBinding()]
param(
    [switch]$Run,
    [switch]$Check,
    [ValidateSet('All','NoUia','Loaded','FromHandle','FindSelf','ReuseSelf','FindChild','ReuseChild')]
    [string]$Mode='All',
    [ValidateSet('MTA','STA')][string]$Apartment='MTA',
    [ValidateSet('Edit','Pane')][string]$ExpectedControl='Edit',
    [ValidateRange(10,2000)][int]$Rounds=400,
    [ValidateRange(1,100)][int]$Warmup=12,
    [ValidateRange(5,200)][int]$Batch=50,
    [ValidateRange(0,15000)][int]$SettleMs=1200,
    [switch]$CollectObserver,
    [ValidateSet('Suite','Observer','Source')][string]$Role='Suite'
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$modes=@('NoUia','Loaded','FromHandle','FindSelf','ReuseSelf','FindChild','ReuseChild')
$Apartment=$Apartment.ToUpperInvariant()
if ($Mode -ne 'All'){$Mode=$modes | Where-Object {$_ -eq $Mode}}
$counterNames=@('handles','gdi','user','private_bytes','working_bytes','managed_bytes','major_collections')
$sourceFile=Join-Path $PSScriptRoot 'ObserverControl.cs'
$scriptFile=Join-Path $PSScriptRoot 'observer-control.ps1'
$reuse=$Mode -in 'ReuseSelf','ReuseChild'

function Convert-OwnCounters([long[]]$Values) {
    if ($Values.Length -ne 7 -or $Values[0] -le 0){throw 'invalid counters'}
    $row=[ordered]@{}
    for ($i=0;$i -lt $Values.Length;$i++){
        if ($Values[$i] -lt 0){throw 'invalid counters'}
        $row[$counterNames[$i]]=$Values[$i]
    }
    return $row
}

function Measure-HandleTrend($Rows,[string]$Side) {
    $n=$Rows.Count
    if ($n -lt 2 -or $Rows[0].round -ne 0 -or $Side -cnotin 'observer','source'){throw 'invalid series'}
    [double]$sx=0;[double]$sy=0;[double]$xx=0;[double]$xy=0
    $previous=-1
    foreach($row in $Rows){
        $x=[double]$row.round
        $y=[double]$row[$Side].handles
        if($x -le $previous -or $x -gt 2000 -or $y -le 0){throw 'invalid series'}
        $sx+=$x; $sy+=$y; $xx+=$x*$x; $xy+=$x*$y
        $previous=$x
    }
    $delta=$Rows[-1][$Side].handles-$Rows[0][$Side].handles
    return [ordered]@{
        delta=$delta
        handles_per_round=[Math]::Round(($n*$xy-$sx*$sy)/($n*$xx-$sx*$sx),5)
    }
}

function Test-ControlFields($Row,[string[]]$Names) {
    if ($Row -isnot [Collections.IDictionary] -or $Row.Count -ne $Names.Length){return $false}
    foreach ($name in $Names){if ($name -cnotin $Row.Keys){return $false}}
    return $true
}

function Test-ControlEnvelope($Row,[string]$Case) {
    # The supervising process only publishes a closed set of counters and
    # verification flags. Never relay a PID, handle value or exception text.
    $base=@('mode','phase','round')
    if ($Row.mode -cne $Case -or $Row.round -isnot [long] -or $Row.round -lt 0 -or
        $Row.round -gt $Rounds){return $false}
    if ($Row.phase -ceq 'failed'){
        return (Test-ControlFields $Row ($base+@('stage','status'))) -and $Row.status -ceq 'unverified' -and
            $Row.stage -cin 'guard','helper','client','source','open','query','end','sample','retire',
                'exit','trend','hidden-no-match','element-process','element-hwnd','element-role',
                'element-pane','element-text','element-custom'
    }
    $base+=@('apartment','observer','source','expected_control')
    if ($Row.apartment -cne $Apartment -or $Row.expected_control -cne $ExpectedControl){return $false}
    if ($Row.phase -ceq 'summary'){
        if (!(Test-ControlFields $Row ($base+@('warmup','batch','forced_gc','reuse','status'))) -or
            $Row.status -cne 'measured' -or $Row.round -ne $Rounds -or
            $Row.warmup -ne $Warmup -or $Row.batch -ne $Batch -or
            $Row.forced_gc -isnot [bool] -or $Row.forced_gc -ne [bool]$CollectObserver -or
            $Row.reuse -isnot [bool] -or $Row.reuse -ne ($Case -in 'ReuseSelf','ReuseChild')){return $false}
        foreach ($side in 'observer','source'){
            $v=$Row[$side]
            if (!(Test-ControlFields $v @('delta','handles_per_round')) -or $v.delta -isnot [long] -or
                ($v.handles_per_round -isnot [double] -and $v.handles_per_round -isnot [long]) -or
                ![double]::IsFinite($v.handles_per_round)){return $false}
        }
        return $true
    }
    if (!(Test-ControlFields $Row ($base+@('client_loaded','client_preloaded','queries'))) -or
        $Row.phase -cnotin 'initial','baseline','held','retired','collected','all-destroyed',
            'settled','source-exited','disposed','final-gc' -or $Row.client_loaded -isnot [bool] -or
        $Row.client_preloaded -isnot [bool] -or $Row.queries -isnot [long] -or
        $Row.client_loaded -ne ($Row.client_preloaded -or $Case -ne 'NoUia')){return $false}
    $expected=if ($Case -in 'NoUia','Loaded' -or $Row.phase -eq 'initial'){0}else{$Warmup + $Row.round}
    if ($Row.queries -ne $expected){return $false}
    foreach ($side in 'observer','source'){
        $values=$Row[$side]
        if ($side -eq 'source' -and $Row.phase -cin 'source-exited','disposed','final-gc'){
            if ($null -ne $values){return $false}
            continue
        }
        if (!(Test-ControlFields $values $counterNames)){return $false}
        foreach ($v in $values.Values){if ($v -isnot [long] -or $v -lt 0){return $false}}
        if (!$values.handles){return $false}
    }
    return $true
}

function Test-ObserverAnalysis {
    $rows=@(0,50,100,137|ForEach-Object {
        @{round=$_;observer=@{handles=640+4*$_};source=@{handles=204}}
    })
    $a=Measure-HandleTrend $rows observer
    $b=Measure-HandleTrend $rows source
    if ($a.delta -ne 548 -or $a.handles_per_round -ne 4 -or $b.delta -or $b.handles_per_round){
        throw 'invalid trend control'
    }
    $valid=Convert-OwnCounters @(8,0,0,32,16,12,1)
    if ($valid.handles -ne 8 -or $valid.major_collections -ne 1){throw 'invalid counter order'}
    foreach($bad in @(@(0,1,2,3,4,5,6),@(1,-1,2,3,4,5,6),@(1,2,3))){
        try {$null=Convert-OwnCounters $bad} catch {continue}
        throw 'invalid counter accepted'
    }
    foreach($changed in 0,100,2100){
        $rows[1].round=$changed
        try {$null=Measure-HandleTrend $rows observer} catch {continue}
        throw 'invalid round accepted'
    }
    $sample=@{mode='NoUia';phase='baseline';round=0;apartment=$Apartment;expected_control=$ExpectedControl;client_loaded=$false;client_preloaded=$false;queries=0;
        observer=$valid;source=$valid}
    $parsed=$sample|ConvertTo-Json -Compress|ConvertFrom-Json -AsHashtable
    if (!(Test-ControlEnvelope $parsed 'NoUia')){throw 'invalid envelope control'}
    $parsed.client_loaded=$true
    if (Test-ControlEnvelope $parsed 'NoUia'){throw 'untracked client load'}
    $parsed.client_preloaded=$true
    if (!(Test-ControlEnvelope $parsed 'NoUia')){throw 'preloaded client rejected'}
    $parsed.queries=1L
    if (Test-ControlEnvelope $parsed 'NoUia'){throw 'unrequested UIA access'}
    $parsed.queries=0L
    $parsed.expected_control='Unknown'
    if (Test-ControlEnvelope $parsed 'NoUia'){throw 'unexpected control type accepted'}
    $parsed.expected_control=$ExpectedControl
    $parsed.observer.pid=1
    if (Test-ControlEnvelope $parsed 'NoUia'){throw 'identity field accepted'}
}

function Write-ControlRecord($Row) {
    [Console]::Out.WriteLine((ConvertTo-Json -InputObject $Row -Depth 5 -Compress))
    [Console]::Out.Flush()
}

function New-ControlProcess([ValidateSet('Observer','Source')][string]$Worker,[string]$Case) {
    $nonce=[guid]::NewGuid().ToString('N')
    $start=[Diagnostics.ProcessStartInfo]::new([IO.Path]::Combine($PSHOME,'pwsh.exe'))
    $start.UseShellExecute=$false
    $start.WorkingDirectory=$PSScriptRoot
    $start.CreateNoWindow=$true
    $start.WindowStyle='Hidden'
    $start.RedirectStandardInput=$true
    $start.RedirectStandardOutput=$true
    $start.RedirectStandardError=$true
    [void]$start.Environment.Remove('LEXIFT_OBSERVER_SOURCE')
    [void]$start.Environment.Remove('LEXIFT_OBSERVER_WORKER')
    $kind=if($Worker -eq 'Source'){'STA'}else{$Apartment}
    $key=if($Worker -eq 'Source'){'LEXIFT_OBSERVER_SOURCE'}else{'LEXIFT_OBSERVER_WORKER'}
    $start.Environment[$key]=$nonce
    foreach ($v in '-NoLogo','-NoProfile','-NonInteractive',"-$kind",'-File',$scriptFile,
        '-Run','-Role',$Worker,'-Mode',$Case,'-Apartment',$Apartment,'-Rounds',$Rounds,
        '-ExpectedControl',$ExpectedControl,'-Warmup',$Warmup,'-Batch',$Batch,'-SettleMs',$SettleMs){
        $start.ArgumentList.Add([string]$v)
    }
    if ($CollectObserver){$start.ArgumentList.Add('-CollectObserver')}
    $p=[Diagnostics.Process]::Start($start)
    try {
        if ($p.Id -eq $PID -or $p.HasExited -or $p.SafeHandle.IsInvalid){throw 'launch failed'}
        return @{process=$p;nonce=$nonce;errors=$p.StandardError.ReadToEndAsync()}
    } catch {
        if (!$p.HasExited){$p.Kill()}
        $p.Dispose()
        throw
    }
}

function Close-ControlProcess($Child) {
    if (!$Child){return}
    $p=$Child.process
    try {
        $p.StandardInput.Close()
        if (!$p.HasExited -and !$p.WaitForExit(4500)){
            # Never enumerate child processes or terminate an arbitrary PID.
            $p.Kill()
            if (!$p.WaitForExit(3500)){throw 'cleanup failed'}
        }
        $p.StandardOutput.Close()
        $p.StandardError.Close()
    } finally {$p.Dispose()}
}

function Test-ClientLoaded {
    return [AppDomain]::CurrentDomain.GetAssemblies().GetName().Name -contains 'UIAutomationClient'
}

function Read-ControlElement {
    $script:queries++
    $entry=$field=$null
    try {
        if ($Mode -in 'FindChild','ReuseChild'){
            $entry=[AutomationElement]::FromHandle($lease.Host)
            if ($null -eq $entry -or $entry.Current.ProcessId -ne $child.process.Id -or
                $entry.Current.NativeWindowHandle -ne $lease.NativeHostId){throw 'parent identity'}
            $lease.Check()
            $field=$entry.FindFirst([TreeScope]::Descendants,$condition)
        } else {
            $entry=[AutomationElement]::FromHandle($lease.Edit)
            if ($Mode -eq 'FromHandle'){$field=$entry}
            else {$field=$entry.FindFirst([TreeScope]::Element,$condition)}
        }
        if ($null -eq $field){throw 'missing hidden element'}
        $script:step='element-process'
        if ($field.Current.ProcessId -ne $child.process.Id) {throw 'edit process changed'}
        $script:step='element-hwnd'
        if ($field.Current.NativeWindowHandle -ne $lease.NativeEditId) {throw 'edit token changed'}
        $script:step='element-role'
        $role=$field.Current.ControlType
        if ($role -ne $expectedRole){
            if ($role -eq [ControlType]::Pane){$script:step='element-pane'}
            if ($role -eq [ControlType]::Text){$script:step='element-text'}
            if ($role -eq [ControlType]::Custom){$script:step='element-custom'}
            throw 'unexpected synthetic control type'
        }
    } finally {$entry=$field=$null}
}

function Invoke-ControlRound {
    $script:step='open'
    $lease.Open()
    if ($Mode -notin 'NoUia','Loaded'){
        $script:step='query'
        Read-ControlElement
    }
    $script:step='end'
    $lease.End()
}

function Write-ControlSample([string]$Phase,[int]$Round,[switch]$SourceExited) {
    $script:step='sample'
    $loaded=Test-ClientLoaded
    if ($loaded -ne ($preloaded -or $Mode -ne 'NoUia')){throw 'client load state'}
    $other=if (!$SourceExited){Convert-OwnCounters $lease.Snapshot()}
    $own=Convert-OwnCounters ([Meter]::Snapshot())
    $row=[ordered]@{mode=$Mode;phase=$Phase;round=$Round;apartment=$Apartment;expected_control=$ExpectedControl;client_loaded=$loaded;
        client_preloaded=$preloaded;queries=$script:queries;observer=$own;source=$other}
    Write-ControlRecord $row
    return $row
}

function Invoke-ObserverCollection {
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
    [GC]::Collect()
}

function Invoke-Observer {
    $script:step='client'
    if ([Threading.Thread]::CurrentThread.GetApartmentState().ToString() -cne $Apartment){throw 'apartment'}
    $preloaded=Test-ClientLoaded
    $script:queries=0
    if ($Mode -ne 'NoUia'){
        Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
        $expectedRole=if ($ExpectedControl -ceq 'Pane'){[ControlType]::Pane}else{[ControlType]::Edit}
    }
    if ($Mode -in 'FindSelf','ReuseSelf','FindChild','ReuseChild'){
        $condition=[PropertyCondition]::new([AutomationElement]::ControlTypeProperty,$expectedRole)
    }
    $script:step='source'
    $child=New-ControlProcess Source $Mode
    try {
        $lease=[Lease]::new($child.process,$child.nonce,$reuse)
        $series=[Collections.Generic.List[object]]::new()
        $null=Write-ControlSample 'initial' 0
        for ($n=1;$n -le $Warmup;$n++){Invoke-ControlRound}
        if ($CollectObserver){Invoke-ObserverCollection}
        $series.Add((Write-ControlSample 'baseline' 0))
        $phase=if($reuse){'held'}else{'retired'}
        for ($n=1;$n -le $Rounds;$n++){
            $script:at=$n
            Invoke-ControlRound
            if ($n % $Batch -eq 0 -or $n -eq $Rounds){
                $series.Add((Write-ControlSample $phase $n))
                if ($CollectObserver) {
                    Invoke-ObserverCollection
                    $null=Write-ControlSample 'collected' $n
                }
            }
        }
        $script:step='retire'
        $lease.Retire()
        $null=Write-ControlSample 'all-destroyed' $Rounds
        [Threading.Thread]::Sleep($SettleMs)
        $null=Write-ControlSample 'settled' $Rounds
        $script:step='exit'
        $lease.Stop()
        if (!$child.errors.Wait(1500) -or $child.errors.Result.Length){throw 'unexpected source output'}
        $null=Write-ControlSample 'source-exited' $Rounds -SourceExited
    } finally {
        $lease=$null
        Close-ControlProcess $child
    }
    [Threading.Thread]::Sleep($SettleMs)
    $null=Write-ControlSample 'disposed' $Rounds -SourceExited
    if ($CollectObserver) {
        Invoke-ObserverCollection
        $null=Write-ControlSample 'final-gc' $Rounds -SourceExited
    }
    $script:step='trend'
    Write-ControlRecord ([ordered]@{mode=$Mode;phase='summary';round=$Rounds;warmup=$Warmup;
        batch=$Batch;apartment=$Apartment;expected_control=$ExpectedControl;forced_gc=[bool]$CollectObserver;reuse=[bool]$reuse;
        observer=(Measure-HandleTrend $series observer);source=(Measure-HandleTrend $series source);
        status='measured'})
}

function Invoke-ControlSuite([string]$Case) {
    $worker=$null
    $step='launch'
    try {
        $worker=New-ControlProcess Observer $Case
        $proc=$worker.process
        $complete=$false
        $failed=$false
        $step='watchdog'
        $watch=[Diagnostics.Stopwatch]::StartNew()
        for ($i=0;$i -lt 850;$i++) {
            $pending=$proc.StandardOutput.ReadLineAsync()
            if (!$pending.Wait(60000) -or $watch.Elapsed.TotalMinutes -gt 10){throw 'timeout'}
            $line=$pending.Result
            if ($null -eq $line){break}
            $step='protocol'
            if ($line.Length -gt 1200 -or $line -cnotmatch '^\{[A-Za-z0-9_.,:{}"-]+\}$' -or
                $complete -or $failed){throw 'invalid worker report'}
            $row=ConvertFrom-Json -InputObject $line -AsHashtable
            if (!(Test-ControlEnvelope $row $Case)){throw 'invalid worker fields'}
            $complete=$row.phase -ceq 'summary' -and $row.status -ceq 'measured' -and $row.round -eq $Rounds
            $failed=$row.phase -ceq 'failed'
            if (!$complete){[Console]::Out.WriteLine($line)}
            else {$summary=$line}
            $step='watchdog'
        }
        if (!$proc.WaitForExit(5000) -or !$worker.errors.Wait(1500) -or $worker.errors.Result.Length){
            throw 'worker cleanup'
        }
        if ($failed){return $false}
        if ($proc.ExitCode -ne 0 -or !$complete){throw 'incomplete worker'}
        [Console]::Out.WriteLine($summary)
        return $true
    } catch {
        Write-ControlRecord @{mode=$Case;phase='failed';stage=$step;status='unverified'}
        return $false
    } finally {Close-ControlProcess $worker}
}

if ($Check -or !$Run){
    if ($Run -or $Role -ne 'Suite'){throw 'check only'}
    Test-ObserverAnalysis
    Add-Type -AssemblyName Microsoft.CodeAnalysis.CSharp
    $tree=[Microsoft.CodeAnalysis.CSharp.CSharpSyntaxTree]::ParseText([IO.File]::ReadAllText($sourceFile))
    if (@($tree.GetDiagnostics()).Count){throw 'control source syntax'}
    Write-ControlRecord @{phase='check';status='offline-controls-verified'}
    return
}
if ($Role -ne 'Suite') {
    $step='guard'
    $at=0
    try {
        $token=if($Role -eq 'Source'){$env:LEXIFT_OBSERVER_SOURCE}else{$env:LEXIFT_OBSERVER_WORKER}
        if (!$IsWindows -or $Mode -cnotin $modes -or $token -cnotmatch '^[a-f0-9]{32}$' -or
            ![Console]::IsInputRedirected -or ![Console]::IsOutputRedirected) {throw 'private runner'}
        $step='helper'
        Add-Type -Path $sourceFile
        if ($Role -eq 'Source'){
            [Source]::Serve($token,($Warmup+$Rounds),$reuse)
        } else {Invoke-Observer}
        exit 0
    } catch {
        if ($Role -eq 'Observer') {
            if ($_.Exception.Message -ceq 'missing hidden element'){$step='hidden-no-match'}
            Write-ControlRecord @{mode=$Mode;phase='failed';round=$at;stage=$step;status='unverified'}
        } else {[Console]::Out.WriteLine('failed')}
        exit 1
    }
}
if (!$IsWindows){throw 'Windows required'}
$selected=if($Mode -eq 'All'){$modes}else{@($Mode)}
$bad=0
foreach ($item in $selected) {
    if (!(Invoke-ControlSuite $item)){$bad++}
}
if ($bad){exit 1}
