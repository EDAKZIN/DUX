<#
.SYNOPSIS
    Descarga el sidecar portable PresentMon (MIT) de DUX en vendor/bin/presentmon.

.DESCRIPTION
    Instala en vendor/bin/presentmon:
      - PresentMon.exe (PresentMon Console 2.6.1, x64, portable de un solo ejecutable).
      - LEEME.md y LICENSE.txt con version, origen, SHA-256 y licencia MIT.

    Es idempotente: si PresentMon.exe ya existe con el SHA-256 esperado no vuelve a
    descargar ni a copiar nada. No necesita privilegios, no instala nada, no pide UAC y
    no ejecuta PresentMon. Se puede ejecutar con Windows PowerShell 5.1 o PowerShell 7.

    Nota: PresentMon inicia una sesion ETW; sin administrador (o sin pertenecer al grupo
    "Usuarios de registro de rendimiento") falla con "failed to start trace session
    (access denied)". DUX lo lanza solo cuando el usuario activa la captura de FPS.

.PARAMETER Force
    Vuelve a descargar y reinstalar aunque el SHA-256 ya coincida.

.PARAMETER KeepCache
    Conserva el ejecutable descargado en vendor/cache/presentmon.
#>
[CmdletBinding()]
param(
    [switch]$Force,
    [switch]$KeepCache
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$destDir = Join-Path $repoRoot 'vendor\bin\presentmon'
$cacheDir = Join-Path $repoRoot 'vendor\cache\presentmon'
$destExe = Join-Path $destDir 'PresentMon.exe'

$version = '2.6.1'
$url = 'https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/PresentMon-2.6.1-x64.exe'
$sha256 = '809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a'
$downloadName = 'PresentMon-2.6.1-x64.exe'

# TLS 1.2 explicito para Windows PowerShell 5.1.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

function Write-Paso {
    param([string]$Mensaje)
    Write-Host "==> $Mensaje"
}

function Write-Ok {
    param([string]$Mensaje)
    Write-Host "    OK: $Mensaje"
}

function Get-Sha256 {
    param([string]$Ruta)
    return (Get-FileHash -LiteralPath $Ruta -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Save-Download {
    param(
        [string]$Url,
        [string]$Destino,
        [string]$Sha256
    )
    $part = "$Destino.part"
    $ultimoError = $null
    for ($intento = 1; $intento -le 3; $intento++) {
        try {
            if (Test-Path -LiteralPath $part) {
                Remove-Item -LiteralPath $part -Force
            }
            $cliente = New-Object System.Net.WebClient
            $cliente.Headers.Add('User-Agent', 'DUX-fetch-presentmon/1.0')
            try {
                $cliente.DownloadFile($Url, $part)
            }
            finally {
                $cliente.Dispose()
            }
            if (-not (Test-Path -LiteralPath $part)) {
                throw "la descarga no genero el archivo $part"
            }
            $hash = Get-Sha256 -Ruta $part
            if ($hash -ne $Sha256) {
                throw "SHA-256 invalido (esperado $Sha256, obtenido $hash)"
            }
            Move-Item -LiteralPath $part -Destination $Destino -Force
            return
        }
        catch {
            $ultimoError = $_.Exception.Message
            if (Test-Path -LiteralPath $part) {
                Remove-Item -LiteralPath $part -Force -ErrorAction SilentlyContinue
            }
        }
    }
    throw "no se pudo descargar $Url : $ultimoError"
}

function Write-Licencia {
    param([string]$Dir)
    $licencia = @'
MIT License

Copyright (C) 2017-2024 Intel Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
'@
    Set-Content -LiteralPath (Join-Path $Dir 'LICENSE.txt') -Value $licencia -Encoding UTF8

    $leeme = @"
# PresentMon Console $version (portable x64)

- Proyecto: https://github.com/GameTechDev/PresentMon (MIT)
- Origen: $url
- Archivo original: $downloadName
- Instalado como: PresentMon.exe
- SHA-256: $sha256

DUX lo usa como sidecar opcional para leer FPS (crates/sensors/src/fps.rs). No se lanza
al arrancar: solo cuando la aplicacion llama a start_fps_capture() tras una accion
explicita del usuario, con los argumentos:

    --output_stdout --no_console_stats --exclude_dropped --session_name DuxFpsCapture --stop_existing_session

Iniciar la sesion ETW de PresentMon requiere ejecutar DUX como administrador o que el
usuario pertenezca al grupo "Usuarios de registro de rendimiento" (Performance Log
Users); si no, PresentMon termina con "failed to start trace session: access denied".
Este script no instala nada ni requiere privilegios. Para actualizar la version se
editan `$version`, `$url` y `$sha256` en scripts/fetch-presentmon.ps1.
"@
    Set-Content -LiteralPath (Join-Path $Dir 'LEEME.md') -Value $leeme -Encoding UTF8
}

Write-Paso "PresentMon Console $version (vendor/bin/presentmon)"

if (-not (Test-Path -LiteralPath $destDir)) {
    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
}

$yaInstalado = $false
if (-not $Force -and (Test-Path -LiteralPath $destExe)) {
    if ((Get-Sha256 -Ruta $destExe) -eq $sha256) {
        $yaInstalado = $true
    }
}

if ($yaInstalado) {
    Write-Ok "PresentMon.exe ya estaba instalado con el SHA-256 esperado"
}
else {
    if (-not (Test-Path -LiteralPath $cacheDir)) {
        New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
    }
    $cacheExe = Join-Path $cacheDir $downloadName
    $cacheValido = $false
    if (-not $Force -and (Test-Path -LiteralPath $cacheExe)) {
        $cacheValido = ((Get-Sha256 -Ruta $cacheExe) -eq $sha256)
        if (-not $cacheValido) {
            Remove-Item -LiteralPath $cacheExe -Force
        }
    }
    if (-not $cacheValido) {
        Write-Host "    Descargando $url"
        Save-Download -Url $url -Destino $cacheExe -Sha256 $sha256
    }
    else {
        Write-Ok "Reutilizando la descarga en cache"
    }
    Copy-Item -LiteralPath $cacheExe -Destination $destExe -Force
    if (-not $KeepCache) {
        Remove-Item -LiteralPath $cacheExe -Force -ErrorAction SilentlyContinue
    }
    Write-Ok "PresentMon.exe instalado ($((Get-Item -LiteralPath $destExe).Length) bytes)"
}

$instaladoHash = Get-Sha256 -Ruta $destExe
if ($instaladoHash -ne $sha256) {
    throw "PresentMon.exe instalado no coincide con el SHA-256 esperado"
}

Write-Licencia -Dir $destDir
Write-Ok "LEEME.md y LICENSE.txt escritos (version $version, SHA-256 $sha256)"
Write-Host "PresentMon listo en vendor/bin/presentmon."
exit 0
