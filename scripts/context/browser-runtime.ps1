using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Assert-NewBrowserSandbox([string]$Folder,[string]$Title) {
    $part=[IO.Path]::GetFullPath((Join-Path $root "target/context/$run"))
    if ($Title -cnotmatch '^LexiftSource-[0-9a-f]{32}$' -or $part -cne $evidence -or
        $Folder -cne (Join-Path $part $Title) -or (Test-Path -LiteralPath $Folder)) {
        throw 'fresh controlled browser profile required'
    }
    while ($part -ine $root) {
        $item=Get-Item -LiteralPath $part -Force
        if (!$item.PSIsContainer -or $item.LinkType -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'unexpected browser workspace'
        }
        $part=[IO.Path]::GetDirectoryName($part)
    }
}

function New-BrowserDocument([string]$Folder,[string]$Profile,[string]$Title,[string]$Name) {
    if ($Profile -cne (Join-Path $Folder 'profile') -or (Test-Path -LiteralPath $Profile) -or
        $Folder -cne (Join-Path $evidence $Title) -or $Title -cnotmatch '^LexiftSource-[0-9a-f]{32}$') {
        throw 'unexpected browser document scope'
    }
    if ($Name -eq 'Pdf') {
        # Keep downloads in this disposable directory even if the built-in
        # viewer cannot open the local file. No download dialog is accepted.
        $default=Join-Path $Profile 'Default'
        $downloads=Join-Path $Folder 'downloads'
        [void][IO.Directory]::CreateDirectory($default)
        [void][IO.Directory]::CreateDirectory($downloads)
        $settingsJson=@{download=@{default_directory=$downloads;prompt_for_download=$true}
            plugins=@{always_open_pdf_externally=$false}} | ConvertTo-Json -Depth 4
        [IO.File]::WriteAllText((Join-Path $default 'Preferences'),$settingsJson)
        $page=Join-Path $Folder "$Title-pdf.pdf"
        [IO.File]::WriteAllBytes($page,(New-SelectionPdf $Title))
    } else {
        $page=Join-Path $Folder 'selection.html'
        [IO.File]::WriteAllText($page,(New-SelectionHtml $Name $Title))
    }
    return $page
}

function Wait-BrowserProof {
    param([Diagnostics.Process]$Child,[IntPtr]$Window,[string]$Title,[int]$Phase,
        [ValidateSet('ready','away')][string]$State)
    $claim=if ($BrowserCase -eq 'Pdf') {"$Title-pdf"} else {"$Title-$State-$Phase-clear"}
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $Child.Refresh()
        if ($Child.HasExited -or ![Desktop]::Owned($Child.Id,$Window) -or $Child.MainWindowHandle -ne $Window -or
            [Desktop]::GetDpiForWindow($Window) -ne $origin.Dpi -or
            !$origin.Work.Contains([Desktop]::Client($Child.Id,$Window))) {
            throw 'controlled browser window changed'
        }
        if ($Child.MainModule.FileName -ine $Child.StartInfo.FileName -or
            !$Child.StartInfo.ArgumentList.Contains("--user-data-dir=$(Join-Path $browserSandbox 'profile')")) {
            throw 'browser process or profile changed'
        }
        $identity=$Child.MainWindowTitle
        if (!$identity.StartsWith($Title,[StringComparison]::Ordinal) -or
            $identity.StartsWith("$Title-blocked",[StringComparison]::Ordinal)) {
            throw 'browser page lost its identity, range or event guard'
        }
        if ($identity.StartsWith($claim,[StringComparison]::Ordinal)) {
            if (([Desktop]::GetForegroundWindow() -eq $Window) -ne ($State -ceq 'ready')) {
                throw 'browser foreground state mismatch'
            }
            return
        }
        [Threading.Thread]::Sleep(25)
    } while ($timer.ElapsedMilliseconds -lt 2200)
    throw 'browser did not confirm the controlled focus and selection'
}

function Get-BrowserAnchor([Diagnostics.Process]$Child,[IntPtr]$Window) {
    $sample=[Lexift.Context.FocusSample]::new($Child.Id,$Window)
    if (!$sample.Valid($Child.Id,$Window) -or !$sample.Visible -or $sample.Kind -notin 'widget','renderer') {
        throw 'unverified browser focus anchor'
    }
    return $sample
}

function Assert-NoBrowserSelection([string]$Name) {
    # The initial app-only tree is not a verdict. Watch past the worker's
    # 800 ms deadline, then require the complete expected command set.
    $script:stage="$scene/restricted"
    $forbidden=$selectionActions+$clipboardActions+@('source-selection','source-clipboard',
        'panel-preview','panel-feedback',$imageSave)
    $expected=$appRows
    if ($Name -in 'Empty','Frames') { $expected=$appRows+@('context.acquire') }
    elseif ($Name -eq 'Password') { $forbidden+='context.acquire' }
    else { throw 'unexpected restricted case' }
    $count=0
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $tree=Read-ContextTree
            foreach ($id in $forbidden) {
                if ($tree.ContainsKey($id)) {
                    $script:mismatch="forbidden-$id"
                    throw 'unexpected context from a restricted source'
                }
            }
            ++$count
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(47)
    } while ($timer.ElapsedMilliseconds -lt 1650)
    if ($count -lt 3) {throw 'insufficient complete snapshots'}
    Wait-ContextState 'restricted-after-worker' -Rows $expected -Headers text
    Write-Record 'checks.jsonl' @{test=$stage; snapshots=$count; observed_ms=$timer.ElapsedMilliseconds
        manual_entry_only=($Name -in 'Empty','Frames'); preview=$false; acquisition_invoked=$false}
}

function Write-PdfScope {
    param([Diagnostics.Process]$Child,[IntPtr]$Window,[string]$Title)
    # Only after a failed assertion. Never activate the viewer, warm its
    # provider before the test, or use any observation as a passing result.
    if ($BrowserCase -ne 'Pdf' -or $Title -cnotmatch '^LexiftSource-[a-f0-9]{32}$' -or
        $selectionToken -cne (Get-BrowserFixture Pdf).text) { throw 'unexpected PDF fixture' }
    Wait-BrowserProof $Child $Window $Title 0 away
    $frame=[AutomationElement]::FromHandle($Window)
    $control=[PropertyCondition]::new([AutomationElement]::ControlTypeProperty,[ControlType]::Document)
    $readable=[PropertyCondition]::new([AutomationElement]::IsTextPatternAvailableProperty,$true)
    $filter=[OrCondition]::new($control,$readable)
    $nodes=$frame.FindAll([TreeScope]::Descendants,$filter)
    $record=[ordered]@{nodes=$nodes.Count; entries=@()}
    if ($nodes.Count -le 32) {
        foreach ($node in $nodes) {
            Wait-BrowserProof $Child $Window $Title 0 away
            $entry=[ordered]@{owned=($node.Current.ProcessId -eq $Child.Id);unknown=($node.Current.ProcessId -le 0)}
            $record.entries+=$entry
            if (!$entry.owned) { continue }
            $entry.type=$node.Current.ControlType.Id
            $entry.native=($node.Current.NativeWindowHandle -ne 0)
            $entry.focusable=$node.Current.IsKeyboardFocusable
            $entry.zero=$node.Current.BoundingRectangle.IsEmpty
            $entry.password=$node.Current.IsPassword
            $entry.enabled=$node.Current.IsEnabled
            $entry.offscreen=$node.Current.IsOffscreen
            if ($entry.password -or !$entry.enabled -or $entry.offscreen) { continue }
            $entry.documents=0
            $entry.ancestry=@()
            $item=$node
            for ($i=0; $i -lt 32; ++$i) {
                if ($null -eq $item -or $item.Current.ProcessId -ne $Child.Id -or
                    $item.Current.IsPassword -or !$item.Current.IsEnabled) { break }
                if ([Automation]::Compare($item,$frame)) { $entry.depth=$i; break }
                if ($item.Current.ControlType.Id -eq [ControlType]::Document.Id) {
                    $entry.documents++
                    $entry.ancestry+=@{step=$i;visible=!$item.Current.IsOffscreen;native=($item.Current.NativeWindowHandle -ne 0)}
                }
                $item=[TreeWalker]::RawViewWalker.GetParent($item)
            }
            if (!$entry.Contains('depth') -or $entry.documents -lt 1) { continue }
            $pattern=$null
            $entry.pattern=$node.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$pattern)
            if (!$entry.pattern) { continue }
            $ranges=$pattern.GetSelection()
            $entry.ranges=$ranges.Count
            if ($ranges.Count -ne 1) { continue }
            $boxes=$ranges[0].GetBoundingRectangles()
            $entry.boxes=$boxes.Length
            $entry.in_frame=($boxes.Length -eq 1 -and $frame.Current.BoundingRectangle.Contains($boxes[0]))
            $entry.in_node=($boxes.Length -eq 1 -and $node.Current.BoundingRectangle.Contains($boxes[0]))
            $trusted=$true
            $readonly=$ranges[0].GetAttributeValue([TextPattern]::IsReadOnlyAttribute)
            $entry.readonly=($readonly -is [bool] -and $readonly)
            $entry.unknown_attribute=($readonly -isnot [bool])
            $item=$ranges[0].GetEnclosingElement()
            $entry.scopes=@()
            for ($i=0; $i -lt 32; ++$i) {
                if ($null -eq $item) { $entry.detached=$true; break }
                if ($item.Current.ProcessId -ne $Child.Id) {
                    $entry.foreign=($item.Current.ProcessId -gt 0)
                    $entry.unknown_range=($item.Current.ProcessId -le 0)
                    break
                }
                $scope=[ordered]@{type=$item.Current.ControlType.Id; enabled=$item.Current.IsEnabled
                    hidden=$item.Current.IsOffscreen; password=$item.Current.IsPassword
                    native=($item.Current.NativeWindowHandle -ne 0);focusable=$item.Current.IsKeyboardFocusable
                    control=$item.Current.IsControlElement;content=$item.Current.IsContentElement}
                $entry.scopes+=$scope
                if ($scope.type -in 50030,50033) {
                    $class=$item.Current.ClassName
                    $scope.signature=switch -CaseSensitive ($class) {
                        'PdfRoot' {'PdfRoot'} 'pdfRoot' {'pdfRoot'} 'RootWebArea' {'RootWebArea'}
                        'PDF' {'PDF'} 'document' {'document'} 'PluginObject' {'PluginObject'}
                        'embed' {'embed'} 'EMBED' {'EMBED'} 'Chrome_RenderWidgetHostHWND' {'renderer'}
                        'pdf-viewer' {'viewer'} '' {'empty'} default {'other'}
                    }
                    $scope.chromium=($item.Current.FrameworkId -eq 'Chrome')
                }
                if ($item.Current.IsPassword) { break }
                if (!$item.Current.IsEnabled) { $trusted=$false }
                if ($item.Current.ControlType.Id -eq [ControlType]::Document.Id) {
                    $alt=$null
                    $scope.pattern=$item.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$alt)
                    if ($scope.pattern) {
                        $inner=$alt.GetSelection()
                        $scope.count=$inner.Count
                        if ($inner.Count -eq 1) {
                            try { $scope.same=$inner[0].Compare($ranges[0]) }
                            catch { $scope.comparison_failed=$true }
                        }
                    }
                }
                if ([Automation]::Compare($item,$node)) {
                    $entry.enclosed=$i
                    if (!$trusted) { break }
                    Wait-BrowserProof $Child $Window $Title 0 away
                    $sample=$ranges[0].GetText(64)
                    $entry.units=$sample.Length
                    $entry.exact=($sample -ceq $selectionToken)
                    $entry.trailing_break=($sample.TrimEnd([char[]]("`r`n")) -ceq $selectionToken)
                    break
                }
                if ([Automation]::Compare($item,$frame)) { break }
                $item=[TreeWalker]::RawViewWalker.GetParent($item)
            }
        }
    }
    Wait-BrowserProof $Child $Window $Title 0 away
    Write-Record 'pdf-scope.jsonl' $record
}

function Confirm-SiblingSelections {
    param([Diagnostics.Process]$Child,[IntPtr]$Window,[string]$Title)
    # Only inspect this private, nonce-verified frame after the product has
    # settled. Do not read names or selection text from either document.
    Wait-BrowserProof $Child $Window $Title 0 away
    $frame=[AutomationElement]::FromHandle($Window)
    $condition=[PropertyCondition]::new([AutomationElement]::ControlTypeProperty,[ControlType]::Document)
    $documents=$frame.FindAll([TreeScope]::Descendants,$condition)
    if ($documents.Count -lt 3 -or $documents.Count -gt 12) {throw 'sibling documents unavailable'}
    $views=@()
    foreach ($doc in $documents) {
        if ($doc.Current.ProcessId -ne $Child.Id -or $doc.Current.IsOffscreen -or
            !$doc.Current.IsEnabled -or $doc.Current.IsPassword) { continue }
        $pattern=$null
        if (!$doc.TryGetCurrentPattern([TextPattern]::Pattern,[ref]$pattern)) { continue }
        $selection=$pattern.GetSelection()
        if ($selection.Count -ne 1) { continue }
        $rects=$selection[0].GetBoundingRectangles()
        if ($rects.Length -eq 1 -and $rects[0].Width -gt 0 -and $rects[0].Height -gt 0 -and
            $doc.Current.BoundingRectangle.Contains($rects[0]) -and $frame.Current.BoundingRectangle.Contains($rects[0])) {
            $views+=$doc.Current.BoundingRectangle
        }
    }
    Wait-BrowserProof $Child $Window $Title 0 away
    if ($views.Count -ne 2 -or $views[0].IntersectsWith($views[1])) {throw 'two selected siblings were not observed'}
    Write-Record 'checks.jsonl' @{test='disjoint-browser-selections';views=$views.Count;copied=$false}
}

function Select-EdgePdfLine([Diagnostics.Process]$Child,[IntPtr]$Window,[string]$Title) {
    # Edge can leave keyboard focus on the outer viewer. Locate the fixed
    # Type 1 sample on the owned white page before clicking, without UIA.
    # No pixels are persisted and the page contains no actions or links.
    if ($BrowserCase -ne 'Pdf' -or $BrowserProduct -ne 'Edge') {throw 'wrong browser case'}
    Wait-BrowserProof $Child $Window $Title 0 ready
    [void](Get-BrowserAnchor $Child $Window)
    $area=[Desktop]::Client($Child.Id,$Window)
    $x=$area.Left+$origin.Scale(84)
    $y=$area.Top+$origin.Scale(220)
    $w=$origin.Scale(196)
    $h=$origin.Scale(110)
    if ($x+$w -gt $area.Right -or $y+$h -gt $area.Bottom) {throw 'unexpected PDF size'}
    [void][Desktop]::DwmFlush()
    [Desktop]::EnsureClear($Child.Id,$Window,$area)
    $image=[Drawing.Bitmap]::new($w,$h,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try {
        $graphics=[Drawing.Graphics]::FromImage($image)
        try {$graphics.CopyFromScreen($x,$y,0,0,$image.Size)}
        finally {$graphics.Dispose()}
        [Desktop]::EnsureClear($Child.Id,$Window,$area)
        Wait-BrowserProof $Child $Window $Title 0 ready
        $left=$w
        $right=0
        $top=$h
        $bottom=0
        $count=0
        for ($row=0;$row -lt $h;++$row) {
            for ($col=0;$col -lt $w;++$col) {
                $pixel=$image.GetPixel($col,$row)
                if ($pixel.R -lt 150 -and $pixel.G -lt 150 -and $pixel.B -lt 150) {
                    $left=[Math]::Min($col,$left)
                    $right=[Math]::Max($col,$right)
                    $top=[Math]::Min($row,$top)
                    $bottom=[Math]::Max($row,$bottom)
                    ++$count
                }
            }
        }
    } finally {$image.Dispose()}
    if ($left -lt 3 -or $top -lt 3 -or $right -ge $w-3 -or $bottom -ge $h-3 -or
        $count -lt 120 -or $count -gt 2600 -or $right-$left -lt $origin.Scale(112) -or
        $bottom-$top -lt $origin.Scale(9) -or $bottom-$top -gt $origin.Scale(27)) {
        throw 'unverified synthetic PDF line'
    }
    $pointX=[int]($x+($left+$right)/2)
    $pointY=[int]($y+($top+$bottom)/2)
    Wait-BrowserProof $Child $Window $Title 0 ready
    [Desktop]::EnsureClear($Child.Id,$Window,$area)
    $hit=[Lexift.Context.FocusSample]::PageAt($Child.Id,$Window,$pointX,$pointY)
    # Triple-click the one-line paragraph. Ctrl+A in this viewer can
    # leave a caret with no range. A drag may stop before the last glyph.
    foreach ($n in 1..3) {
        Wait-BrowserProof $Child $Window $Title 0 ready
        if ([Lexift.Context.FocusSample]::PageAt($Child.Id,$Window,$pointX,$pointY) -ne $hit) {
            throw 'controlled PDF renderer changed'
        }
        [Desktop]::Click($Child.Id,$hit,$pointX,$pointY)
        [Threading.Thread]::Sleep(46)
    }
    [Threading.Thread]::Sleep(150)
    Wait-BrowserProof $Child $Window $Title 0 ready
    [void](Get-BrowserAnchor $Child $Window)
    Write-Record 'checks.jsonl' @{test='owned-pdf-line';source_dpi=$origin.Dpi;renderer=$true;clicks=3}
}

function Test-BrowserSelection {
    param([Diagnostics.Process]$Child,[IntPtr]$Window,[string]$Title)
    $spec=Get-BrowserFixture $BrowserCase
    $stages=if ($spec.second) {2} else {1}
    $denied=$BrowserCase -in 'Empty','Password','Frames'
    for ($phase=0; $phase -lt $stages; ++$phase) {
        $label="native-browser-$BrowserCase-$phase"
        $script:stage="$label/verify-source"
        $script:selectionToken=if ($phase) {$spec.second} else {$spec.text}
        $script:selectionCharacters=[Globalization.StringInfo]::ParseCombiningCharacters($selectionToken).Length
        if ($phase) {
            Wait-BrowserProof $Child $Window $Title 0 ready
            [void](Get-BrowserAnchor $Child $Window)
            [Desktop]::Key($Child.Id,$Window,9,0)
        }
        if ($BrowserCase -eq 'Pdf') {
            # No UIA preheating. Both gestures must select the complete
            # line. The subsequent header and preview assert every unit.
            [Threading.Thread]::Sleep(1250)
            Wait-BrowserProof $Child $Window $Title $phase ready
            [void](Get-BrowserAnchor $Child $Window)
            if ($BrowserProduct -eq 'Edge') {Select-EdgePdfLine $Child $Window $Title}
            else {[Desktop]::Key($Child.Id,$Window,65,17)}
            [Threading.Thread]::Sleep(240)
        }
        Wait-BrowserProof $Child $Window $Title $phase ready
        $original=Get-BrowserAnchor $Child $Window
        Open-NativeSelection $Child $Window $label
        Wait-BrowserProof $Child $Window $Title $phase away
        if ($denied) {
            Assert-NoBrowserSelection $BrowserCase
            if ($BrowserCase -eq 'Frames') {Confirm-SiblingSelections $Child $Window $Title}
        }
        else {
            try { Assert-NativeRange $Child $Window }
            catch {
                if ($BrowserCase -eq 'Pdf') {
                    try { Write-PdfScope $Child $Window $Title }
                    catch { Write-Record 'pdf-scope.jsonl' @{failed=$true;line=$_.InvocationInfo.ScriptLineNumber} }
                }
                throw
            }
        }
        $script:stage="$label/release"
        Wait-BrowserProof $Child $Window $Title $phase away
        if ($phase) {
            # Moving focus to another controlled process must dismiss the
            # panel without reactivating the former browser window.
            Set-TestFocus
            Wait-Window 'Lexift Next' -Closed
            [Threading.Thread]::Sleep(220)
            Wait-TestFocus
            Wait-BrowserProof $Child $Window $Title $phase away
        } else {
            Close-NativeSelection $Child $Window
            Wait-BrowserProof $Child $Window $Title $phase ready
            $returned=Get-BrowserAnchor $Child $Window
            if ($original.Handle -ne $returned.Handle) {throw 'source focus handle changed'}
        }
        $events=if ($BrowserCase -ne 'Pdf') {0} else {$null}
        Write-Record 'checks.jsonl' @{test=$label; locale=$locale; source_dpi=$origin.Dpi; panel_dpi=$display.Dpi
            restored=(!$phase); operator_focus_kept=([bool]$phase); exact_range=(!$denied)
            dom_copy_or_cut_events=$events; acquisition_invoked=$false; anchor=$original.Kind}
        $script:panel=[IntPtr]::Zero
        Set-ContextScene empty
    }
}
