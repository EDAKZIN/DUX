<#
.SYNOPSIS
    Descarga y compila el helper de temperatura de CPU de DUX en vendor/bin/lhm.

.DESCRIPTION
    Instala en vendor/bin/lhm:
      - LibreHardwareMonitorLib 0.9.6 (net472, win-x64) y sus dos dependencias de
        ejecucion (System.Memory 4.6.3 y System.Runtime.CompilerServices.Unsafe 6.1.2).
      - cpu-temp.exe, compilado con el csc.exe de .NET Framework 4.8 a partir de
        scripts/lhm-helper/cpu-temp.cs.
      - LEEME.md y LICENCIAS.

    Es idempotente: reutiliza los archivos ya instalados si su SHA-256 coincide. No
    necesita privilegios, no instala drivers ni servicios y no ejecuta nada. El driver
    PawnIO que necesita el helper para leer la CPU lo instala el usuario aparte si
    quiere activar la temperatura. Se puede ejecutar con Windows PowerShell 5.1 o
    PowerShell 7.

.PARAMETER Force
    Vuelve a descargar todo y recompila el helper.

.PARAMETER KeepCache
    Conserva los paquetes descargados en vendor/cache/lhm.
#>
[CmdletBinding()]
param(
    [switch]$Force,
    [switch]$KeepCache
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$destDir = Join-Path $repoRoot 'vendor\bin\lhm'
$cacheDir = Join-Path $repoRoot 'vendor\cache\lhm'
$sourceDir = Join-Path $PSScriptRoot 'lhm-helper'

# TLS 1.2 explicito para Windows PowerShell 5.1.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
Add-Type -AssemblyName System.IO.Compression.FileSystem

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
            $cliente.Headers.Add('User-Agent', 'DUX-fetch-lhm/1.0')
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

function Get-Cached {
    param(
        [string]$Url,
        [string]$NombreArchivo,
        [string]$Sha256
    )
    $ruta = Join-Path $cacheDir $NombreArchivo
    if (-not $Force -and (Test-Path -LiteralPath $ruta)) {
        if ((Get-Sha256 -Ruta $ruta) -eq $Sha256) {
            return $ruta
        }
        Remove-Item -LiteralPath $ruta -Force
    }
    Write-Host "    Descargando $Url"
    Save-Download -Url $Url -Destino $ruta -Sha256 $Sha256
    return $ruta
}

function Expand-Cache {
    param(
        [string]$Archivo,
        [string]$Nombre
    )
    $carpeta = Join-Path $cacheDir ("_tmp_" + $Nombre)
    if (Test-Path -LiteralPath $carpeta) {
        Remove-Item -LiteralPath $carpeta -Recurse -Force
    }
    [System.IO.Compression.ZipFile]::ExtractToDirectory($Archivo, $carpeta)
    return $carpeta
}

# Paquetes NuGet: cada uno aporta uno o mas archivos a vendor/bin/lhm.
$paquetes = @(
    @{
        Id = 'librehardwaremonitorlib'
        Version = '0.9.6'
        NupkgSha = '60db5e0d9135f4658b385cae139d3b9eaeac0a8e867d322d20b5dbe4c4039197'
        Miembros = @(
            @{ Source = 'runtimes/win-x64/lib/net472/LibreHardwareMonitorLib.dll'; Target = 'LibreHardwareMonitorLib.dll'; Sha = '6ebc194316536ba61af5be24508ad9fcbb2ecc685e716c12e787c79530f66bf0' }
        )
    },
    @{
        Id = 'system.memory'
        Version = '4.6.3'
        NupkgSha = '26078aeb758c9ae985e8bf851f973026061da6a5eb4837204d0c2d2204c72955'
        Miembros = @(
            @{ Source = 'lib/net462/System.Memory.dll'; Target = 'System.Memory.dll'; Sha = 'd5e8e4866f9cfa66f7765660f84b210198893e55335487afe5ebda342c0e913d' }
        )
    },
    @{
        Id = 'system.runtime.compilerservices.unsafe'
        Version = '6.1.2'
        NupkgSha = '5f6a7f53af3465f92beb6da873ebe0e496206c313313b98badee4355a6b25937'
        Miembros = @(
            @{ Source = 'lib/net462/System.Runtime.CompilerServices.Unsafe.dll'; Target = 'System.Runtime.CompilerServices.Unsafe.dll'; Sha = '08cbd7278b66f1e68425a82d4b97181a4130d93e3dd91831407aba7212ccdacf' }
        )
    }
)

New-Item -ItemType Directory -Force -Path $destDir | Out-Null
New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null

try {
    # 1. DLL de LibreHardwareMonitorLib y dependencias de ejecucion.
    foreach ($paquete in $paquetes) {
        Write-Paso "$($paquete.Id) $($paquete.Version)"
        $pendientes = @()
        foreach ($miembro in $paquete.Miembros) {
            $destino = Join-Path $destDir $miembro.Target
            $ok = (-not $Force) -and (Test-Path -LiteralPath $destino) -and ((Get-Sha256 -Ruta $destino) -eq $miembro.Sha)
            if (-not $ok) {
                $pendientes += $miembro
            }
        }
        if ($pendientes.Count -eq 0) {
            Write-Ok "ya instalado y con SHA-256 valido."
            continue
        }

        $url = "https://api.nuget.org/v3-flatcontainer/$($paquete.Id)/$($paquete.Version)/$($paquete.Id).$($paquete.Version).nupkg"
        $nupkg = Get-Cached -Url $url -NombreArchivo "$($paquete.Id).$($paquete.Version).nupkg" -Sha256 $paquete.NupkgSha
        $extraido = $null
        try {
            $extraido = Expand-Cache -Archivo $nupkg -Nombre "$($paquete.Id)-$($paquete.Version)"
            foreach ($miembro in $pendientes) {
                $relativo = $miembro.Source -replace '/', '\'
                $origen = Join-Path $extraido $relativo
                if (-not (Test-Path -LiteralPath $origen)) {
                    throw "no se encontro $($miembro.Source) dentro de $($paquete.Id).nupkg"
                }
                if ((Get-Sha256 -Ruta $origen) -ne $miembro.Sha) {
                    throw "SHA-256 inesperado para $($miembro.Source)"
                }
                $destino = Join-Path $destDir $miembro.Target
                Copy-Item -LiteralPath $origen -Destination "$destino.part" -Force
                Move-Item -LiteralPath "$destino.part" -Destination $destino -Force
                Write-Ok "instalado $($miembro.Target)."
            }
        }
        finally {
            if ($extraido -and (Test-Path -LiteralPath $extraido)) {
                Remove-Item -LiteralPath $extraido -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
        if (-not $KeepCache) {
            Remove-Item -LiteralPath $nupkg -Force -ErrorAction SilentlyContinue
        }
    }

    # 2. Compilacion del helper con .NET Framework 4.8 (C# 5).
    Write-Paso "Compilando cpu-temp.exe"
    $csc = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    if (-not (Test-Path -LiteralPath $csc)) {
        throw "no se encontro csc.exe de .NET Framework 4.8 en $csc"
    }
    $fuente = Join-Path $sourceDir 'cpu-temp.cs'
    if (-not (Test-Path -LiteralPath $fuente)) {
        throw "no se encontro el codigo del helper en $fuente"
    }
    $destinoExe = Join-Path $destDir 'cpu-temp.exe'
    $recompilar = $Force -or (-not (Test-Path -LiteralPath $destinoExe)) -or ((Get-Item -LiteralPath $fuente).LastWriteTimeUtc -gt (Get-Item -LiteralPath $destinoExe).LastWriteTimeUtc)
    if ($recompilar) {
        $compilado = Join-Path $destDir 'cpu-temp.build.exe'
        if (Test-Path -LiteralPath $compilado) {
            Remove-Item -LiteralPath $compilado -Force
        }
        $referencia = Join-Path $destDir 'LibreHardwareMonitorLib.dll'
        & $csc /nologo /optimize+ /target:winexe /platform:x64 "/out:$compilado" "/r:$referencia" /r:System.ServiceProcess.dll $fuente
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $compilado)) {
            throw "csc.exe fallo al compilar cpu-temp.cs (codigo $LASTEXITCODE)"
        }
        Move-Item -LiteralPath $compilado -Destination $destinoExe -Force
        Write-Ok "cpu-temp.exe compilado ($((Get-Item -LiteralPath $destinoExe).Length) bytes)."
    }
    else {
        Write-Ok "cpu-temp.exe ya esta actualizado."
    }

    # 3. Documentacion y licencias.
    Write-Paso "Documentacion y licencias"
    Copy-Item -LiteralPath (Join-Path $sourceDir 'LEEME.md') -Destination (Join-Path $destDir 'LEEME.md') -Force
    $licDestino = Join-Path $destDir 'LICENCIAS'
    New-Item -ItemType Directory -Force -Path $licDestino | Out-Null
    foreach ($licencia in Get-ChildItem -LiteralPath (Join-Path $sourceDir 'LICENCIAS') -Filter '*.txt') {
        Copy-Item -LiteralPath $licencia.FullName -Destination (Join-Path $licDestino $licencia.Name) -Force
    }
    Write-Ok "LEEME.md y LICENCIAS copiados."

    # 4. Verificacion final.
    Write-Paso "Verificando vendor/bin/lhm"
    $esperados = @(
        'cpu-temp.exe',
        'LibreHardwareMonitorLib.dll',
        'System.Memory.dll',
        'System.Runtime.CompilerServices.Unsafe.dll',
        'LEEME.md'
    )
    foreach ($nombre in $esperados) {
        $ruta = Join-Path $destDir $nombre
        if (-not (Test-Path -LiteralPath $ruta) -or ((Get-Item -LiteralPath $ruta).Length -le 0)) {
            throw "falta $nombre en vendor/bin/lhm"
        }
        Write-Ok "$nombre ($((Get-Item -LiteralPath $ruta).Length) bytes)"
    }
}
catch {
    Write-Host "ERROR: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}

Write-Host ''
Write-Host "Helper de temperatura de CPU listo en vendor/bin/lhm." -ForegroundColor Green
exit 0
