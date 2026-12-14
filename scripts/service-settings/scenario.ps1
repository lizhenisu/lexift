using namespace Lexift.Appearance

function Test-KeyActions {
    Click-Service 'service-deepl'
    Save-Service 'key-empty'
    Click-Service 'service-key-edit'
    Enter-Service 'service-key-input' $probeKey
    $key=(Wait-Services @('service-key-input'))['service-key-input']
    if ($key.value -is [string] -and $key.value.Length -gt 0) { throw 'unmasked input value' }
    Send-Key $settings 13
    Wait-Services @('service-key-copy','service-key-delete') -Idle -Absent @('service-key-input') | Out-Null
    Click-Service 'service-key-copy'
    $copy=(Wait-Services @('services-feedback') -Idle)['services-feedback'].name
    if ($copy -cnotin 'Key copied','密钥已复制') { throw 'isolated copy' }
    Click-Service 'service-key-delete'
    Wait-Services @('confirm-delete') | Out-Null
    Send-Key $settings 27
    Wait-Services @('service-key-copy') -Idle -Absent @('confirm-delete') | Out-Null
    Click-Service 'service-key-delete'
    Wait-Services @('confirm-delete') | Out-Null
    Send-Key $settings 13
    Wait-Services @('service-key-copy') -Idle -Absent @('confirm-delete') | Out-Null
    Click-Service 'service-key-delete'
    [Threading.Thread]::Sleep(230)
    Save-Service 'key-removal'
    Click-Service 'confirm-delete'
    Wait-Services @('service-key-edit') -Idle -Absent @('service-key-copy','service-key-delete') | Out-Null
    Click-Service 'services-back'
    Write-Record 'checks.jsonl' @{test='credentials'; masked=$true; isolated_copy=$true; delete_cancelled_then_confirmed=$true}
}

function Test-Connection {
    Click-Service 'service-ollama'
    Save-Service 'connection'
    Enter-Service 'service-url' 'invalid'
    Click-Service 'service-apply'
    $errorRow=(Wait-Services @('services-feedback','service-apply') -Idle)['services-feedback']
    if ($errorRow.name -cnotin 'Enter a valid service URL.','请输入有效的服务地址。') { throw 'unhandled URL validation' }
    Click-Service 'service-cancel'
    $value=(Wait-Services @('service-url'))['service-url'].value
    if ($value -cne 'http://127.0.0.1:11434') { throw 'connection not restored' }
    Enter-Service 'service-url' "http://127.0.0.1:$port"
    Click-Service 'service-add-header'
    Enter-Service 'service-header-native-1-name' 'x-lexift-fixture'
    Enter-Service 'service-header-native-1-value' $probeHeader
    Click-Service 'service-apply'
    Wait-Services @('service-url') -Idle -Absent @('service-apply') | Out-Null
    $before=Invoke-Fixture stats
    Click-Service 'service-check'
    Wait-Probe 'tags' ($before.tags+1)
    Wait-Services @('services-feedback') -Idle | Out-Null
    Click-Service 'go-models'
    Wait-Services @('service-model-sync') -Idle | Out-Null
    Save-Service 'models-empty'
    Click-Service 'service-model-sync'
    $ids=@('service-model-ollama-local-one-enable','service-model-ollama-local-two-enable','service-model-ollama-embed-only-enable')
    $tree=Wait-Services $ids -Idle
    if ($tree[$ids[2]].enabled -or $tree['service-model-batch'].enabled) { throw 'unsupported model enabled' }
    foreach ($id in $ids[0..1]) {
        Click-Service $id
        Wait-Services $ids -Idle | Out-Null
    }
    Enter-Service 'services-model-search' 'two'
    Wait-Services @($ids[1]) -Idle -Absent @($ids[0],$ids[2]) | Out-Null
    Send-Key $settings 65 17
    Send-Key $settings 8
    Wait-Services $ids -Idle | Out-Null
    Save-Service 'catalog'
}

function Test-ModelRequests {
    $before=Invoke-Fixture normal
    Click-Service 'service-model-ollama-local-one-test'
    Wait-Probe 'one' ($before.one+1)
    Wait-Services @('service-model-batch') -Idle | Out-Null
    Click-Service 'service-model-batch'
    Wait-Services @('confirm-batch') | Out-Null
    Send-Key $settings 27
    Wait-Services @('service-model-batch') -Idle -Absent @('confirm-batch') | Out-Null
    $one=Invoke-Fixture partial
    if ($one.one -ne $before.one+1 -or $one.two -ne $before.two) { throw 'cancelled batch sent traffic' }
    Click-Service 'service-model-batch'
    Click-Service 'confirm-batch'
    Wait-Probe 'two' ($one.two+1)
    Wait-Services @('service-model-batch') -Idle | Out-Null
    $partial=Invoke-Fixture hold
    if ($partial.one -ne $one.one+1 -or $partial.two -ne $one.two+1) { throw 'serial continuation' }
    Save-Service 'batch-partial'
    Click-Service 'service-model-batch'
    Click-Service 'confirm-batch'
    Wait-Probe 'one' ($partial.one+1)
    Wait-Services @('services-stop') | Out-Null
    Click-Service 'services-stop'
    Wait-Services @('service-model-batch') -Idle -Timeout 2400 | Out-Null
    $cancelled=Invoke-Fixture normal
    if ($cancelled.two -ne $partial.two) { throw 'batch continued after cancellation' }
    Write-Record 'checks.jsonl' @{test='single-partial-cancel'; single=$true; continued_after_error=$true; cancelled=$true}
    $before=Invoke-Fixture hold
    Click-Service 'service-model-batch'
    Click-Service 'confirm-batch'
    Wait-Probe 'one' ($before.one+1)
    Click-Service 'service-model-skip'
    Invoke-Fixture normal | Out-Null
    Wait-Probe 'two' ($before.two+1)
    $status='service-model-ollama-local-one-status'
    $tree=Wait-Services @($status) -Idle
    if ($tree[$status].name -cnotin 'Skipped','已跳过') { throw 'skip result' }
    $test='service-model-ollama-local-one-test'
    $before=Invoke-Fixture offline
    Click-Service 'service-model-sync'
    Wait-Probe 'tags' ($before.tags+1)
    if ((Wait-Services @($test) -Idle)[$test].enabled) { throw 'absent model available' }
    $before=Invoke-Fixture normal
    Click-Service 'service-model-sync'
    Wait-Probe 'tags' ($before.tags+1)
    if (-not (Wait-Services @($test) -Idle)[$test].enabled) { throw 'model not restored' }
    Write-Record 'checks.jsonl' @{test='skip-and-offline'; skipped=$true; offline_retained=$true}
}

function Test-Options {
    Click-Service 'service-model-ollama-local-one-options'
    Wait-Services @('model-stream','default-temperature') | Out-Null
    Click-Service 'model-stream'
    Click-Service 'default-temperature'
    Enter-Service 'model-temperature' '2.01'
    if ((Wait-Services @('model-options-apply'))['model-options-apply'].enabled) { throw 'invalid temperature accepted' }
    Enter-Service 'model-temperature' '0.65'
    Save-Service 'parameters'
    Click-Service 'model-options-apply'
    Wait-Services @('service-model-sync') -Idle | Out-Null
    Click-Service 'services-back'
    $before=Invoke-Fixture stats
    Click-Service 'services-select'
    Wait-Services @('services-choose-ollama-local-one') | Out-Null
    Save-Service 'model-selection'
    Click-Service 'services-choose-ollama-local-one'
    Wait-Services @('services-select') -Idle | Out-Null
    $after=Invoke-Fixture stats
    if ($before.tags -ne $after.tags -or $before.one -ne $after.one -or $before.two -ne $after.two) {
        throw 'selection sent traffic'
    }
    Save-Service 'selected'
}

function Test-Prompt {
    Click-Service 'services-prompt'
    Wait-Services @('services-prompt-input','services-prompt-reset') | Out-Null
    Save-Service 'prompt'
    Enter-Service 'services-prompt-input' 'Missing token'
    if ((Wait-Services @('services-prompt-apply'))['services-prompt-apply'].enabled) { throw 'missing target token accepted' }
    $draft='Translate to {target_language}.'
    Enter-Service 'services-prompt-input' $draft
    Click-Service 'services-prompt-reset'
    Click-Service 'services-prompt-reset'
    if ((Wait-Services @('services-prompt-input'))['services-prompt-input'].value -cne $draft) { throw 'undo' }
    Click-Service 'services-prompt-apply'
    Wait-Services @('services-select') -Idle | Out-Null
}

function Test-ServicePage {
    $script:stage='start'
    Set-TestFocus
    $script:settingsTitle=if ($locale -eq 'en') {'Lexift Next · Settings'} else {'Lexift Next · 设置'}
    $script:app=New-Launch @("--$locale",'--translation-settings')
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $ready=Join-Path $directory 'ready'
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -gt 6000) { throw 'no isolated handshake' }
        [Threading.Thread]::Sleep(25)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Wait-KeyState 32 $false
    $script:settings=Wait-Window $settingsTitle
    $script:stage='first-frame'
    Wait-Services @('services-select','service-deepl') -Idle | Out-Null
    Invoke-Control $settings 'nav-appearance'
    $theme=if (($requestedDpi -eq 96) -eq ($locale -eq 'en')) {'light'} else {'dark'}
    Set-PreferenceLayout $settings $requestedDpi $theme
    Click-Service 'go-translation'
    Wait-Services @('service-ollama','services-select') -Idle | Out-Null
    Save-Service 'overview'
    Test-KeyActions
    Test-Connection
    Test-ModelRequests
    Test-Options
    Test-Prompt
    $script:stage='profile'
    $file=Join-Path $directory 'translation.toml'
    $data=[IO.File]::ReadAllText($file)
    if ($data.Contains($probeKey) -or $data.Contains($probeHeader)) { throw 'sensitive value persisted' }
    python -I -B (Join-Path $PSScriptRoot 'verify.py') $file $port
    if ($LASTEXITCODE) { throw 'stored settings' }
    Test-SavedTranslation
    $script:stage='quit'
    Close-PreferenceProcess $settings
    Write-Record 'checks.jsonl' @{test='stored-and-closed'; locale=$locale; dpi=$requestedDpi; private=$true}
}
