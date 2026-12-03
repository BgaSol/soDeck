param([switch]$Submission)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Install CI tools only on an isolated GitHub-hosted Windows runner'
}
$toolRoot = Join-Path $env:RUNNER_TEMP 'sodeck-winget-tools'
New-Item -ItemType Directory -Path $toolRoot -Force | Out-Null
function Get-PinnedFile($Url, $Name, $Hash, $Algorithm = 'SHA256') {
    $file = Join-Path $toolRoot $Name
    Invoke-WebRequest -Uri $Url -OutFile $file
    if ((Get-FileHash -LiteralPath $file -Algorithm $Algorithm).Hash.ToLowerInvariant() -ne $Hash) {
        throw "Tool download hash mismatch: $Name"
    }
    return $file
}
$bundle = Get-PinnedFile 'https://github.com/microsoft/winget-cli/releases/download/v1.29.380/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle' 'winget.msixbundle' '65dea9c01ce08ee7b763366b27c0e651f97db857c11ca9b9c301826c10092f2e'
$dependencies = Get-PinnedFile 'https://github.com/microsoft/winget-cli/releases/download/v1.29.380/DesktopAppInstaller_Dependencies.zip' 'dependencies.zip' 'ba875afe9d190f61218985ac0292a99d1db710bf93e13c68944ca9d89f0d82d1'
$dependencyRoot = Join-Path $toolRoot 'dependencies'
Expand-Archive -LiteralPath $dependencies -DestinationPath $dependencyRoot -Force
$architecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
if ($architecture -notin @('x64', 'arm64')) { throw 'Native x64/ARM64 Windows is required' }
$dependencyPaths = @(Get-ChildItem -LiteralPath (Join-Path $dependencyRoot $architecture) -File | Where-Object { $_.Extension -in @('.appx', '.msix') } | Select-Object -ExpandProperty FullName)
if ($dependencyPaths.Count -eq 0) { throw 'Missing native WinGet runtime dependencies' }
Add-AppxPackage -Path $bundle -DependencyPath $dependencyPaths -ForceApplicationShutdown
$app = Get-AppxPackage -Name Microsoft.DesktopAppInstaller
if (-not $app) { throw 'WinGet registration failed' }
$winget = Join-Path $app.InstallLocation 'winget.exe'
if ((& $winget --version).Trim() -ne 'v1.29.380') { throw 'Unexpected WinGet version' }
"WINGET_EXE=$winget" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
if ($Submission) {
    if ($architecture -ne 'x64') { throw 'The pinned standalone WingetCreate runs on x64' }
    $creator = Get-PinnedFile 'https://github.com/microsoft/winget-create/releases/download/v1.28.1.0/wingetcreate.exe' 'wingetcreate.exe' '63d980ba79e97042395bd6eb5992c2db9e01e9e7a8a22958a95c288f27310413'
    $runtime = Get-PinnedFile 'https://builds.dotnet.microsoft.com/dotnet/Runtime/9.0.15/dotnet-runtime-9.0.15-win-x64.zip' 'dotnet.zip' 'f715359a0391e89f2265fa7e96241139c76d5842f2b727698cff4b9c4a5546f8697680d6503c128090ce6b72e17b31aa5787c49f22f52a4433b8df00c59ce5c5' 'SHA512'
    $dotnetRoot = Join-Path $toolRoot 'dotnet'
    Expand-Archive -LiteralPath $runtime -DestinationPath $dotnetRoot -Force
    "DOTNET_ROOT=$dotnetRoot" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
    "WINGETCREATE_EXE=$creator" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
}
