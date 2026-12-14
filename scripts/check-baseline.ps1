# Audit only. Never check out, stage or write to the legacy tree.
[CmdletBinding()]
param([switch]$Record, [switch]$Remote)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path -Parent $PSScriptRoot)
$base = '93921edddc2544df453bd962f0b83ef42eb09f45'
$root = '2d789877dbbc1bf354d0a890d73d85a81ede1e41'
$legacy = (git worktree list --porcelain | Select-String '^worktree ' |
    ForEach-Object { $_.Line.Substring(9) } | Where-Object {
        (git -C $_ symbolic-ref -q --short HEAD) -eq 'main'
    } | Select-Object -First 1)
if (!$legacy -or (git branch --show-current) -ne 'rewrite/gpui') { throw 'Unexpected worktree' }
foreach ($ref in @('main', 'v0.0.1-rc.18^{}', 'legacy/slint')) {
    if ((git rev-parse $ref) -ne $base) { throw "Changed ref $ref" }
}
if ((git rev-list --max-parents=0 HEAD) -ne $root) { throw 'Unexpected root' }
if ((git ls-tree -r --name-only $root) -notmatch '^([.]agents/.*|[.]gitignore|AGENTS[.]md|README[.]md)$') {
    throw 'Review root file list'
}
if ($Remote) {
    $refs = git -c 'core.sshCommand=ssh -o HostName=ssh.github.com -p 443 -o BatchMode=yes' ls-remote origin refs/heads/main refs/heads/rewrite/gpui 'refs/tags/v0.0.1-rc.18*'
    foreach ($ref in @('refs/heads/main', 'refs/tags/v0.0.1-rc.18^{}', 'refs/heads/rewrite/gpui')) {
        $expected = if ($ref.EndsWith('gpui')) { git rev-parse origin/rewrite/gpui } else { $base }
        if ($refs -notcontains "$expected`t$ref") { throw "Changed remote $ref" }
    }
}
# Store just a digest, count and git status invariant. Include the names of
# untracked decision records in the digest without printing them.
$files = Get-ChildItem -File -Force -Recurse -LiteralPath (Join-Path $legacy '.agents')
$files = @($files) + (Get-Item -LiteralPath (Join-Path $legacy 'AGENTS.md'))
$summary = $files | Sort-Object FullName | ForEach-Object {
    [IO.Path]::GetRelativePath($legacy, $_.FullName) + ' ' + (Get-FileHash -LiteralPath $_.FullName).Hash
}
$status = git -C $legacy --no-optional-locks status --porcelain
$digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData(
    [Text.Encoding]::UTF8.GetBytes((@($summary) + @($status)) -join "`n")
))
$path = 'target/m0/baseline.txt'
if ($Record) {
    New-Item -ItemType Directory -Force target/m0 | Out-Null
    if (Test-Path -LiteralPath $path) { throw 'Baseline already exists' }
    Set-Content -LiteralPath $path -Value $digest
} elseif ((Get-Content -LiteralPath $path) -ne $digest) {
    throw 'Legacy workspace changed. Check for user edits, never restore automatically.'
}
Write-Output "Legacy metadata files $($files.Count), digest $digest"
