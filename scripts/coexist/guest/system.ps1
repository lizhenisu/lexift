# Exact standalone libtest invocations in an already verified offline console.
# Do not enumerate installed credentials or run the general ignored test set.
function Get-ProbeDigest([ValidateSet('vault','platform')][string]$Name) {
    $relative="target/controlled/$Name.exe"
    $row=@($inventory.files|Where-Object name -CEQ $relative)
    if($row.Count -ne 1 -or $row[0].sha256 -cnotmatch '^[A-F0-9]{64}$'){throw 'missing isolated test'}
    Assert-File (Join-Path $qadir $relative) $row[0].sha256
    return $row[0].sha256
}

function Invoke-SystemProbes {
    $script:stage='check-vault'
    if($Scenario -cne 'J' -or ($inventory.scenarios -join '') -cne 'J' -or
       $run -cnotmatch '^[a-f0-9]{10}$' -or $PSHOME -ine "$runtime\sh" -or
       $PSScriptRoot -ine "$qadir\scripts\coexist\guest" -or $env:USERNAME -cne "LxGuest-$run" -or
       $env:COMPUTERNAME -ine "LX$run" -or $qadir -ine "$local\QA-$run-J"){throw 'wrong test account'}
    $vault=Get-ProbeDigest vault
    $platform=Get-ProbeDigest platform
    if($vault -ceq $platform){throw 'test images must differ'}
    $exe=Join-Path $qadir 'target/controlled/vault.exe'
    $digest=$vault
    Assert-File $exe $digest
    $script:stage='protect-scratch'
    $scratch=Join-Path $qadir 'target/vault-work'
    if([IO.Directory]::Exists($scratch)){throw 'reused directory'}
    [void](New-Item -Path $scratch -ItemType Directory)
    $tests=[ordered]@{
      headers='store::tests::native_headers::three_headers_recover_after_native_writes_retirement_and_sharing_denial'
      removal='store::tests::removal::temporary_wincred_purge_uses_only_the_new_profile_and_restores_on_failure'
    }
    $tests.roundtrip='native::credentials::tests::temporary_credential_isolated_round_trip'
    $tests.registration='native::startup::tests::isolated_run_registration_rejects_conflicts_and_rolls_back'
    $tests.rebind='native::shell::tests::rebind_is_transactional_even_during_cancellation'
    $tests.tray='native::shell::tests::double_failure_recovers_and_repopulates_our_explorer_entry'
    foreach($scenarioName in $tests.Keys){
      if($scenarioName -ceq 'roundtrip'){
        $exe=Join-Path $qadir 'target/controlled/platform.exe'
        $digest=$platform
        Assert-File $exe $digest
      }
      $script:stage='test-'+$scenarioName
      $full=$tests[$scenarioName]
      if([IO.Directory]::GetFileSystemEntries($scratch).Length){throw 'residue'}
      $process=[Diagnostics.Process]::new()
      $handle=[IO.File]::Open($exe,'Open','Read','Read')
      try{
       if([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($handle)) -cne $digest){throw 'wrong binary'}
       $si=$process.StartInfo
       $si.FileName=$exe
       $si.WorkingDirectory=$scratch
       $si.CreateNoWindow=$true
       $si.UseShellExecute=$false
       $si.WindowStyle='Hidden'
       $si.RedirectStandardError=$true
       $si.RedirectStandardOutput=$true
       $si.Environment['TEMP']=$scratch
       $si.Environment['TMP']=$scratch
       foreach($param in '--ignored','--exact',$full,'--test-threads=1','--color','never'){$si.ArgumentList.Add($param)}
       if(!$process.Start()){throw 'no test process'}
       $out=$process.StandardOutput.ReadToEndAsync()
       $err=$process.StandardError.ReadToEndAsync()
       if(!$process.WaitForExit(35000)){throw 'test timeout'}
       $outputText=$out.GetAwaiter().GetResult()
       $unreported=$err.GetAwaiter().GetResult()
       $ok=$process.ExitCode -eq 0 -and !$unreported -and $outputText.Contains("test $full ... ok") -and
          $outputText.Contains('test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;') -and
          $outputText.Contains('running 1 test') -and $outputText.Length -lt 1000
       if(!$ok){
          Write-LabSignal 'pair-error' @{action=$scenarioName;code=[int]$process.ExitCode;diagnostic=[bool]$unreported;
            conflict=$outputText.Contains('Conflict');storage=$outputText.Contains('Storage');unavailable=$outputText.Contains('Credentials')}
          throw 'test result'
       }
      }finally{$handle.Dispose();$process.Dispose()}
      Assert-File $exe $digest
      if([IO.Directory]::GetFileSystemEntries($scratch).Length){throw 'scratch files remain'}
      Write-LabSignal 'paired' @{action=$scenarioName;ran=1;passed=1;exact=$true;temporary=$true;empty=$true}
    }
    Assert-BlankProducts
    Write-LabSignal 'passed' @{case=$Scenario;source=$vault;platform=$platform;checks=6;temporary=$true}
}
