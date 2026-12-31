param([string]$Binary = "target/debug/poe2-app.exe", [int]$Runs = 5, [int]$Seconds = 5)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Binary).Path
$previous = $env:POE2_TOOLS_HOME
$oldPob = $env:POB_DIR
try {
    foreach ($i in 1..$Runs) {
        $profileDir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
        $env:POE2_TOOLS_HOME = $profileDir.FullName
        $env:POB_DIR = Join-Path $profileDir.FullName "none"
        $info = [Diagnostics.ProcessStartInfo]::new($exe)
        $info.WorkingDirectory = $profileDir.FullName
        $info.UseShellExecute = $false
        # The instance port file must not survive between runs or contact a user session.
        $info.EnvironmentVariables["TMP"] = $profileDir.FullName
        $info.EnvironmentVariables["TEMP"] = $profileDir.FullName
        $info.CreateNoWindow = $true
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $app = [Diagnostics.Process]::Start($info)
        try {
            do {
                Start-Sleep -Milliseconds 10
                $app.Refresh()
                if ($app.HasExited -or $clock.Elapsed.TotalSeconds -gt 30) { throw 'No responsive window. Close any running instance first.' }
            } until ($app.MainWindowHandle -ne 0 -and $app.Responding)
            $startup = $clock.ElapsedMilliseconds
            Start-Sleep -Seconds 3
            $app.Refresh()
            $start = $app.TotalProcessorTime
            $clock.Restart()
            Start-Sleep -Seconds $Seconds
            $app.Refresh()
            if ($app.HasExited) { throw 'App exited during measurement' }
            $cpu = ($app.TotalProcessorTime - $start).TotalSeconds / $clock.Elapsed.TotalSeconds
            [pscustomobject]@{ Run=$i; StartupMs=$startup; WorkingSetMiB=[math]::Round($app.WorkingSet64/1MB,2); PrivateMiB=[math]::Round($app.PrivateMemorySize64/1MB,2); OneCorePercent=[math]::Round(100*$cpu,3) }
        } finally {
            if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
            $app.Dispose()
            $dir = (Resolve-Path -LiteralPath $profileDir.FullName).Path
            if ((Split-Path $dir -Parent) -eq (Resolve-Path -LiteralPath $env:TEMP).Path -and (Split-Path $dir -Leaf) -match '^[a-f0-9-]{36}$') {
                Remove-Item -LiteralPath $dir -Recurse -Force
            }
        }
    }
} finally {
    $env:POE2_TOOLS_HOME = $previous
    $env:POB_DIR = $oldPob
}
