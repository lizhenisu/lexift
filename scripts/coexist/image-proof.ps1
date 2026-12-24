#Requires -Version 7.4
# Shared directory guards come from proof.ps1. Only the explicitly reviewed
# image comparison executable is allowed, never an installed version.
function Confirm-LegacyImageBuild {
    param([string]$Archive,[string]$Sha256)
    if ($Archive -cnotmatch '^source-[0-9a-f]{12}$' -or $Sha256 -notmatch '^[A-F0-9]{64}$') {
        throw 'invalid comparison identity'
    }
    $path=Join-Path $base "$Archive-image.json"
    Assert-LocalArtifact $path
    $entry=Get-Content -LiteralPath $path -Raw | ConvertFrom-Json -AsHashtable
    if ($entry.commit -cne '93921edddc2544df453bd962f0b83ef42eb09f45' -or
        $entry.tag -cne 'v0.0.1-rc.18' -or $entry.source -cne $Archive -or
        $entry.binary -cne 'lexift-image-rc18.exe' -or $entry.legacy_sha256 -ine $Sha256 -or
        $entry.offline -ne $true -or $entry.jobs -ne 2 -or $entry.direct_imports_checked -lt 3 -or
        $entry.toolchain -cne '1.98.1-x86_64-pc-windows-msvc') {throw 'image comparison provenance'}
    $inputs=@('archive.py','build.py','patch.py','fixture.rs.in','image.rs.in','build_images.py')
    if ($entry.inputs.Count -ne $inputs.Count){throw 'unreviewed image input'}
    foreach($name in $inputs){
        $file=Join-Path $PSScriptRoot $name
        if ((Get-Item -LiteralPath $file).Attributes -band [IO.FileAttributes]::ReparsePoint -or
            $entry.inputs[$name] -ine (Get-FileHash -LiteralPath $file).Hash){throw 'image build script changed'}
    }
    $files=@('Cargo.lock','crates/lexift-app/Cargo.toml',
        'crates/lexift-app/src/main.rs','crates/lexift-app/src/bootstrap.rs','crates/lexift-app/src/controller.rs',
        'crates/lexift-app/src/fixture.rs','crates/lexift-app/src/runtime/mod.rs','crates/lexift-app/src/wiring.rs',
        'crates/lexift-platform/src/capabilities.rs','crates/lexift-platform/src/windows/hotkey.rs',
        'crates/lexift-platform/src/windows/instance.rs')
    if ($entry.patches.Count -ne $files.Count){throw 'unexpected image fixture changes'}
    foreach($file in $files){
        if ((Get-PairHash (Join-Path $base "$Archive/$file")) -ine $entry.patches[$file]){
            throw 'image fixture source changed'
        }
    }
    $backend=Join-Path $base "$Archive/fixture-vendor/i-slint-backend-winit-1.19.0/clipboard.rs"
    Assert-LocalArtifact $backend
    if ((Get-Content -LiteralPath $backend -Raw) -cnotmatch
        '\{\s*\(Box::new\(SilentClipboardContext\), Box::new\(SilentClipboardContext\)\)\s*\}\s*$') {
        throw 'image fixture toolkit input changed'
    }
    if ((Get-PairHash $companion) -ine $Sha256){throw 'image fixture binary changed'}
    return $entry
}
