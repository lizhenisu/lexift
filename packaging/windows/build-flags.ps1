#Requires -Version 7.4
# Only modifies the child build environment. Pass --target explicitly so host
# proc macros and build scripts are compiled with their usual host ABI.
function Get-LexiftReleaseFlags {
    param([Parameter(Mandatory)][string]$Root)
    $mappings = [ordered]@{}
    $mappings[$env:USERPROFILE] = '/build/home'
    if ($env:CARGO_HOME) { $mappings[$env:CARGO_HOME] = '/build/cargo' }
    if ($env:RUSTUP_HOME) { $mappings[$env:RUSTUP_HOME] = '/build/rustup' }
    $mappings[[IO.Path]::GetFullPath($Root)] = '/build/lexift'
    $flags = @('-C','target-feature=+crt-static')
    foreach ($entry in $mappings.GetEnumerator()) {
        $flags += "--remap-path-prefix=$($entry.Key)=$($entry.Value)"
    }
    return $flags -join [char]31
}
