using namespace Lexift.Appearance

function Get-VisibleClock {
    $token=$ClockSha256.Substring(0,12).ToUpperInvariant()
    $target=Get-Item -LiteralPath (Join-Path $root "target/m14/bin/clock-$token.exe")
    foreach($entry in $target,$target.Directory,$target.Directory.Parent,$target.Directory.Parent.Parent){
        if($entry.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'clock fixture link'}
    }
    if ($target.PSIsContainer -or (Get-FileHash -LiteralPath $target.FullName).Hash -cne $ClockSha256){
        throw 'unexpected presentation helper'
    }
    return $target.FullName
}

function Test-VisiblePlayback([IntPtr]$Preview,[int]$Frames) {
    $script:stage='visible-auth'
    Confirm-DisposableHost
    $clock=Get-VisibleClock
    $freq=[Diagnostics.Stopwatch]::Frequency
    # A passive reveal can leave focus on an earlier application window.
    # Select the owned in-point first, keeping the original range intact.
    Invoke-RecordControl $Preview 'video-start'
    Wait-RecordControl $Preview 'video-position' '^00:00\.000 / '|Out-Null
    [Threading.Thread]::Sleep(160)
    for ($pass=1; $pass -le $VisiblePasses; $pass++) {
        $script:stage="visible-$pass-guard"
        $view=Wait-RecordControl $Preview 'video-stage'
        $client=[Desktop]::Client($app.Id,$Preview)
        $button=Wait-RecordControl $Preview 'video-play' '^(播放|Play)$'
        Wait-RecordControl $Preview 'video-position' '^00:00\.000 / '|Out-Null
        $affinity=[Lexift.Recording.Host]::Affinity($app.Id,$Preview)
        Write-Record 'visible-guard.jsonl' @{pass=$pass;affinity=$affinity}
        if ($affinity -ne 0 -or $view.x -ne $client.Left -or $view.width -ne $client.Width -or
            $app.HasExited -or $cards.HasExited -or -not [Desktop]::Owned($cards.Id,$desktopSource.Current.Hwnd) -or
            [Desktop]::GetForegroundWindow() -ne $Preview){
            throw 'presentation surface is excluded or not eligible'
        }
        $script:stage="visible-$pass-init"
        $child=[Diagnostics.Process]::new()
        $launched=$false
        $errors=$null
        try {
            $start=$child.StartInfo
            $start.FileName=$clock
            $start.WorkingDirectory=$root
            $start.UseShellExecute=$false
            $start.WindowStyle='Hidden'
            $start.CreateNoWindow=$true
            $start.RedirectStandardOutput=$true
            $start.RedirectStandardError=$true
            $start.Environment['LEXIFT_RECORDING_FIXTURE']='controlled'
            foreach ($argument in $identity,$executableHash.Substring(0,12),$app.Id,[long]$Preview,$cards.Id,
                    [long]$desktopSource.Current.Hwnd,($view.y-$client.Top),$view.height,$Frames,$FrameRate){
                $start.ArgumentList.Add([string]$argument)
            }
            if ($VisibleSeconds){$start.ArgumentList.Add([string]$VisibleSeconds)}
            $launched=$child.Start()
            if (!$launched){throw 'presentation helper start'}
            $errors=$child.StandardError.ReadToEndAsync()
            $handshake=$child.StandardOutput.ReadLineAsync()
            if (!$handshake.Wait(5500) -or !$handshake.Result -or
                $handshake.Result -cnotmatch '^ready \d+ \d+ \d+ [01]$'){throw 'missing guarded first picture'}
            $rest=$child.StandardOutput.ReadToEndAsync()
            $script:stage="visible-$pass-play"
            $before=[Diagnostics.Stopwatch]::GetTimestamp()
            [Desktop]::Click($app.Id,$Preview,$button.xcenter,$button.ycenter)
            $after=[Diagnostics.Stopwatch]::GetTimestamp()
            Wait-RecordControl $Preview 'video-play' '^(暂停|Pause)$'|Out-Null
            if ($VisibleSeconds){
                # No UIA polling while the observer watches the steady part.
                $deadline=$before+[long](($Frames/$FrameRate-1.5)*$freq)
                $sleep=[int][Math]::Floor(1000.0*($deadline-[Diagnostics.Stopwatch]::GetTimestamp())/$freq)
                if ($sleep -le 0 -or $child.WaitForExit($sleep)){throw 'continuous observation ended early'}
            }
            Wait-RecordControl $Preview 'video-play' '^(播放|Play)$' -Timeout 8500|Out-Null
            $end=[Diagnostics.Stopwatch]::GetTimestamp()
            $last=Read-ClockIndex (Wait-RecordControl $Preview 'video-position').name
            if ($last -ne $Frames-1){throw 'visible playback did not finish on last frame'}
            $script:stage="visible-$pass-proof"
            $limit=switch ($VisibleSeconds){12 {5120};600 {196608};default {2048}}
            $size=if($VisibleSeconds){3MB}else{128KB}
            if (!$child.WaitForExit(4200) -or $child.ExitCode -ne 0 -or !$rest.Wait(1200) -or
                $rest.Result.Length -gt $size){throw 'incomplete presentation samples'}
            $raw=@($handshake.Result)+@($rest.Result.Trim() -split '\r?\n')
            if ($raw[-1] -cnotmatch '^done (\d+) (\d+)$'){throw 'missing presentation receipt'}
            $total=[int]$Matches[1]
            $distinct=[int]$Matches[2]
            if ($distinct+1 -ne $raw.Count -or $distinct -gt $Frames -or
                $distinct -gt $total -or $total -gt $limit){throw 'presentation count'}
            $points=for($i=0; $i -lt $distinct; $i++){
                if ($raw[$i] -cnotmatch '^(?:ready|show) (\d+) (\d+) (\d+) ([01])$'){throw 'invalid sample'}
                @{frame=[long]$Matches[1];read=[long]$Matches[2];id=[int]$Matches[3];flash=[int]$Matches[4]}
            }
            Write-Record 'visible-clock.jsonl' @{pass=$pass;frequency=$freq;before=$before;after=$after;
                end=$end;samples=$total;points=$points}
        } finally {
            if ($launched){
                if (!$child.HasExited){$child.Kill();[void]$child.WaitForExit(3200)}
                if ($errors -and $errors.Wait(600)){
                    $codes=@($errors.Result.Trim() -split '\r?\n' |
                        Where-Object {$_ -cmatch '^(authorized|surface|started|failed (?:[0-9A-F]{8}|panic))$'})
                    Write-Record 'visible-worker.jsonl' @{pass=$pass;status=$child.ExitCode;codes=$codes}
                }
            }
            $child.Dispose()
        }
        Invoke-RecordControl $Preview 'video-start'
        Wait-RecordControl $Preview 'video-position' '^00:00\.000 / '|Out-Null
        [Threading.Thread]::Sleep(150)
    }
}
