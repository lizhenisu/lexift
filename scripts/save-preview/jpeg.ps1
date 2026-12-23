using namespace System.Drawing
using namespace System.Drawing.Imaging

# Quality is not a header byte. Compare both 8-bit quantization tables and
# check that the frame really selects them.
function Get-QuantizationTables([byte[]]$Bytes) {
    $n=$Bytes.Length
    if ($n -lt 160 -or $n -gt 2000000 -or $Bytes[0] -ne 255 -or $Bytes[1] -ne 216 -or
        $Bytes[$n-2] -ne 255 -or $Bytes[$n-1] -ne 217){throw 'JPEG signature'}
    $tables=@{}
    $frame=$false
    $scan=$false
    $i=2
    while ($i+4 -lt $n){
        if ($Bytes[$i] -ne 255){throw 'marker boundary'}
        $kind=[int]$Bytes[$i+1]
        $size=256*[int]$Bytes[$i+2]+[int]$Bytes[$i+3]
        $end=$i+2+$size
        if ($size -lt 2 -or $end -gt $n-2){throw 'truncated segment'}
        $start=$i+4
        if ($kind -eq 218) {$scan=$true;break}
        if ($kind -eq 192) {
            if ($frame -or $size -ne 17 -or $Bytes[$start] -ne 8 -or $Bytes[$start+5] -ne 3 -or
                $Bytes[$start+8] -ne 0 -or $Bytes[$start+11] -ne 1 -or $Bytes[$start+14] -ne 1){
                throw 'unexpected frame quantizer mapping'
            }
            $frame=$true
        }
        if ($kind -eq 219){
            for ($offset=$start;$offset -lt $end;$offset+=65) {
                $id=[int]$Bytes[$offset]
                if (($id -notin 0,1) -or $offset+65 -gt $end -or $tables.ContainsKey($id)) {throw 'invalid quantization table'}
                $tables[$id]=[Convert]::ToHexString($Bytes,($offset+1),64)
            }
        }
        $i=$end
    }
    if (!$frame -or !$scan -or $tables.Count -ne 2){throw 'missing baseline quantizers'}
    return $tables[0]+$tables[1]
}

function Get-JpegReference([ValidateRange(50,100)][int]$Quality) {
    $jpg=[ImageCodecInfo]::GetImageEncoders()|Where-Object MimeType -eq 'image/jpeg'|Select-Object -First 1
    $image=[Bitmap]::new(8,8)
    $options=[EncoderParameters]::new(1)
    $bytes=[IO.MemoryStream]::new()
    try {
        # GDI+ uses a different mapping at high qualities. Request its base
        # tables and verify against Annex K in zigzag order before scaling.
        $options.Param[0]=[EncoderParameter]::new([System.Drawing.Imaging.Encoder]::Quality,[long]50)
        $image.Save($bytes,$jpg,$options)
        $base=[Convert]::FromHexString((Get-QuantizationTables $bytes.ToArray()))
        if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($base)) -cne
            '0B91BE661E0EEF723DF2F6240CFDCB32A7D0D62F3D5EE7602F8DCB0BD57F5E50') {throw 'unexpected reference tables'}
        $scale=200-2*$Quality
        $tables=[byte[]]($base | ForEach-Object {[Math]::Max(1,[int][Math]::Floor(($_*$scale+50)/100))})
        return [Convert]::ToHexString($tables)
    } finally {
        $bytes.Dispose()
        $options.Dispose()
        $image.Dispose()
    }
}
