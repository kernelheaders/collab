# Run a native test command with a wall-clock deadline. Keep both streams in
# the run's scratch directory so a killed test still has a diagnostic log.
param(
    [Parameter(Mandatory = $true)][string] $Program,
    [Parameter(Mandatory = $true)][string] $Arguments,
    [Parameter(Mandatory = $true)][string] $LogBase,
    [ValidateRange(1, 2147483)][int] $TimeoutSeconds = 600
)

$ErrorActionPreference = 'Stop'
$stdout = "$LogBase.stdout"
$stderr = "$LogBase.stderr"
$process = Start-Process -FilePath $Program -ArgumentList $Arguments -NoNewWindow -PassThru `
    -RedirectStandardOutput $stdout -RedirectStandardError $stderr

try {
    # Windows PowerShell needs an open handle to read the exit code after waiting.
    $null = $process.Handle
    $timedOut = -not $process.WaitForExit($TimeoutSeconds * 1000)
    if ($timedOut) {
        $ErrorActionPreference = 'Continue'
        & "$env:SystemRoot\System32\taskkill.exe" /PID $process.Id /T /F
        $ErrorActionPreference = 'Stop'
        if (-not $process.WaitForExit(10000)) {
            throw "Test process $($process.Id) did not stop. Logs: $LogBase"
        }
    }

    $lines = @(Get-Content -LiteralPath $stdout, $stderr)
    $lines | Write-Output
    if ($timedOut) {
        $started = @{}
        foreach ($line in $lines) {
            if ($line -match '^test (\S+) (has been running for over \d+ seconds|\.\.\.)\s*$') {
                $started[$Matches[1]] = $true
            } elseif ($line -match '^test (\S+) \.\.\. (ok|FAILED|ignored)\b') {
                $started.Remove($Matches[1])
            }
        }
        Write-Output "Test command exceeded ${TimeoutSeconds}s: $Program $Arguments"
        foreach ($name in ($started.Keys | Sort-Object)) { Write-Output "No result: $name" }
        exit 124
    }
    if ($null -eq $process.ExitCode) { throw "No exit code for test process $($process.Id). Logs: $LogBase" }
    exit $process.ExitCode
} finally {
    $process.Dispose()
}
