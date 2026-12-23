# Arithmetic only. No capture, input or process access in these checks.
function Convert-PaintObservation($Report,[ValidateSet('Paired','Quiet')][string]$Kind) {
    $r=$Report
    foreach ($key in 'Arm','Baseline','Ready','Input','Sent','Field','Result','Flush','Stop',
        'HeightFrame','Matched','Received','Copied','ReferenceA','ReferenceB','FrameCount',
        'Eligible','Early','IconDelta','TextDelta','CaptureOffsetAbsMax'){
        if (($r.$key -isnot [long] -and $r.$key -isnot [int]) -or $r.$key -lt 0){throw 'invalid capture count'}
    }
    if ($r.Arm -le 0 -or $r.Arm -gt $r.Baseline -or $r.Baseline -gt $r.Ready -or $r.Ready -gt $r.Input -or
        $r.Input -gt $r.Sent -or $r.Sent -gt $r.Field -or $r.Field -gt $r.Result -or
        $r.Result -gt $r.Flush -or $r.Flush -gt $r.Stop -or $r.Stop -ge $r.ReferenceA -or
        $r.ReferenceA -ge $r.ReferenceB -or $r.Sent -gt $r.HeightFrame -or
        $r.HeightFrame -gt $r.Matched -or ($r.Matched -gt $r.Stop -or $r.Sent -gt $r.Received) -or
        $r.Received -gt $r.Copied -or $r.Copied -gt $r.Stop -or
        $r.CaptureOffsetAbsMax -gt 1500000 -or $r.CaptureOffsetAbsMax -lt [math]::Abs($r.Received-$r.Matched) -or $r.FrameCount -gt 256 -or
        $r.Eligible -lt 1 -or $r.Eligible -gt $r.FrameCount -or $r.Early -ne 0 -or
        $r.IconDelta -lt 8 -or $r.TextDelta -lt 64 -or
        ($Kind -eq 'Quiet' -and $r.Field-$r.Sent -lt 1800000)) {throw 'inconsistent capture observation'}
    return [ordered]@{
        diagnostic=$true; mode=$Kind; frames=$r.FrameCount; eligible=$r.Eligible
        changed_icon=$r.IconDelta; changed_label=$r.TextDelta
        prepare_ms=($r.Ready-$r.Arm)/10000.0; ready_to_input_ms=($r.Input-$r.Ready)/10000.0
        send_ms=($r.Sent-$r.Input)/10000.0
        value_ms=($r.Field-$r.Input)/10000.0; result_ms=($r.Result-$r.Input)/10000.0
        flush_ms=($r.Flush-$r.Input)/10000.0; deferred_uia=($Kind -eq 'Quiet')
        first_height_ms=($r.HeightFrame-$r.Input)/10000.0
        matching_frame_ms=($r.Matched-$r.Input)/10000.0
        received_minus_frame_ms=($r.Received-$r.Matched)/10000.0
        received_ms=($r.Received-$r.Input)/10000.0; copied_ms=($r.Copied-$r.Input)/10000.0
        result_minus_frame_ms=($r.Result-$r.Matched)/10000.0
        capture_offset_abs_max_ms=$r.CaptureOffsetAbsMax/10000.0
        observed_until_ms=($r.Stop-$r.Input)/10000.0
        reference_gap_ms=($r.ReferenceB-$r.ReferenceA)/10000.0
    }
}

function Test-PaintObservation {
    $sample=@{Arm=100;Baseline=110;Ready=165;Input=200;Sent=300;Field=40200;Result=340200
        Flush=360200;Stop=2600200;HeightFrame=81000;Matched=95200;Received=97000;Copied=115000
        ReferenceA=3210000;ReferenceB=3810000;FrameCount=7;Eligible=4;Early=0
        IconDelta=30;TextDelta=256;CaptureOffsetAbsMax=2000}
    $result=Convert-PaintObservation $sample Paired
    if ($result.matching_frame_ms -ne 9.5 -or $result.result_minus_frame_ms -ne 24.5 -or
        $result.deferred_uia -or $result.prepare_ms -ne 0.0065){throw 'bad test clock'}
    $quiet=$sample.Clone()
    $quiet.Field=2000200; $quiet.Result=2020200; $quiet.Flush=2050200
    if (!(Convert-PaintObservation $quiet Quiet).deferred_uia){throw 'bad deferred observation'}
    try {$null=Convert-PaintObservation $sample Quiet; $accepted=$true} catch {$accepted=$false}
    if ($accepted){throw 'missing delay accepted'}
    $ahead=$sample.Clone()
    $ahead.Field=10000; $ahead.Result=20000; $ahead.Flush=30000
    if ((Convert-PaintObservation $ahead Paired).result_minus_frame_ms -ge 0){throw 'UIA lead discarded'}
    $lead=$sample.Clone()
    $lead.Received=94000
    if ((Convert-PaintObservation $lead Paired).received_minus_frame_ms -ne -0.12){throw 'bad compositor lead'}
    $lead.CaptureOffsetAbsMax=100
    try {$null=Convert-PaintObservation $lead Paired; $accepted=$true} catch {$accepted=$false}
    if ($accepted){throw 'inconsistent negative offset accepted'}
    $bad=@{Arm=116;Ready=202;Sent=81001;HeightFrame=96000;Matched=100000;Received=120000
        Copied=2600300;Field=340201;Result=360201;Stop=3210000;ReferenceB=3200000
        FrameCount=257;Eligible=8;Early=1;IconDelta=7;TextDelta=63;CaptureOffsetAbsMax=100}
    foreach ($key in $bad.Keys) {
        $broken=$sample.Clone()
        $broken[$key]=$bad[$key]
        try {$null=Convert-PaintObservation $broken Paired} catch {continue}
        throw 'bad diagnostic accepted'
    }
}
