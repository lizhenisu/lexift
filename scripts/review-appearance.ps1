#Requires -Version 7.4
# Create local contact sheets from the native runner's own fixture frames.
param([Parameter(Mandatory)][ValidatePattern('^\d{8}T\d{6}\.\d{7}Z$')][string]$Run)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing.Common
$base=Join-Path (Split-Path -Parent $PSScriptRoot) "target/appearance/$Run"
$index=Get-Content (Join-Path $base 'result.json') -Raw | ConvertFrom-Json
if($index.status -ne 'measured' -or $index.settings_screens -ne 104 -or $index.panel_screens -ne 96 -or $index.linked_updates -ne 48) { throw 'Incomplete appearance sample' }
$settings=Get-Content (Join-Path $base 'settings.jsonl') | ConvertFrom-Json
$panels=Get-Content (Join-Path $base 'panel.jsonl') | ConvertFrom-Json
$keys=Get-Content (Join-Path $base 'keyboard.jsonl') | ConvertFrom-Json
if ($keys.Count -ne 8 -or ($keys | Where-Object { !$_.activated -or $_.order.Count -ne 9 })) { throw 'Incomplete keyboard paths' }
foreach ($state in $settings) {
    $controls=$state.controls
    foreach ($group in @('theme-','accent-')) {
        $row=@($controls.PSObject.Properties | Where-Object { $_.Name.StartsWith($group) } | ForEach-Object { $_.Value } | Sort-Object x)
        if (@($row | Where-Object selected).Count -ne 1 -or @($row.y | Sort-Object -Unique).Count -ne 1 -or @($row.height | Sort-Object -Unique).Count -ne 1) { throw "Selection or vertical drift in $($state.shot)" }
        $gaps=@(1..($row.Count-1) | ForEach-Object { $row[$_].x - ($row[$_-1].x+$row[$_-1].width) })
        if (@($gaps | Select-Object -Unique).Count -ne 1) {throw "Unequal spacing in $($state.shot)"}
    }
    if ($controls.'theme-light'.x -ne $controls.'accent-lavender'.x -or
        $controls.'theme-system'.x+$controls.'theme-system'.width -ne $controls.'accent-graphite'.x+$controls.'accent-graphite'.width) {throw 'Mismatched section edges'}
}
foreach ($panel in $panels) {
    $item=$panel.controls.($panel.selected_command)
    if ($item.x*2+$item.width -ne $panel.width -or !$item.selected -or !$panel.controls.'panel-search'.focused) {throw "Panel alignment or focus changed in $($panel.shot)"}
}
$out=Join-Path $base 'review'
New-Item -ItemType Directory -Force $out | Out-Null
foreach ($locale in 'zh','en') {
    foreach ($dpi in 120,96) {
        foreach ($size in 'normal','narrow') {
            $prefix="$locale-$dpi-$size"
            $sheet=[Drawing.Bitmap]::new(1440,1540)
            $graphics=[Drawing.Graphics]::FromImage($sheet)
            $graphics.InterpolationMode='HighQualityBicubic'
            $graphics.Clear([Drawing.Color]::DimGray)
            try {
                $counter=0
                foreach ($accent in 'lavender','lake','teal','amber','rose','graphite') {
                    foreach ($mode in 'light','dark') {
                        $x=360*($counter%4)
                        $y=510*[int][Math]::Floor($counter/4)
                        foreach ($surface in 'settings','panel') {
                            $file=Join-Path $base "$prefix-$accent-$mode-$surface.png"
                            $image=[Drawing.Image]::FromFile($file)
                            try {
                                $h=[int]($image.Height*352/$image.Width)
                                $graphics.DrawImage($image,[Drawing.Rectangle]::new($x+4,$y+4,352,$h))
                            } finally { $image.Dispose() }
                            $y+=268
                        }
                        $counter++
                    }
                }
                $sheet.Save((Join-Path $out "$prefix.png"),[Drawing.Imaging.ImageFormat]::Png)
            } finally { $graphics.Dispose();$sheet.Dispose() }
        }
    }
}
Write-Output "Verified $($settings.Count) settings surfaces, $($panels.Count) panels and $($keys.Count) keyboard paths."
