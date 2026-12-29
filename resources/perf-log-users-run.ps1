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
    $arguments = @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $helper,
        '-Action', $Action, '-Target', $Target
    )
    $process = Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList $arguments
    exit $process.ExitCode
} catch {
    exit 1
}
