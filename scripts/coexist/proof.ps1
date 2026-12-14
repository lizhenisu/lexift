# Static guards shared by check.ps1 and run.ps1. Nothing here starts a program.
function Assert-LocalArtifact {
    param([string]$Path)
    $full = [IO.Path]::GetFullPath($Path)
    if (-not $full.StartsWith((Join-Path $root 'target\'), [StringComparison]::OrdinalIgnoreCase)) {
        throw 'not a workspace artifact'
    }
    $current = $full
    while ($current -ne $root) {
        try { $attributes = [IO.File]::GetAttributes($current) }
        catch [IO.FileNotFoundException],[IO.DirectoryNotFoundException] {
            $current = [IO.Path]::GetDirectoryName($current)
            continue
        }
        if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw 'artifact under a reparse point'
        }
        $current = [IO.Path]::GetDirectoryName($current)
    }
}

function Get-PairHash {
    param([string]$Path)
    Assert-LocalArtifact $Path
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
}

function Confirm-PairBuild {
    $proof = Join-Path $base 'verified.json'
    Assert-LocalArtifact $proof
    $stamp = Get-Content -Raw -LiteralPath $proof | ConvertFrom-Json -AsHashtable
    if ($stamp.commit -cne '93921edddc2544df453bd962f0b83ef42eb09f45' -or
        $stamp.tag -cne 'v0.0.1-rc.18' -or $stamp.source -cnotmatch '^source-[a-f0-9]{12}$' -or
        $stamp.offline -ne $true -or $stamp.jobs -ne 4 -or $stamp.direct_imports_checked -lt 3) {
        throw 'invalid companion provenance'
    }
    foreach ($file in 'archive.py','build.py','fixture.rs.in','patch.py') {
        $hash = (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot $file) -Algorithm SHA256).Hash
        if ($stamp.inputs[$file] -ne $hash) { throw 'companion inputs changed since the offline build' }
    }
    $archive = Join-Path $base $stamp.source
    if ((Get-PairHash (Join-Path $archive 'Cargo.lock')) -ne $stamp.temporary_lock_sha256) {
        throw 'temporary legacy lock changed'
    }
    $patches = @('crates/lexift-app/Cargo.toml','crates/lexift-app/src/bootstrap.rs',
        'crates/lexift-app/src/fixture.rs','crates/lexift-app/src/main.rs',
        'crates/lexift-app/src/runtime/mod.rs','crates/lexift-app/src/wiring.rs',
        'crates/lexift-platform/src/capabilities.rs','crates/lexift-platform/src/windows/hotkey.rs',
        'crates/lexift-platform/src/windows/instance.rs')
    if ($stamp.patches.Count -ne $patches.Count) { throw 'unreviewed legacy patch list' }
    foreach ($file in $patches) {
        if ($stamp.patches[$file] -ne (Get-PairHash (Join-Path $archive $file))) {
            throw 'archived companion source changed'
        }
    }
    $backend = Join-Path $archive 'fixture-vendor/i-slint-backend-winit-1.19.0/clipboard.rs'
    Assert-LocalArtifact $backend
    if ((Get-Content -LiteralPath $backend -Raw) -cnotmatch
        '\{\s*\(Box::new\(SilentClipboardContext\), Box::new\(SilentClipboardContext\)\)\s*\}\s*$') {
        throw 'legacy toolkit clipboard provider changed'
    }
    if ((Get-PairHash $companion) -ne $stamp.legacy_sha256) { throw 'companion checksum mismatch' }
    $legacyInfo = [Diagnostics.FileVersionInfo]::GetVersionInfo($companion)
    if ($legacyInfo.ProductName -cne 'Lexift' -or $legacyInfo.OriginalFilename -cne 'lexift-coexist-rc18.exe' -or
        $legacyInfo.ProductVersion -cnotmatch '^0\.0\.1-rc\.18$') { throw 'companion identity mismatch' }
    return $stamp
}

function Confirm-NextBuild {
    $relative = [IO.Path]::GetRelativePath($root,$executable).Replace('\','/')
    if ($relative -cnotmatch '^target/(?:release|m6|m7)/lexift-next(?:-native|-round[0-9]+)?\.exe$') {
        throw 'expected local native test build'
    }
    Assert-LocalArtifact $executable
    $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($executable)
    if ($info.ProductName -cne 'Lexift Next' -or $info.OriginalFilename -cne 'lexift-next.exe') {
        throw 'next product identity mismatch'
    }
    $bytes = [IO.File]::ReadAllBytes($executable)
    # LLVM can split short argument literals into immediate comparisons.
    # Require feature-only diagnostics and the compile-time profile root.
    $strings = [Text.Encoding]::UTF8.GetString($bytes)
    foreach ($token in 'missing test profile','isolate fault injection','target/m3/profiles',
        'live testing requires an isolated profile',(Join-Path $root 'crates/app')) {
        if (-not $strings.Contains($token)) { throw 'missing local native test support' }
    }
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
}
