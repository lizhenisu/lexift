using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Windows.Automation

# Never read a display or a font file. All observations below are either
# PID-checked UIA state, isolated settings, or original native-test PNGs.
function Assert-FontBuild {
    $stream=[IO.File]::OpenRead($executable)
    $block=[byte[]]::new(131072)
    $tail=''
    $found=@{}
    try {
        while (($n=$stream.Read($block,0,$block.Length)) -gt 0) {
            $text=$tail+[Text.Encoding]::ASCII.GetString($block,0,$n)
            # The compiler can fold the profile option into immediate
            # comparisons. Check the OCR launcher and both native-only
            # evidence paths, then require the nonce profile's ready PID.
            foreach ($key in '--test-ocr-source','mask-ocr-proof','ocr-region-proof') {
                if ($text.Contains($key,[StringComparison]::Ordinal)) {$found[$key]=$true}
            }
            if ($found.Count -eq 3) {return}
            $tail=$text.Substring([Math]::Max(0,$text.Length-32))
        }
        throw 'missing native test launch isolation'
    } finally {$stream.Dispose()}
}

function Set-FontLocale([string]$Tag) {
    $script:Language=$Tag
    $script:locale=$Tag
    $script:settingsTitle=if ($Tag -eq 'en') {'Lexift Next · Settings'} else {'Lexift Next · 设置'}
    $script:historyTitle=if ($Tag -eq 'en') {'Lexift Next · Image history'} else {'Lexift Next · 图片历史'}
    $script:editorTitle=if ($Tag -eq 'en') {'Lexift Next · Image editor'} else {'Lexift Next · 图片编辑器'}
    $script:overlayTitle=if ($Tag -eq 'en') {'Lexift Next · Screenshot'} else {'Lexift Next · 截图'}
}

function Assert-FontSource {
    Assert-OcrProfile
    if ($app.HasExited -or $desktopSource.Process.HasExited -or $desktopSource.Process.Id -ne $desktopSource.Pid -or
        $desktopSource.Process.StartInfo.ArgumentList.Count -ne 1 -or
        $desktopSource.Process.StartInfo.ArgumentList[0] -cne '--ocr-source' -or
        [IO.Path]::Exists((Join-Path $directory 'history-fixture'))) {throw 'fixture changed'}
    foreach ($display in $desktopSource.Displays) {
        $window=[IntPtr]$display.Hwnd
        if (-not [Desktop]::Owned($desktopSource.Pid,$window) -or
            [Desktop]::GetDpiForWindow($window) -ne $display.Dpi) {throw 'changed card owner'}
        $area=[Desktop]::Client($desktopSource.Pid,$window)
        if ($area.Left -ne $display.X -or $area.Top -ne $display.Y -or
            $area.Width -ne $display.Width -or $area.Height -ne $display.Height) {throw 'changed card size'}
    }
}

function Open-FontPanelCommand([string]$Query,[string]$Command) {
    Assert-FontSource
    $fixture=[IO.Path]::GetFullPath((Join-Path $root 'target/platform-check/release/examples/freeze.exe'))
    Assert-OcrPath ([IO.Path]::GetDirectoryName($fixture)) (Join-Path $root 'target/platform-check') -Directory
    if ([IO.File]::GetAttributes($fixture) -band [IO.FileAttributes]::ReparsePoint) {throw 'fixture link'}
    [StyleTestSource]::Lower($desktopSource.Process,$fixture,$desktopSource.Foreground,[IntPtr[]]$desktopSource.Displays.Hwnd)
    Set-TestFocus
    $panel=Open-HotPanel
    Invoke-PanelCommand $panel $Query $Command
}

function Switch-FontLanguage([ValidateSet('en','zh')][string]$Next) {
    $script:stage="switch-$Next"
    $old=$Language
    $query=if ($Language -eq 'en') {'settings'} else {'设置'}
    Open-FontPanelCommand $query 'app.settings'
    $settings=Wait-Window $settingsTitle
    Invoke-Control $settings 'nav-general'
    $radio=if ($Next -eq 'zh') {'zh-CN'} else {'en'}
    [void](Wait-Controls $settings @('zh-CN','en') @('nav-general'))
    Invoke-Control $settings $radio
    Set-FontLocale $Next
    if ((Wait-Window $settingsTitle) -ne $settings) {throw 'language replaced settings owner'}
    $tree=Wait-Controls $settings @('zh-CN','en') @('nav-general',$radio)
    if ($tree['zh-CN'].selected -eq $tree['en'].selected) {throw 'ambiguous display language'}
    Assert-OcrPath $configuration $directory
    Wait-TestValue ('(?m)^language\s*=\s*"'+$radio+'"\s*$')
    [Desktop]::Close($app.Id,$settings)
    Wait-Window $settingsTitle -Closed
    Write-Record 'language.jsonl' @{before=$old;after=$Next;persisted=$true;same_window=$true}
}

function Select-FontTool([IntPtr]$Window,[ValidateSet('text','number','watermark')][string]$Role) {
    Assert-FontSource
    if ($Role -eq 'watermark') {
        Send-Key $Window 189 16
        try {
            [void](Wait-Controls $Window @('anno-value') @('anno-watermark'))
        } catch {
            if ([Desktop]::Owned($app.Id,$Window)) {
                $observed=Read-Controls $Window
                $flags=@{}
                foreach ($id in 'anno-text','anno-number','anno-watermark','anno-prop-template','anno-value',
                    'anno-prop-guide','anno-text-input','anno-prop-caption','anno-copy','anno-more','anno-undo') {
                    if ($observed.ContainsKey($id)) {
                        $item=$observed[$id]
                        $flags[$id]=@{selected=$item.selected;visible=!$item.offscreen;enabled=$item.enabled;focus=$item.focused}
                    }
                }
                Write-Record 'toolbar.jsonl' @{stage=$stage;flags=$flags;foreground=([Desktop]::GetForegroundWindow() -eq $Window)}
                if ([Desktop]::GetForegroundWindow() -eq $Window) {
                    Assert-FontSource
                    [void](Save-Client $Window 'toolbar-failure')
                }
            }
            throw
        }
        Send-Key $Window 27
        Wait-Absent $Window @('anno-value')
    } else {
        Invoke-Control $Window "anno-$Role"
        [void](Wait-Controls $Window @('anno-copy') @("anno-$Role"))
    }
    Find-InkProperty $Window 'font'
}

function Open-FontPicker([IntPtr]$Window) {
    Find-InkProperty $Window 'font'
    Invoke-Control $Window 'anno-prop-font'
    $field=Wait-Controls $Window @('anno-value','anno-field-next','anno-field-previous')
    if (-not $field['anno-value'].focused) {Invoke-Control $Window 'anno-value'}
    if (-not (Wait-Controls $Window @('anno-value'))['anno-value'].focused) {throw 'search focus'}
}

function Get-FontItems([IntPtr]$Window) {
    if ($app.HasExited -or [Desktop]::GetForegroundWindow() -ne $Window -or
        -not [Desktop]::Owned($app.Id,$Window)) {throw 'font picker lost its owner'}
    $rows=Wait-Controls $Window @('anno-value')
    foreach ($id in $rows.Keys) {
        if ($id -cmatch '^anno-option-([0-9]+)$' -and -not $rows[$id].offscreen -and $rows[$id].width -gt 0) {
            [pscustomobject]@{index=[int]$Matches[1];name=$rows[$id].name;selected=($rows[$id].selected -eq $true)}
        }
    }
}

function Wait-SelectedFont([IntPtr]$Window,[string]$Name='', [int]$Index=-1,[switch]$Last,[switch]$Paged) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $visible=@(Get-FontItems $Window | Sort-Object index)
        $chosen=@($visible | Where-Object selected)
        if ($chosen.Count -eq 1 -and (-not $Name -or $chosen[0].name -ceq $Name) -and
            ($Index -lt 0 -or $chosen[0].index -eq $Index) -and
            (-not $Paged -or $chosen[0].index -gt 0) -and
            (-not $Last -or ($chosen[0].index -gt 1 -and $chosen[0].index -eq $visible[-1].index -and
                -not $lastTree['anno-field-next'].enabled)) -and $lastTree['anno-value'].focused) {
            return $chosen[0].index
        }
        [Threading.Thread]::Sleep(25)
    } while ($clock.ElapsedMilliseconds -lt 2700)
    throw 'active family is not visible'
}

function Search-FontItem([IntPtr]$Window,[string]$Name) {
    Send-Key $Window 65 17
    [Desktop]::Unicode($app.Id,$Window,$Name)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $options=@(Get-FontItems $Window)
        $exact=@($options | Where-Object name -ceq $Name)
        if ($exact.Count -eq 1) {
            # Wait for the query itself, not an old page that already had a match.
            $rootNode=[AutomationElement]::FromHandle($Window)
            if ($rootNode.Current.ProcessId -ne $app.Id) {throw 'wrong UIA root'}
            $query=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'anno-value')
            $inputField=$rootNode.FindFirst([TreeScope]::Descendants,$query)
            if ($null -ne $inputField -and $inputField.Current.HasKeyboardFocus) {
                $value=$inputField.GetCurrentPropertyValue([ValuePattern]::ValueProperty,$true)
                if ($value -isnot [string]) {$value=$inputField.GetCurrentPattern([TextPattern]::Pattern).DocumentRange.GetText(80)}
                if ($value.TrimEnd([char]13,[char]10) -ceq $Name) {return $exact[0].selected}
            }
        }
        [Threading.Thread]::Sleep(30)
    } while ($clock.ElapsedMilliseconds -lt 2700)
    if ($options.Count -eq 0) {$script:stage='missing-family'}
    throw 'synthetic font query failed'
}

function Test-FontKeys([IntPtr]$Window,[string]$Name) {
    Open-FontPicker $Window
    Send-Key $Window 36
    [void](Wait-SelectedFont $Window -Index 0)
    Send-Key $Window 40
    [void](Wait-SelectedFont $Window -Index 1)
    Send-Key $Window 38
    [void](Wait-SelectedFont $Window -Index 0)
    Send-Key $Window 35
    $last=Wait-SelectedFont $Window -Last
    Send-Key $Window 38
    [void](Wait-SelectedFont $Window -Index ($last-1))
    Send-Key $Window 40
    [void](Wait-SelectedFont $Window -Index $last)
    Send-Key $Window 36
    [void](Wait-SelectedFont $Window -Index 0)
    Send-Key $Window 34
    [void](Wait-SelectedFont $Window -Paged)
    Send-Key $Window 33
    [void](Wait-SelectedFont $Window -Index 0)
    Invoke-Control $Window 'anno-field-next'
    [void](Wait-SelectedFont $Window -Paged)
    Send-Key $Window 27
    Wait-Absent $Window @('anno-value')
    Open-FontPicker $Window
    [void](Wait-SelectedFont $Window $Name)
    [Desktop]::Unicode($app.Id,$Window,'LexiftNoSuchFamily000')
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while (@(Get-FontItems $Window).Count -gt 0) {
        if ($clock.ElapsedMilliseconds -gt 2800) {throw 'no-match query still has results'}
        [Threading.Thread]::Sleep(20)
    }
    $empty=Wait-Controls $Window @('anno-value','anno-font-empty')
    $message=if ($Language -eq 'zh') {'没有匹配的字体'}else{'No matching fonts'}
    if ($empty['anno-font-empty'].name -cne $message -or $empty['anno-font-empty'].offscreen) {
        throw 'missing font status'
    }
    [void](Save-Client $Window "empty-$Language")
    Send-Key $Window 13
    $empty=Wait-Controls $Window @('anno-value','anno-font-empty')
    if (!$empty['anno-value'].focused -or $empty.ContainsKey('anno-input-error') -or
        $empty['anno-font-empty'].name -cne $message) {throw 'invalid result accepted'}
    Send-Key $Window 27
    Wait-Absent $Window @('anno-value')
    Open-FontPicker $Window
    [void](Wait-SelectedFont $Window $Name)
    Send-Key $Window 27
    Wait-Absent $Window @('anno-value')
    Write-Record 'keys.jsonl' @{language=$Language;arrows=$true;edges=$true;page=$true;cancel=$true
        empty_rejected=$true;empty_status=$true}
}

function Test-FontLayout([IntPtr]$Window,[string]$Role) {
    $ids='capture-size','annotation-toolbar','anno-value'
    $nodes=Wait-Controls $Window $ids
    $record=@{language=$Language;role=$Role}
    if (!$nodes.ContainsKey('anno-option-0')) {throw 'missing match'}
    $record.single=!$nodes.ContainsKey('anno-option-1')
    $record.next=$nodes.ContainsKey('anno-field-next')
    $record.previous=$nodes.ContainsKey('anno-field-previous')
    if ($record.single -and ($record.next -or $record.previous)) {throw 'unused paging controls'}
    foreach($id in $ids) {
        $node=$nodes[$id]
        if ($node.offscreen -or !$node.enabled) {throw 'hidden layout element'}
        $record[$id]=@($node.x,$node.y,$node.width,$node.height)
    }
    $a=$nodes['capture-size']
    $b=$nodes['annotation-toolbar']
    Write-Record 'layout.jsonl' $record
    if ($a.name -cne '605 × 335' -or $a.role -cne 'ControlType.Button' -or
        ($a.x -lt $b.x+$b.width -and $b.x -lt $a.x+$a.width -and
         $a.y -lt $b.y+$b.height -and $b.y -lt $a.y+$a.height)) {
        throw 'unavailable capture size'
    }
}

function Test-FontDefaults {
    $script:stage="defaults-$Language"
    $pair=Open-Screen $Dpi
    Select-Block $pair $cropX $cropY 605 335
    $expected=if ($Language -eq 'en') {'Segoe UI'} else {'微软雅黑'}
    $roles=if ($Untouched) {'text'} else {'text','number','watermark'}
    foreach ($role in $roles) {
        $script:stage="$Language-untouched-$role"
        $w=$pair.main
        Select-FontTool $w $role
        Open-FontPicker $w
        # Do not fail early on the old build. Measure the actual mutation.
        $selected=@(Get-FontItems $w | Where-Object selected)
        $visible=$selected.Count -eq 1 -and $selected[0].name -ceq $expected
        Send-Key $w 13
        Wait-Absent $w @('anno-value')
        Open-FontPicker $w
        # Independently check the unfiltered value first. A new query can
        # highlight a candidate even if a previous Enter changed the family.
        $again=@(Get-FontItems $w | Where-Object selected)
        $wasCurrent=$again.Count -eq 1 -and $again[0].name -ceq $expected
        $matched=Search-FontItem $w $expected
        $unchanged=$wasCurrent -and $matched
        if ($wasCurrent -and $matched -and -not $Untouched) {
            [void](Save-Client $w "field-$Language-$role")
            Test-FontLayout $w $role
        }
        Write-Record 'defaults.jsonl' @{language=$Language;role=$role;visible=$visible;unchanged=$unchanged}
        if (-not $unchanged -or -not $visible) {throw 'default changed without a choice or was not visible'}
        Send-Key $w 27
        Wait-Absent $w @('anno-value')
        if ($role -eq 'text' -and -not $Untouched) {Test-FontKeys $w $expected}
    }
    Send-Key $pair.main 87 17
    Wait-RegionClosed $pair
}

function Set-DocumentFont([IntPtr]$Window,[string]$Family,[bool]$Change) {
    Open-FontPicker $Window
    if ($Change) {
        [void](Search-FontItem $Window $Family)
    } else {
        [void](Wait-SelectedFont $Window $Family)
    }
    Send-Key $Window 13
    Wait-Absent $Window @('anno-value')
    Open-FontPicker $Window
    [void](Wait-SelectedFont $Window $Family)
    Send-Key $Window 27
    Wait-Absent $Window @('anno-value')
}

function Set-DocumentText([IntPtr]$Window,[string]$Value) {
    $tree=Wait-Controls $Window @('anno-text-input','anno-text-editor')
    if (-not $tree['anno-text-input'].focused) {throw 'inline entry not focused'}
    [Desktop]::Unicode($app.Id,$Window,$Value)
    Wait-InkText $Window $Value
    Send-Key $Window 13 17
    Wait-Absent $Window @('anno-text-input')
    if (-not (Wait-Controls $Window @('anno-undo'))['anno-undo'].enabled) {throw 'missing annotation'}
}

function Click-FontPoint([IntPtr]$Window,[int]$X,[int]$Y) {
    Assert-FontSource
    $card=$desktopSource.Current
    [Desktop]::Click($app.Id,$Window,($card.X+$cropX+$X),($card.Y+$cropY+$Y))
    [Threading.Thread]::Sleep(115)
}

function Write-DocumentInk([IntPtr]$Window,[string]$Role) {
    switch ($Role) {
        'text' {
            Set-InkSwatch $Window 'D9472B'
            Find-InkProperty $Window size
            Set-InkNumber $Window size 28
            Click-FontPoint $Window 68 35
            Set-DocumentText $Window 'MWi 41780 甲'
        }
        'number' {
            Set-InkSwatch $Window '256FE3'
            Set-NumberOption $Window size 22
            Click-FontPoint $Window 80 163
            Set-NumberOption $Window shape 3
            Set-NumberOption $Window number 8
            Find-InkProperty $Window caption
            Invoke-Control $Window 'anno-prop-caption'
            Set-DocumentText $Window 'MWi 41780 乙'
            Find-InkProperty $Window guide
            if ((Wait-Controls $Window @('anno-prop-guide'))['anno-prop-guide'].selected) {
                Invoke-Control $Window 'anno-prop-guide'
            }
        }
        'watermark' {
            Find-InkProperty $Window template
            Invoke-Control $Window 'anno-prop-template'
            $tree=Wait-Controls $Window @('anno-value','anno-apply')
            if (-not $tree['anno-value'].focused) {Invoke-Control $Window 'anno-value'}
            Send-Key $Window 65 17
            [Desktop]::Unicode($app.Id,$Window,'MWi 41780 丙')
            [Threading.Thread]::Sleep(100)
            Send-Key $Window 13 17
            Wait-Absent $Window @('anno-value')
            Set-InkSwatch $Window '1D9E71'
            Find-InkProperty $Window strength
            Set-InkNumber $Window strength 100
            Find-InkProperty $Window size
            Set-InkNumber $Window size 28
            Find-InkProperty $Window position
            Set-InkChoice $Window position 6
        }
    }
}

function Save-FontReceipt([string]$Phase,[string]$Before) {
    Assert-FontSource
    $leaf=if ($Phase -eq 'history') {'copied.png'} else {'capture-copy.png'}
    $path=Join-Path $directory $leaf
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $id=[Native]::Inspect($path,$false)
        if ($id -and $id -cne $Before) {break}
        if ($app.HasExited -or $clock.ElapsedMilliseconds -gt 6500) {throw 'no new PNG'}
        [Threading.Thread]::Sleep(24)
    } while ($true)
    Assert-OcrPath $evidence (Join-Path $root 'target/m11/font-docs') -Directory
    $out=Join-Path $evidence "$Phase.png"
    if ([IO.FileInfo]::new($path).Length -gt 1572864) {throw 'oversized PNG'}
    $hash=[Native]::Hash($path)
    [IO.File]::Copy($path,$out,$false)
    if ([Native]::Inspect($path,$false) -cne $id -or [Native]::Hash($out) -cne $hash) {throw 'receipt changed'}
    return $hash
}

function New-FontDocument([string]$Phase,[string[]]$Families,[string[]]$Change) {
    $script:stage="$Phase-start"
    Assert-FontSource
    $before=[Native]::Inspect((Join-Path $directory 'capture-copy.png'),$false)
    $pair=Open-Screen $Dpi
    Select-Block $pair $cropX $cropY 605 335
    $w=$pair.main
    $i=0
    foreach ($role in 'text','number','watermark') {
        $script:stage="$Phase-$role-family"
        Select-FontTool $w $role
        Set-DocumentFont $w $Families[$i] ($role -in $Change)
        $script:stage="$Phase-$role-ink"
        Write-DocumentInk $w $role
        ++$i
    }
    $script:stage="$Phase-copy"
    Invoke-Control $w 'anno-copy'
    Wait-RegionClosed $pair
    $hash=Save-FontReceipt $Phase $before
    # Only the explicit allowlisted probes are recorded, never other installed names.
    Write-Record 'documents.jsonl' @{phase=$Phase;language=$Language;families=$Families;change=@($Change);hash=$hash;fresh=$true}
}

function Test-FontHistory {
    $script:stage='previous-document'
    $before=[Native]::Inspect((Join-Path $directory 'copied.png'),$false)
    if ($before) {throw 'unexpected editor output'}
    Open-FontPanelCommand 'tpls' 'history.images'
    $history=Wait-Window $historyTitle
    $tree=Wait-Controls $history @('images-row-1','images-row-2','images-row-3','images-edit')
    if (-not $tree['images-row-1'].name.Contains('605 × 335') -or $tree.ContainsKey('images-row-4')) {throw 'unexpected image history'}
    Invoke-Control $history 'images-row-1'
    [void](Wait-Controls $history @('images-edit') @('images-row-1'))
    Invoke-Control $history 'images-edit'
    $editor=Wait-Window $editorTitle
    if ([Desktop]::Owned($app.Id,$history)) {
        [Desktop]::Close($app.Id,$history)
        Wait-Window $historyTitle -Closed
    }
    $script:stage='restore-across-dpi'
    $other=$displays | Where-Object Dpi -ne $Dpi | Select-Object -First 1
    [Desktop]::Place($app.Id,$editor,$other,952,660)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Controls $editor @('picture-stage','picture-dimensions','picture-copy')
        if ($tree['picture-copy'].enabled -and $tree['picture-dimensions'].name -ceq '605 × 335 px') {break}
        if ($clock.ElapsedMilliseconds -gt 5400) {throw 'wrong restored document'}
        [Threading.Thread]::Sleep(24)
    } while ($true)
    if ([Desktop]::GetForegroundWindow() -ne $editor -or [Desktop]::GetDpiForWindow($editor) -ne $other.Dpi) {
        throw 'lost original document owner'
    }
    $script:stage='history-copy'
    Send-Key $editor 67 17
    $hash=Save-FontReceipt 'history' $before
    Wait-Window 'Lexift Next' -Closed
    [Desktop]::Close($app.Id,$editor)
    Wait-Window $editorTitle -Closed
    Write-Record 'documents.jsonl' @{phase='history';language=$Language;row=1;editor_dpi=$other.Dpi;hash=$hash;fresh=$true}
}
