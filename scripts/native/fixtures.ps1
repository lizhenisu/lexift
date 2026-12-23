# Shared Windows shell fixtures. The caller owns the forms and the check list.
function Wait-Events([int]$Milliseconds) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $Milliseconds)
}

function Wait-Condition([scriptblock]$Condition, [int]$Timeout = 3000) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!( & $Condition )) {
        if ($clock.ElapsedMilliseconds -gt $Timeout) { throw 'Timed out waiting for native state.' }
        Wait-Events 18
    }
}

function Add-Check([string]$Name, [bool]$Passed, [hashtable]$Evidence = @{}) {
    $checks.Add([ordered]@{ name = $Name; passed = $Passed; evidence = $Evidence })
    if (!$Passed) { throw "Check failed ($Name)." }
}

function New-Fixture([string]$Title, [int]$Row = 0) {
    $screen = [Windows.Forms.Screen]::AllScreens | Where-Object { !$_.Primary } | Select-Object -First 1
    if (!$screen) { $screen = [Windows.Forms.Screen]::PrimaryScreen }
    $bounds = $screen.WorkingArea
    $form = [Windows.Forms.Form]::new()
    $form.StartPosition = 'Manual'
    $form.FormBorderStyle = 'None'
    $form.Text = "Lexift Next · $Title"
    $form.Width = 560
    $form.Height = 240
    $form.Location = [Drawing.Point]::new($bounds.Left + 32, $bounds.Top + 32 + $Row * 280)
    $form.BackColor = [Drawing.Color]::Lavender
    $form.Show()
    return $form
}

function Set-FixtureFocus($Form) {
    if ([ShellProbe]::GetForegroundWindow() -ne $Form.Handle) {
        $Form.TopMost = $true
        try {
            $Form.Activate()
            Wait-Events 100
            if ([ShellProbe]::GetForegroundWindow() -ne $Form.Handle) {
                $point = $Form.PointToScreen([Drawing.Point]::new(32, 32))
                [ShellProbe]::ClickFixture($Form.Handle, $PID, $point.X, $point.Y)
            }
            Wait-Condition { [ShellProbe]::GetForegroundWindow() -eq $Form.Handle }
        } finally { $Form.TopMost = $false }
    }
    Wait-Events 100
}
