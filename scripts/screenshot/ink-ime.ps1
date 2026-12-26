using namespace Lexift.Appearance

# Reference behavior is measured on the same display with an owned EDIT. No
# input-language switching, clipboard operation or candidate-window capture.
function Get-InkImeReference([int]$Scale) {
    $origin=$displays | Where-Object Dpi -eq $Scale
    $other=$displays | Where-Object Dpi -ne $Scale
    $ref=@{}
    try {
        foreach ($action in 'escape','enter','space') {
            $answer=Test-ReferenceEdit $origin $action
            if ($answer.dpi -ne $Scale -or !$answer.dismissed -or
                ($action -eq 'escape' -and !$answer.empty) -or
                ($action -eq 'space' -and !$answer.chinese) -or
                ($action -eq 'enter' -and !$answer.chinese -and !$answer.pinyin)) {
                throw 'unexpected reference EDIT behavior'
            }
            $ref[$action]=$answer
        }
        $ref['ctrl-enter']=Get-CompoundReference 'ctrl-enter'
        return $ref
    } catch {
        $unavailable=$_.Exception.GetBaseException().Message -match 'Chinese IME unavailable|EDIT baseline unavailable|candidate unavailable|no native reference candidate|Caps Lock is on'
        Write-Record 'coverage.json' @{dpi=$Scale; stage=$stage; unavailable=$unavailable}
        throw
    }
}

function Invoke-InkPreedit([IntPtr]$Window,[int]$Scale,[string]$Action,$Ref,[string]$Prefix) {
    $script:stage="$Scale-ime-$Action"
    Wait-InkText $Window $Prefix
    $field=(Wait-Controls $Window @('anno-text-input','anno-text-editor'))['anno-text-input']
    if (!$field.focused) {throw 'editor did not retain focus'}
    $display=$displays | Where-Object Dpi -eq $Scale
    $candidate=Start-CompoundPreedit $Window $Ref.provider $display
    $popup=[ShellProbe]::Rect($candidate)
    $client=[Desktop]::Client($app.Id,$Window)
    $dx=$popup.Left-($client.Left+$field.x)
    $dy=$popup.Top-($client.Top+$field.y)
    $pad=$display.Scale(16)
    if ($dx -lt -$pad -or $dy -lt -$pad -or $dx -gt ($field.width+$pad) -or
        $dy -gt ($field.height+$pad)) {throw 'candidate far from inline input'}
    if ($Action -eq 'ctrl-enter') {
        [ShellProbe]::Chord($Window,$app.Id,17,13)
        [Threading.Thread]::Sleep(290)
        if ([ShellProbe]::Shown($candidate) -ne $Ref.retained) {throw 'Ctrl+Enter differs from native EDIT'}
        if ($Ref.retained) {[ShellProbe]::Chord($Window,$app.Id,27)}
        $expected=$Ref.value
    } else {
        $key=@{escape=27;enter=13;space=32}[$Action]
        [ShellProbe]::Chord($Window,$app.Id,$key)
        $expected=if ($Ref.empty) {$Prefix} elseif ($Ref.chinese) {$Prefix+'设置'} else {$Prefix+'shezhi'}
    }
    [Threading.Thread]::Sleep(280)
    if ([ShellProbe]::Shown($candidate)) {throw 'composition still active'}
    Wait-InkText $Window $expected
    Write-Record 'composition.jsonl' @{
        stage=$stage; dpi=$Scale; action=$Action; match=$true; focused=$true
        dismissed=$true; relative=@($dx,$dy); origin=@($field.x,$field.y); size=@($field.width,$field.height)
        length=$expected.Length; line_break=$expected.IndexOf([char]10)
    }
}

function Test-InkIme([int]$Scale) {
    $reference=Get-InkImeReference $Scale
    $testPrefix='Review'+[char]10
    foreach($kind in 'ime','unicode') {
        $script:stage="$Scale-$kind-new"
        $pair=New-InkSheet $Scale
        $w=$pair.main
        Invoke-Control $w 'anno-text'
        [void](Wait-Controls $w @('anno-copy') @('anno-text'))
        Find-InkProperty $w font
        Set-InkSwatch $w 'D9472B'
        Find-InkProperty $w size
        Set-InkNumber $w size 28
        if ($kind -eq 'ime') {
            foreach($key in 'escape','enter','ctrl-enter') {
                $script:stage="$Scale-ime-open-$key"
                Click-InkPoint $w 168 93
                [void](Wait-Controls $w @('anno-text-input','anno-text-editor'))
                $prefix=if ($key -eq 'ctrl-enter') {'Seed-'} else {''}
                if ($prefix) {[Desktop]::Unicode($app.Id,$w,$prefix)}
                Invoke-InkPreedit $w $Scale $key $reference[$key] $prefix
                Send-Key $w 27
                Wait-Absent $w @('anno-text-input')
                if ((Wait-Controls $w @('anno-undo'))['anno-undo'].enabled) {
                    throw 'discarded text changed the document'
                }
            }
        }
        $script:stage="$Scale-$kind-lines"
        Click-InkPoint $w 122 80
        [void](Wait-Controls $w @('anno-text-input','anno-text-editor'))
        [Desktop]::Unicode($app.Id,$w,'Review')
        Wait-InkText $w 'Review'
        Send-Key $w 13
        Wait-InkText $w $testPrefix
        if ($kind -eq 'ime') {
            Invoke-InkPreedit $w $Scale 'space' $reference['space'] $testPrefix
        } else {
            [Desktop]::Unicode($app.Id,$w,'设置')
        }
        Wait-InkText $w ($testPrefix+'设置')
        # A visual sample only on the direct Unicode path, with no candidate.
        if ($kind -eq 'unicode') {Save-Client $w "$Scale-unicode-editor" | Out-Null}
        Send-Key $w 13 17
        Wait-Absent $w @('anno-text-input')
        if (!(Wait-Controls $w @('anno-undo'))['anno-undo'].enabled) {throw 'commit missing'}
        $script:stage="$Scale-$kind-output"
        $bitmap=Complete-Ink $pair -Original
        $bitmap.Dispose()
    }
    $actual=[Lexift.Installation.Native]::Hash((Join-Path $evidence "$Scale-ime-output-raw.png"))
    $expected=[Lexift.Installation.Native]::Hash((Join-Path $evidence "$Scale-unicode-output-raw.png"))
    if ($actual -cne $expected) {throw 'IME and Unicode exports differ'}
}
