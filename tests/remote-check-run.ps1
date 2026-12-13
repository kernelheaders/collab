# Run by tests/remote-check.sh on Windows. Runs cargo fmt, clippy and nextest
# in $Dir\src, each with its own wall-clock limit, under a home, temp and
# cargo home inside $Dir. Writes $Dir\logs\STAGE.log and one line per stage
# to $Dir\logs\stages: "STAGE EXIT SECONDS DEADLINE".
param(
    [Parameter(Mandatory = $true)][string] $Dir,
    [Parameter(Mandatory = $true)][int] $FmtLimit,
    [Parameter(Mandatory = $true)][int] $BuildLimit
)

$ErrorActionPreference = 'Stop'
[IO.File]::WriteAllText((Join-Path $Dir 'runner.pid'), "$PID")
$sysroot = (& (Join-Path $env:USERPROFILE '.cargo\bin\rustc.exe') --print sysroot).Trim()
$cargo = Join-Path $sysroot 'bin\cargo.exe'
$logs = Join-Path $Dir 'logs'
foreach ($name in @('home', 'appdata', 'localappdata', 'tmp', 'cargo', 'logs')) {
    New-Item -Type Directory -Path (Join-Path $Dir $name) | Out-Null
}
$vendor = Join-Path $Dir 'vendor'
[IO.File]::WriteAllText((Join-Path $Dir 'cargo\config.toml'),
    "[source.crates-io]`nreplace-with = `"vendored-sources`"`n[source.vendored-sources]`ndirectory = '$vendor'`n")
# A hung test ends as TIMEOUT after 2 minutes, before the stage limit.
$nextestConfig = Join-Path $Dir 'nextest.toml'
[IO.File]::WriteAllText($nextestConfig, "[profile.default]`nslow-timeout = { period = '30s', terminate-after = 4 }`n")
Get-ChildItem Env: | Where-Object { $_.Name -match '^(COLLAB|OPENAI|ANTHROPIC|CLAUDE|CODEX|CARGO|RUSTUP)_' } |
    ForEach-Object { [Environment]::SetEnvironmentVariable($_.Name, $null, 'Process') }
$env:Path = (Join-Path $sysroot 'bin') + ';' + $env:Path + ';' + (Join-Path $env:USERPROFILE '.cargo\bin') +
    ';C:\Program Files\LLVM\bin;C:\Program Files\Git\cmd'
$env:HOME = $env:USERPROFILE = Join-Path $Dir 'home'
$env:APPDATA = Join-Path $Dir 'appdata'
$env:LOCALAPPDATA = Join-Path $Dir 'localappdata'
$env:TEMP = $env:TMP = Join-Path $Dir 'tmp'
$env:CARGO_HOME = Join-Path $Dir 'cargo'
$env:CARGO_TARGET_DIR = Join-Path $Dir 'target'
$env:CARGO_NET_OFFLINE = 'true'
$env:COLLAB_NO_UPDATE = '1'
$env:GIT_CONFIG_NOSYSTEM = '1'
$src = Join-Path $Dir 'src'
Write-Output "Windows $env:PROCESSOR_ARCHITECTURE"
& $cargo -V

# On the limit, stop the whole process tree, then mark the log.
function Invoke-Stage([string] $Name, [int] $Limit, [string] $Arguments) {
    Write-Output ">>> $Name"
    $log = Join-Path $logs "$Name.log"
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $cargo -ArgumentList $Arguments -WorkingDirectory $src -NoNewWindow -PassThru `
        -RedirectStandardOutput "$log.out" -RedirectStandardError "$log.err"
    try {
        # Windows PowerShell needs an open handle to read the exit code after waiting.
        $null = $process.Handle
        $hit = -not $process.WaitForExit($Limit * 1000)
        if ($hit) {
            $ErrorActionPreference = 'Continue'
            & "$env:SystemRoot\System32\taskkill.exe" /PID $process.Id /T /F *> $null
            $ErrorActionPreference = 'Stop'
            $null = $process.WaitForExit(10000)
        }
        $text = [IO.File]::ReadAllText("$log.out") + [IO.File]::ReadAllText("$log.err")
        if ($hit) { $text += "collab-check: deadline`n" }
        [IO.File]::WriteAllText($log, $text)
        Remove-Item -LiteralPath "$log.out", "$log.err"
        $code = if ($hit) { 124 } elseif ($null -eq $process.ExitCode) { 125 } else { $process.ExitCode }
        $seconds = [int]$clock.Elapsed.TotalSeconds
        Write-Output "<<< $Name exit $code ${seconds}s"
        [IO.File]::AppendAllText((Join-Path $logs 'stages'), "$Name $code $seconds $([int]$hit)`n")
    } finally {
        $process.Dispose()
    }
}

Invoke-Stage 'fmt' $FmtLimit 'fmt --check'
Invoke-Stage 'clippy' $BuildLimit 'clippy --locked -q --all-targets -- -D warnings'
Invoke-Stage 'test' $BuildLimit "nextest run --config-file `"$nextestConfig`" --locked --no-fail-fast --color never --status-level pass --final-status-level none"
Remove-Item -LiteralPath (Join-Path $Dir 'runner.pid')
