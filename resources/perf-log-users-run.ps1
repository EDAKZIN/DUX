# Lanzador no elevado: pide UAC una vez, ejecuta perf-log-users.ps1 elevado y devuelve su código.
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
    # PowerShell de 64 bits: el modulo LocalAccounts (Add/Remove-LocalGroupMember) no
    # existe en el PowerShell de 32 bits que se obtiene desde un instalador NSIS x86.
    $sysnative = Join-Path $env:WINDIR 'Sysnative\WindowsPowerShell\v1.0\powershell.exe'
    $powershell = if (Test-Path -LiteralPath $sysnative) {
        $sysnative
    } else {
        Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
    }
    $process = Start-Process -FilePath $powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList $arguments
    exit $process.ExitCode
} catch {
    try {
        Set-Content -LiteralPath (Join-Path $env:TEMP 'dux-perf-error.log') -Value $_.Exception.Message -Encoding UTF8
    } catch {
    }
    exit 1
}
