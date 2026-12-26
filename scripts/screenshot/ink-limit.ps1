using namespace Lexift.Appearance
using namespace System.Windows.Automation

# Set only one of two fixed, synthetic values on the fixture's own focused
# field. No clipboard or lengthy burst of simulated keyboard input is needed.
function Set-InkBoundary([IntPtr]$Window,[switch]$Exceed) {
    $value=('文'*21845)+'a'
    $bytes=65536
    if ($Exceed) {$value+='b'; $bytes++}
    if ([Text.Encoding]::UTF8.GetByteCount($value) -ne $bytes -or
        ![Desktop]::Owned($app.Id,$Window) -or [Desktop]::GetForegroundWindow() -ne $Window) {
        throw 'inline input scope lost'
    }
    $condition=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'anno-text-input')
    $rootField=[AutomationElement]::FromHandle($Window)
    $fields=$rootField.FindAll([TreeScope]::Descendants, $condition)
    if ($fields.Count -ne 1) {throw 'expected a single field'}
    $field=$fields[0]
    $pattern=$null
    if (!$field.TryGetCurrentPattern([ValuePattern]::Pattern,[ref]$pattern) -or
        $pattern.Current.IsReadOnly -or $field.Current.ProcessId -ne $app.Id -or
        !$field.Current.HasKeyboardFocus -or $field.Current.IsPassword -or
        [Desktop]::GetForegroundWindow() -ne $Window -or ![Desktop]::Owned($app.Id,$Window)) {
        throw 'no owned editable value provider'
    }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $pattern.SetValue($value)
    Wait-InkText $Window $value
    $elapsed=$watch.ElapsedMilliseconds
    $ids=@('anno-text-input','anno-text-editor','anno-text-done','anno-text-cancel')
    if ($Exceed) {$ids+='anno-text-error'}
    $tree=Wait-Controls $Window $ids
    $inputField=$tree['anno-text-input']
    $done=$tree['anno-text-done']
    $cancel=$tree['anno-text-cancel']
    if (!$inputField.focused -or $done.enabled -eq $Exceed.IsPresent -or !$cancel.enabled -or
        $tree.ContainsKey('anno-text-error') -ne $Exceed.IsPresent) {
        throw 'field validation state'
    }
    $receipt=@{stage=$stage; bytes=$bytes; elapsed_ms=$elapsed; focused=$inputField.focused
        done=$done.enabled; cancel=$cancel.enabled; exact=$true}
    if ($Exceed) {
        $label=if ($Language -eq 'zh') {'文字超过 64 KiB，请缩短后重试。'} else {'Text exceeds 64 KiB. Shorten it to continue.'}
        $errorBox=$tree['anno-text-error']
        if ($errorBox.name -cne $label -or $errorBox.y -lt ($inputField.y+$inputField.height) -or
            $errorBox.y+$errorBox.height -gt [Math]::Min($cancel.y,$done.y)) {throw 'error placement or language'}
        $receipt.gaps=@(($errorBox.y-$inputField.y-$inputField.height),
            ([Math]::Min($cancel.y,$done.y)-$errorBox.y-$errorBox.height))
        Send-Key $Window 13 17
        Wait-InkText $Window $value
        $receipt.preserved=$true
        Save-Client $Window "$stage-limit" |Out-Null
    }
    Write-Record 'boundary.jsonl' $receipt
}

function Test-InkLimit([int]$Scale) {
    foreach($kind in 'repair','direct') {
        $script:stage="$Scale-$kind-new"
        $pair=New-InkSheet $Scale
        $w=$pair.main
        Invoke-Control $w 'anno-text'
        [void](Wait-Controls $w @('anno-copy') @('anno-text'))
        Find-InkProperty $w font
        Set-InkSwatch $w 'D9472B'
        Find-InkProperty $w size
        Set-InkNumber $w size 28
        if ($kind -eq 'repair') {
            $script:stage="$Scale-cancel"
            Click-InkPoint $w 98 164
            [void](Wait-Controls $w @('anno-text-input','anno-text-done'))
            Set-InkBoundary $w
            Set-InkBoundary $w -Exceed
            Send-Key $w 27
            Wait-Absent $w @('anno-text-input','anno-text-error')
            if ((Wait-Controls $w @('anno-undo'))['anno-undo'].enabled) {
                throw 'cancel created undo history'
            }
        }
        $script:stage="$Scale-$kind"
        Click-InkPoint $w 122 80
        [void](Wait-Controls $w @('anno-text-input','anno-text-done'))
        if ($kind -eq 'repair') {
            Set-InkBoundary $w -Exceed
            Send-Key $w 65 17
        }
        [Desktop]::Unicode($app.Id,$w,'Review')
        Wait-InkText $w 'Review'
        Send-Key $w 13
        Wait-InkText $w ('Review'+[char]10)
        [Desktop]::Unicode($app.Id,$w,'设置')
        Wait-InkText $w ('Review'+[char]10+'设置')
        Wait-Absent $w @('anno-text-error')
        $controls=Wait-Controls $w @('anno-text-input','anno-text-done')
        if (!$controls['anno-text-input'].focused -or !$controls['anno-text-done'].enabled) {
            throw 'editor did not recover'
        }
        if ($kind -eq 'repair') {Invoke-Control $w 'anno-text-done'}
        else {Send-Key $w 13 17}
        Wait-Absent $w @('anno-text-input','anno-text-error')
        if (!(Wait-Controls $w @('anno-undo'))['anno-undo'].enabled) {throw 'no committed text'}
        $script:stage="$Scale-$kind-output"
        $image=Complete-Ink $pair -Original
        $image.Dispose()
    }
}
