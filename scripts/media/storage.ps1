# Terminate only the probe launched here, after confirming its fixed image,
# fresh dedicated directory, open fixture file and stage-specific handshake.
function Test-InterruptedRecording([ValidateSet('writing','sealed')][string]$Phase) {
    $child=[Diagnostics.Process]::new()
    $config=$child.StartInfo
    $config.FileName=$binary
    $config.WorkingDirectory=$root
    $config.UseShellExecute=$false
    $config.CreateNoWindow=$true
    $config.WindowStyle='Hidden'
    $config.RedirectStandardInput=$true
    $config.RedirectStandardOutput=$true
    $config.RedirectStandardError=$true
    $config.Environment['LEXIFT_MEDIA_EXIT_FIXTURE']='controlled'
    $config.ArgumentList.Add($stamp)
    $config.ArgumentList.Add("--hold-$Phase")
    $dir=Join-Path $folder "hold-$Phase"
    if ([IO.Directory]::Exists($dir)){throw 'exit directory collision'}
    $started=$false
    try {
        $started=$child.Start()
        if (-not $started){throw 'exit fixture launch failure'}
        $hello=$child.StandardOutput.ReadLineAsync()
        if (-not $hello.Wait(12000) -or $hello.Result -cne "holding $Phase" -or
            $child.HasExited -or $child.MainModule.FileName -ine $binary){throw 'exit fixture identity'}
        $files=@(Get-ChildItem -LiteralPath $dir -Force)
        if ($files.Count -ne 1 -or $files[0].Name -cnotmatch '^lexift-next-[A-Za-z0-9]+\.part\.mp4$' -or
            $files[0].PSIsContainer -or ($files[0].Attributes -band [IO.FileAttributes]::ReparsePoint)){
            throw 'private media fixture not found'
        }
        $read=[IO.File]::Open($files[0].FullName,[IO.FileMode]::Open,[IO.FileAccess]::Read,
            ([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
        try {$before=$read.Length} finally {$read.Dispose()}
        if ($before -lt 100 -or ($Phase -eq 'writing' -and $before -lt 4096)){throw 'empty recording'}
        $child.Kill()
        if (-not $child.WaitForExit(5000) -or $child.ExitCode -eq 0){throw 'expected abnormal exit'}
        $clock=[Diagnostics.Stopwatch]::StartNew()
        while ([IO.Directory]::GetFileSystemEntries($dir).Length) {
            if ($clock.ElapsedMilliseconds -ge 2500){throw 'abnormal exit retained private data'}
            [Threading.Thread]::Sleep(20)
        }
        $row=@{phase=$Phase;private_files=1;bytes_before=$before;abnormal=$true;remaining=0}
        [IO.File]::WriteAllText((Join-Path $folder "exit-$Phase.json"),(ConvertTo-Json -Compress -InputObject $row))
    } finally {
        if ($started -and -not $child.HasExited){
            $child.StandardInput.Close()
            if (-not $child.WaitForExit(3000)){$child.Kill();[void]$child.WaitForExit(2500)}
        }
        $child.Dispose()
    }
}
