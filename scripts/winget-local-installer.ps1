# A local manifest lacks the community source's verified-installer trust path.
# Unblock only the exact Release bytes under test, never system reputation policy.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This local-manifest helper is only for isolated hosted Windows tests'
}
$expected = @()
foreach ($file in @('selection.json', 'baseline/selection.json')) {
    $selection = Get-Content -LiteralPath (Join-Path $env:SODECK_WINGET_OUTPUT $file) -Raw | ConvertFrom-Json
    $installer = $selection.installers | Where-Object { $_.architecture -eq $env:SODECK_WINGET_ARCHITECTURE }
    if (-not $installer -or $installer.name -notmatch '^SoDeck_[0-9]+\.[0-9]+\.[0-9]+_(x64|arm64)-setup\.exe$' -or $installer.sha256 -notmatch '^[0-9a-f]{64}$') { throw 'Invalid allowlisted Release installer' }
    $expected += [pscustomobject]@{ Name = $installer.name; Hash = $installer.sha256; Path = Join-Path $env:TEMP "WinGet/BgaSol.SoDeck.$($selection.version)/$($installer.name)" }
}
$deadline = (Get-Date).AddSeconds(110)
$verified = @{}
Set-Content -LiteralPath $env:SODECK_WINGET_READY -Value 'ready' -Encoding ascii
while ((Get-Date) -lt $deadline) {
    foreach ($installer in $expected) {
        if (-not (Test-Path -LiteralPath $installer.Path)) { continue }
        try {
            if (-not $verified.ContainsKey($installer.Path)) {
                $hash = (Get-FileHash -LiteralPath $installer.Path -Algorithm SHA256).Hash.ToLowerInvariant()
                if ($hash -ne $installer.Hash) { throw 'Refusing to unblock a file with different SHA-256' }
                $verified[$installer.Path] = $true
            }
            if (Get-Item -LiteralPath $installer.Path -Stream Zone.Identifier -ErrorAction SilentlyContinue) {
                # Recheck before every change, even if WinGet reapplies the mark after its scan.
                if ((Get-FileHash -LiteralPath $installer.Path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $installer.Hash) { throw 'Installer changed after verification' }
                Unblock-File -LiteralPath $installer.Path
                @{ installer = $installer.Name; sha256 = $installer.Hash; localManifestOnly = $true; action = 'Unblock-File on exact verified cache EXE'; time = (Get-Date).ToUniversalTime().ToString('o') } | ConvertTo-Json | Out-File -LiteralPath (Join-Path $env:SODECK_WINGET_DIAGNOSTICS "$($installer.Name).json") -Encoding utf8
            }
        } catch [System.IO.IOException] { continue }
    }
    Start-Sleep -Milliseconds 20
}
