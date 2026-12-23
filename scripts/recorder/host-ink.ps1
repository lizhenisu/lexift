using namespace Lexift.Appearance

# Only fixture-local identities and integer coverage totals. The retained
# annotation surface and the WGC card are deliberately separate windows.
function Cancel-RecordTestText([IntPtr]$Toolbar,[IntPtr]$Plane) {
    $script:stage='ink-cancel-text'
    Send-Key $Plane 27
    $watch=[Diagnostics.Stopwatch]::StartNew()
    while ((Read-RecordControls $Plane).ContainsKey('anno-text-input')) {
        if ($watch.ElapsedMilliseconds -gt 2400){throw 'text input cancellation timeout'}
        [Threading.Thread]::Sleep(30)
    }
    if ([Desktop]::GetForegroundWindow() -ne $Plane){throw 'lost controlled annotation focus'}
    $state=if ($FinishPaused){'继续|Resume'}else{'暂停|Pause'}
    Wait-RecordControl $Toolbar 'record-pause' $state -Timeout 1100|Out-Null
    Wait-RecorderHotkeys $false
    Write-Record 'review.jsonl' @{step='ink-cancel-text';field_closed=$true;keys_live=$true}
}

function Read-InkEntry([ValidateSet('resume.json','tail.json','timing.txt','ink-denied.json','ink-interrupted.txt')][string]$Name) {
    $folder=Join-Path $directory 'record-ink'
    $info=Get-Item -LiteralPath $folder -ErrorAction Stop
    if (!$info.PSIsContainer -or $info.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'ink evidence folder'}
    $file=Get-Item -LiteralPath (Join-Path $folder $Name) -ErrorAction Stop
    if ($file.PSIsContainer -or $file.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        $file.Length -lt 10 -or $file.Length -gt 500){throw 'ink evidence size'}
    return [IO.File]::ReadAllText($file.FullName)
}

function Write-InkEvidence {
    $script:stage='ink-readback'
    $phases=if($RejectSwitch){'resume'}else{'resume','tail'}
    foreach($phase in $phases){
        $row=Read-InkEntry "$phase.json"|ConvertFrom-Json -AsHashtable
        $keys=@('pid','session','request','revision','dpi','text','stroke_bins','text_pixels','text_span','outside')
        if ($row.ContainsKey('switches')){
            $keys+='switches'
            if ($row.switches.Count -ne 3){throw 'invalid window transition fields'}
            foreach($counter in $row.switches){
                if (($counter -isnot [long] -and $counter -isnot [int]) -or $counter -lt 0){throw 'invalid switch count'}
            }
        } elseif ($SwitchProof){throw 'missing window transition evidence'}
        if ((Compare-Object $keys @($row.Keys) -CaseSensitive) -or $row.pid -ne $app.Id -or
            $row.session -ne 1 -or $row.dpi -ne $Dpi -or $row.text -isnot [bool] -or $row.stroke_bins.Count -ne 4) {
            throw 'ink evidence identity or shape'
        }
        foreach($number in @($row.pid,$row.session,$row.request,$row.revision,$row.dpi,$row.text_pixels,
                              $row.text_span,$row.outside)+@($row.stroke_bins)){
            if (($number -isnot [long] -and $number -isnot [int]) -or $number -lt 0){throw 'ink evidence type'}
        }
        $row.step="ink-$phase"
        Write-Record 'review.jsonl' $row
    }
    $script:stage='ink-sample'
    $file='timing.txt'
    if ($RejectSwitch) {
        foreach($unexpected in 'tail.json','timing.txt'){
            if(Test-Path -LiteralPath (Join-Path $directory "record-ink/$unexpected")){
                throw 'successful final approval during refusal'
            }
        }
        $denied=Read-InkEntry 'ink-denied.json'|ConvertFrom-Json -AsHashtable
        if ((Compare-Object @('pid','request','switches') @($denied.Keys) -CaseSensitive) -or
            $denied.pid -ne $app.Id -or $denied.switches.Count -ne 3){throw 'unexpected refusal receipt'}
        foreach ($counter in @($denied.request)+@($denied.switches)) {
            if (($counter -isnot [long] -and $counter -isnot [int]) -or $counter -lt 0){throw 'invalid refusal counts'}
        }
        $denied.step='ink-denied'
        Write-Record 'review.jsonl' $denied
        $file='ink-interrupted.txt'
    }
    $line=(Read-InkEntry $file).Trim()
    if ($line -cnotmatch '^(\d+) (\d+) (30|60) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)$' -or
        [int]$Matches[1] -ne $app.Id -or [int]$Matches[3] -ne $FrameRate){
        throw 'ink tail process or timestamp'
    }
    Write-Record 'review.jsonl' @{step='ink-slot';pid=[int]$Matches[1];request=[int]$Matches[2];
        interrupted=[bool]$RejectSwitch;
        fps=[int]$Matches[3];frames=[long]$Matches[4];pts=[long]$Matches[5];fresh=[long]$Matches[6];
        source=[long]$Matches[7];sealed=[long]$Matches[8];marker=[int]$Matches[9]}
}
