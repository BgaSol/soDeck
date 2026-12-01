$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$hostBytes='__HOST__'
$childScript="[Console]::OutputEncoding=[Text.UTF8Encoding]::new(`$false);try{`$name=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('$hostBytes'));[Net.Dns]::GetHostAddresses(`$name)|Select-Object -Unique -First 8|ForEach-Object{[Console]::WriteLine(`$_.ToString())};exit 0}catch{exit 2}"
$start=[Diagnostics.ProcessStartInfo]::new()
$start.FileName=(Get-Process -Id $PID).Path
$start.Arguments='-NoLogo -NoProfile -NonInteractive -EncodedCommand '+[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($childScript))
$start.UseShellExecute=$false
$start.CreateNoWindow=$true
$start.RedirectStandardOutput=$true
$start.RedirectStandardError=$true
$start.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$child=[Diagnostics.Process]::new()
$child.StartInfo=$start
try {
    [void]$child.Start()
    if(-not $child.WaitForExit(2000)) {
        $child.Kill()
        if(-not $child.WaitForExit(1000)){exit 126}
        $status='timeout';$addresses=@()
    } else {
        $addresses=@($child.StandardOutput.ReadToEnd().Split([char]10)|ForEach-Object{$_.Trim()}|Where-Object{$_})
        if($child.ExitCode -eq 0 -and $addresses.Count -gt 0){$status='ok'}else{$status='notFound';$addresses=@()}
    }
    [Console]::WriteLine('SODECK_RESOLVE_V1')
    [Console]::WriteLine($status)
    foreach($address in $addresses){[Console]::WriteLine($address)}
    [Console]::WriteLine('END')
} finally {
    if($child.Id -and -not $child.HasExited){$child.Kill();$child.WaitForExit()}
    $child.Dispose()
}
exit 0
