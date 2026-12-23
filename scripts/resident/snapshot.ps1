using namespace System.Windows.Automation
using namespace Lexift.Appearance

# Optional A/B observer. Only the root of the current, verified panel stays
# live. Every FindFirst/FindAll obtains fresh values with no child providers.
function New-ResidentCache {
    param([switch]$Search)
    $request = [CacheRequest]::new()
    $request.AutomationElementMode = [AutomationElementMode]::None
    $request.TreeScope = [TreeScope]::Element
    foreach ($property in [AutomationElement]::AutomationIdProperty,
        [AutomationElement]::IsEnabledProperty,[AutomationElement]::IsOffscreenProperty,
        [AutomationElement]::BoundingRectangleProperty) { $request.Add($property) }
    if ($Search) {
        $request.Add([AutomationElement]::HasKeyboardFocusProperty)
        $request.Add([ValuePattern]::ValueProperty)
        $request.Add([ValuePattern]::IsReadOnlyProperty)
    } else {
        $request.Add([TogglePattern]::ToggleStateProperty)
        $request.Add([SelectionItemPattern]::IsSelectedProperty)
    }
    return $request
}

function Confirm-ResidentTarget {
    param([hashtable]$Scope,[IntPtr]$Window)
    if ($NoUia -or !$SnapshotUia -or $Scope.owner -ne $app.Id -or $Scope.window -ne $Window -or
        $app.HasExited -or ![Desktop]::Owned($app.Id,$Window) -or
        [Desktop]::GetForegroundWindow() -ne $Window) { throw 'snapshot target retired' }
}

function Get-ResidentNodes {
    param([hashtable]$Scope,[IntPtr]$Window,[switch]$Search)
    Confirm-ResidentTarget $Scope $Window
    if ($null -eq $Scope.root) {
        $Scope.root=[AutomationElement]::FromHandle($Window)
        if ($null -ne $Scope.trace -and !$Scope.trace.Contains('bound')) {
            $Scope.trace.bound=[Lexift.Resident.Gesture]::ObserverHandles()
        }
        Confirm-ResidentTarget $Scope $Window
    }
    $cache=if ($Search) { $residentFieldCache } else { $residentRowCache }
    $lease=$cache.Activate()
    try {
        if ($Search) {
            $nodes=$Scope.root.FindFirst([TreeScope]::Descendants,$searchId)
        } else {
            $nodes=$Scope.root.FindAll([TreeScope]::Descendants,[Condition]::TrueCondition)
        }
    } finally { $lease.Dispose() }
    Confirm-ResidentTarget $Scope $Window
    return ,$nodes
}

function Test-ResidentFieldSnapshot {
    param([hashtable]$Scope,[IntPtr]$Window,[string]$Expected)
    $node=Get-ResidentNodes $Scope $Window -Search
    if ($null -eq $node) {
        # An HWND can become foreground before its accessibility provider
        # has been attached. Do not pin an early, empty host for all retries.
        $Scope.root=$null
        return $false
    }
    $field=$node.Cached
    $value=$node.GetCachedPropertyValue([ValuePattern]::ValueProperty,$true)
    $readOnly=$node.GetCachedPropertyValue([ValuePattern]::IsReadOnlyProperty,$true)
    Test-ResidentFieldValues $field $value $readOnly $Expected
}

function Test-ResidentFieldValues {
    param($Field,$Value,$ReadOnly,[string]$Expected)
    # An unsupported value can otherwise look like the expected empty query.
    return $Field.AutomationId -ceq 'panel-search' -and $Field.HasKeyboardFocus -and
        $Field.IsEnabled -and !$Field.IsOffscreen -and !$Field.BoundingRectangle.IsEmpty -and
        $Field.BoundingRectangle.Width -gt 0 -and $Field.BoundingRectangle.Height -gt 0 -and
        $Value -is [string] -and $Value -ceq $Expected -and $ReadOnly -is [bool] -and !$ReadOnly
}

function Read-ResidentResultSnapshot {
    param([hashtable]$Scope,[IntPtr]$Window)
    $nodes=Get-ResidentNodes $Scope $Window
    $client=[Desktop]::Client($app.Id,$Window)
    $rows=@{}
    foreach ($node in $nodes) {
        $info=$node.Cached
        $id=$info.AutomationId
        # Only these IDs participate in Wait-ResultRow. The ordinary full
        # control reader is used again after DWM and supplies the click target.
        if ($id -cnotin 'app.quit','app.toggle-theme','capture.multiple','app.settings') { continue }
        if ($rows.ContainsKey($id)) { throw 'duplicate resident result' }
        $rect=$info.BoundingRectangle
        if ($null -eq $rect -or $rect.IsEmpty) { continue }
        $toggle=$node.GetCachedPropertyValue([TogglePattern]::ToggleStateProperty,$true)
        $selected=$node.GetCachedPropertyValue([SelectionItemPattern]::IsSelectedProperty,$true)
        if ($toggle -is [ToggleState]) { $selected=$toggle -eq [ToggleState]::On }
        elseif ($selected -isnot [bool]) { $selected=$null }
        $rows[$id]=[ordered]@{
            enabled=$info.IsEnabled
            offscreen=$info.IsOffscreen
            selected=$selected
            x=[int][math]::Round($rect.Left)-$client.Left
            y=[int][math]::Round($rect.Top)-$client.Top
            width=[int][math]::Round($rect.Width)
            height=[int][math]::Round($rect.Height)
        }
    }
    return $rows
}
