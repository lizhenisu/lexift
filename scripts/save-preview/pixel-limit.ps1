using namespace Lexift.Appearance
using namespace Lexift.Installation
using namespace System.Drawing
using namespace System.Drawing.Imaging
using namespace System.Security.Cryptography

function Assert-LimitPixels([string]$Path){
    Confirm-OutputProfile
    $fileKey=[Lexift.Installation.Native]::Inspect($Path,$false)
    if (!$fileKey -or $Path -cne (Join-Path $directory 'output.png') -or
        [IO.FileInfo]::new($Path).Length -gt 32MB){throw 'unexpected synthetic output'}
    $file=[IO.File]::Open($Path,'Open','Read','Read')
    try {
        if ([Lexift.Installation.Native]::FileIdentity($file.SafeFileHandle) -cne $fileKey){throw 'output substituted'}
        $image=[Bitmap]::new($file)
        try {
            if ($image.RawFormat.Guid -ne [ImageFormat]::Png.Guid -or
                $image.Width -ne $limitReference.width -or $image.Height -ne $limitReference.height){
                throw 'unexpected limit dimensions or encoding'
            }
            # Read the non-premultiplied BGRA rows from GDI+, independently of
            # the encoder. The oracle uses source-band overlap weights in Python.
            $rect=[Rectangle]::new(0,0,$image.Width,$image.Height)
            $data=$image.LockBits($rect,[ImageLockMode]::ReadOnly,[PixelFormat]::Format32bppArgb)
            try {
                $buffer=[byte[]]::new($image.Width*4)
                if ([Math]::Abs($data.Stride) -lt $buffer.Length){throw 'short decoded frame'}
                $hasher=[IncrementalHash]::CreateHash([HashAlgorithmName]::SHA256)
                try {
                    for ($i=0;$i -lt $image.Height;++$i){
                        $row=[IntPtr]::Add($data.Scan0,$data.Stride*$i)
                        [Runtime.InteropServices.Marshal]::Copy($row,$buffer,0,$buffer.Length)
                        $hasher.AppendData($buffer)
                    }
                    $actual=[Convert]::ToHexString($hasher.GetHashAndReset())
                }finally{$hasher.Dispose()}
            }finally{$image.UnlockBits($data)}
        }finally{$image.Dispose()}
    }finally{$file.Dispose()}
    Write-Record 'checks.jsonl' @{test=$stage;pixels=$limitReference.pixels;expected=$limitReference.bgra;actual=$actual}
    if ($actual -ine $limitReference.bgra){throw 'large image pixels did not match'}
}

function Test-PixelLimit {
    $scenario='pixel-limit'
    $target=Join-Path $directory 'output.png'
    if ([IO.Path]::Exists($target)){throw 'pre-existing output'}
    Open-Preview
    Invoke-Preview 'picture-save-ratio'
    Set-PreviewInput 'picture-save-width' '8000'
    Set-PreviewInput 'picture-save-height' '5001'
    [void](Wait-Preview 'picture-save-submit' -Disabled)
    Save-PictureFrame $dialog 'larger-than-limit'
    if ([IO.Path]::Exists($target)){throw 'over-limit content was written'}
    Set-PreviewInput 'picture-save-height' '5000'
    [void](Wait-Preview 'picture-save-dimensions' -Name '8000 × 5000 px')
    [void](Wait-Preview 'picture-save-submit' -Enabled)
    Save-PictureFrame $dialog 'at-limit'
    $app.Refresh()
    $initial=$peak=$app.PrivateMemorySize64
    $timer=[Diagnostics.Stopwatch]::StartNew()
    Invoke-Preview 'picture-save-submit'
    $script:stage="$tag/$scenario/save"
    while ([Desktop]::Alive($app.Id,$dialog)){
        if ($timer.ElapsedMilliseconds -gt 45000 -or $app.HasExited -or
            [Desktop]::GetForegroundWindow() -notin $dialog,$editor){throw 'oversized, stalled or unavailable preview'}
        $app.Refresh()
        $peak=[Math]::Max($peak,$app.PrivateMemorySize64)
        [Threading.Thread]::Sleep(30)
    }
    $elapsed=$timer.ElapsedMilliseconds
    Wait-Editor
    $script:stage="$tag/$scenario/validate"
    Assert-LimitPixels $target
    if ([IO.Directory]::GetFiles($directory,'.lexift-next-*.part').Length){throw 'temporary output leaked'}
    $app.Refresh()
    Write-Record 'checks.jsonl' @{test="$tag/$scenario";oversized_rejected=$true;export_ms=$elapsed
        private_before=$initial;private_peak_sample=$peak;private_with_history=$app.PrivateMemorySize64}
}
