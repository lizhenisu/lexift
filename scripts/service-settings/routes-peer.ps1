# A bounded stdin protocol arms exactly one expected request sequence. Nothing
# from the app's request headers, TOML contents or submitted text is logged.
function Invoke-RoutePeer {
    param([Parameter(Mandatory)][string]$Command)
    if ($null -eq $server -or $server.HasExited) {throw 'route peer unavailable'}
    $server.StandardInput.WriteLine($Command)
    $server.StandardInput.Flush()
    $line=$server.StandardOutput.ReadLineAsync()
    if (!$line.Wait(3200) -or !$line.Result -or $line.Result.Length -gt 131072) {throw 'route peer timeout'}
    $reply=$line.Result | ConvertFrom-Json -Depth 10
    $count=$reply.requests.Count
    if ($count -lt $script:routeLogged -or $count -gt 64) {throw 'invalid route sequence'}
    while ($script:routeLogged -lt $count) {
        $record=$reply.requests[$script:routeLogged]
        if ($record.seq -ne ($script:routeLogged+1) -or !$record.exact_headers) {throw 'invalid request receipt'}
        if ($script:routeLogging) {Write-Record 'requests.jsonl' $record}
        $script:routeLogged++
    }
    if ($reply.rejected -ne 0) {
        if ($script:routeLogging) {
            Write-Record 'peer-error.jsonl' @{route=$reply.route; phase=$reply.phase; failure=$reply.failure; rejected=$reply.rejected}
        }
        throw "unexpected route traffic ($($reply.failure))"
    }
    return $reply
}

function Start-RoutePeer {
    $script:routeLogged=0
    $process=[Diagnostics.Process]::new()
    $info=$process.StartInfo
    $info.FileName=(Get-Command python -CommandType Application | Select-Object -First 1).Source
    foreach ($arg in '-I','-B',$fixture,'--serve') {$info.ArgumentList.Add($arg)}
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.WindowStyle='Hidden'
    $info.RedirectStandardInput=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    if (!$process.Start()) {$process.Dispose();throw 'route peer failed to launch'}
    $script:server=$process
    $line=$server.StandardOutput.ReadLineAsync()
    if (!$line.Wait(3500) -or $line.Result -notmatch '^[1-9][0-9]{1,4}$' -or [int]$line.Result -gt 65535) {
        throw 'route peer port'
    }
    $script:port=[int]$line.Result
    $script:probeKey='rkey-'+[Guid]::NewGuid().ToString('N')
    $script:probeHeader='rmark-'+[Guid]::NewGuid().ToString('N')
    [void](Invoke-RoutePeer "init $probeKey $probeHeader")
}

function Stop-RoutePeer {
    if ($null -eq $script:server) {return}
    try {
        $last=Invoke-RoutePeer stats
        if ($script:routeLogging) {
            Write-Record 'peer.json' @{count=$last.requests.Count; rejected=$last.rejected; pending=$last.pending}
        }
        $server.StandardInput.WriteLine('quit')
        $server.StandardInput.Close()
        if (!$server.WaitForExit(3500) -or $server.ExitCode -ne 0) {throw 'route peer exit'}
    } finally {
        if (!$server.HasExited) {$server.Kill();[void]$server.WaitForExit(2000)}
        $server.Dispose()
        $script:server=$null
    }
}

function Start-RoutePhase {
    param([string]$Route,[ValidateSet('check','sync','submit','missing','blocked','recover')][string]$Phase)
    $script:stage="$Route/$Phase"
    $reply=Invoke-RoutePeer "$Route $Phase"
    $expected=1
    if ($Route -in 'lm-chat','lm-responses' -and $Phase -ne 'check') {$expected++}
    if ($Phase -in 'submit','recover') {$expected++}
    if ($Phase -eq 'missing') {$expected=0}
    if ($reply.route -cne $Route -or $reply.phase -cne $Phase -or $reply.pending -ne $expected) {
        throw 'fixture plan and UI action disagree'
    }
    $script:routeStart=$reply.requests.Count
    $script:routeExpected=$expected
}

function Complete-RoutePhase {
    param([string]$Route,[string]$Phase)
    $script:stage="$Route/$Phase"
    $reply=Invoke-RoutePeer stats
    if ($reply.phase -cne $Phase -or $reply.route -cne $Route -or $reply.pending -ne 0 -or
        $reply.requests.Count -ne ($script:routeStart+$script:routeExpected)) {throw 'incomplete route sequence'}
    $seq=@()
    for ($idx=$script:routeStart;$idx -lt $reply.requests.Count;$idx++) {
        $entry=$reply.requests[$idx]
        if ($entry.route -cne $Route -or $entry.phase -cne $Phase) {throw 'misattributed request'}
        $seq+=$entry.seq
    }
    if ($script:routeLogging) {
        Write-Record 'phases.jsonl' @{route=$Route; phase=$Phase; seq=$seq; count=$seq.Count; exact_order=$true}
    }
    if ($Phase -in 'submit','recover') {
        $last=$reply.requests[-1]
        if ($last.verb -cne 'POST' -or !$last.prompt_verified) {throw 'generation receipt missing'}
        return $last
    }
}

function Read-RouteRows([string]$File) {
    foreach ($line in [IO.File]::ReadAllLines((Join-Path $evidence $File))) {
        $line | ConvertFrom-Json -Depth 10
    }
}

# Rejoin what was actually persisted after the client exits. A screenshot or
# server response alone cannot prove the app exposed the complete translation.
function Assert-RouteReport {
    param([string]$Provider,[int]$Total)
    $script:stage="$Provider/report"
    $rows=@(Read-RouteRows 'requests.jsonl')
    $receipts=@(Read-RouteRows 'receipts.jsonl')
    $profiles=@(Read-RouteRows 'profiles-verified.jsonl')
    $phases=@(Read-RouteRows 'phases.jsonl')
    $prefix=if ($Provider -eq 'lmstudio') {'lm'} else {'ds'}
    $expected=@("$prefix-native/submit","$prefix-chat/submit","$prefix-chat/blocked",
                "$prefix-chat/recover","$prefix-responses/submit")
    $submitted=@($rows | Where-Object verb -eq 'POST')
    if ($rows.Count -ne $Total -or $receipts.Count -ne $expected.Count -or
        $profiles.Count -ne 3 -or $submitted.Count -ne 4) {throw 'incomplete route evidence'}
    $next=1
    foreach ($section in $phases) {
        foreach ($seq in $section.seq) {
            $request=$rows[$next-1]
            if ($seq -ne $next -or $request.seq -ne $next -or !$request.exact_headers -or
                $request.route -cne $section.route -or $request.phase -cne $section.phase) {
                throw 'misordered route evidence'
            }
            $next++
        }
    }
    if ($next -ne $Total+1) {throw 'unaccounted route requests'}
    for ($i=0;$i -lt $receipts.Count;$i++) {
        $receipt=$receipts[$i]
        $key="$($receipt.route)/$($receipt.phase)"
        $saved=@($profiles | Where-Object route -eq $receipt.route)
        $section=@($phases | Where-Object {$_.route -eq $receipt.route -and $_.phase -eq $receipt.phase})
        if ($key -cne $expected[$i] -or $saved.Count -ne 1 -or $section.Count -ne 1 -or
            $saved[0].sha256 -cne $receipt.settings_sha256 -or $receipt.provider -cne $Provider -or
            $receipt.first_seq -ne $section[0].seq[0] -or $receipt.last_seq -ne $section[0].seq[-1]) {
            throw 'receipt missing settings or request chain'
        }
        $name="$tag-$($receipt.route)-$($receipt.phase).png"
        if ($receipt.screenshot -cne $name -or
            (Get-FileHash -LiteralPath (Join-Path $evidence $name)).Hash -cne $receipt.screenshot_sha256) {
            throw 'missing or changed application screenshot'
        }
        $last=$rows[$receipt.last_seq-1]
        if ($receipt.phase -eq 'blocked') {
            if (!$receipt.blocked -or $receipt.output_sha256 -or $receipt.generation_seq -or
                $last.verb -cne 'GET') {throw 'rejected model has a generation receipt'}
        } elseif ($receipt.blocked -or $last.verb -cne 'POST' -or $last.seq -ne $receipt.generation_seq -or
            $last.model -cne $receipt.model -or $last.input_sha256 -ine $receipt.input_sha256 -or
            $last.output_sha256 -ine $receipt.output_sha256) {throw 'client and request evidence do not match'}
    }
    Write-Record 'report.json' @{provider=$Provider; locale=$locale; dpi=$scale; settings_dpi=$requestedDpi
        requests=$Total; submitted=$submitted.Count; blocked=1; profiles=$profiles.Count
        matched_receipts=$receipts.Count; verified_screenshots=$receipts.Count; release_sha256=$Sha256}
}
