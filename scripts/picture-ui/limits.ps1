using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace Lexift.PictureTests

function Confirm-TextSample {
    $text=[Text.StringBuilder]::new()
    foreach($n in 1..2048){
        $suffix=$n.ToString('0000',[Globalization.CultureInfo]::InvariantCulture)
        [void]$text.Append("文字贴图 · Lexift ID-$suffix").Append([char]13).Append([char]10)
    }
    $bytes=[Text.Encoding]::UTF8.GetBytes($text.ToString())
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    if($text.Length -ne 47104 -or $bytes.Length -ne 65536 -or
        $digest -cne '381B6AD16D314F60C5AD061C30F8EF6A7CC7AA23F66E49EEF76ABBBDA0D809FF'){
        throw 'invalid independent text reference'
    }
}

function Test-TextBytes {
    $script:stage="$tag/boundary"
    Confirm-TextSample
    Invoke-PictureAction 'clipboard-pin.text' 'wztt'
    $window=Wait-VisiblePin $textTitle
    Wait-TestFocus
    if(![Pin]::Topmost($app.Id,$window)){throw 'text pin missing its default band'}
    [void](Wait-Controls $window @('picture-text-pin','picture-text-value','picture-text-copy'))
    Save-PictureFrame $window 'first'
    $script:stage="$tag/drag"
    Invoke-Control $window 'picture-text-value'
    [void](Wait-Window $textTitle)
    $bounds=[Desktop]::Client($app.Id,$window)
    [Desktop]::Drag($app.Id,$window,($bounds.Left+$display.Scale(86)),($bounds.Top+$display.Scale(22)),42,27)
    [Threading.Thread]::Sleep(120)
    $moved=[Desktop]::Client($app.Id,$window)
    Write-Record 'checks.jsonl' @{test=$stage;dx=$moved.Left-$bounds.Left;dy=$moved.Top-$bounds.Top}
    if([Math]::Abs($moved.Left-$bounds.Left-42) -gt 3 -or [Math]::Abs($moved.Top-$bounds.Top-27) -gt 3){
        throw 'text drag did not retain its anchor'
    }
    $script:stage="$tag/scroll"
    [Desktop]::Wheel($app.Id,$window,($moved.Left+$display.Scale(130)),($moved.Top+$display.Scale(115)),-4)
    Save-PictureFrame $window 'scrolled'
    $before=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-first.png"))
    try {
        $after=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-scrolled.png"))
        try {
            $delta=0
            for($y=$display.Scale(82);$y -lt $display.Scale(304);$y+=2){
                for($x=$display.Scale(72);$x -lt $display.Scale(290);$x+=2){
                    if($before.GetPixel($x,$y).ToArgb() -ne $after.GetPixel($x,$y).ToArgb()){++$delta}
                }
            }
            Write-Record 'checks.jsonl' @{test=$stage;changed=$delta}
            if($delta -lt 24){throw 'text body did not scroll'}
        } finally {$after.Dispose()}
    } finally {$before.Dispose()}
    $script:stage="$tag/copy"
    Send-Key $window 65 17
    Send-Key $window 67 17
    Wait-PinMark 'text-boundary'
    Write-Record 'checks.jsonl' @{test=$stage;bytes=65536;utf16=47104;matched=$true;original_crlf=$true}
    $script:stage="$tag/oversized"
    Confirm-PictureFixture
    $marker=Join-Path $directory 'context'
    if(-not [Native]::Inspect($marker,$false) -or [IO.File]::ReadAllText($marker) -cne 'pin-exact'){throw 'test source changed'}
    [IO.File]::WriteAllText($marker,'pin-oversized')
    Invoke-PictureAction 'selection-pin.text' 'wztt' -ExpectBytes
    $survivors=Confirm-TextWindows 1
    if($survivors[0] -ne $window){throw 'capacity failure replaced text pin'}
    Write-Record 'checks.jsonl' @{test=$stage;rejected_bytes=65537;retained=$true}
    Invoke-Control $window 'picture-text-value'
    [void](Wait-Window $textTitle)
    Send-Key $window 27
    Wait-Window $textTitle -Closed
}

function Wait-ManagerPage([IntPtr]$Window,[int]$Index) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $box=[Desktop]::Client($app.Id,$Window)
    if([Math]::Abs($box.Height-$display.Scale(524)) -gt 1){throw 'partial initial row height'}
    $textName=if($zh){'文字贴图'}else{'Text pin'}
    $imageName=if($zh){'图片贴图'}else{'Image pin'}
    do {
        $tree=Wait-Controls $Window @('picture-manager','picture-manager-close')
        $rows=@($tree.Keys | Where-Object {
            if ($_ -notmatch '^picture-row-[0-9]+$'){return $false}
            $row=$tree[$_]
            !$row.offscreen -and $row.height -ge $display.Scale(62)-1 -and
                $row.y -ge $display.Scale(48) -and $row.y+$row.height -le $box.Height
        } | Sort-Object {$tree[$_].y})
        $selected=@($rows|Where-Object {$tree[$_].selected -eq $true})
        $images=@($rows|Where-Object {$tree[$_].name -ceq $imageName})
        $texts=@($rows|Where-Object {$tree[$_].name -ceq $textName})
        $expected=if($Index -eq 0){0}else{1}
        $valid=($rows.Count -eq 7 -and $images.Count -eq $expected -and $texts.Count -eq 7-$expected -and
            $selected.Count -eq 1 -and $selected[0] -ceq $rows[$Index])
        if($valid){break}
        [Threading.Thread]::Sleep(40)
    } while($clock.ElapsedMilliseconds -lt 3000)
    Write-Record 'checks.jsonl' @{test=$stage;height=$box.Height;whole_rows=$rows.Count;images=$images.Count;text=$texts.Count;selected=$selected.Count;selection_matches=$valid}
    if(!$valid){
        Save-PictureFrame $Window 'page-failure'
        $all=@($tree.Keys|Where-Object {$_ -match '^picture-row-[0-9]+$'}|Sort-Object {$tree[$_].y})
        Write-Record 'checks.jsonl' @{test=$stage;expected_height=$display.Scale(62);
            all_bounds=@($all|ForEach-Object {@{y=$tree[$_].y;h=$tree[$_].height;
                offscreen=$tree[$_].offscreen;selected=$tree[$_].selected}})}
        Write-Record 'checks.jsonl' @{test=$stage;geometry=@($rows|ForEach-Object {@{y=$tree[$_].y;height=$tree[$_].height;selected=$tree[$_].selected}})}
        throw 'manager page selection or layout'
    }
    Assert-ManagerSpacing $Window $tree $rows
    return $selected[0]
}

function Test-ManagerNavigation([IntPtr]$Window,[IntPtr]$Image,[IntPtr[]]$Texts,[IntPtr]$FirstHandle) {
    $script:stage="$tag/initial-page"
    $first=Wait-ManagerPage $Window 0
    Save-PictureFrame $Window 'many'
    $script:stage="$tag/end"
    Send-Key $Window 35
    $last=Wait-ManagerPage $Window 6
    Save-PictureFrame $Window 'many-end'
    $script:stage="$tag/last-image"
    Send-Key $Window 32
    Wait-Window $pinTitle -Closed
    [void](Confirm-TextWindows 20)
    Send-Key $Window 32
    if((Wait-ImagePin 400 240) -ne $Image){throw 'image identity after manager toggle'}
    if((Wait-ManagerPage $Window 6) -cne $last){throw 'manager lost selected image'}
    $script:stage="$tag/up"
    Send-Key $Window 38
    $previous=Wait-ManagerPage $Window 5
    if($previous -in $first,$last){throw 'manager selected wrong row'}
    $script:stage="$tag/home"
    Send-Key $Window 36
    if((Wait-ManagerPage $Window 0) -cne $first){throw 'manager lost original first entry'}
    Send-Key $Window 32
    $hidden=Confirm-TextWindows 19
    if($FirstHandle -in $hidden -or (Wait-ImagePin 400 240) -ne $Image){throw 'wrong item hidden'}
    Send-Key $Window 32
    $shown=Confirm-TextWindows 20
    foreach ($item in $Texts){if($item -notin $shown){throw 'manager lost text identity'}}
    Write-Record 'checks.jsonl' @{test=$stage;restored_text=20;image=1;same_instances=$true}
}

function Confirm-LinkSample {
    $url='  https://lexift.invalid/'+('part-0123456789abcdef/'*19)+'?id=42#tail  '
    $bytes=[Text.Encoding]::UTF8.GetBytes($url)
    $digest=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    if($bytes.Length -ne 456 -or $digest -cne '349F94C5375F2456701CF5093AD6BA69F923D63809FECD1531B3C03716519104'){
        throw 'invalid link fixture reference'
    }
}

function Test-TextLink {
    $script:stage="$tag/wrap"
    Confirm-LinkSample
    $owner=Wait-VisiblePin $textTitle
    Wait-TestFocus
    [void](Wait-Controls $owner @('picture-text-pin','picture-text-value','picture-text-copy'))
    Save-PictureFrame $owner 'link'
    $bitmap=[Drawing.Bitmap]::new((Join-Path $evidence "$tag-link.png"))
    try {
        $last=$first=-1
        $clusters=0
        $top=$display.Scale(52)
        $bottom=$bitmap.Height-$display.Scale(20)
        $left=$display.Scale(26)
        $right=$bitmap.Width-$display.Scale(28)
        $plain=$bitmap.GetPixel($display.Scale(5),$top)
        for($y=$top;$y -lt $bottom;$y++){
            $ink=0
            for($x=$left;$x -lt $right;$x+=3){
                $p=$bitmap.GetPixel($x,$y)
                if([Math]::Abs([int]$p.G-$plain.G) -gt 48){++$ink}
            }
            if($ink -lt 4){continue}
            if($first -eq -1){$first=$y}
            if($y-$last -gt 4){++$clusters}
            $last=$y
        }
        Write-Record 'checks.jsonl' @{test=$stage;visible_groups=$clusters;ink_height=$last-$first}
        if($clusters -lt 6 -or $last-$first -lt $display.Scale(112)){throw 'link did not wrap'}
    } finally {$bitmap.Dispose()}
    $script:stage="$tag/copy"
    Invoke-Control $owner 'picture-text-value'
    [void](Wait-Window $textTitle)
    Send-Key $owner 65 17
    Send-Key $owner 67 17
    Wait-PinMark 'text-wrapped'
    Wait-TextReceipt $owner $true
    Write-Record 'checks.jsonl' @{test=$stage;bytes=456;no_inserted_breaks=$true}
    Send-Key $owner 27
    Wait-Window $textTitle -Closed
}

function Test-TextEdges {
    $script:stage="$tag/resize"
    $owner=Wait-VisiblePin $textTitle
    Wait-TestFocus
    Invoke-Control $owner 'picture-text-value'
    [void](Wait-Window $textTitle)
    $frame=[Desktop]::Client($app.Id,$owner)
    foreach($x in -1,0,1){foreach($y in -1,0,1){
        if(!$x -and !$y){continue}
        Confirm-PictureFixture
        $px=if($x -lt 0){$frame.Left+3}elseif($x -gt 0){$frame.Right-3}else{$frame.Left+[int]($frame.Width/2)}
        $py=if($y -lt 0){$frame.Top+3}elseif($y -gt 0){$frame.Bottom-3}else{$frame.Top+[int]($frame.Height/2)}
        $dx=16*$x
        $dy=12*$y
        [Desktop]::Drag($app.Id,$owner,$px,$py,$dx,$dy)
        $next=[Desktop]::Client($app.Id,$owner)
        $dw=$next.Width-$frame.Width
        $dh=$next.Height-$frame.Height
        $mx=$next.Left-$frame.Left
        $my=$next.Top-$frame.Top
        Write-Record 'checks.jsonl' @{test=$stage;direction=@($x,$y);dx=$mx;dy=$my;dw=$dw;dh=$dh}
        if([Math]::Abs($dw-[Math]::Abs($dx)) -gt 3 -or [Math]::Abs($dh-[Math]::Abs($dy)) -gt 3 -or
            [Math]::Abs($mx-[Math]::Min($dx,0)) -gt 3 -or [Math]::Abs($my-[Math]::Min($dy,0)) -gt 3){
            throw 'text resize mismatch'
        }
        $frame=$next
    }}
    $script:stage="$tag/minimum"
    [Desktop]::Drag($app.Id,$owner,($frame.Right-3),($frame.Bottom-3),($display.Scale(187)-$frame.Width),($display.Scale(82)-$frame.Height))
    $small=[Desktop]::Client($app.Id,$owner)
    Write-Record 'checks.jsonl' @{test=$stage;w=$small.Width;h=$small.Height}
    Save-PictureFrame $owner 'minimum'
    if([Math]::Abs($small.Width-$display.Scale(276)) -gt 2 -or [Math]::Abs($small.Height-$display.Scale(140)) -gt 2){
        throw 'minimum tracking mismatch'
    }
    [void](Wait-Controls $owner @('picture-text-close','picture-text-copy','picture-text-top','picture-text-value'))
    Invoke-Control $owner 'picture-text-copy'
    Wait-PinMark 'text-full'
    Wait-TextReceipt $owner $true
    Save-PictureFrame $owner 'copied'
    Invoke-Control $owner 'picture-text-close'
    Wait-Window $textTitle -Closed
}

function Test-TextRetirement {
    $script:stage="$tag/start-copy"
    $owner=Wait-VisiblePin $textTitle
    Wait-TestFocus
    Invoke-Control $owner 'picture-text-value'
    [void](Wait-Window $textTitle)
    Send-Key $owner 65 17
    Send-Key $owner 67 17
    Wait-PinMark 'text-copy-ready'
    $tree=Wait-Controls $owner @('picture-text-copy','picture-text-status')
    $busy=if($zh){'正在复制…'}else{'Copying…'}
    if($tree['picture-text-copy'].enabled -or $tree['picture-text-status'].name -cne $busy){throw 'text copy not busy'}
    $script:stage="$tag/retire"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    if($suite -eq 'textClose'){
        Send-Key $owner 27
        Wait-Window $textTitle -Closed
        Wait-PinMark 'text-copy-released'
        if([Desktop]::Alive($app.Id,$owner)){throw 'text pin remained hidden after escape'}
    }else{
        Set-TestFocus
        Wait-PinMark 'text-copy-retired'
        Wait-TestFocus
        $expected=if($zh){'未能复制，请重试'}else{'Copy failed. Try again.'}
        do {
            $tree=Wait-Controls $owner @('picture-text-copy','picture-text-status')
            if($tree['picture-text-copy'].enabled -and $tree['picture-text-status'].name -ceq $expected){break}
            if($clock.ElapsedMilliseconds -gt 2300){throw 'retry after blur unavailable'}
            [Threading.Thread]::Sleep(20)
        }while($true)
        Wait-TestFocus
    }
    Confirm-PictureFixture
    foreach($marker in 'text-full','text-part'){
        if([Native]::Inspect((Join-Path $directory $marker),$false)){throw 'deferred text committed'}
    }
    Write-Record 'checks.jsonl' @{test=$stage;mode=$suite;elapsed_ms=$clock.Elapsed.TotalMilliseconds;published=$false}
    if($suite -eq 'textBlur'){
        Invoke-Control $owner 'picture-text-value'
        [void](Wait-Window $textTitle)
        Send-Key $owner 27
        Wait-Window $textTitle -Closed
    }
}
