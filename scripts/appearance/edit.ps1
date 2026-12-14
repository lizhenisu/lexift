using namespace Lexift.Appearance
using namespace System.Windows.Forms

# An independent native EDIT control receives the same scan codes and IME.
# No preferred input language, layout, dictionary or conversion mode is set.
function Wait-Edit {
    param([int]$Milliseconds)
    $wait = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Application]::DoEvents()
        [Threading.Thread]::Sleep(5)
    } while ($wait.ElapsedMilliseconds -lt $Milliseconds)
}

function Test-ReferenceEdit {
    param([Desktop+Display]$Display, [string]$Action)
    $script:stage = "native EDIT $($Display.Dpi) $Action"
    $form = [Form]::new()
    $edit = [TextBox]::new()
    try {
        $form.Text = 'Lexift Next'
        $form.ShowInTaskbar = $false
        $form.StartPosition = [FormStartPosition]::Manual
        $form.FormBorderStyle = [FormBorderStyle]::FixedToolWindow
        $form.Width = $Display.Scale(460)
        $form.Height = $Display.Scale(120)
        $form.Left = $Display.Work.Left + ($Display.Work.Width - $form.Width) / 2
        $form.Top = $Display.Work.Top + ($Display.Work.Height - $form.Height) / 3
        $edit.Dock = [DockStyle]::Fill
        $edit.Multiline = $true
        $form.Controls.Add($edit)
        $launcher = [Desktop]::PrepareLaunch()
        try {
            [void][Desktop]::UsePhysicalCoordinates()
            $form.Show()
            [Desktop]::Place($PID, $form.Handle, $Display, 460, 120)
            $form.Activate()
            [void]$edit.Focus()
            Wait-Edit 150
        } finally { [Desktop]::Release($launcher) }
        if (-not $edit.Focused -or [ShellProbe]::Language($form.Handle) -ne 0x804) {
            throw 'reference EDIT Chinese IME unavailable'
        }
        $before = [ShellProbe]::Visible()
        foreach ($key in 'SHEZHI'.ToCharArray()) {
            [ShellProbe]::Chord($form.Handle, $PID, [int]$key)
            Wait-Edit 45
        }
        Wait-Edit 270
        $candidate = Find-Candidate $before
        if ($null -eq $candidate) { throw 'reference EDIT candidate unavailable' }
        $provider = [ShellProbe]::ClassName($candidate)
        $key = @{ enter = 13; space = 32; escape = 27 }[$Action]
        [ShellProbe]::Chord($form.Handle, $PID, $key)
        Wait-Edit 250
        $result = [ordered]@{
            dpi = [Desktop]::GetDpiForWindow($form.Handle)
            action = $Action
            candidate = $true
            dismissed = -not [ShellProbe]::Shown($candidate)
            chinese = $edit.Text -ceq '设置'
            pinyin = $edit.Text -ieq 'shezhi'
            empty = $edit.Text.Length -eq 0
        }
        Write-Record 'native-edit.jsonl' $result
        $result.provider = $provider
        return $result
    } finally {
        $form.Close()
        $form.Dispose()
        $edit.Dispose()
    }
}
