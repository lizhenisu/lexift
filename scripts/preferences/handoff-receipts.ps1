# No UI dependencies. The pure negative controls also run under compound -Check.
function Assert-HandoffClient([object]$Row,[int]$Number) {
    $fields=@('accepted','callbacks','index','resumed','revision','session')
    if (($Row.PSObject.Properties.Name | Sort-Object) -join ',' -cne ($fields -join ',')) {
        throw 'unexpected receipt fields'
    }
    foreach ($key in $fields) {
        if ($Row.$key -isnot [long] -and $Row.$key -isnot [int]) {throw 'invalid receipt counter'}
    }
    $expected=[int]($Number -in 2,4)
    if ($Number -notin 1,2,3,4 -or $Row.index -ne $Number -or $Row.session -lt 1 -or $Row.revision -lt 1 -or
        $Row.resumed -ne $expected -or $Row.callbacks -ne $expected -or $Row.accepted -ne $expected) {
        throw "wrong finish counts for request $Number"
    }
}

function Assert-HandoffReceipts([object[]]$Clients,[object[]]$Responses) {
    if ($Clients.Count -ne 4 -or $Responses.Count -ne 4) {throw 'incomplete handoff ledger'}
    $order=1,2,4,3
    for ($i=0;$i -lt 4;++$i) {
        Assert-HandoffClient $Clients[$i] ($i+1)
        $reply=$Responses[$i]
        $held=$order[$i] -in 1,3
        if ($reply.index -ne $order[$i] -or $reply.held -isnot [bool] -or $reply.held -ne $held -or
            !($reply.state -ceq 'written' -or ($held -and $reply.state -ceq 'closed'))) {
            throw 'out-of-order or undelivered peer response'
        }
    }
    if ($Clients[0].session -ne $Clients[1].session -or $Clients[0].revision -ge $Clients[1].revision -or
        $Clients[1].session -eq $Clients[2].session -or $Clients[1].session -eq $Clients[3].session -or
        $Clients[2].session -eq $Clients[3].session) {throw 'lost document identity or revision'}
}

function Test-HandoffContracts {
    $clients=@(1..4 | ForEach-Object {
        $success=[int]($_ -in 2,4)
        [pscustomobject]@{index=$_; session=@(2,2,3,4)[$_-1]; revision=$_; resumed=$success
            callbacks=$success; accepted=$success}
    })
    $replies=@(1,2,4,3 | ForEach-Object {
        [pscustomobject]@{index=$_; held=($_ -in 1,3); state=if ($_ -eq 3) {'closed'} else {'written'}}
    })
    Assert-HandoffReceipts $clients $replies
    foreach ($fault in 'resumed','callbacks','accepted','missing','extra','reused','source','revision','order','closed','gate') {
        $bad=@($clients | ForEach-Object {$_.PSObject.Copy()})
        $out=@($replies | ForEach-Object {$_.PSObject.Copy()})
        switch ($fault) {
            'missing' {$bad=$bad[0..2]}
            'extra' {$bad+=$bad[0]}
            'reused' {$bad[3].session=$bad[2].session}
            'source' {$bad[1].session=5}
            'revision' {$bad[1].revision=$bad[0].revision}
            'order' {$out=$out[0,1,3,2]}
            'closed' {$out[2].state='closed'}
            'gate' {$out[0].held=$false}
            default {$bad[2].$fault=1}
        }
        try {Assert-HandoffReceipts $bad $out} catch {continue}
        throw "counterexample was accepted: $fault"
    }
}

function Get-HandoffReceipt([int]$Number) {
    $path=Join-Path $directory "ime-handoff-$Number.json"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ($timer.ElapsedMilliseconds -lt 3700) {
        if ([IO.File]::Exists($path)) {
            $item=Get-Item -LiteralPath $path
            if ($item.Length -gt 384 -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw 'unexpected client receipt'
            }
            try {$line=[IO.File]::ReadAllText($path)}
            catch [IO.IOException] {$line=''}
            if ($line.EndsWith('}')) {
                $row=ConvertFrom-Json -InputObject $line
                Assert-HandoffClient $row $Number
                return $row
            }
        }
        [Threading.Thread]::Sleep(22)
    }
    throw "missing finish receipt $Number"
}

function Release-HandoffResponse([ValidateSet(1,3)][int]$Number) {
    # The UI cancellation must precede release. The transport may observe
    # either a closed socket or a successful send to a disconnected client.
    [void](Get-HandoffReceipt $Number)
    $path=Join-Path $evidence 'responses.jsonl'
    $prior=if ($Number -eq 1) {0} else {3}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $lines=Read-PeerLedger $path
        if ($server.HasExited -or $lines.Length -gt $prior) {throw 'early peer reply'}
        if ($lines.Length -eq $prior -and (!$prior -or $lines[-1].EndsWith('}'))) {break}
        if ($timer.ElapsedMilliseconds -gt 1800) {throw 'missing earlier reply'}
        [Threading.Thread]::Sleep(18)
    } while ($true)
    [IO.File]::Open((Join-Path $evidence "release-$Number"),[IO.FileMode]::CreateNew).Dispose()
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $lines=Read-PeerLedger $path
        if ($server.HasExited -or $lines.Length -gt ($prior+1)) {throw 'unexpected peer termination or response'}
        if ($lines.Length -eq ($prior+1) -and $lines[-1].EndsWith('}')) {
            $row=ConvertFrom-Json -InputObject $lines[-1]
            if ($row.index -ne $Number -or !$row.held -or $row.state -cnotin 'written','closed') {
                throw 'unexpected delayed reply'
            }
            return
        }
        [Threading.Thread]::Sleep(18)
    } while ($timer.ElapsedMilliseconds -lt 2800)
    throw 'peer did not release response'
}

function Complete-HandoffLedger {
    if ($null -ne $app) {throw 'host must exit before sealing the ledger'}
    Stop-CompoundPeer
    $files=@(Get-ChildItem -LiteralPath $directory -File -Filter 'ime-handoff-*.json')
    if ($files.Count -ne 4 -or (Get-RequestCount) -ne 4) {throw 'late or duplicate translation'}
    $clients=@(1..4 | ForEach-Object {Get-HandoffReceipt $_})
    $rows=@([IO.File]::ReadAllLines($requests) | ForEach-Object {ConvertFrom-Json -InputObject $_})
    $samples='  测试 β🚀  ',$editorRef.value,'Replay','Replay'
    for ($i=0;$i -lt 4;++$i) {
        $row=$rows[$i]
        if ($row.index -ne $clients[$i].index -or $row.status -ne 200 -or
            $row.source -cne 'AUTO' -or $row.target -cne 'ZH-HANS' -or $row.input -ine (Get-TextDigest $samples[$i])) {
            throw 'peer request does not match its client receipt'
        }
    }
    $responses=@([IO.File]::ReadAllLines((Join-Path $evidence 'responses.jsonl')) |
        ForEach-Object {ConvertFrom-Json -InputObject $_})
    Assert-HandoffReceipts $clients $responses
    $totals=@{}
    foreach ($field in 'resumed','callbacks','accepted') {
        $totals[$field]=($clients | Measure-Object -Property $field -Sum).Sum
    }
    Write-Record 'handoff.json' @{profile=$identity; requests=(Get-RequestCount); clients=$clients
        peer=$responses; totals=$totals; stale_callbacks=($clients[0].callbacks+$clients[2].callbacks)}
}
