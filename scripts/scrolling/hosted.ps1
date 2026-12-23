using namespace Lexift.Appearance

# A private IME client inside desktop_probe. Never inspect another window's
# input context, candidate HWND, text or accessibility tree.
$script:hostedFlags=@('Ok','Focused','Clean','Context','Pointer','Sent','Released','Processed',
    'Started','Composition','Painted','Cancelled','Ended','Cleared','Complete')

function Test-HostedFields($Reply) {
    $fields=@($Reply.PSObject.Properties.Name|Sort-Object)
    $required=@(($script:hostedFlags+@('Fault','Letters'))|Sort-Object)
    if (($fields -join ',') -cne ($required -join ',')){return $false}
    foreach ($name in $script:hostedFlags) {
        if ($Reply.$name -isnot [bool]){return $false}
    }
    return ($Reply.Letters -is [int] -or $Reply.Letters -is [long]) -and
        $Reply.Letters -in 0,1 -and $Reply.Fault -is [string] -and
        $Reply.Fault -cin '','unmarked','unexpected-key','key-order','unexpected-composition',
            'committed','composition-order','pointer','focus','interference','paint','present',
            'not-armed','busy-context','send','context','length','cancel-owner','cancel','sequence'
}

function Test-HostedReceipt($Reply,[bool]$Finished) {
    if (!(Test-HostedFields $Reply) -or $Reply.Letters -ne 1 -or $Reply.Fault -cne ''){return $false}
    foreach($name in 'Ok','Focused','Clean','Context','Pointer','Sent','Released','Started','Composition','Painted') {
        if (!$Reply.$name){return $false}
    }
    foreach($name in 'Cancelled','Ended','Cleared','Complete') {
        if ($Reply.$name -ne $Finished){return $false}
    }
    return $true
}

function Test-HostedControls {
    foreach ($finished in $false,$true) {
        $r=[ordered]@{Fault='';Letters=1}
        foreach($name in $script:hostedFlags){
            $r[$name]=($name -notin 'Cancelled','Ended','Cleared','Complete' -or $finished)
        }
        if (!(Test-HostedReceipt ([pscustomobject]$r) $finished)){throw 'invalid hosted control'}
        foreach($name in $script:hostedFlags){
            if ($name -eq 'Processed'){continue}
            $r[$name]=!$r[$name]
            if (Test-HostedReceipt ([pscustomobject]$r) $finished){throw 'incomplete hosted receipt accepted'}
            $r[$name]=!$r[$name]
        }
        foreach ($bad in 0,2,'1',$true) {
            $r.Letters=$bad
            if (Test-HostedReceipt ([pscustomobject]$r) $finished){throw 'unverified hosted letter'}
        }
        $r.Letters=1
        $r.Fault='unmarked'
        if (Test-HostedReceipt ([pscustomobject]$r) $finished){throw 'foreign hosted input accepted'}
        $r.Fault=''
        $r.Unknown=1
        if (Test-HostedFields ([pscustomobject]$r)){throw 'unexpected hosted field'}
    }
}

function Invoke-HostedCommand([ValidateSet('begin','press','state','cancel','finish')][string]$Verb) {
    Assert-ScrollCard $hwnd
    $proc=$desktopSource.Process
    $argsList=$proc.StartInfo.ArgumentList
    if (!$hostedTrial -or $case -cne 'InputHosted' -or $argsList.Count -ne 1 -or
        $argsList[0] -cne '--surface-hosted' -or $proc.MainModule.FileName -ine $fixtureExe -or
        $proc.StartInfo.Environment['LEXIFT_DESKTOP_FIXTURE'] -cne '1' -or
        ($Verb -ceq 'press' -and [Desktop]::GetForegroundWindow() -ne $hwnd)){
        throw 'unexpected hosted source'
    }
    $proc.StandardInput.WriteLine("hosted $scale $Verb")
    $reply=Read-OcrSourceReply $proc
    if ($Verb -ceq 'begin') {
        if ($reply.Ok -isnot [bool] -or !$reply.Ok){throw 'hosted input not armed'}
        return
    }
    if (!(Test-HostedFields $reply)){throw 'invalid hosted receipt'}
    if ($Verb -cne 'state' -or !$reply.Clean -or !$reply.Focused) {
        Write-Record 'hosted.jsonl' @{stage=$stage;command=$Verb;receipt=$reply}
    }
    if (!$reply.Ok -or !$reply.Focused -or !$reply.Clean -or $reply.Fault -cne ''){
        throw 'hosted source rejected input'
    }
    return $reply
}

function Wait-HostedReceipt([bool]$Finished) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    for ($i=0;$i -lt 48;$i++){
        $receipt=Invoke-HostedCommand state
        if (Test-HostedReceipt $receipt $Finished) {
            Write-Record 'hosted.jsonl' @{stage=$stage;command='state';receipt=$receipt}
            return
        }
        if ($watch.ElapsedMilliseconds -ge 1550){break}
        [Threading.Thread]::Sleep(35)
    }
    Write-Record 'hosted.jsonl' @{stage=$stage;command='timeout';receipt=$receipt}
    throw 'hosted composition incomplete'
}

function Confirm-HostedProgress([int]$Delta) {
    Assert-ScrollCard $hwnd
    Assert-ScrollExclusions
    if ([Desktop]::GetForegroundWindow() -ne $hwnd -or (Read-ScrollLoss $lossToken) -cne 'not-reported'){
        throw 'hosted sampling lost'
    }
    Wait-ScrollSize $Delta
    Assert-ScrollExclusions
    if ([Desktop]::GetForegroundWindow() -ne $hwnd -or (Read-ScrollLoss $lossToken) -cne 'not-reported'){
        throw 'hosted sampling lost'
    }
    Write-Record 'checks.jsonl' @{stage=$stage;growth=$Delta;foreground_preserved=$true;excluded=4;paused=$false}
}

function Stop-HostedComposition {
    $cancelled=Invoke-HostedCommand cancel
    if (!$cancelled.Cancelled){throw 'hosted cancellation refused'}
    Wait-HostedReceipt $true
    $finished=Invoke-HostedCommand finish
    if (!(Test-HostedReceipt $finished $true)){throw 'hosted composition incomplete'}
}

function Test-HostedInput {
    $script:stage="$tag/hosted-arm"
    $hwnd=$desktopSource.Foreground
    $fixtureExe=[IO.Path]::Combine($root,'target','platform-check','release','examples','desktop_probe.exe')
    Assert-ScrollCard $hwnd
    Assert-ScrollExclusions
    if ([Desktop]::GetForegroundWindow() -ne $bar -or !$lossToken){throw 'hosted start lost focus'}
    $fixtureHash=(Get-FileHash -LiteralPath $fixtureExe -Algorithm SHA256).Hash
    Write-Record 'hosted.jsonl' @{stage=$stage;fixture_sha256=$fixtureHash;dpi=$scale;axis=$axis}
    Invoke-HostedCommand begin
    Test-ScrollPointer $hwnd
    $script:stage="$tag/hosted-letter"
    $pressed=Invoke-HostedCommand press
    if (!$pressed.Sent -or !$pressed.Context -or !$pressed.Pointer){throw 'hosted key blocked'}
    try {
        [Threading.Thread]::Sleep(195)
        Wait-HostedReceipt $false
        [Threading.Thread]::Sleep(195)
        Confirm-HostedProgress 40
        # Keep the real composition open through the next accepted extension.
        $script:stage="$tag/hosted-held"
        Show-Document 335
        Confirm-HostedProgress 95
        Wait-HostedReceipt $false
    } catch {
        $failure=$_
        # Only a complete, still-owned, uncommitted synthetic preedit is
        # cancellable. Never press a recovery key or resume the recorder.
        try {
            $current=Invoke-HostedCommand state
            if (Test-HostedReceipt $current $false){Stop-HostedComposition}
        } catch {
            Write-Record 'hosted.jsonl' @{stage=$stage;cleanup_confirmed=$false}
        }
        throw $failure
    }
    $script:stage="$tag/hosted-cancel"
    Stop-HostedComposition
    Confirm-HostedProgress 95
    $script:stage="$tag/hosted-after"
    Show-Document 390
    Confirm-HostedProgress 150
    if ((Get-FileHash -LiteralPath $fixtureExe -Algorithm SHA256).Hash -cne $fixtureHash){
        throw 'hosted source changed'
    }
    [Desktop]::Click($app.Id,$bar,($bounds.Left+50),($bounds.Bottom-14))
    [void](Wait-Window $scrollTitle)
    Copy-Scroll 240 390
}
