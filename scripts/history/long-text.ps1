using namespace Lexift.Appearance
using namespace Lexift.HistoryTests
using namespace Lexift.Installation
using namespace System.Security.Cryptography

function New-LongHistoryPayload {
    # Produce the documented encrypted record independently. All content is
    # generated in memory. There is no input path or access to an old store.
    $utf8=[Text.Encoding]::UTF8
    $line=[Environment]::NewLine
    $prefix="  跨语言样本 · Sample 200$line"+"Leading and trailing spaces  $line"+'한글 문장 · '
    $suffix='LX_END_OF_PRIVATE_FIXTURE  '
    $available=1048576-$utf8.GetByteCount($prefix+$suffix)
    $first=$prefix+('字'*[int][Math]::Floor($available/3))+('q'*($available%3))+$suffix
    $last="  Sample 1$line"+"最后一行  "
    if ($utf8.GetByteCount($first) -ne 1048576){throw 'incorrect UTF-8 boundary'}
    $magic=[Text.Encoding]::ASCII.GetBytes('LexiftNext:history'+[char]1)
    $inner=[Text.Encoding]::ASCII.GetBytes('LXNH'+[char]1)
    $memory=[IO.MemoryStream]::new()
    $writer=[IO.BinaryWriter]::new($memory,$utf8,$true)
    try {
        $writer.Write($inner)
        $writer.Write([uint16]200)
        foreach ($i in 200..1){
            $text=switch ($i){200{$first}1{$last}default{"Sample $i"}}
            $encoded=$utf8.GetBytes($text)
            $writer.Write([uint64]$i)
            $writer.Write([uint32]$encoded.Length)
            $writer.Write($encoded)
        }
        $writer.Flush()
        $data=$memory.ToArray()
        try {
            $sealed=[ProtectedData]::Protect($data,$magic,[DataProtectionScope]::CurrentUser)
        }finally{[Array]::Clear($data)}
    }finally{
        [Array]::Clear($memory.GetBuffer())
        $writer.Dispose()
        $memory.Dispose()
    }
    if ($sealed.Length -le 1048576 -or $sealed.Length -gt 1200000){throw 'unexpected DPAPI envelope'}
    return @{magic=$magic;sealed=$sealed;first=$first;last=$last}
}

function Test-LongHistoryPayload {
    # Exercise only the data just created here. No caller-supplied path or
    # ciphertext is accepted by this independent format check.
    $test=New-LongHistoryPayload
    $payload=[ProtectedData]::Unprotect($test.sealed,$test.magic,[DataProtectionScope]::CurrentUser)
    $memory=[IO.MemoryStream]::new($payload,$false)
    $reader=[IO.BinaryReader]::new($memory)
    try {
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(5)) -cne ('LXNH'+[char]1) -or
            $reader.ReadUInt16() -ne 200){throw 'unexpected synthetic history header'}
        foreach ($id in 200..1){
            if ($reader.ReadUInt64() -ne $id){throw 'wrong generated row identifier'}
            $count=$reader.ReadUInt32()
            if (!$count -or $count -gt 1048576){throw 'wrong generated sample length'}
            $expected=switch($id){200{$test.first}1{$test.last}default{"Sample $id"}}
            if ([Text.Encoding]::UTF8.GetString($reader.ReadBytes($count)) -cne $expected){
                throw 'generated record mismatch'
            }
        }
        if ($memory.Position -ne $memory.Length){throw 'unexpected trailing bytes'}
    }finally{
        $reader.Dispose()
        $memory.Dispose()
        [Array]::Clear($payload)
    }
}

function New-LongHistoryFixture {
    Assert-HistoryRoot
    if ($kind -cne 'text' -or [IO.Path]::Exists((Join-Path $directory 'history'))){throw 'not a new history profile'}
    New-HistoryData 'clipboard.toml' @"
version = 1
enabled = false
limit = 200
"@
    New-HistoryData 'history-target' 'writable'
    $folder=Join-Path $directory 'history'
    New-Item -ItemType Directory -Path $folder|Out-Null
    $key=[Lexift.Installation.Native]::Inspect($folder,$true)
    $payload=New-LongHistoryPayload
    Assert-HistoryRoot
    if (!$key -or [Lexift.Installation.Native]::Inspect($folder,$true) -cne $key){throw 'history location changed'}
    $stream=[IO.File]::Open((Join-Path $folder 'clipboard-history.dat'),'CreateNew','Write','None')
    try {
        $stream.Write($payload.magic)
        $stream.Write([BitConverter]::GetBytes([uint32]$payload.sealed.Length))
        $stream.Write($payload.sealed)
        $stream.Flush($true)
    }finally{$stream.Dispose()}
    return @{first=$payload.first;last=$payload.last}
}

function Move-HistoryList([int]$Steps,[int]$Target){
    $script:stage="$tag/wheel-$Target"
    $rect=[Lexift.Appearance.Desktop]::Client($app.Id,$window)
    $x=[int]($rect.Left+$rect.Width*0.35)
    $y=[int]($rect.Top+$rect.Height*0.52)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    for ($i=1;$i -le 100;++$i){
        [Lexift.HistoryTests.Passive]::Wheel($app.Id,$window,$source.Window,$x,$y,$Steps)
        if ($i%2 -ne 0){continue}
        $tree=Wait-HistoryTree @('clipboard-title')
        $count=@($tree.Keys |Where-Object {$_ -cmatch '^clipboard-paste-\d+$'}).Count
        if (!$count -or $count -gt 20){throw 'unbounded virtual history rows'}
        $id="clipboard-paste-$Target"
        if ($tree.ContainsKey($id) -and $tree[$id].visible -and !$tree[$id].bounds.IsEmpty -and
            $tree[$id].bounds.Top -ge $rect.Top+42 -and $tree[$id].bounds.Bottom -le $rect.Bottom-42){
            Write-Record 'checks.jsonl' @{test=$stage;events=$i;visible_rows=$count;duration_ms=$timer.ElapsedMilliseconds}
            return
        }
    }
    throw 'list did not reach expected boundary'
}

function Test-LongHistory {
    $script:stage="$tag/long-text"
    $proof=New-LongHistoryFixture
    $archive=Join-Path $directory 'history/clipboard-history.dat'
    $preferences=Join-Path $directory 'clipboard.toml'
    $stored=[Lexift.Installation.Native]::Hash($archive)
    $settings=[Lexift.Installation.Native]::Hash($preferences)
    Start-HistoryWindow 'text'
    Wait-Count 200
    [Lexift.Appearance.Desktop]::Place($app.Id,$window,$display,354,324)
    $tree=Wait-HistoryTree @('clipboard-copy-200','clipboard-paste-200','clipboard-delete-200')
    if ($tree['clipboard-pin'].checked -ne $false){throw 'initial pin state unavailable'}
    $excerpt=$tree['clipboard-paste-200'].name
    if ($excerpt.Length -gt 265 -or !$excerpt.EndsWith('…') -or $excerpt.Contains('LX_END_OF_PRIVATE_FIXTURE')){
        throw 'unbounded or incomplete accessible excerpt'
    }
    Save-HistoryView 'long-top'
    Click-History 'clipboard-pin'
    if ((Wait-HistoryTree @('clipboard-pin'))['clipboard-pin'].checked -ne $true){throw 'pin activation state unavailable'}
    $sample=$proof.first
    Click-History 'clipboard-copy-200'
    Assert-Transfer 'copy'
    Wait-TestFocus
    Move-HistoryList -8 1
    Save-HistoryView 'long-bottom'
    $sample=$proof.last
    Click-History 'clipboard-paste-1'
    Assert-Transfer 'paste'
    Wait-TestFocus
    Wait-Count 200
    Move-HistoryList 8 200
    Click-History 'clipboard-delete-200'
    Wait-Count 200
    Close-HistoryWindow
    if ([Lexift.Installation.Native]::Hash($archive) -cne $stored){throw 'unconfirmed deletion changed ciphertext'}
    Start-HistoryWindow 'text'
    Wait-Count 200
    $reopened=Wait-HistoryTree @('clipboard-copy-200','clipboard-delete-200')
    if ($reopened['clipboard-pin'].checked -ne $false){throw 'pin state leaked into next session'}
    Close-HistoryWindow
    if ([Lexift.Installation.Native]::Hash($archive) -cne $stored -or
        [Lexift.Installation.Native]::Hash($preferences) -cne $settings){throw 'restart rewrote paused history'}
    Write-Record 'checks.jsonl' @{
        test="$tag/long-text";items=200;bytes=1048576;excerpt_units=$excerpt.Length;full_copy=$true
        last_paste=$true;virtual_scroll=$true;paused=$true;system_clipboard=$false;restart=$true
    }
}
