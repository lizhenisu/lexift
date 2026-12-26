#Requires -Version 7.4
# Only dot-sourced by the isolated, non-admin guest controller after all
# optical files and the empty guest profile have been verified.
Set-StrictMode -Version Latest
function Invoke-LocalTranslationTrial {
    param([string]$Token,[string]$Root,[string]$Digest,[string]$Python)
    if($Token -cnotmatch '^[a-f0-9]{10}$' -or $env:COMPUTERNAME -ine "LX$Token" -or
       $env:USERNAME -ine "LxGuest-$Token" -or $env:USERPROFILE -ine ([IO.Path]::Combine($env:SystemDrive+'\','Users',"LxGuest-$Token")) -or
       $env:LOCALAPPDATA -ine "$env:USERPROFILE\AppData\Local" -or
       $Root -ine "$env:LOCALAPPDATA\QA-$Token-U" -or
       $PSScriptRoot -ine "$Root\scripts\translation-service" -or
       $Python -ine (Join-Path ($env:SystemDrive+'\') "LXQ-$Token\py\python.exe") -or
       ([Security.Principal.WindowsIdentity]::GetCurrent().Groups.Value -contains 'S-1-5-32-544') -or
       (Get-CimInstance Win32_ComputerSystem).Model -ine 'Virtual Machine' -or
       @(Get-CimInstance Win32_NetworkAdapter | Where-Object {$_.PhysicalAdapter -or $_.NetEnabled}).Count -or
       @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=4').Count -or
       [Environment]::OSVersion.Version.Build -ne 26200) {throw 'Wrong isolated machine'}
    foreach ($service in 'vmicrdv','vmicguestinterface'){
        $s=Get-Service -Name $service
        if($s.Status -ne 'Stopped' -or $s.StartType -ne 'Disabled'){throw 'Sharing active'}
    }
    foreach($p in '.lmstudio','.lmstudio-home-pointer','.cache\lm-studio'){
        if(Test-Path -LiteralPath (Join-Path $env:USERPROFILE $p)){throw 'Existing local runtime'}
    }
    if(@(Get-Process -Name 'llmster','lms','llama-server','lm studio' -ErrorAction SilentlyContinue).Count){throw 'Existing service'}
    $port=15447
    if(@([Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners() |
         Where-Object Port -eq $port).Count){throw 'Test port already in use'}
    if ((Get-PSDrive -Name C).Free -lt 9GB){throw 'Guest storage'}
    $files=Join-Path $Root 'target'
    $model=Join-Path $files 'qwen2.5-1.5b-instruct-q4_k_m.gguf'
    $archive=Join-Path $files 'llmster.zip'
    $tester=Join-Path $files 'local-model.exe'
    Assert-File $tester $Digest
    Assert-File $model '183715C435899236895DA3869489CC30AC241476B4971A20285B1A462818A5B4'
    Assert-File $archive '93A20BD73A9420B38AA6130B733BFD3B185C4860ECDF28FB246F907132689D10'
    Write-LabSignal 'payloads' @{proof=$Digest;version='0.1.6-1';model='qwen2.5-1.5b';copy=$true}
    $stage='unpack-runtime'
    $expanded=Join-Path $env:USERPROFILE 'local-runtime'
    if(Test-Path -LiteralPath $expanded){throw 'Runtime already expanded'}
    $zip=[IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $members=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        $capacity=0L
        foreach($entry in $zip.Entries) {
            $capacity+=$entry.Length
            $name=$entry.FullName.Replace('/','\')
            if ($capacity -gt 2735242927L -or $name.StartsWith('\') -or $name.Contains('\\') -or
                $name -match '[:<>?*|"\x00-\x1f]|(?:^|\\)\.\.?(?:\\|$)|[. ](?:\\|$)' -or !$members.Add($name) -or
                (($entry.ExternalAttributes -shr 16) -band 0xf000) -notin 0,0x4000,0x8000 -or
                ($entry.ExternalAttributes -band 1024)){throw 'Unexpected archive path'}
        }
        if($capacity -ne 2735242927L -or $members.Count -ne 7138){throw 'Unexpected archive size'}
    } finally {$zip.Dispose()}
    [IO.Compression.ZipFile]::ExtractToDirectory($archive,$expanded,$false)
    $daemonHash='EBE7B308EE1BE4EADC70F0F42A8736AED3C16665892134EC5DD834325099D830'
    $cliHash='05CDA8C1B43E5E78E00A7C4E8FEC472737F9287DA9A7CA42907C71B107481F60'
    $daemon=Join-Path $expanded 'llmster.exe'
    $cli=Join-Path $expanded '.bundle\lms.exe'
    Assert-File $daemon $daemonHash
    Assert-File $cli $cliHash
    Write-LabSignal 'checkpoint' @{action='unpacked';members=$members.Count;identities=$true}
    function Invoke-ModelProcess([string]$Name,[string]$Image,[string]$Hash,[string[]]$Arguments,[int]$Seconds){
        Assert-File $Image $Hash
        $start=[Diagnostics.ProcessStartInfo]::new($Image)
        $start.CreateNoWindow=$true
        $start.WindowStyle='Hidden'
        $start.UseShellExecute=$false
        $start.WorkingDirectory=if ($Name -ceq 'bootstrap'){$expanded}else{$Root}
        $start.RedirectStandardInput=$true
        $start.RedirectStandardOutput=$true
        $start.RedirectStandardError=$true
        foreach($part in $Arguments){$start.ArgumentList.Add($part)}
        if($Name -ceq 'bootstrap'){$start.Environment['LMS_BOOTSTRAP_INSTALL_SH']='1'}
        if($Name -ceq 'translate'){$start.Environment['LEXIFT_VERIFIED_LM_GUEST']=$Token}
        $start.Environment['NO_COLOR']='1'
        $child=[Diagnostics.Process]::Start($start)
        try {
            $child.StandardInput.Close()
            $stdout=$child.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
            $stderr=$child.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
            if(!$child.WaitForExit(1000*$Seconds)){
                Write-LabSignal 'checkpoint' @{action=$Name;timeout=$true}
                throw 'Local operation timed out'
            }
            $exit=$child.ExitCode
            Write-LabSignal 'exit-code' @{stage=$Name;exit=$exit;expected=0}
            return $exit
        } finally {$child.Dispose()}
    }

    function Assert-ModelListener {
        $found=@(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetTCPConnection -Filter "LocalPort=$port AND State=2")
        if($found.Count -ne 1 -or $found[0].LocalAddress -cne '127.0.0.1') {throw 'Missing private listener'}
        $service=Get-Process -Id $found[0].OwningProcess
        if($service.ProcessName -ine 'llmster' -or $service.SessionId -ne (Get-Process -Id $PID).SessionId -or
           !$service.Path.StartsWith($env:USERPROFILE+'\',[StringComparison]::OrdinalIgnoreCase)){
            throw 'Unexpected service identity'
        }
        Assert-File $service.Path $daemonHash
    }
    function Read-LocalModelKey {
        Assert-ModelListener
        $handler=[Net.Http.HttpClientHandler]::new()
        $handler.UseProxy=$false
        $handler.AllowAutoRedirect=$false
        $handler.UseCookies=$false
        $client=[Net.Http.HttpClient]::new($handler)
        $client.MaxResponseContentBufferSize=1MB
        $client.Timeout=[timespan]::FromSeconds(8)
        try {
            $list=$client.GetStringAsync("http://127.0.0.1:$port/api/v1/models").GetAwaiter().GetResult()|ConvertFrom-Json
            $choices=@($list.models|Where-Object type -ceq 'llm')
            if ($choices.Count -ne 1 -or $choices[0].key -notmatch '^[a-zA-Z0-9][a-zA-Z0-9_./@-]{1,150}$' -or
                $choices[0].key.Contains('..') -or $choices[0].key -notmatch 'qwen'){throw 'Unexpected local model'}
            return [string]$choices[0].key
        } finally {$client.Dispose()}
    }
    if((Invoke-ModelProcess bootstrap $daemon $daemonHash @('bootstrap') 120) -ne 0){throw 'Offline bootstrap failed'}
    $installedCli=Join-Path $env:USERPROFILE '.lmstudio\bin\lms.exe'
    if(Test-Path -LiteralPath $installedCli){
        Assert-File $installedCli $cliHash
        $cli=$installedCli
    }
    $daemonUp=$false
    $listening=$false
    try {
        if((Invoke-ModelProcess start $cli $cliHash @('daemon','up') 90) -ne 0){throw 'Daemon unavailable'}
        $daemonUp=$true
        if((Invoke-ModelProcess import $cli $cliHash @('import',$model,'--copy','--user-repo','lexift/qwen2.5-1.5b-instruct-gguf','--yes') 120) -ne 0){throw 'Model import failed'}
        Assert-File $model '183715C435899236895DA3869489CC30AC241476B4971A20285B1A462818A5B4'
        if((Invoke-ModelProcess listen $cli $cliHash @('server','start','--port',"$port",'--bind','127.0.0.1') 45) -ne 0){throw 'Server failed'}
        $listening=$true
        $key=Read-LocalModelKey
        if((Invoke-ModelProcess load $cli $cliHash @('load',$key,'--gpu','off','--context-length','2048','--identifier','lexift-verified-qwen') 180) -ne 0){throw 'Local load failed'}
        Assert-ModelListener
        Write-LabSignal 'checkpoint' @{action='model-ready';verified=$true;scope='localhost';port=$port;cpu=$true}
        $test=Invoke-ModelProcess translate $tester $Digest @('--ignored','--exact','isolated_guest','--test-threads=1') 720
        Assert-ModelListener
        $report=Join-Path $Root 'local-check.jsonl'
        $log=Get-Item -LiteralPath $report -Force
        if($log.LinkType -or ($log.Attributes -band 1024) -or $log.Length -gt 128KB){throw 'Report mismatch'}
        $steps=@(Get-Content -LiteralPath $report|ConvertFrom-Json)
        foreach($route in 'native','chat','responses'){
            $cases=@($steps|Where-Object route -ceq $route)
            $last=if(!$cases.Count){'missing'}else{$cases[-1].kind}
            $category=if($last -ceq 'failed'){$cases[-1].reason}else{'none'}
            if($last -cnotin 'failed','missing','complete','sample','selected','cancel','recovery' -or
                $category -cnotmatch '^[A-Za-z]{1,32}$' -or $cases.Count -gt 20){throw 'Route schema'}
            Write-LabSignal 'checkpoint' @{action='route';route=$route;count=$cases.Count;terminal=$last;reason=$category}
        }
        if ($test -ne 0){throw 'Translation failed'}
        $proof=& $Python -I -B (Join-Path $PSScriptRoot 'lm_results.py') $report
        if($LASTEXITCODE -ne 0){throw 'Incomplete or invalid measurements'}
        $summaries=@($proof|ConvertFrom-Json)
        if($summaries.Count -ne 6){throw 'Missing sample groups'}
        foreach($sample in $summaries){
            Write-LabSignal 'checkpoint' @{action='quality';summary=$sample}
        }
        Write-LabSignal 'checkpoint' @{action='report';digest=(Get-FileHash -LiteralPath $report).Hash;rows=60}
    } finally {
        if($listening){
            if((Invoke-ModelProcess stop $cli $cliHash @('server','stop') 40) -ne 0){throw 'Stop server failed'}
        }
        if($daemonUp){
            if((Invoke-ModelProcess shutdown $cli $cliHash @('daemon','down') 60) -ne 0){throw 'Stop daemon failed'}
        }
    }
    if(@([Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners() |
         Where-Object Port -eq $port).Count){throw 'Listener not retired'}
    Write-LabSignal 'passed' @{runtime=$true;services_stopped=$true;translations=48;cancellations=3;recoveries=3}
}
