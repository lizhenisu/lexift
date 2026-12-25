# Pure UIA assertions. No native imports or input during -Check.
function Get-GuideHelp {
    param([ValidateSet('zh','en')][string]$Language,[switch]$Blocked,[switch]$Tray,[switch]$Narrow)
    if ($Language -eq 'zh') {
        return @{
            'guide-ocr'=if ($Narrow) {
                '在“OCR”中安装基础包。框选屏幕区域后，可复制或翻译文字。'
            } else {'在“文字识别”中安装基础包。框选屏幕区域后，可复制或翻译文字。'}
            'guide-translation'=if ($Blocked) {
                '在“翻译”中选择服务。按 Ctrl+K 搜索“打开翻译窗口”，输入文字后按 Ctrl+Enter。'
            } else {'先在“翻译”中选择服务，再选中文字并按快捷键。若未显示原文，输入或粘贴文字后按 Ctrl+Enter。'}
            'guide-images'=if ($Tray) {
                '从托盘菜单或快捷面板打开图片、查看图片历史，或将剪贴板内容贴到桌面。'
            } else {'在设置中按 Ctrl+K，可打开图片、查看图片历史或将剪贴板内容贴到桌面。'}
        }
    }
    return @{
        'guide-ocr'=if ($Narrow) {
            "Install the base package in OCR.`nSelect an area to copy or translate its text."
        } else {"Install the base package in Text recognition.`nSelect an area to copy or translate its text."}
        'guide-translation'=if ($Blocked) {
            'Choose a service in Translation. Press Ctrl+K here and search for “Open translator”. Enter text and press Ctrl+Enter.'
        } else {'Choose a service in Translation. Use the shortcut on selected text. If no text appears, type or paste it and press Ctrl+Enter.'}
        'guide-images'=if ($Tray) {
            'Open images, browse image history or pin clipboard content from the tray menu or command panel.'
        } else {'Press Ctrl+K in Settings to open images, browse image history or pin clipboard content.'}
    }
}

function Assert-GuideHelp([hashtable]$Items,[hashtable]$Instructions) {
    foreach ($id in 'guide-translation','guide-ocr','guide-images') {
        if (!$Items.ContainsKey($id) -or $Items[$id].name -cne $Instructions[$id] -or
            $Items[$id].role -cne 'ControlType.Group' -or $Items[$id].offscreen) {
            throw "incorrect guide instructions $id"
        }
    }
}

function Assert-GuideTop {
    param([hashtable]$Items,[ValidateSet('zh','en')][string]$Language,[switch]$Failed,[switch]$Recovered)
    $zh=$Language -eq 'zh'
    $status=if ($Failed) {
        if ($zh) {'改键失败，原快捷键仍有效。'} else {'Change failed. The previous shortcut still works.'}
    } elseif ($Recovered) {
        if ($zh) {'按下快捷键或单击托盘图标。'} else {'Press the shortcut or click the tray icon.'}
    } else {
        if ($zh) {'按下当前快捷键即可打开。'} else {'Press the current shortcut to open it.'}
    }
    $manage=if ($zh) {'管理快捷键'} else {'Manage shortcuts'}
    if ($Items['guide-access'].role -cne 'ControlType.StatusBar' -or $Items['guide-access'].name -cne $status -or
        $Items['guide-key'].role -cne 'ControlType.StatusBar' -or $Items['guide-key'].name -cne 'Alt+Space' -or
        $Items['guide-shortcuts'].name -cne $manage -or $Items['guide-shortcuts'].role -cne 'ControlType.Button' -or
        !$Items['guide-shortcuts'].enabled -or !$Items['guide-shortcuts'].focusable -or
        $Items.ContainsKey('guide-tray') -ne [bool]$Recovered) {throw 'incorrect panel access or binding'}
    if ($Recovered) {
        $tip=if ($zh) {'右键单击托盘图标可打开设置或退出应用。'} else {'Right-click the tray icon to open settings or quit.'}
        if ($Items['guide-tray'].role -cne 'ControlType.Group' -or $Items['guide-tray'].name -cne $tip) {
            throw 'incorrect recovered tray instructions'
        }
    }
}

function Test-GuideBounds($Item,[int]$Width,[int]$Height,[int]$Dpi) {
    return ($null -ne $Item -and !$Item.offscreen -and $Item.width -gt 0 -and $Item.height -gt 0 -and
        $Item.x -ge 0 -and $Item.x+$Item.width -le $Width -and
        $Item.y -ge 44*$Dpi/96 -and $Item.y+$Item.height -le $Height)
}

function Test-GuideContracts {
    foreach ($language in 'zh','en') {
        $fallback=Get-GuideHelp $language -Blocked -Narrow
        $regular=Get-GuideHelp $language -Tray
        $items=@{}
        foreach ($id in $fallback.Keys) {
            $items[$id]=@{name=$fallback[$id];role='ControlType.Group';offscreen=$false}
        }
        Assert-GuideHelp $items $fallback
        foreach ($id in $fallback.Keys) {
            if ($id -eq 'guide-ocr') {
                $wide=if ($language -eq 'zh') {'文字识别'} else {'Text recognition'}
                if (!$items[$id].name.Contains('OCR') -or !$regular[$id].Contains($wide) -or
                    $items[$id].name.Replace('OCR',$wide) -cne $regular[$id]) {
                    throw 'missing OCR navigation label'
                }
                $items[$id].name=$regular[$id]
            } else {
                if (!$items[$id].name.Contains('Ctrl+K')) {throw 'missing recovery route'}
                $items[$id].name=$regular[$id]
            }
            try {Assert-GuideHelp $items $fallback; throw 'accepted stale instructions'}
            catch {if ($_.Exception.Message -cne "incorrect guide instructions $id") {throw}}
            $items[$id].name=$fallback[$id]
        }
        $items['guide-key']=@{role='ControlType.StatusBar';name='Alt+Space'}
        $items['guide-access']=@{role='ControlType.StatusBar';name=if ($language -eq 'zh') {'改键失败，原快捷键仍有效。'} else {'Change failed. The previous shortcut still works.'}}
        $items['guide-shortcuts']=@{role='ControlType.Button';name=if ($language -eq 'zh') {'管理快捷键'} else {'Manage shortcuts'};enabled=$true;focusable=$true}
        Assert-GuideTop $items $language -Failed
        foreach ($mutation in 'key','stale','tray','tab') {
            $changed=$items.Clone()
            switch ($mutation) {
                'key' {$changed['guide-key']=@{name='Alt+F8';role='ControlType.StatusBar'}}
                'stale' {$changed['guide-access']=@{name='';role='ControlType.StatusBar'}}
                'tray' {$changed['guide-tray']=@{}}
                'tab' {$changed['guide-shortcuts']=$items['guide-shortcuts'].Clone(); $changed['guide-shortcuts'].focusable=$false}
            }
            try {Assert-GuideTop $changed $language -Failed; throw "accepted $mutation"}
            catch {if ($_.Exception.Message -cne 'incorrect panel access or binding') {throw}}
        }
    }
    $item=@{offscreen=$false;x=220;y=50;width=400;height=32}
    if (!(Test-GuideBounds $item 688 504 96) -or (Test-GuideBounds $item 860 630 120)) {throw 'title bar overlap'}
    $item.y=473
    if ((Test-GuideBounds $item 688 504 96) -or !(Test-GuideBounds $item 860 630 120)) {throw 'clipped bottom edge'}
}
