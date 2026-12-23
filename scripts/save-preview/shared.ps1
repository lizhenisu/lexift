using namespace Lexift.Appearance
using namespace Lexift.Installation

function Test-SiblingPresets {
    $scenario='shared'
    $customTitle=if ($zh){'Lexift Next · 自定义截图'}else{'Lexift Next · Custom screenshot'}
    $path=Join-Path $directory 'capture-parameters.toml'
    if ([IO.Path]::Exists($path)){throw 'nonempty preset fixture'}
    Open-Preview
    Set-PreviewInput 'picture-save-width' '200'
    Invoke-Preview 'picture-save-add-preset'
    $manager=Wait-Window $managerTitle
    Set-PreviewInput 'preset-name' 'Medium' $manager
    Invoke-Preview 'preset-save' $manager
    [void](Wait-Preview 'preset-row-1' $manager)
    Invoke-Preview 'preset-finish' $manager
    [void](Wait-Window $saveTitle)
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    if (![Lexift.Installation.Native]::Inspect($path,$false)){throw 'saved preset missing'}
    $before=[Lexift.Installation.Native]::Hash($path)
    # Select the named row directly to exercise selection invalidation when
    # its definition is changed from the custom screenshot sheet.
    Invoke-Preview 'picture-save-original'
    Invoke-Preview 'picture-save-sizes'
    Send-Key $dialog 40
    Send-Key $dialog 13
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Set-PreviewInput 'picture-save-name' 'unchanged.png'
    $script:stage="$tag/$scenario/custom-open"
    $panel=Open-HotPanel 32 $dialog
    [Lexift.Appearance.Desktop]::Unicode($app.Id,$panel,'zdyjt')
    [void](Wait-Controls $panel @('capture.custom'))
    Invoke-Control $panel 'capture.custom'
    $form=Wait-Window $customTitle
    [void](Wait-Controls $form @('capture-form-manage','capture-form-cancel'))
    # Never submit a capture. All interactions in this window are limited to
    # opening the preset manager and cancelling the original numeric draft.
    Invoke-Control $form 'capture-form-manage'
    $manager=Wait-Window $managerTitle
    [void](Wait-Preview 'preset-row-1' $manager)
    Set-PreviewInput 'preset-width' '320' $manager
    Set-PreviewInput 'preset-name' 'Shared' $manager
    Invoke-Preview 'preset-save' $manager
    $tree=Wait-Preview 'preset-save' $manager -Disabled
    if ($tree['preset-ratio'].toggle -cne 'On' -or
        $tree['preset-row-1'].bounds.Top -lt $tree['preset-list'].bounds.Top+4){
        throw 'short preset list clipped or ratio semantics missing'
    }
    Save-PictureFrame $manager 'sibling-manager'
    if ([Lexift.Installation.Native]::Hash($path) -ceq $before){throw 'other window did not publish'}
    Invoke-Preview 'preset-finish' $manager
    $script:stage="$tag/$scenario/cancel-custom"
    if ((Wait-Window $customTitle) -ne $form){throw 'capture draft was replaced'}
    [void](Wait-Controls $form @('capture-form-cancel'))
    Invoke-Control $form 'capture-form-cancel'
    Wait-Window $customTitle -Closed
    if ((Wait-Window $saveTitle) -ne $dialog){throw 'save draft did not survive'}
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Save-PictureFrame $dialog 'sibling-draft'
    Invoke-Preview 'picture-save-original'
    Invoke-Preview 'picture-save-sizes'
    Send-Key $dialog 40
    Send-Key $dialog 13
    $tree=Wait-Preview 'picture-save-dimensions' -Name '320 × 192 px'
    if ($tree['picture-save-ratio'].toggle -cne 'On'){throw 'linked preset was not exposed'}
    Invoke-Preview 'picture-save-ratio'
    if ((Wait-Preview 'picture-save-ratio')['picture-save-ratio'].toggle -cne 'Off'){throw 'ratio did not unlock'}
    Invoke-Preview 'picture-save-ratio'
    Save-PictureFrame $dialog 'sibling-updated'
    if ([IO.Path]::Exists((Join-Path $directory 'unchanged.png')) -or
        [IO.Path]::Exists((Join-Path $directory 'custom-capture.toml'))){throw 'unexpected side effect'}
    Send-Key $dialog 27
    Wait-Editor
    Write-Record 'checks.jsonl' @{test="$tag/shared";preserved=$true;old_width=200;new_width=320;captured=$false}
}
