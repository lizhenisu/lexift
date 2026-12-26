# Pure parsers shared by the host script and its offline checks.
function Get-SeriesReportName([string[]]$Lines) {
    if (!$Lines -or $Lines.Count -gt 12) {throw 'incomplete comparison'}
    $names=@($Lines | Where-Object {
        $_ -cmatch '^timing-both-[0-9]{8}T[0-9]{6}[.][0-9]{6}Z[.]json$'
    })
    if ($names.Count -ne 1) {throw 'incomplete comparison'}
    return $names[0]
}

function Add-OpeningCounters([string]$Line,[int]$Owner,[int]$Index,[hashtable]$Measurement) {
    if ($Line -cnotmatch '^[1-9][0-9]{0,18}( [1-9][0-9]{0,18}){9}$') {throw 'invalid opening counters'}
    $samples=[long[]]$Line.Split(' ')
    if ($samples[0] -ne $Owner -or $samples[1] -ne $Index -or
        $samples[2] -ne $Measurement.encoded_100ns -or $samples[3] -ne $Measurement.sealed_100ns) {
        throw 'opening trace for another measurement'
    }
    $Measurement.opening_100ns=$samples[4..9]
}
