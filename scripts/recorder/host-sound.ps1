# Dedicated production-control layout checks on the existing synthetic
# recording fixture. Keep geometry and booleans only, never the UIA text.
using namespace Lexift.Appearance

function Save-SoundControls([IntPtr]$Preview,[bool]$Compact) {
    $zh=$Language -ceq 'zh'
    $mode=if ($Audio) {$OutputSound} else {'Absent'}
    $listen=if (!$Audio) {
        if ($zh) {'没有音轨'} else {'No audio track'}
    } elseif ($mode -ceq 'Remove') {
        if ($zh) {'已移除音轨'} else {'Audio removed'}
    } elseif ($zh) {'开启试听'} else {'Unmute preview'}
    $voice=if ($zh) {'成品声音'}else{'Export audio'}
    $option=switch ($mode) {
        'Original' {if ($zh) {'原声'}else{'Original'}}
        'Half' {if ($zh) {'50% 音量'}else{'50% volume'}}
        'Remove' {if ($zh) {'移除音轨'}else{'Remove audio'}}
        'Absent' {if ($zh) {'没有音轨'}else{'No audio track'}}
        default {throw 'unknown audio choice'}
    }
    $silent=$mode -in 'Absent','Remove'
    [void](Wait-RecordControl $Preview 'video-mute' -Disabled:$silent)
    [void](Wait-RecordControl $Preview 'video-audio' -Disabled:(!$Audio))
    [void](Wait-RecordControl $Preview 'video-save')
    if ([Desktop]::DwmFlush() -ne 0){throw 'audio layout flush failed'}
    $area=[Desktop]::Client($app.Id,$Preview)
    $dpi=[Desktop]::GetDpiForWindow($Preview)
    $ui=Read-RecordControls $Preview
    $items=@()
    foreach ($part in 'play','mute','position','crop','speed','audio','save') {
        $key="video-$part"
        if (!$ui.ContainsKey($key)) {throw 'missing preview action'}
        $box=$ui[$key]
        $items+=@{id=$part;x=$box.x-$area.Left;y=$box.y-$area.Top;width=$box.width;height=$box.height;
                   enabled=[bool]$box.enabled}
    }
    $mute=$ui['video-mute']
    $track=$ui['video-audio']
    if ($mute.name -cne $listen -or ($track.name -creplace '\s+',' ') -cne "$voice $option" -or
        $mute.enabled -eq $silent -or $track.enabled -ne [bool]$Audio) {
        throw 'wrong preview or export audio state'
    }
    $stem=if ($Compact){'compact'}else{'audio-wide'}
    [void](Save-Client $Preview $stem)
    $after=[Desktop]::Client($app.Id,$Preview)
    $again=Read-RecordControls $Preview
    if ($area.Left -ne $after.Left -or $area.Top -ne $after.Top -or
        $area.Width -ne $after.Width -or $area.Height -ne $after.Height -or
        $dpi -ne [Desktop]::GetDpiForWindow($Preview)) {throw 'preview moved during audio check'}
    foreach ($item in $items) {
        $key="video-$($item.id)"
        if (!$again.ContainsKey($key)) {throw 'preview action retired'}
        foreach ($property in 'name','enabled','x','y','width','height') {
            if ($again[$key].$property -cne $ui[$key].$property) {throw 'preview action changed'}
        }
    }
    Write-Record 'sound-layout.jsonl' @{compact=$Compact;dpi=$dpi;width=$area.Width;height=$area.Height;
        mode=$mode;listen_checked=$true;output_checked=$true;stable=$true;items=$items;
        sha256=(Get-FileHash -LiteralPath (Join-Path $evidence "$stem.png")).Hash}
}
