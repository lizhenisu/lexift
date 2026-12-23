using namespace Lexift.Appearance
using namespace Lexift.Installation

function Show-UnstablePattern {
    param([ValidateSet('Fixed','Repeat','Blank')][string]$Pattern,[ValidateRange(1,4096)][int]$Offset)
    Confirm-PictureFixture
    if($desktopSource.Closed -or $desktopSource.Process.HasExited){throw 'document fixture no longer live'}
    $surface=@($desktopSource.Displays | Where-Object Dpi -eq $scale)
    if($surface.Count -ne 1 -or ![Desktop]::Owned($desktopSource.Pid,[IntPtr]$surface[0].Hwnd)){
        throw 'document fixture display unavailable'
    }
    if($Pattern -eq 'Blank'){
        [void](Set-CaptureDocument $desktopSource -Axis Clear -Dpi $scale)
        return
    }
    $mode=if($Pattern -eq 'Fixed'){5}else{7}
    if($horizontal){++$mode}
    $value=$mode*10000+$Offset
    $desktopSource.Process.StandardInput.WriteLine("document $scale $value")
    $answer=Read-OcrSourceReply $desktopSource.Process
    if(!$answer.Ok){throw 'unstable pattern not presented'}
}

function Wait-Registration([bool]$Aligned){
    $expected=if(!$Aligned){
        if($zh){'暂未对齐，请滚回已采集的内容'}else{'Scroll back to previously captured content to align.'}
    }elseif($horizontal){
        if($zh){'在选区内向左或向右滚动'}else{'Scroll left or right inside the area'}
    }else{
        if($zh){'在选区内向上或向下滚动'}else{'Scroll up or down inside the area'}
    }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-PictureFixture
        $controls=Wait-Controls $bar @('capture-scroll-status','capture-scroll-copy','capture-scroll-pause')
        if($controls['capture-scroll-status'].name -ceq $expected -and $controls['capture-scroll-copy'].enabled){
            Write-Record 'checks.jsonl' @{stage=$stage;aligned=$Aligned;copy_enabled=$true;reply_ms=$watch.Elapsed.TotalMilliseconds}
            return
        }
        [Threading.Thread]::Sleep(23)
    }while($watch.ElapsedMilliseconds -lt 2900)
    throw 'invalid registration feedback'
}

function Test-UnstableDocument {
    if($case -eq 'Periodic'){
        $script:stage="$tag/ambiguous"
        Show-UnstablePattern 'Repeat' 243
        Wait-Registration $false
        Wait-ScrollSize 0
        $script:stage="$tag/full-period"
        Show-UnstablePattern 'Repeat' 248
        Wait-Registration $true
        Wait-ScrollSize 0
        $controls=Wait-Controls $bar @('capture-scroll-axis')
        if(!$controls['capture-scroll-axis'].enabled){throw 'periodic source locked axis'}
        $script:stage="$tag/confirmed-only"
        Show-UnstablePattern 'Repeat' 247
        Wait-Registration $false
        Send-Key $bar 67 17
        Wait-Window $scrollTitle -Closed
        Confirm-PictureFixture
        $path=Join-Path $directory 'scroll-copy.png'
        if(![Native]::Inspect($path,$false)){throw 'missing PNG'}
        $result=python -I -B $decoder $identity 'scroll-copy' $axis 240 240 --periodic | ConvertFrom-Json
        if($LASTEXITCODE -or !$result.rgba -or $result.pixels -ne 171000){throw 'periodic output mismatch'}
        Write-Record 'checks.jsonl' @{stage=$stage;decoded=$result;period=8;unconfirmed_growth=0}
        return
    }
    $script:stage="$tag/initial"
    Show-Document 319
    Wait-ScrollSize 79
    $patterns=if($case -eq 'FixedChange'){@('Fixed')}else{@('Blank','Repeat','Fixed')}
    foreach($pattern in $patterns){
        $script:stage="$tag/$pattern"
        Show-UnstablePattern $pattern 368
        [Threading.Thread]::Sleep(360)
        Wait-Registration $false
        Wait-ScrollSize 79
        # Neither key may trim from the last known position while the
        # current picture fails to register, regardless of toolbar hover.
        foreach($vk in 74,75){
            Send-Key $bar $vk
            [Threading.Thread]::Sleep(120)
            Wait-ScrollSize 79
        }
        Wait-Registration $false
    }
    $script:stage="$tag/return"
    Show-Document 319
    Wait-Registration $true
    Wait-ScrollSize 79
    Show-Document 368
    Wait-ScrollSize 128
    Copy-Scroll 240 368
}
