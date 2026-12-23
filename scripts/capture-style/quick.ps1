using namespace Lexift.Appearance
using namespace Lexift.Installation

function New-StyleFolder([ValidateSet('exports','exports 2')][string]$Name){
    Assert-OcrProfile
    $path=Join-Path $directory $Name
    if ([IO.Path]::Exists($path)){throw 'unexpected export location'}
    New-Item -ItemType Directory -Path $path|Out-Null
    Assert-OcrPath $path $directory -Directory
    $places[$Name]=[Lexift.Installation.Native]::Inspect($path,$true)
}

function Initialize-StyleOutput {
    if ($Case -notin 'quick','shared-folder','automatic','pin-failure','queue','quit','drain'){return ''}
    Assert-OcrProfile
    $script:places=@{}
    $script:published=@{}
    $prefix="prefix = '  文档 2.0  '"
    $folder=Join-Path $directory 'exports'
    if ([IO.Path]::Exists($folder)){throw 'nonempty profile'}
    if ($Case -in 'quick','shared-folder'){
        New-StyleFolder 'exports'
        New-StyleFolder 'exports 2'
        $script:picker=Join-Path $directory 'save-picker'
        $file=[IO.File]::Open($picker,'CreateNew','Write','None')
        try {
            $file.Write([Text.Encoding]::ASCII.GetBytes('cancel'))
            $script:pickerId=[Lexift.Installation.Native]::FileIdentity($file.SafeFileHandle)
        } finally {$file.Dispose()}
        if ($Case -eq 'shared-folder'){
            $entry=if ($scale -eq 96){'vertical'}else{'horizontal'}
            return "$prefix`nentry = '$entry'`nshortcuts = true"
        }
        return $prefix
    }
    # Keep the destination absent for the first publication. Enabling this
    # preference should never silently invent a missing directory.
    return @"
$prefix
directory = '$folder'
auto_save = true
"@
}

function Set-StylePicker([ValidateSet('first','second','cancel')][string]$Value){
    Assert-OcrProfile
    if ($picker -cne (Join-Path $directory 'save-picker') -or
        [Lexift.Installation.Native]::Inspect($picker,$false) -cne $pickerId){throw 'picker identity changed'}
    $handle=[IO.File]::Open($picker,'Open','Write','None')
    try {
        if ([Lexift.Installation.Native]::FileIdentity($handle.SafeFileHandle) -cne $pickerId){throw 'changed marker handle'}
        $handle.SetLength(0)
        $handle.Write([Text.Encoding]::ASCII.GetBytes($Value))
    } finally {$handle.Dispose()}
}

# Always inventory both folders. A reported success in the correct folder
# must not hide a second write or a changed file in the old location.
function Assert-StyleFiles {
    param([ValidateSet('exports','exports 2')][string]$Folder,[switch]$Copy,
        [switch]$Triangle,[int]$Width=360,[int]$Height=184,[string]$ExpectedColor)
    Assert-OcrProfile
    if ($Folder -and $Copy) {
        # A successful clipboard write now retires the overlay without
        # waiting for compression or an atomic disk commit.
        Wait-StyleExports ($published.Count+1)
    }
    $extra=$null
    $found=0
    foreach ($name in 'exports','exports 2'){
        $path=Join-Path $directory $name
        if (!$places.ContainsKey($name)){
            if ([IO.Path]::Exists($path)){throw 'unrequested directory'}
            continue
        }
        if ([Lexift.Installation.Native]::Inspect($path,$true) -cne $places[$name]){throw 'export folder changed'}
        foreach ($file in [IO.Directory]::GetFileSystemEntries($path)){
            $leaf=[IO.Path]::GetFileName($file)
            if ($leaf -cnotmatch '^文档 2\.0-\d{8}-\d{6}-\d{3}\.png$'){throw 'incorrect prefix or stray file'}
            $hash=[Lexift.Installation.Native]::Hash($file)
            if ($published.ContainsKey($file)){
                if ($published[$file] -cne $hash){throw 'earlier output was overwritten'}
                ++$found
            }elseif(!$Folder -or $Folder -cne $name -or $null -ne $extra){
                throw 'unexpected output'
            }else{$extra=$file}
        }
    }
    if ($found -ne $published.Count){throw 'lost earlier output'}
    if (!$Folder){return}
    if ($null -eq $extra){throw 'missing output'}
    $digest=[Lexift.Installation.Native]::Hash($extra)
    if ($Copy -and [Lexift.Installation.Native]::Hash((Join-Path $directory 'capture-copy.png')) -cne $digest){
        throw 'automatic save differs from the copy'
    }
    $image=Read-Frame ([IO.Path]::GetRelativePath($directory,$extra)) $Width $Height
    try {
        if (!$ExpectedColor){$ExpectedColor=$desktopSource.Current.Color}
        Assert-Frame $image $ExpectedColor -Triangle:$Triangle
        if ($Triangle -and ($image.GetPixel(30,30).A -ne 255 -or $image.GetPixel(64,66).A -ne 0)){
            throw 'subtracted hole lost'
        }
    }finally{$image.Dispose()}
    $published[$extra]=$digest
    Write-Record 'quick.jsonl' @{test=$stage;folder=$Folder;prior=$found;prefix=$true;copy_match=[bool]$Copy;sha=$digest}
}

function Wait-StyleFolder {
    [Threading.Thread]::Sleep(285)
    if ((Wait-Style 'capture-size').name -cne '360 × 184'){throw 'selection changed'}
    [void](Wait-Style 'anno-copy')
    Assert-StyleFiles
}

function Invoke-StyleQuick([string]$Folder){
    $script:stage="$scale-$scenario-publish"
    [Lexift.Appearance.Desktop]::QuickSave($app.Id,$hw)
    Wait-RegionClosed $pair
    Assert-StyleFiles $Folder
}

function Test-StyleQuick {
    $scenario='quick-first'
    Open-Style
    $script:stage="$scale-$scenario-cancel"
    $initial=[Lexift.Installation.Native]::Hash($prefs)
    [Lexift.Appearance.Desktop]::QuickSave($app.Id,$hw)
    Wait-StyleFolder
    if ([Lexift.Installation.Native]::Hash($prefs) -cne $initial){throw 'cancel changed initial preferences'}
    Set-StylePicker 'first'
    Invoke-StyleQuick 'exports'
    foreach ($answer in 'cancel','second'){
        $scenario="quick-$answer"
        $before=[Lexift.Installation.Native]::Hash($prefs)
        Set-StylePicker $answer
        Open-Style
        $script:stage="$scale-$scenario-menu"
        Invoke-Control $hw 'anno-output-more'
        [void](Wait-Controls $hw @('capture-quick-folder'))
        Invoke-Control $hw 'capture-quick-folder'
        Wait-StyleFolder
        if (([Lexift.Installation.Native]::Hash($prefs) -ceq $before) -ne ($answer -eq 'cancel')){
            throw 'invalid directory persistence'
        }
        Set-StylePicker 'cancel'
        Invoke-StyleQuick $(if($answer -eq 'cancel'){'exports'}else{'exports 2'})
    }
    $scenario='quick-restart'
    Stop-Style
    Start-Style
    Open-Style
    Invoke-StyleQuick 'exports 2'
    if ([IO.Path]::Exists((Join-Path $directory 'capture-copy.png'))){throw 'quick save also copied'}
    $scenario='manual'
    Open-Style
    Send-Key $hw 83 17
    $dialog=Wait-Window $saveTitle
    [void](Wait-Controls $dialog @('picture-save-submit'))
    Invoke-Control $dialog 'picture-save-submit'
    Wait-Window $saveTitle -Closed
    Wait-RegionClosed $pair
    $script:stage="$scale-$scenario-independent"
    $manual=Read-Frame 'output.png' 360 184
    try{Assert-Frame $manual $desktopSource.Current.Color}finally{$manual.Dispose()}
    Assert-StyleFiles
}
