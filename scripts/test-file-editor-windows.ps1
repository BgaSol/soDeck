# Only used on disposable Windows Actions runners. The SSH fixture stays in
# the original account. WebView2 needs a non-elevated host for automation.
param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'The isolated editor account is only for GitHub-hosted runners'
}

$name = 'sdedit' + [guid]::NewGuid().ToString('N').Substring(0, 12)
$password = ConvertTo-SecureString ([Convert]::ToBase64String([Security.Cryptography.RandomNumberGenerator]::GetBytes(32)) + 'aA1!') -AsPlainText -Force
$user = New-LocalUser -Name $name -Password $password -AccountExpires (Get-Date).AddHours(1)
try {
    if (-not (Get-LocalGroupMember -SID 'S-1-5-32-545' | Where-Object SID -eq $user.SID)) {
        Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $user
    }
    $fixture = Split-Path -Parent $env:SODECK_TEST_SSH_CONFIG
    $reports = New-Item -ItemType Directory -Force -Path 'artifacts/files-ui'
    # Start-Process -UseNewEnvironment discards -Environment overrides. Give
    # Node the four test inputs directly, retaining the account's own profile.
    $inputs = Join-Path $fixture 'editor.env'
    @(
        "SODECK_TEST_SSH_CONFIG=$env:SODECK_TEST_SSH_CONFIG"
        "SODECK_TEST_FILES_PLUGIN=$env:SODECK_TEST_FILES_PLUGIN"
        "SODECK_EDITOR_STANDARD_USER=true"
        "GITHUB_SHA=$env:GITHUB_SHA"
    ) | Set-Content -LiteralPath $inputs -Encoding utf8NoBOM
    foreach ($file in @($inputs, $env:SODECK_TEST_SSH_CONFIG, (Join-Path $fixture 'user'), (Join-Path $fixture 'native-file.txt'))) {
        icacls.exe $file /grant ("*"+$user.SID.Value+':R') | Out-Null
        if ($LASTEXITCODE) { throw 'Cannot share editor test input' }
    }
    icacls.exe $reports.FullName /grant ("*"+$user.SID.Value+':(OI)(CI)M') | Out-Null
    if ($LASTEXITCODE) { throw 'Cannot prepare editor reports' }
    $credential = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
    $options = @{
        FilePath = (Get-Command node.exe).Source
        ArgumentList = @(('--env-file="' + $inputs + '"'), 'scripts/test-file-editor-native.mjs', ('"' + $Executable + '"'))
        WorkingDirectory = $PWD.Path
        Credential = $credential
        LoadUserProfile = $true
        UseNewEnvironment = $true
        WindowStyle = 'Hidden'
        RedirectStandardOutput = (Join-Path $fixture 'driver-out.txt')
        RedirectStandardError = (Join-Path $fixture 'driver-error.txt')
        Wait = $true
        PassThru = $true
    }
    $child = Start-Process @options
    if ($child.ExitCode -ne 0) {
        # Only expose bounded error codes and locations, never the child output.
        $stderr = Get-Content -LiteralPath $options.RedirectStandardError -Raw
        [regex]::Matches([string]$stderr, 'Editor test requires medium integrity|test-file-editor-native\.mjs:\d+|\b(?:ERR_[A-Z_]+|EPERM|EACCES|ENOENT|MODULE_NOT_FOUND|AssertionError)\b') |
            ForEach-Object Value | Select-Object -Unique -First 5 | Write-Host
        $failure = Join-Path $reports.FullName 'native-editor-failure.json'
        if (Test-Path -LiteralPath $failure) { Get-Content -LiteralPath $failure }
        throw "Editor test process exited with code $($child.ExitCode)"
    }
} finally {
    Remove-LocalUser -SID $user.SID
}
