using namespace Lexift.Appearance
using namespace Lexift.Installation

function Test-Layout {
    $scenario='layout'
    Open-Preview
    Save-PictureFrame $dialog 'preview'
    $normal=[Lexift.Appearance.Desktop]::Client($app.Id,$dialog)
    [Lexift.Appearance.Desktop]::Drag($app.Id,$dialog,($normal.Left+144),($normal.Top+28),32,18)
    $moved=[Lexift.Appearance.Desktop]::Client($app.Id,$dialog)
    if ([Math]::Abs($moved.Left-$normal.Left-32) -gt 4 -or [Math]::Abs($moved.Top-$normal.Top-18) -gt 4){throw 'title movement'}
    [Lexift.Appearance.Desktop]::Place($app.Id,$dialog,$display,610,440)
    $tree=Wait-Preview 'picture-save-submit'
    $client=[Lexift.Appearance.Desktop]::Client($app.Id,$dialog)
    $footer=$tree['picture-save-submit'].bounds.Top-8
    foreach($button in 'picture-save-submit','picture-save-name','picture-save-folder','picture-save-png','picture-save-jpeg','picture-save-manage') {
        $b=$tree[$button].bounds
        if ($b.IsEmpty -or $b.Right -gt $client.Right -or $b.Bottom -gt $client.Bottom) {throw 'clipped save controls'}
        if ($button -ne 'picture-save-submit' -and $b.Bottom -ge $footer){throw 'footer occludes save controls'}
    }
    Save-PictureFrame $dialog 'narrow'
    [Lexift.Appearance.Desktop]::Place($app.Id,$dialog,$display,848,548)
    Set-OutputMarker 'save-picker' 'cancel'
    Invoke-Preview 'picture-save-folder'
    [void](Wait-Preview 'picture-save-submit' -Enabled)
    Invoke-Preview 'picture-save-jpeg'
    Set-PreviewInput 'picture-save-name' '冲突.png'
    [void](Wait-Preview 'picture-save-submit' -Disabled)
    Save-PictureFrame $dialog 'format-error'
    Send-Key $dialog 27
    Wait-Editor
    if ([IO.Path]::Exists((Join-Path $directory 'output.jpg')) -or [IO.Path]::Exists((Join-Path $directory '冲突.png'))){throw 'cancelled save wrote a file'}
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";drag=$true;small_window=$true;browse_cancelled=$true}
}

function Assert-ReplaceConfirmation {
    [void](Wait-Preview 'picture-save-submit' -Name $(if($zh){'替换文件'}else{'Replace file'}))
    [void](Wait-Preview 'picture-save-locked' -Name 'output.png')
    [void](Wait-Preview 'picture-save-cancel' -Focused)
    foreach ($id in 'picture-save-name','picture-save-folder','picture-save-width','picture-save-jpeg'){
        [void](Wait-Preview $id -Gone)
    }
}

function Test-OutputSize {
    $scenario='sizes'
    Open-Preview
    foreach ($invalid in '0','40.5','50000000') {
        Set-PreviewInput 'picture-save-width' $invalid
        [void](Wait-Preview 'picture-save-submit' -Disabled)
        [void](Wait-Preview 'picture-save-dimensions' -Name $(if($zh){'原始尺寸 · 400 × 240 px'}else{'Original size · 400 × 240 px'}))
        Invoke-Preview 'picture-save-original'
        [void](Wait-Preview 'picture-save-dimensions' -Name '400 × 240 px')
    }
    Invoke-Preview 'picture-save-percent'
    Set-PreviewInput 'picture-save-width' '５０'
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Save-PictureFrame $dialog 'percent'
    foreach ($i in 1..3) {
        Invoke-Preview 'picture-save-pixels'
        Invoke-Preview 'picture-save-percent'
        [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    }
    Invoke-Preview 'picture-save-pixels'
    Invoke-Preview 'picture-save-name'
    Send-Key $dialog 13
    Wait-Editor
    Assert-OutputPng 'half'
    $out=Join-Path $directory 'output.png'
    $original=[Lexift.Installation.Native]::Hash($out)
    Open-Preview -Existing
    Save-PictureFrame $dialog 'replace'
    Assert-ReplaceConfirmation
    Send-Key $dialog 27
    [void](Wait-Preview 'picture-save-name' -Enabled)
    Send-Key $dialog 27
    Wait-Editor
    if (([Lexift.Installation.Native]::Hash($out)) -cne $original){throw 'cancel changed file'}
    Open-Preview
    Invoke-Preview 'picture-save-submit'
    Assert-ReplaceConfirmation
    $lock=[IO.File]::Open($out,'Open','Read','Read')
    try {
        Invoke-Preview 'picture-save-submit'
        [void](Wait-Preview 'picture-save-name' -Enabled)
        [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'文件正被占用，请关闭后重试。'}else{'The file is in use. Close it and try again.'}))
        if ([Lexift.Installation.Native]::Hash($out) -cne $original){throw 'blocked output changed'}
        Save-PictureFrame $dialog 'protected'
    } finally { $lock.Dispose() }
    Invoke-Preview 'picture-save-submit'
    Assert-ReplaceConfirmation
    # A new writer after the prompt invalidates that exact decision. Both
    # files were created and independently decoded in this single fixture.
    $script:stage="$tag/$scenario/replaced-by-writer"
    Confirm-OutputProfile
    $seed=Join-Path $directory 'fixture.png'
    $expectedOutput=[Lexift.Installation.Native]::Inspect($out,$false)
    if (!$expectedOutput -or ![Lexift.Installation.Native]::Inspect($seed,$false) -or
        [Lexift.Installation.Native]::Hash($out) -cne $original -or [IO.FileInfo]::new($seed).Length -gt 2000000) {
        throw 'race inputs changed'
    }
    $competitor=[Lexift.Installation.Native]::Hash($seed)
    $draft=[IO.File]::Open($out,'Open','ReadWrite','None')
    try {
        if ([Lexift.Installation.Native]::FileIdentity($draft.SafeFileHandle) -cne $expectedOutput -or
            [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($draft)) -cne $original) {throw 'writer race fixture changed'}
        $content=[IO.File]::ReadAllBytes($seed)
        $draft.SetLength(0)
        $draft.Position=0
        $draft.Write($content,0,$content.Length)
        $draft.Flush($true)
    }finally{$draft.Dispose()}
    if ($competitor -ceq $original -or [Lexift.Installation.Native]::Hash($out) -cne $competitor){throw 'race setup'}
    Invoke-Preview 'picture-save-submit'
    [void](Wait-Preview 'picture-save-name' -Enabled)
    if ([Lexift.Installation.Native]::Hash($out) -cne $competitor){throw 'stale confirmation overwrote newer bytes'}
    Save-PictureFrame $dialog 'superseded'
    Invoke-Preview 'picture-save-submit'
    Assert-ReplaceConfirmation
    Invoke-Preview 'picture-save-submit'
    Wait-Editor
    Assert-FixturePixels 'output' 'source'
    $leftovers=@([IO.Directory]::GetFiles($directory,'.lexift-next-*.part'))
    if ($leftovers.Count) {throw 'staging file leaked'}
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";unit_roundtrip=$true;overwrite_cancelled=$true;lock_retry=$true;writer_race=$true}
}

function Test-FolderTags {
    $scenario='directories'
    Open-Preview
    Set-OutputMarker 'save-picker' 'first'
    Invoke-Preview 'picture-save-folder'
    [void](Wait-Preview 'picture-save-tag-add' -Enabled)
    Invoke-Preview 'picture-save-tag-add'
    Set-PreviewInput 'picture-save-tag-name' 'Primary'
    Save-PictureFrame $dialog 'add-tag'
    Invoke-Preview 'picture-save-submit'
    [void](Wait-Preview 'picture-save-tag-edit' -Enabled)
    $tags=Join-Path $directory 'save-paths.toml'
    $hash=[Lexift.Installation.Native]::Hash($tags)
    Invoke-Preview 'picture-save-tag-edit'
    Set-OutputMarker 'save-picker' 'second'
    Invoke-Preview 'picture-save-folder'
    Set-PreviewInput 'picture-save-tag-name' '交付'
    $lock=[IO.File]::Open($tags,'Open','Read','Read')
    try {
        Invoke-Preview 'picture-save-submit'
        [void](Wait-Preview 'picture-save-tag-name' -Enabled)
        [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'未能保存常用目录，请重试。'}else{"Couldn’t update saved folders. Try again."}))
        if ([Lexift.Installation.Native]::Hash($tags) -cne $hash){throw 'failed rename changed tags'}
    } finally {$lock.Dispose()}
    Invoke-Preview 'picture-save-submit'
    [void](Wait-Preview 'picture-save-tag-edit' -Enabled)
    if ([Lexift.Installation.Native]::Hash($tags) -ceq $hash){throw 'rename not persisted'}
    Set-PreviewInput 'picture-save-name' '新建.png'
    Save-PictureFrame $dialog 'renamed-tag'
    Invoke-Preview 'picture-save-submit'
    Wait-Editor
    Assert-OutputPng 'changed'
    Restart-OutputProfile
    Open-Preview
    Invoke-Preview 'picture-save-tags'
    Send-Key $dialog 40
    Send-Key $dialog 13
    [void](Wait-Preview 'picture-save-tag-edit' -Enabled)
    Invoke-Preview 'picture-save-tag-edit'
    Invoke-Preview 'picture-save-tag-delete'
    [void](Wait-Preview 'picture-tag-reject')
    Send-Key $dialog 13
    [void](Wait-Preview 'picture-tag-confirm' -Gone)
    Invoke-Preview 'picture-save-tag-delete'
    Save-PictureFrame $dialog 'remove-tag'
    Invoke-Preview 'picture-tag-confirm'
    [void](Wait-Preview 'picture-save-tags' -Gone)
    [void](Wait-Preview 'picture-save-submit' -Enabled)
    Send-Key $dialog 27
    Wait-Editor
    Assert-OutputPng 'changed'
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";restart=$true;write_retry=$true;delete_preserved_pixels=$true}
}

function Invoke-SyntheticPaste([string]$Kind,[switch]$Insert) {
    Set-OutputMarker 'save-paste' $Kind
    Invoke-Preview 'picture-save-name'
    [void](Wait-Preview 'picture-save-name' -Focused)
    Send-Key $dialog 65 17
    [void](Wait-Preview 'picture-save-name' -Focused)
    Confirm-OutputProfile
    if ([Lexift.Appearance.Desktop]::GetForegroundWindow() -ne $dialog){throw 'paste focus lost'}
    if ($Insert){Send-Key $dialog 45 16}else{Send-Key $dialog 86 17}
    [Threading.Thread]::Sleep(130)
    [void](Wait-Preview 'picture-save-name' -Enabled)
}

function Test-Destinations {
    $scenario='paste'
    Open-Preview
    foreach ($caseName in 'network','invalid','slash','multiple') {
        Invoke-SyntheticPaste $caseName
        [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'请粘贴单个本地文件的完整路径或有效文件名。'}else{'Paste a single local file path or a valid file name.'}))
    }
    Save-PictureFrame $dialog 'rejected'
    Invoke-SyntheticPaste 'missing'
    [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'无法使用此目录，请选择本地文件夹。'}else{'Choose an available local folder.'}))
    Invoke-SyntheticPaste 'quoted' -Insert
    $result=Join-Path $directory 'exports/引号 图.png'
    if ([IO.Path]::Exists($result)){throw 'implicit publication'}
    Set-PreviewInput 'picture-save-width' '200'
    Invoke-Preview 'picture-save-ratio'
    Set-PreviewInput 'picture-save-height' '60'
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 60 px')
    Save-PictureFrame $dialog 'unlocked'
    Invoke-Preview 'picture-save-submit'
    Wait-Editor
    Assert-OutputPng 'unlocked'
    foreach ($caseName in 'file','url') {
        Open-Preview
        Invoke-SyntheticPaste $caseName
        $leaf=if ($caseName -eq 'file'){'文件 A.JPEG'}else{'网页 图.jpg'}
        if ([IO.Path]::Exists((Join-Path $directory "exports/$leaf"))){throw 'unexpected paste output'}
        Save-PictureFrame $dialog "jpeg-$caseName"
        Invoke-Preview 'picture-save-submit'
        Wait-Editor
        Assert-OutputJpeg $leaf
    }
    Open-Preview
    Invoke-SyntheticPaste 'plain' -Insert
    Invoke-Preview 'picture-save-submit'
    Wait-Editor
    Assert-OutputPng 'plain'
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";controlled_paste=$true;system_clipboard=$false;cases=9}
}

function Test-SaveFaults {
    $scenario='faults'
    Open-Preview
    $normal=(Wait-Preview 'picture-save-name')['picture-save-name'].bounds.Height
    $wrapped=('预览长文件名'*13)+'.png'
    $file=Join-Path $directory $wrapped
    $cancelled=Join-Path $directory 'cancelled.png'
    if ([IO.Path]::Exists($file) -or [IO.Path]::Exists($cancelled)){throw 'fixture collision'}
    Set-PreviewInput 'picture-save-name' $wrapped
    $height=(Wait-Preview 'picture-save-name' -Focused)['picture-save-name'].bounds.Height
    if ($height -le $normal+8){throw 'long filename did not wrap'}
    Save-PictureFrame $dialog 'wrapped'
    Send-Key $dialog 13 16
    [void](Wait-Preview 'picture-save-name' -Focused)
    if ([IO.Path]::Exists($file)){throw 'Shift+Enter submitted the name'}
    Set-OutputMarker 'save-fault' 'publish'
    $script:stage="$tag/$scenario/after-encoding"
    Send-Key $dialog 13
    [void](Wait-Preview 'picture-save-status' -Name $(if($zh){'无法保存图片'}else{"Couldn’t save the image"}))
    [void](Wait-Preview 'picture-save-name' -Focused)
    Save-PictureFrame $dialog 'staging-error'
    if ([IO.Path]::Exists($file) -or [IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length){throw 'staging error leaked an artifact'}
    Set-OutputMarker 'save-fault' 'normal'
    Send-Key $dialog 13
    Wait-Editor
    Assert-OutputPng 'wrapped'
    $kept=[Lexift.Installation.Native]::Hash($file)
    Open-Preview
    Set-PreviewInput 'picture-save-name' 'cancelled.png'
    Set-OutputMarker 'save-fault' 'hold'
    Invoke-Preview 'picture-save-submit'
    $script:stage="$tag/$scenario/cancel-staged"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        Confirm-OutputProfile
        if ($timer.ElapsedMilliseconds -gt 1200){throw 'staging interval not observed'}
        $parts=[IO.Directory]::GetFiles($directory,'.lexift-next-*.part')
        if ($parts.Length -eq 1 -and [Lexift.Installation.Native]::Inspect($parts[0],$false) -and
            [IO.FileInfo]::new($parts[0]).Length -gt 0){break}
        [Threading.Thread]::Sleep(15)
    }while($true)
    [void](Wait-Preview 'picture-save-submit' -Disabled)
    Invoke-Preview 'picture-save-cancel'
    Wait-Editor
    Set-OutputMarker 'save-fault' 'normal'
    if ([IO.Path]::Exists($cancelled) -or [IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length -or
        [Lexift.Installation.Native]::Hash($file) -cne $kept){throw 'cancellation did not retire the staged output'}
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";auto_grow=$true;shift_enter_preserved=$true;post_encode_retry=$true;staged_cancel=$true}
}

function Test-ParameterSets {
    $scenario='presets'
    Open-Preview
    Set-PreviewInput 'picture-save-width' '200'
    Invoke-Preview 'picture-save-add-preset'
    $manager=Wait-Window $managerTitle
    Set-PreviewInput 'preset-name' 'Medium' $manager
    Set-PreviewInput 'preset-description' '预览尺寸' $manager
    Save-PictureFrame $manager 'new-preset'
    Invoke-Preview 'preset-save' $manager
    [void](Wait-Preview 'preset-row-1' $manager)
    Invoke-Preview 'preset-duplicate' $manager
    [void](Wait-Preview 'preset-row-2' $manager)
    Invoke-Preview 'preset-delete' $manager
    [void](Wait-Preview 'preset-accept' $manager)
    Send-Key $manager 13
    [void](Wait-Preview 'preset-accept' $manager -Gone)
    Invoke-Preview 'preset-delete' $manager
    Invoke-Preview 'preset-accept' $manager
    [void](Wait-Preview 'preset-row-2' $manager -Gone)
    Save-PictureFrame $manager 'single-preset'
    Invoke-Preview 'preset-finish' $manager
    [void](Wait-Window $saveTitle)
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Send-Key $dialog 27
    Wait-Editor
    Restart-OutputProfile
    Open-Preview
    Invoke-Preview 'picture-save-sizes'
    Send-Key $dialog 40
    Send-Key $dialog 13
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Invoke-Preview 'picture-save-manage'
    $manager=Wait-Window $managerTitle
    Invoke-Preview 'preset-reset' $manager
    Save-PictureFrame $manager 'reset-confirmation'
    Invoke-Preview 'preset-accept' $manager
    [void](Wait-Preview 'preset-row-1' $manager -Gone)
    Invoke-Preview 'preset-finish' $manager
    [void](Wait-Window $saveTitle)
    [void](Wait-Preview 'picture-save-dimensions' -Name '200 × 120 px')
    Send-Key $dialog 27
    Wait-Editor
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";restart=$true;duplicate=$true;confirmed_delete=$true;reset=$true}
}
