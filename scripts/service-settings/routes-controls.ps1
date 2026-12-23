using namespace Lexift.Appearance
using namespace System.Windows.Automation

function Get-RouteLabel([string]$Zh,[string]$En) {
    if ($locale -eq 'zh') {return $Zh}
    return $En
}

# Kit selectors and the Top-p checkbox expose a localized name and role,
# without stable automation IDs. Never resolve arbitrary controls by text.
function Get-RouteWidget {
    param([ValidateSet('protocol','authentication','reasoning','top-default')][string]$Kind,
          [string]$Expected='', [switch]$Click)
    $label=switch ($Kind) {
        'protocol' {Get-RouteLabel '协议' 'Protocol'}
        'authentication' {Get-RouteLabel '认证方式' 'Authentication'}
        'reasoning' {Get-RouteLabel '思考模式' 'Reasoning'}
        'top-default' {Get-RouteLabel 'Top-P · 模型默认' 'Top-p · Model default'}
    }
    $script:stage="widget/$Kind"
    $condition=[PropertyCondition]::new([AutomationElement]::NameProperty,$label)
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {
            $tree=Read-Services
            $rootElement=[AutomationElement]::FromHandle($settings)
            if ($rootElement.Current.ProcessId -ne $app.Id) {throw 'selector host mismatch'}
            $nodes=$rootElement.FindAll([TreeScope]::Descendants,$condition)
            $target=$null
            foreach ($node in $nodes) {
                $item=$node.Current
                if ($item.ControlType -notin [ControlType]::ComboBox,[ControlType]::Button,[ControlType]::CheckBox) {continue}
                $value=$node.GetCurrentPropertyValue([ValuePattern]::ValueProperty,$true)
                if ($Expected -and $value -cne $Expected) {continue}
                if ($null -ne $target) {throw 'ambiguous route widget'}
                $target=$item
            }
            if ($null -ne $target) {
                if (!$Click) {return [bool]$target.IsEnabled}
                if (!$target.IsEnabled) {throw 'disabled route widget'}
                $rect=$target.BoundingRectangle
                $viewport=$tree['services-viewport'].bounds
                $client=[Desktop]::Client($app.Id,$settings)
                if ($viewport.IsEmpty -or $viewport.Height -lt 160) {throw 'no service viewport'}
                if (!$rect.IsEmpty -and !$target.IsOffscreen -and $rect.Width -gt 0 -and $rect.Height -gt 0 -and
                    $rect.Top -ge $viewport.Top-1 -and $rect.Bottom -le $viewport.Bottom+1) {
                    if ($rect.Left -lt $client.Left -or $rect.Right -gt $client.Right+1) {throw 'widget outside client'}
                    [Desktop]::Click($app.Id,$settings,[int]($rect.Left+$rect.Width/2),[int]($rect.Top+$rect.Height/2))
                    [Threading.Thread]::Sleep(150)
                    return
                }
                $x=$client.Right-60
                $y=$client.Bottom-82
                $direction=if (!$rect.IsEmpty -and $rect.Top -lt $viewport.Top) {1} else {-1}
                [Desktop]::Move($x,$y)
                [Threading.Thread]::Sleep(30)
                [Lexift.Context.Wheel]::Turn($app.Id,$settings,$x,$y,$direction)
                [Threading.Thread]::Sleep(95)
            }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(32)
    } while ($clock.ElapsedMilliseconds -lt 4600)
    throw "missing route widget or unexpected value ($Kind)"
}

function Set-RoutePicker {
    param([string]$Kind,[string]$Before,[string]$After)
    Get-RouteWidget $Kind $Before -Click
    Send-Key $settings 40
    Send-Key $settings 13
    if (!(Get-RouteWidget $Kind $After)) {throw "route selector did not commit ($Kind)"}
}

function Wait-RouteFeedback {
    param([string]$Pattern)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        $tree=Wait-Services @('services-feedback') -Idle
        if ($tree['services-feedback'].name -cmatch $Pattern) {return}
        [Threading.Thread]::Sleep(36)
    } while ($timer.ElapsedMilliseconds -lt 3500)
    throw 'unexpected service feedback'
}

function Assert-RouteProvider {
    param([IntPtr]$Window,[string]$Provider)
    $criteria=[PropertyCondition]::new([AutomationElement]::AutomationIdProperty,'translation-provider')
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited -or ![Desktop]::Owned($app.Id,$Window)) {throw 'translation closed'}
        try {
            $hostNode=[AutomationElement]::FromHandle($Window)
            if ($hostNode.Current.ProcessId -ne $app.Id) {throw 'translation UI host'}
            $nodes=$hostNode.FindAll([TreeScope]::Descendants,$criteria)
            if ($nodes.Count -eq 1) {
                $label=$nodes[0].Current
                if ($label.Name -ceq $Provider -and !$label.IsOffscreen -and !$label.BoundingRectangle.IsEmpty) {
                    return
                }
            }
        } catch [ElementNotAvailableException] { }
        [Threading.Thread]::Sleep(32)
    } while ($timer.ElapsedMilliseconds -lt 3200)
    throw 'wrong provider in translation window'
}

function Assert-RouteSettings {
    param([string]$Route)
    $script:stage="$Route/stored"
    if ($identity -cnotmatch '^routes-[0-9a-f]{32}$' -or
        $directory -ine (Join-Path $root "target/m3/profiles/$identity") -or
        [IO.File]::ReadAllText((Join-Path $directory 'ready')) -cne [string]$app.Id) {
        throw 'unverified isolated profile'
    }
    $file=Join-Path $directory 'translation.toml'
    foreach ($path in $directory,$file) {
        $entry=Get-Item -LiteralPath $path
        if (($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $entry.LinkType) {throw 'profile link'}
    }
    if ($entry.Length -le 0 -or $entry.Length -gt 2MB) {throw 'controlled settings size'}
    $raw=[IO.File]::ReadAllText($file)
    if ($raw.Contains($probeKey) -or $raw.Contains($probeHeader)) {throw 'sensitive value in settings'}
    $hash=(Get-FileHash -LiteralPath $file).Hash
    python -I -B $fixture --profile $Route $port $file
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $file).Hash -cne $hash) {
        throw 'saved route configuration'
    }
    Write-Record 'profiles-verified.jsonl' @{route=$Route; sha256=$hash; masked=$true; settings_verified=$true}
    return $hash
}

function Set-RouteConnection {
    param([string]$Route,[string]$Path)
    $script:stage="$Route/connection"
    Click-Service "service-$providerId"
    [void](Wait-Services @('service-url','service-check') -Idle)
    $protocol='native'
    $automatic=Get-RouteLabel '自动' 'Automatic'
    $native=Get-RouteLabel '原生协议' 'Native'
    if ($Route.EndsWith('-chat')) {
        $protocol='chat-completions'
        Set-RoutePicker protocol $native 'Chat Completions'
    } elseif ($Route.EndsWith('-responses')) {
        $protocol='responses'
        Set-RoutePicker protocol 'Chat Completions' 'Responses'
    } elseif (!(Get-RouteWidget protocol $native)) {throw 'unexpected initial protocol'}
    if (!(Get-RouteWidget authentication $automatic)) {throw 'initial authentication'}
    $expected=if ($providerId -eq 'deepseek') {'https://api.deepseek.com'}
        elseif ($protocol -eq 'native') {'http://127.0.0.1:1234'} else {'http://127.0.0.1:1234/v1'}
    $tree=Wait-Services @('service-url') -Idle
    if ($tree['service-url'].value -cne $expected) {throw 'unexpected initial address'}
    $header="x-lexift-$Route"
    if ($Route -eq 'lm-chat') {
        Set-RoutePicker authentication $automatic (Get-RouteLabel '自定义请求头' 'Custom headers')
        $header='Authorization'
    }
    $address="http://127.0.0.1:$port$Path"
    Enter-Service 'service-url' $address
    Click-Service 'service-add-header'
    Enter-Service "service-header-$protocol-1-name" $header
    Enter-Service "service-header-$protocol-1-value" "$probeHeader-$Route"
    Click-Service 'service-apply'
    $tree=Wait-Services @('service-url','service-check') -Idle -Absent @('service-apply')
    if ($tree['service-url'].value -cne $address) {throw 'controlled endpoint not saved'}
    if ($Route -eq 'ds-native') {
        Start-RoutePhase $Route missing
        Click-Service 'service-check'
        Wait-RouteFeedback (Get-RouteLabel '^请先设置 API 密钥。$' '^Set an API key first\.$')
        Complete-RoutePhase $Route missing
        Click-Service 'service-key-edit'
        Enter-Service 'service-key-input' $probeKey
        $keyField=(Wait-Services @('service-key-input'))['service-key-input']
        if ($keyField.value -is [string] -and $keyField.value.Length -gt 0) {throw 'unmasked test input'}
        Send-Key $settings 13
        [void](Wait-Services @('service-key-copy','service-key-delete') -Idle -Absent @('service-key-input'))
    }
    Start-RoutePhase $Route check
    Click-Service 'service-check'
    Wait-RouteFeedback (Get-RouteLabel '^连接成功，耗时 [0-9]+ 毫秒$' '^Connected in [0-9]+ ms$')
    Complete-RoutePhase $Route check
    Write-Record 'checks.jsonl' @{route=$Route; default_profile=$true; connection=$true; protocol=$protocol}
}
