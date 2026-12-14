$script:ownedId = $null

function Get-RunFixture {
    # An exact generated ID is mandatory even on a cleanup or failure path.
    if ($null -eq $script:ownedId -or $ownedId -cne $identity -or $ownedId -cnotmatch '\A(?:startup|privacy)-[0-9a-f]{32}\z') {
        throw 'unrecognized fixture identity'
    }
    return "Software\LexiftNext\Tests\$ownedId\Run"
}

function Read-RunFixture {
    param([switch]$Cleanup)
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey((Get-RunFixture),[bool]$Cleanup)
    if ($null -eq $key) { return $false }
    try {
        if ($key.SubKeyCount -ne 0 -or $key.ValueCount -gt 1) { throw 'unknown data in the test key' }
        if ($key.ValueCount -eq 0) { return $false }
        $name = 'LexiftNext'
        $command = $key.GetValue($name,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        $expected = '"' + $executable + '" --background'
        if ($command -isnot [string] -or $command -cne $expected -or $key.GetValueKind($name) -ne [Microsoft.Win32.RegistryValueKind]::String) {
            throw 'unknown startup value, type or target'
        }
        if ($Cleanup) { $key.DeleteValue($name,$true) }
        return $true
    } finally { $key.Dispose() }
}

function Clear-RunFixture {
    if ($null -eq $script:ownedId) { return }
    $path = Get-RunFixture
    $wasEnabled = Read-RunFixture -Cleanup
    foreach ($item in @($path,"Software\LexiftNext\Tests\$ownedId")) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($item)
        if ($null -eq $key) { continue }
        try {
            if ($key.SubKeyCount -ne 0 -or $key.ValueCount -ne 0) { throw 'will not remove a nonempty fixture key' }
        } finally { $key.Dispose() }
        # DeleteSubKey does not recurse. Neither the Tests parent nor any
        # other profile is removed, even with a partially completed run.
        [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKey($item,$true)
    }
    $check = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\LexiftNext\Tests\$ownedId")
    if ($null -ne $check) { $check.Dispose(); throw 'startup test key remained after cleanup' }
    Write-Record 'checks.jsonl' @{test='cleanup'; removed_exact_value=$wasEnabled; test_id_absent=$true}
    $script:ownedId = $null
}

function Initialize-RunFixture {
    if ($identity -cnotmatch '\A(?:startup|privacy)-[0-9a-f]{32}\z') { throw 'invalid test ID' }
    $prior = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\LexiftNext\Tests\$identity")
    if ($null -ne $prior) { $prior.Dispose(); throw 'startup test key collision' }
    $script:ownedId = $identity
}
