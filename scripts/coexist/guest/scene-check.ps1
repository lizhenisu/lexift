# Pixel math only. No screen, clipboard or GUI APIs are called here.
using namespace Lexift.Coexist

function Test-ScenePixels {
    if ([GuestScene]::Width -ne 384 -or [GuestScene]::Height -ne 224) {throw 'scene extent'}
    $head=[byte[]]::new(45)
    [Convert]::FromHexString('89504E470D0A1A0A0000000D4948445200000180000000E00806000000').CopyTo($head,0)
    if (![GuestScene]::ExpectedPng($head)) {throw 'PNG bounds'}
    foreach ($at in 0,12,16,22,25) {
        $invalid=$head.Clone()
        $invalid[$at]=255
        if ([GuestScene]::ExpectedPng($invalid)) {throw 'unexpected PNG accepted'}
    }
    $count=384*224
    $expected=[int[]]::new($count)
    [Array]::Fill[int]($expected,0x244971)
    if (![GuestScene]::Scene($expected,$false) -or [GuestScene]::Scene($expected,$true)) {throw 'background'}
    foreach ($y in 32..147) {[Array]::Fill[int]($expected,0x2ca181,384*$y+24,192)}
    foreach ($y in 80..207) {[Array]::Fill[int]($expected,0x867352,384*$y+124,232)}
    foreach ($y in 80..147) {[Array]::Fill[int]($expected,0x8a9f5a,384*$y+124,92)}
    if (![GuestScene]::Scene($expected,$true) -or [GuestScene]::Scene($expected,$false)) {throw 'composite'}
    $expected[115*384+132]=0xe13e7e
    if ([GuestScene]::Scene($expected,$true)) {throw 'covered window visible'}
    $expected[115*384+132]=0x8a9f5a
    $decoded=[int[]]::new($count)
    for($i=0;$i -lt $count;++$i){$decoded[$i]=$expected[$i] -bor 0xff000000}
    $dib=[byte[]]::new(124+$count*4)
    [Buffer]::BlockCopy($decoded,0,$dib,124,$count*4)
    $fields=@{0=124;4=384;8=-224;12=0x200001;16=3;20=$count*4;40=0xff0000;44=0xff00;
              48=0xff;52=0xff000000;56=0x73524742}
    foreach ($at in $fields.Keys) {[BitConverter]::GetBytes([int]$fields[$at]).CopyTo($dib,$at)}
    [GuestScene]::Compare($expected,$decoded,$dib)
    foreach ($position in 8,52,124,($dib.Length-1)) {
        $bad=$dib.Clone()
        $bad[$position]=$bad[$position] -bxor 1
        $caught=$false
        try {[GuestScene]::Compare($expected,$decoded,$bad)}
        catch [InvalidOperationException] {$caught=$true}
        if (!$caught) {throw 'bad DIB accepted'}
    }
    $decoded[-1]=$decoded[-1] -band 0xffffff
    try {[GuestScene]::Compare($expected,$decoded,$dib)}
    catch [InvalidOperationException] {return}
    throw 'bad PNG accepted'
}
