<#
.SYNOPSIS
    Compila el sidecar de FPS de DUX basado en NVIDIA FrameView SDK en vendor/bin/frameview.

.DESCRIPTION
    Compila scripts/fps-helper/fv_fps.cpp con el compilador MSVC (cl.exe) que ya tenga
    instalado la maquina (Visual Studio Build Tools) y lo enlaza contra el SDK de
    FrameView que instala NVIDIA App en:
      C:\Program Files\NVIDIA Corporation\FrameViewSDK\SDK\Public_Release
        - FvSDK.h
        - FvSDK_x64.lib  (envoltorios C++ que cargan FvSDK_x64.dll en tiempo de ejecucion)

    Genera:
      vendor\bin\frameview\fv-fps.exe   (x64, CRT estatico /MT, sin ventana de consola propia)
      vendor\bin\frameview\LEEME.md
      vendor\bin\frameview\ORIGEN.txt   (rutas y SHA-256 usados en la compilacion)

    Requisitos:
      - NVIDIA App / FrameView SDK instalado en la maquina de compilacion (solo para
        compilar: aporta FvSDK.h y FvSDK_x64.lib). En ejecucion hace falta que NVIDIA App
        siga instalado (servicio FvSvc y C:\Windows\System32\FvSDK_x64.dll).
      - MSVC x64 (Build Tools). No instala nada, no eleva, no ejecuta el sidecar.

    No copia ni redistribuye FvSDK.h, FvSDK_x64.lib ni FvSDK_x64.dll: el ejecutable
    resultante usa el FvSDK_x64.dll que NVIDIA App deja en System32.

.PARAMETER SdkDir
    Carpeta del SDK de FrameView (por defecto la ruta estandar de NVIDIA App).

.PARAMETER Force
    Recompila aunque fv-fps.exe sea mas nuevo que el fuente y la libreria.
#>
[CmdletBinding()]
param(
    [string]$SdkDir = 'C:\Program Files\NVIDIA Corporation\FrameViewSDK\SDK\Public_Release',
    [switch]$Force
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$sourceDir = Join-Path $PSScriptRoot 'fps-helper'
$sourceFile = Join-Path $sourceDir 'fv_fps.cpp'
$leeme = Join-Path $sourceDir 'LEEME.md'
$destDir = Join-Path $repoRoot 'vendor\bin\frameview'
$destExe = Join-Path $destDir 'fv-fps.exe'
$buildDir = Join-Path $repoRoot 'vendor\cache\fps-helper'
$sdkHeader = Join-Path $SdkDir 'FvSDK.h'
$sdkLib = Join-Path $SdkDir 'FvSDK_x64.lib'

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

function Find-VcVars64 {
    $candidatos = @()
    $vswhere = 'C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        try {
            $instalaciones = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
            foreach ($instalacion in $instalaciones) {
                if ($instalacion) {
                    $candidatos += (Join-Path $instalacion 'VC\Auxiliary\Build\vcvars64.bat')
                }
            }
        }
        catch {
            # Sin vswhere se prueban las rutas conocidas.
        }
    }
    $bases = @(
        'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools',
        'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools',
        'C:\Program Files (x86)\Microsoft Visual Studio\2022\Community',
        'C:\Program Files (x86)\Microsoft Visual Studio\2022\Professional',
        'C:\Program Files (x86)\Microsoft Visual Studio\2022\Enterprise',
        'C:\Program Files (x86)\Microsoft Visual Studio\2019\BuildTools',
        'C:\Program Files (x86)\Microsoft Visual Studio\2019\Community',
        'C:\Program Files\Microsoft Visual Studio\2022\Community',
        'C:\Program Files\Microsoft Visual Studio\2022\Professional',
        'C:\Program Files\Microsoft Visual Studio\2022\Enterprise'
    )
    foreach ($base in $bases) {
        $candidatos += (Join-Path $base 'VC\Auxiliary\Build\vcvars64.bat')
    }
    foreach ($candidato in $candidatos) {
        if (Test-Path -LiteralPath $candidato) {
            return $candidato
        }
    }
    return $null
}

Write-Paso "Sidecar de FPS FrameView (vendor/bin/frameview)"

if (-not (Test-Path -LiteralPath $sourceFile)) {
    throw "no se encontro el fuente $sourceFile"
}
if (-not (Test-Path -LiteralPath $sdkHeader) -or -not (Test-Path -LiteralPath $sdkLib)) {
    throw "no se encontro el SDK de FrameView en $SdkDir (FvSDK.h y FvSDK_x64.lib). Instala NVIDIA App/FrameView SDK o pasa -SdkDir."
}

if (-not (Test-Path -LiteralPath $destDir)) {
    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
}

$yaActualizado = $false
if (-not $Force -and (Test-Path -LiteralPath $destExe)) {
    $exeInfo = Get-Item -LiteralPath $destExe
    $fuenteInfo = Get-Item -LiteralPath $sourceFile
    $libInfo = Get-Item -LiteralPath $sdkLib
    if ($exeInfo.LastWriteTimeUtc -ge $fuenteInfo.LastWriteTimeUtc -and $exeInfo.LastWriteTimeUtc -ge $libInfo.LastWriteTimeUtc) {
        $yaActualizado = $true
    }
}

if ($yaActualizado) {
    Write-Ok "fv-fps.exe ya esta compilado y es mas nuevo que el fuente y FvSDK_x64.lib (usa -Force para recompilar)"
}
else {
    $vcvars = Find-VcVars64
    if (-not $vcvars) {
        throw "no se encontro vcvars64.bat (MSVC x64 Build Tools). Instala Visual Studio Build Tools con el conjunto de herramientas de C++ o compila en otra maquina y copia vendor/bin/frameview/fv-fps.exe."
    }
    Write-Paso "Compilando con $vcvars"
    if (-not (Test-Path -LiteralPath $buildDir)) {
        New-Item -ItemType Directory -Force -Path $buildDir | Out-Null
    }
    $objFile = Join-Path $buildDir 'fv_fps.obj'
    if (Test-Path -LiteralPath $objFile) {
        Remove-Item -LiteralPath $objFile -Force
    }
    if (Test-Path -LiteralPath $destExe) {
        Remove-Item -LiteralPath $destExe -Force
    }

    # cl.exe: C++17, optimizacion, CRT estatico (/MT) para no depender de VC++ Redistributable.
    $comando = 'call "' + $vcvars + '" >nul 2>&1 && cl /nologo /EHsc /O2 /MT /W3 /utf-8 /DUNICODE /D_UNICODE /Fo:"' + $objFile + '" /Fe:"' + $destExe + '" "' + $sourceFile + '" /I "' + $SdkDir + '" "' + $sdkLib + '"'
    & cmd.exe /d /s /c $comando
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $destExe)) {
        throw "la compilacion de fv-fps.exe fallo (codigo $LASTEXITCODE)"
    }
    if (Test-Path -LiteralPath $objFile) {
        Remove-Item -LiteralPath $objFile -Force -ErrorAction SilentlyContinue
    }
    Write-Ok "fv-fps.exe compilado ($((Get-Item -LiteralPath $destExe).Length) bytes)"
}

Copy-Item -LiteralPath $leeme -Destination (Join-Path $destDir 'LEEME.md') -Force

$sdkDll = Join-Path $env:SystemRoot 'System32\FvSDK_x64.dll'
$origen = @()
$origen += "Compilado: $([DateTime]::UtcNow.ToString('yyyy-MM-dd HH:mm:ss')) UTC"
$origen += "Fuente: scripts/fps-helper/fv_fps.cpp (SHA-256 $(Get-Sha256 -Ruta $sourceFile))"
$origen += "SDK dir: $SdkDir"
$origen += "FvSDK_x64.lib SHA-256: $(Get-Sha256 -Ruta $sdkLib)"
if (Test-Path -LiteralPath $sdkDll) {
    $origen += "System32\FvSDK_x64.dll SHA-256: $(Get-Sha256 -Ruta $sdkDll)"
}
else {
    $origen += "System32\FvSDK_x64.dll: no presente en esta maquina"
}
$origen += "fv-fps.exe SHA-256: $(Get-Sha256 -Ruta $destExe)"
Set-Content -LiteralPath (Join-Path $destDir 'ORIGEN.txt') -Value $origen -Encoding UTF8

Write-Ok "LEEME.md y ORIGEN.txt escritos en vendor/bin/frameview"
Write-Host "Sidecar de FPS FrameView listo en vendor/bin/frameview/fv-fps.exe."
exit 0
