# Pure geometry checks. A regular inside-editor anchor needs no exception.
# When the candidate is wider than the entire editor, require the native
# EDIT with the same input and provider to reproduce right-edge clamping.
function Test-CompoundClamp($Sample,$Reference) {
    if ($null -eq $Reference -or !$Sample.inside -or !$Reference.inside) {return $false}
    $width,$height=$Sample.span
    $right=$Sample.room[0]
    $limit=[Math]::Round(2*$Sample.dpi/96,[MidpointRounding]::AwayFromZero)
    return $Sample.dpi -eq $Sample.expected -and $Sample.dpi -eq $Reference.dpi -and
        $Reference.left_overhang -gt 0 -and $Reference.width -gt $Reference.client_width -and
        $width -eq $Reference.width -and $height -eq $Reference.height -and
        $right -eq $Reference.room -and $right -ge 0 -and $right -le $limit -and
        $width -gt $Sample.size[0] -and $Sample.anchor[0] -lt 0 -and
        $Sample.anchor[0]+$width -ge $Sample.size[0]
}

function Test-CompoundClampControls {
    $sample=@{dpi=96;expected=96;inside=$true;span=@(572,41);anchor=@(-46,141);size=@(508,376);room=@(1,214)}
    $reference=@{dpi=96;inside=$true;width=572;height=41;left_overhang=109;client_width=444;room=1}
    if (!(Test-CompoundClamp $sample $reference) -or (Test-CompoundClamp $sample $null)) {
        throw 'clamp requires a matching reference'
    }
    foreach ($row in @(@{dpi=120},@{inside=$false},@{width=571},@{height=40},
                       @{left_overhang=0},@{client_width=572},@{room=2})) {
        $bad=$reference.Clone()
        foreach ($key in $row.Keys) {$bad[$key]=$row[$key]}
        if (Test-CompoundClamp $sample $bad) {throw 'invalid clamp reference accepted'}
    }
    foreach ($row in @(@{expected=120},@{inside=$false},@{anchor=@(0,141)},@{anchor=@(-65,141)},
                       @{size=@(572,376)},@{room=@(-1,214)},@{room=@(4,214)})) {
        $bad=$sample.Clone()
        foreach ($key in $row.Keys) {$bad[$key]=$row[$key]}
        $replay=$reference.Clone()
        $replay.room=$bad.room[0]
        if (Test-CompoundClamp $bad $replay) {throw 'invalid clamp sample accepted'}
    }
}
