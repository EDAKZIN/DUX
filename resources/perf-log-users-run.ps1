// Lanzador no elevado: pide UAC una vez, ejecuta perf-log-users.ps1 elevado y devuelve su código.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('add', 'remove')]
    [string]$Action,
    [Parameter(Mandatory = $true)]
    [string]$Target
)

$ErrorActionPreference = 'Stop'
$helper = Join-Path $PSScriptRoot 'perf-log-users.ps1'

try {
    if (-not (Test-Path -LiteralPath $helper)) {
        throw "No existe $helper"
    }
    $arguments = @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ('"' + $helper + '"'),
        '-Action', $Action, '-Target', ('"' + $Target + '"')
    )
    $process = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList $arguments
    exit $process.ExitCode
} catch {
    try {
        Set-Content -LiteralPath (Join-Path $env:TEMP 'dux-perf-error.log') -Value $_.Exception.Message -Encoding UTF8
    } catch {
    }
    exit 1
}
