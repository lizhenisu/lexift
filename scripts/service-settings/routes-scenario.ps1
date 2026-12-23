using namespace Lexift.Appearance

function Set-RouteOptions {
    param([string]$Route,[string]$Model)
    $prefix="service-model-$providerId-$Model"
    Click-Service 'go-models'
    [void](Wait-Services @('service-model-sync') -Idle)
    Start-RoutePhase $Route sync
    Click-Service 'service-model-sync'
    Wait-RouteFeedback (Get-RouteLabel '^模型已同步$' '^Models synced$')
    Complete-RoutePhase $Route sync
    $tree=Wait-Services @("$prefix-enable","$prefix-options") -Idle
    if (!$tree["$prefix-enable"].enabled -or $tree["$prefix-options"].enabled) {
        throw 'new endpoint changed opt-in semantics'
    }
    if ($providerId -eq 'lmstudio') {
        $disabled=@('lm-vector')
        if ($Route -ne 'lm-native') {
            $disabled+=@('ambiguous','label')
            foreach ($name in 'worker-a','worker-b','lm-offline') {
                if (!$tree["service-model-lmstudio-$name-enable"].enabled) {throw 'exact instance or native key unavailable'}
            }
        }
        foreach ($name in $disabled) {
            if ($tree["service-model-lmstudio-$name-enable"].enabled) {throw 'guessed or unsupported model'}
        }
    }
    Click-Service "$prefix-enable"
    $tree=Wait-Services @("$prefix-options") -Idle
    if (!$tree["$prefix-options"].enabled) {throw 'model not enabled'}
    Click-Service "$prefix-options"
    $tree=Wait-Services @('model-stream','default-temperature','model-temperature','model-top-p','model-options-apply') -Idle
    $wantsStream=$Route -in 'lm-native','lm-responses','ds-chat'
    $wasStreaming=$Route -ne 'ds-chat'
    $accessibleStream=$tree['model-stream'].selected
    if ($null -ne $accessibleStream -and $accessibleStream -ne $wasStreaming) {throw 'unexpected stream preference'}
    if ($wantsStream -ne $wasStreaming) {Click-Service 'model-stream'}
    if ($Route -in 'lm-native','ds-chat') {
        Set-RoutePicker reasoning (Get-RouteLabel '关闭' 'Off') (Get-RouteLabel '低' 'Low')
    } elseif ($Route -eq 'ds-native') {
        if (!(Get-RouteWidget reasoning (Get-RouteLabel '关闭' 'Off'))) {throw 'missing disabled reasoning mode'}
    }
    $temperature,$topP=switch ($Route) {
        'lm-native'    {'0.25';'0.90'}
        'lm-chat'      {'0.31';'0.87'}
        'lm-responses' {'0.15';'0.91'}
        'ds-native'    {'0.47';''}
        'ds-chat'      {'';'0.97'}
        'ds-responses' {'0.11';'0.01'}
    }
    $tree=Wait-Services @('model-temperature','model-top-p','default-temperature')
    Write-Record 'sampling.jsonl' @{
        route=$Route; temperature_enabled=$tree['model-temperature'].enabled
        temperature_default=$tree['default-temperature'].selected
        temperature_supported=$tree['default-temperature'].enabled
        top_p_enabled=$tree['model-top-p'].enabled
    }
    Save-Service "$Route-defaults"
    if ($tree['default-temperature'].selected -ne $true -or
        $tree['model-temperature'].enabled -or $tree['model-top-p'].enabled) {
        throw 'default sampling readouts must not expose editable textboxes'
    }
    if ($tree['default-temperature'].enabled -ne [bool]$temperature -or
        (Get-RouteWidget top-default) -ne [bool]$topP) {throw 'sampling controls do not match model and reasoning'}
    if ($temperature) {
        Click-Service 'default-temperature'
        if (!(Wait-Services @('model-temperature'))['model-temperature'].enabled) {
            throw 'manual temperature did not enable the number editor'
        }
        Enter-Service 'model-temperature' $temperature
    } elseif ($tree['model-temperature'].enabled) {throw 'temperature enabled while thinking'}
    if ($topP) {
        Get-RouteWidget top-default -Click
        if (!(Wait-Services @('model-top-p'))['model-top-p'].enabled) {
            throw 'manual top-p did not enable the number editor'
        }
        if ($Route -eq 'ds-chat') {
            Enter-Service 'model-top-p' '0.94'
            if ((Wait-Services @('model-options-apply'))['model-options-apply'].enabled) {throw 'invalid low-mode top-p accepted'}
        }
        Enter-Service 'model-top-p' $topP
    } elseif ($tree['model-top-p'].enabled) {throw 'disabled-mode top-p allowed'}
    Save-Service "$Route-options"
    Click-Service 'model-options-apply'
    [void](Wait-Services @('service-model-sync') -Idle -Absent @('model-options-apply'))
    Click-Service 'services-back'
    Click-Service 'services-select'
    $id="services-choose-$providerId-$Model"
    $entry=(Wait-Services @($id) -Idle)[$id]
    if ($entry.name -cne $Model -or !$entry.enabled) {throw 'wrong model selector item'}
    Click-Service $id
    $tree=Wait-Services @('services-select') -Idle -Absent @($id)
    if ($tree['services-select'].name -cne "$providerTitle / $Model") {throw 'wrong selected service or model'}
    Save-Service "$Route-selected"
}

function Invoke-RouteTranslation {
    param([IntPtr]$Window,[string]$Route,[string]$Phase,[string]$Model,[string]$SettingsHash)
    $script:stage="$Route/$Phase/input"
    $sample="Route $Route $Phase"
    $answer="受控译文 $Route $Phase"
    Set-TranslationInput $Window $sample
    Wait-TranslationResult $Window -Empty
    Assert-RouteProvider $Window $providerTitle
    Start-RoutePhase $Route $Phase
    Send-Key $Window 13 17
    $blocked=$Phase -eq 'blocked'
    if ($blocked) {
        $tree=Wait-Controls $Window @('translation-error','copy-output','translation-configure')
        $message=if ($Route -eq 'lm-chat') {
            Get-RouteLabel '模型不可用，请重新同步或选择其他模型。' 'Model unavailable. Sync again or choose another model.'
        } else {
            Get-RouteLabel '该模型不支持所选思考模式。' 'This thinking mode is not supported by the model.'
        }
        if ($tree['translation-error'].name -cne $message -or $tree['copy-output'].enabled) {
            throw 'changed model was not rejected clearly'
        }
    } else {
        Wait-TranslationResult $Window
    }
    $last=Complete-RoutePhase $Route $Phase
    Assert-RouteProvider $Window $providerTitle
    if ([Desktop]::GetDpiForWindow($Window) -ne $scale -or
        [Desktop]::GetDpiForWindow($settings) -ne $requestedDpi -or
        !$origin.Work.Contains([Desktop]::Client($app.Id,$Window))) {throw 'lost dual screen placement'}
    $stem="$Route-$Phase"
    Save-Translation $Window $stem
    $image=(Get-FileHash -LiteralPath (Join-Path $evidence "$tag-$stem.png")).Hash
    $dest=Join-Path $directory 'translation-copy.sha256'
    Assert-TranslationCopy $Window source $sample
    $actualSource=[IO.File]::ReadAllText($dest)
    $actualOutput=$null
    $generated=$null
    if (!$blocked) {
        Assert-TranslationCopy $Window output $answer
        $actualOutput=[IO.File]::ReadAllText($dest)
        $generated=$last.seq
        if ($last.model -cne $Model -or $last.input_sha256 -ine $actualSource -or
            $last.output_sha256 -ine $actualOutput) {throw 'application and peer receipts differ'}
    }
    if ((Get-FileHash -LiteralPath (Join-Path $directory 'translation.toml')).Hash -cne $SettingsHash) {
        throw 'submission changed saved profile'
    }
    Write-Record 'receipts.jsonl' @{
        route=$Route; phase=$Phase; provider=$providerId; model=$Model; locale=$locale
        dpi=$scale; settings_dpi=$requestedDpi; settings_sha256=$SettingsHash; client_pid=$app.Id
        first_seq=($script:routeStart+1); last_seq=$script:routeLogged; generation_seq=$generated
        input_sha256=$actualSource; output_sha256=$actualOutput; blocked=$blocked; real_clipboard=$false
        screenshot="$tag-$stem.png"; screenshot_sha256=$image
    }
}

# Keep the same pinned document through two language changes. Service
# requests, translation targets and result contents must remain untouched.
function Assert-LiveTitles([IntPtr]$Pinned,[string]$LastRoute,[string]$Hash){
    $initial=$locale
    $other=if($initial -eq 'zh'){'en'}else{'zh'}
    $expectedSource="Route $LastRoute submit"
    $expectedOutput="受控译文 $LastRoute submit"
    foreach($next in $other,$initial){
        $script:stage="switch-title/$next"
        Invoke-Control $Pinned 'translator-settings'
        if((Wait-Window $settingsTitle) -ne $settings){throw 'lost original settings'}
        Invoke-Control $settings 'nav-general'
        $code=if ($next -eq 'zh'){'zh-CN'}else{'en'}
        Invoke-Control $settings $code
        $settingsTitle=if ($next -eq 'zh'){'Lexift Next · 设置'}else{'Lexift Next · Settings'}
        if((Wait-Window $settingsTitle) -ne $settings){throw 'settings replaced during switch'}
        Wait-TestValue ('language = "' + $code + '"')
        $prior=$title
        $title=if ($next -eq 'zh'){'Lexift Next · 翻译'}else{'Lexift Next · Translation'}
        $expected=if ($next -eq 'zh'){'复制译文'}else{'Copy translation'}
        $clock=[Diagnostics.Stopwatch]::StartNew()
        do {
            $tree=Wait-Controls $Pinned @('copy-output','translator-pin') @('translator-pin')
            $newTitle=[Desktop]::FindExcept($app.Id,$title,[IntPtr]::Zero) -eq $Pinned
            $oldGone=[Desktop]::FindExcept($app.Id,$prior,[IntPtr]::Zero) -eq [IntPtr]::Zero
            $name=$tree['copy-output'].name -ceq $expected
            if ($newTitle -and $oldGone -and $name) {break}
            if($clock.ElapsedMilliseconds -ge 3000){break}
            [Threading.Thread]::Sleep(35)
        }while($true)
        $stayed=[Desktop]::GetForegroundWindow() -eq $settings
        Write-Record 'titles.jsonl' @{language=$code; caption=$newTitle; replaced=$oldGone; label=$name; owner=$stayed}
        if(!$newTitle -or !$oldGone -or !$name -or !$stayed){throw 'title, client language or foreground mismatch'}
        if((Wait-Translator -Passive) -ne $Pinned){throw 'lost original pinned document'}
        Invoke-Control $Pinned 'translation-input'
        Wait-TranslationResult $Pinned
        Save-Translation $Pinned "changed-$next"
        Assert-TranslationCopy $Pinned source $expectedSource
        Assert-TranslationCopy $Pinned output $expectedOutput
        if((Get-FileHash -LiteralPath (Join-Path $directory 'translation.toml')).Hash -cne $Hash){
            throw 'switching interface language changed translation settings'
        }
    }
}

function Invoke-RouteScenario {
    param([string]$Provider,[string]$DisplayLanguage,[int]$DisplayDpi)
    $providerId=$Provider
    $providerTitle=if ($Provider -eq 'lmstudio') {'LM Studio'} else {'DeepSeek'}
    $locale=$DisplayLanguage
    $scale=$DisplayDpi
    $requestedDpi=if ($scale -eq 120) {96} else {120}
    $theme=if ($scale -eq 120) {'dark'} else {'light'}
    $tag="$locale-$scale"
    $origin=$displays | Where-Object Dpi -eq $scale | Select-Object -First 1
    $title=Get-RouteLabel 'Lexift Next · 翻译' 'Lexift Next · Translation'
    $script:settingsTitle=Get-RouteLabel 'Lexift Next · 设置' 'Lexift Next · Settings'
    $script:stage="$Provider/$tag/start"
    Start-RoutePeer
    Set-TestFocus
    $script:app=New-Launch @("--$locale",'--translation-settings')
    $ready=Join-Path $directory 'ready'
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or $timer.ElapsedMilliseconds -ge 6500) {throw 'test handshake unavailable'}
        [Threading.Thread]::Sleep(20)
    } until ([IO.File]::Exists($ready) -and [IO.File]::ReadAllText($ready) -ceq [string]$app.Id)
    [IO.File]::WriteAllText((Join-Path $directory 'context'),'empty')
    Wait-KeyState 32 $false
    $script:settings=Wait-Window $settingsTitle
    $initial=Wait-Services @('services-select',"service-$providerId") -Idle
    if ($initial['services-select'].name -cne 'DeepL') {throw 'not a fresh service profile'}
    Invoke-Control $settings 'nav-appearance'
    Set-PreferenceLayout $settings $requestedDpi $theme
    Click-Service 'go-translation'
    [void](Wait-Services @('services-select',"service-$providerId") -Idle)
    Write-Record 'matrix.json' @{provider=$Provider; locale=$locale; dpi=$scale; settings_dpi=$requestedDpi; theme=$theme; pid=$app.Id}
    $cases=if ($providerId -eq 'lmstudio') {
        @{route='lm-native'; path='/lm/api/v1'; model='lm-beta'}
        @{route='lm-chat'; path='/bridge/v1'; model='worker-b'}
        @{route='lm-responses'; path='/response/v1'; model='lm-offline'}
    } else {
        @{route='ds-native'; path='/ds'; model='sample'}
        @{route='ds-chat'; path='/ds-chat/v1'; model='sample'}
        @{route='ds-responses'; path='/ds-responses/v1'; model='deepseek-v4-pro'}
    }
    $w=[IntPtr]::Zero
    foreach ($case in $cases) {
        $route=$case.route
        Set-RouteConnection $route $case.path
        Set-RouteOptions $route $case.model
        $hash=Assert-RouteSettings $route
        $script:stage="$route/open"
        if ($w -eq [IntPtr]::Zero) {
            Set-TestFocus
            [Desktop]::Move(($origin.Work.Left+45),($origin.Work.Top+80))
            $panel=Open-HotPanel
            Invoke-PanelCommand $panel 'translator' 'translate.open'
            $w=Wait-Translator
            Invoke-Control $w 'translator-pin'
            [void](Wait-Controls $w @('translator-pin') @('translator-pin'))
        } else {
            Invoke-Control $w 'translation-input'
            if ((Wait-Translator) -ne $w) {throw 'pinned translation was replaced'}
        }
        Invoke-RouteTranslation $w $route submit $case.model $hash
        if ($route.EndsWith('-chat')) {
            Invoke-RouteTranslation $w $route blocked $case.model $hash
            Invoke-RouteTranslation $w $route recover $case.model $hash
        }
        if (!$route.EndsWith('-responses')) {
            Invoke-Control $w 'translator-settings'
            if ((Wait-Window $settingsTitle) -ne $settings) {throw 'settings window changed'}
            [void](Wait-Services @('services-select',"service-$providerId") -Idle)
        }
    }
    if ($TitleProof) {Assert-LiveTitles $w $route $hash}
    $script:stage="$Provider/$tag/quit"
    Invoke-Control $w 'translator-close'
    Wait-Window $title -Closed
    Close-PreferenceProcess $settings
    $stats=Invoke-RoutePeer stats
    $expected=if ($Provider -eq 'lmstudio') {21} else {15}
    if ($stats.pending -ne 0 -or $stats.requests.Count -ne $expected) {throw 'unexpected total request count'}
    Assert-RouteReport $Provider $expected
}
