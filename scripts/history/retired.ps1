using namespace Lexift.Appearance
using namespace Lexift.Installation

function Set-PreviewInstruction {
    param([ValidateSet('empty','history-preview')][string]$Next)
    Assert-HistoryRoot
    if ($kind -cne 'commands' -or $app.HasExited -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id){
        throw 'wrong command fixture'
    }
    $expected=if ($Next -eq 'empty'){'history-preview'}else{'empty'}
    $path=Join-Path $directory 'context'
    $file=[IO.File]::Open($path,'Open','ReadWrite','None')
    try {
        if ([Lexift.Installation.Native]::FileIdentity($file.SafeFileHandle) -cne $contextKey -or
            $file.Length -ne $expected.Length){throw 'release target unavailable'}
        $bytes=[byte[]]::new($expected.Length)
        $file.ReadExactly($bytes,0,$bytes.Length)
        if ([Text.Encoding]::ASCII.GetString($bytes) -cne $expected){throw 'unexpected context state'}
        $file.SetLength(0)
        $file.Position=0
        $file.Write([Text.Encoding]::ASCII.GetBytes($Next))
    }finally{$file.Dispose()}
    if ([Lexift.Installation.Native]::Inspect($path,$false) -cne $contextKey){throw 'context replaced'}
}

function Wait-PreviewSignal {
    param([ValidateSet('preview-ready','preview-returned')][string]$Name)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $path=Join-Path $directory $Name
    do {
        Assert-HistoryRoot
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 2300){throw 'missing worker signal'}
        if ([Lexift.Installation.Native]::Inspect($path,$false)){
            if ([IO.FileInfo]::new($path).Length -ne 0){throw 'invalid worker signal'}
            return
        }
        [Threading.Thread]::Sleep(16)
    }while($true)
}

function Assert-ReopenedCommandPanel([IntPtr]$Panel){
    $tree=Wait-Controls $Panel @('app.settings','recent-app.guide','panel-search')
    if (!$tree['panel-search'].focused){throw 'replacement panel lost focus'}
    foreach ($id in 'source-selection','selection-context.preview','panel-preview','panel-feedback','app-feedback'){
        if ($tree.ContainsKey($id)){throw 'replacement panel accepted retired content'}
    }
}

function Test-RetiredCommand([IntPtr]$Settings){
    $script:stage="$tag/retire-command"
    Assert-HistoryRoot
    $contextKey=[Lexift.Installation.Native]::Inspect((Join-Path $directory 'context'),$false)
    if (!$contextKey){throw 'missing synthetic context'}
    foreach ($name in 'preview-ready','preview-release','preview-returned'){
        if ([IO.Path]::Exists((Join-Path $directory $name))){throw 'pre-existing preview signal'}
    }
    $before=[Lexift.Installation.Native]::Hash($database)
    Set-PreviewInstruction 'history-preview'
    $panel=Open-HotPanel 32 $Settings
    [void](Wait-Controls $panel @('selection-context.preview'))
    Invoke-Control $panel 'selection-context.preview'
    Wait-PreviewSignal 'preview-ready'
    $script:stage="$tag/retire-reopen"
    if ([Lexift.Background.Source]::Free(1,32)){throw 'shortcut released'}
    Send-Key $panel 32 18
    Assert-MainWindow $Settings
    Set-PreviewInstruction 'empty'
    $replacement=Open-HotPanel 32 $Settings
    Assert-ReopenedCommandPanel $replacement
    if ([IO.Path]::Exists((Join-Path $directory 'preview-returned'))){throw 'premature completion'}
    $script:stage="$tag/retire-release"
    Assert-HistoryRoot
    $gate=Join-Path $directory 'preview-release'
    $file=[IO.File]::Open($gate,'CreateNew','Write','None')
    try {$file.Write([Text.Encoding]::ASCII.GetBytes('go'))}finally{$file.Dispose()}
    Wait-PreviewSignal 'preview-returned'
    [Threading.Thread]::Sleep(480)
    Assert-ReopenedCommandPanel $replacement
    Send-Key $replacement 27
    Assert-MainWindow $Settings
    Wait-Text $Settings 'history-count' $(if ($locale -eq 'zh'){'已记录 1 条命令'}else{'1 recorded command'})
    Assert-CommandState 'guide'
    if ([Lexift.Installation.Native]::Hash($database) -cne $before){throw 'retired command changed database'}
    Write-Record 'checks.jsonl' @{test="$tag/retired";computed=$true;after_reopen=$true;recorded=$false;replay=$false}
}
