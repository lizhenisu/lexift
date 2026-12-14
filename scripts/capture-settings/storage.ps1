using namespace Lexift.Installation

function Assert-CaptureProfile {
    if ($identity -cnotmatch '^c(en|zh)(96|120)-[a-f0-9]{32}$') { throw 'unexpected test identity' }
    $parent=Join-Path $root 'target/m3/profiles'
    if ($directory -cne (Join-Path $parent $identity) -or
        $captureFile -cne (Join-Path $directory 'capture.toml') -or
        $exports -cne (Join-Path $directory 'exports') -or
        -not $profileKey -or -not $exportKey -or
        [Native]::Inspect($directory,$true) -cne $profileKey -or
        [Native]::Inspect($exports,$true) -cne $exportKey) { throw 'wrong fixture location' }
}

function Set-CapturePicker {
    param([ValidateSet('cancel','choose')][string]$Value)
    Assert-CaptureProfile
    $path=Join-Path $directory 'capture-picker'
    if ($null -eq $script:pickerKey) {
        if ([Native]::Inspect($path,$false)) { throw 'unexpected picker fixture' }
        $stream=[IO.File]::Open($path,'CreateNew','ReadWrite','None')
        $script:pickerKey=[Native]::FileIdentity($stream.SafeFileHandle)
    } else {
        if ([Native]::Inspect($path,$false) -cne $pickerKey) { throw 'picker identity changed' }
        $stream=[IO.File]::Open($path,'Open','ReadWrite','None')
    }
    try {
        if ([Native]::FileIdentity($stream.SafeFileHandle) -cne $pickerKey) { throw 'picker replaced' }
        if ($stream.Length -gt 0) {
            if ($stream.Length -ne 6) { throw 'unexpected picker fixture size' }
            $content=[byte[]]::new(6)
            $stream.ReadExactly($content,0,6)
            if ([Text.Encoding]::ASCII.GetString($content) -cnotin 'cancel','choose') { throw 'unrecognized picker fixture' }
            $stream.Position=0
        }
        $stream.Write([Text.Encoding]::ASCII.GetBytes($Value),0,6)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
}

function Read-CaptureConfig {
    Assert-CaptureProfile
    $fileKey=[Native]::Inspect($captureFile,$false)
    if (-not $fileKey) { return @{} }
    $file=[IO.File]::Open($captureFile,'Open','Read',([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
    try {
        if ([Native]::FileIdentity($file.SafeFileHandle) -cne $fileKey -or $file.Length -gt 65536) {
            throw 'bad config identity'
        }
        $bytes=[byte[]]::new($file.Length)
        $file.ReadExactly($bytes,0,$bytes.Length)
        return Convert-CaptureConfig ([Text.Encoding]::UTF8.GetString($bytes))
    } finally { $file.Dispose() }
}

# Only the expected flat synthetic document is accepted. Never include
# paths, editor values or the document in errors or the evidence stream.
function Convert-CaptureConfig {
    param([string]$Text)
    $values=@{}
    foreach ($row in $Text -split '\r?\n') {
        if (-not $row.Trim()) { continue }
        if ($row -cnotmatch '^([a-z_]+)\s*=\s*(.+?)\s*$') { throw 'unexpected configuration syntax' }
        $key=$Matches[1]
        $value=$Matches[2]
        if ($values.ContainsKey($key) -or $key -cnotin 'version','auto_save','directory','prefix','pin_copy','mode','entry',
            'polygon_radius','auto_trim','shortcuts','confirm_clear_long','ask_mode','confirm_small_pin') {
            throw 'unexpected configuration schema'
        }
        if ($value -cmatch '^".*"$') {
            $value=ConvertFrom-Json -InputObject $value
        } elseif ($value -cmatch "^'(.*)'$") {
            $value=$Matches[1]
        } elseif ($value -cnotmatch '^(true|false|[0-9]+)$') {
            throw 'unexpected configuration value'
        }
        # Rust's manifest-relative fixture directory uses both valid Windows
        # separators. Keep segment spelling and identity checks exact.
        $values[$key]=if($key -ceq 'directory') { $value.Replace('/','\') } else { $value }
    }
    if ($values['version'] -cne '1') { throw 'unexpected version' }
    return $values
}

function Get-CaptureHash {
    Assert-CaptureProfile
    if (-not [Native]::Inspect($captureFile,$false)) { return 'missing' }
    return [Native]::Hash($captureFile)
}

function Wait-CaptureValue {
    param([string]$Key,[string]$Expected)
    $script:stage="persist/$Key"
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'early exit' }
        try {
            $config=Read-CaptureConfig
            if ($config.ContainsKey($Key) -and $config[$Key] -ceq $Expected) {
                Wait-CaptureControls @('capture-viewport') @('capture-error') | Out-Null
                return
            }
        } catch [IO.IOException] { }
        [Threading.Thread]::Sleep(28)
    } while ($timer.ElapsedMilliseconds -lt 4200)
    throw 'save did not complete'
}

function Assert-CaptureValues {
    $expected=@{
        version='1'; auto_save='true'; directory=$exports; pin_copy='true'; prefix='文档 2.0'
        mode='polygon'; ask_mode='false'; confirm_small_pin='false'; polygon_radius='9'
        entry='horizontal'; auto_trim='true'; shortcuts='false'; confirm_clear_long='false'
    }
    $actual=Read-CaptureConfig
    foreach ($key in $expected.Keys) {
        if ($actual[$key] -cne $expected[$key]) { $script:stage="reloaded/$key"; throw 'saved value mismatch' }
    }
    if ([IO.Directory]::GetFileSystemEntries($exports).Length -ne 0) { throw 'unexpected output' }
}
