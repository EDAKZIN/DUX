// Script elevado que añade o quita al usuario del grupo "Usuarios de registro de rendimiento"
// (SID S-1-5-32-559), necesario para que PresentMon capture FPS sin administrador.
// Códigos de salida: 0 = cambio hecho, 3 = no hacía falta, 1 = error.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('add', 'remove')]
    [string]$Action,
    [Parameter(Mandatory = $true)]
    [string]$Target
)

$ErrorActionPreference = 'Stop'
$sid = 'S-1-5-32-559'

try {
    $member = $false
    try {
        $members = Get-LocalGroupMember -SID $sid -ErrorAction Stop
        foreach ($item in $members) {
            if ($item.Name -ieq $Target) {
                $member = $true
                break
            }
        }
    } catch {
        // Grupo sin miembros o consulta no disponible: se trata como "no es miembro".
    }

    if ($Action -eq 'add') {
        if ($member) { exit 3 }
        Add-LocalGroupMember -SID $sid -Member $Target -ErrorAction Stop
        exit 0
    }

    if (-not $member) { exit 3 }
    Remove-LocalGroupMember -SID $sid -Member $Target -ErrorAction Stop
    exit 0
} catch {
    try {
        Add-Content -LiteralPath (Join-Path $env:TEMP 'dux-perf-error.log') -Value ("${Action} ${Target}: $($_.Exception.Message)") -Encoding UTF8
    } catch {
    }
    exit 1
}
