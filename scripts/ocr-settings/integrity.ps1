Add-Type -Path (Join-Path $PSScriptRoot '../installation/Native.cs')

function Assert-OcrPath {
    param([string]$Path,[string]$Parent,[switch]$Directory)
    $full=[IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($Path))
    $owner=[IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($Parent)) + [IO.Path]::DirectorySeparatorChar
    if (-not $full.StartsWith($owner,[StringComparison]::OrdinalIgnoreCase)) { throw 'wrong scope' }
    if (-not [Lexift.Installation.Native]::Inspect($full,$Directory.IsPresent)) { throw 'unverified object' }
}

function Test-OcrDigest {
    param([IO.Stream]$Stream,[object]$Entry)
    $Stream.Position=0
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Stream))
    if ($Stream.Length -ne $Entry.bytes -or $digest -ine $Entry.sha256) { throw 'wrong package identity' }
    $Stream.Position=0
}

function Open-OcrArchives {
    $sourceFolder=[IO.Path]::GetFullPath($Archives,$root)
    Assert-OcrPath $sourceFolder (Join-Path $root 'target/m9') -Directory
    $script:archiveRoot=$sourceFolder
    foreach ($kind in 'base','korean') {
        $manifest=if ($kind -eq 'base') {'assets.json'} else {'korean-assets.json'}
        $catalog=Get-Content (Join-Path $root "crates/ocr/src/$manifest") -Raw | ConvertFrom-Json
        $zipName=[IO.Path]::GetFileName(([Uri]$catalog.url).AbsolutePath)
        if ($zipName -cnotmatch '^lexift-ocr-(?:korean-)?v1-windows-x86_64\.zip$' -or
            $catalog.version -cnotin 'v1','korean-v1') { throw 'unrecognized manifest' }
        $zipPath=[IO.Path]::Combine($sourceFolder,$zipName)
        Assert-OcrPath $zipPath $sourceFolder
        $stream=[IO.File]::Open($zipPath,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        $leases.Add($stream)
        Test-OcrDigest $stream $catalog
        $catalogs[$kind]=$catalog
    }
}

function Assert-OcrProfile {
    if ($identity -cnotmatch '^o(en|zh)(96|120)-[a-f0-9]{32}$') { throw 'invalid test identity' }
    $area=Join-Path $root 'target/m3/profiles'
    if ($directory -cne (Join-Path $area $identity)) { throw 'profile location' }
    Assert-OcrPath $directory $area -Directory
    if ([Lexift.Installation.Native]::Inspect($directory,$true) -cne $profileKey) {throw 'profile changed'}
    if ($ocrRoot -cne (Join-Path $directory 'ocr')) { throw 'resource location' }
    if ([IO.Path]::Exists($ocrRoot)) { Assert-OcrPath $ocrRoot $directory -Directory }
}

function Assert-OcrPackages {
    param([switch]$Base,[switch]$Korean)
    Assert-OcrProfile
    if ([IO.Path]::Exists($ocrRoot)) {
        $incoming=[IO.Directory]::GetFileSystemEntries($ocrRoot,'.incoming-*')
        if ($incoming.Length) { throw 'staging did not retire' }
        if ([IO.Path]::Exists((Join-Path $ocrRoot 'pending-removal'))) { throw 'unexpected pending removal' }
    }
    foreach ($kind in 'base','korean') {
        $catalog=$catalogs[$kind]
        $folder=Join-Path $ocrRoot $catalog.version
        $expected=if ($kind -eq 'base') {$Base.IsPresent} else {$Korean.IsPresent}
        if (-not $expected) {
            if ([IO.Path]::Exists($folder)) { throw 'unexpected resource folder' }
            continue
        }
        Assert-OcrPath $folder $ocrRoot -Directory
        $entries=[IO.Directory]::GetFileSystemEntries($folder)
        if ($entries.Length -ne $catalog.files.Length) { throw 'package contents' }
        foreach ($part in $catalog.files) {
            if ($part.name -cnotmatch '^[A-Za-z0-9_-]+\.(txt|onnx|dll)$') { throw 'invalid catalog path' }
            $file=Join-Path $folder $part.name
            Assert-OcrPath $file $folder
            $stream=[IO.File]::OpenRead($file)
            try { Test-OcrDigest $stream $part }
            finally { $stream.Dispose() }
        }
    }
}

function Set-OcrTestDamage {
    # Only a known text dictionary in this run's initially absent profile.
    # Keep the file open throughout the identity check and one-byte edit.
    Assert-OcrPackages -Base -Korean
    $catalog=$catalogs['korean']
    $entry=$catalog.files | Where-Object name -CEQ 'korean.txt'
    $folder=Join-Path $ocrRoot $catalog.version
    $file=Join-Path $folder 'korean.txt'
    Assert-OcrPath $file $folder
    $before=[Lexift.Installation.Native]::Inspect($file,$false)
    $stream=[IO.File]::Open($file,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    try {
        if ([Lexift.Installation.Native]::FileIdentity($stream.SafeFileHandle) -cne $before) {throw 'dictionary changed'}
        Test-OcrDigest $stream $entry
        $byte=$stream.ReadByte()
        if ($byte -lt 0) { throw 'empty dictionary' }
        $stream.Position=0
        $stream.WriteByte($byte -bxor 1)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
}
