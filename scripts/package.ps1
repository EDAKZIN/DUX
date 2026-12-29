<#
.SYNOPSIS
    Compila DUX en release y genera el instalador NSIS en dist\.

.DESCRIPTION
    Comprueba los sidecars propios de vendor\bin, compila dux.exe en release, prepara
    dist\stage (dux.exe, bin\ y docs\) y compila resources\installer.nsi con un NSIS
    portable propio guardado en vendor\nsis. Si NSIS falta, se descarga y se verifica su
    SHA-256; no se usa ninguna instalación global ni la de otros programas.

    Deja en dist\ el instalador DUX-<version>-x64-setup.exe y su archivo .sha256.

.PARAMETER SkipBuild
    No recompila: usa target\release\dux.exe si ya existe.

.PARAMETER KeepStage
    Conserva dist\stage después de compilar el instalador.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [switch]$KeepStage
)

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

function Write-Paso {
    param([string]$Mensaje)
    Write-Host "==> $Mensaje" -ForegroundColor Cyan
}

function Get-Sha256 {
    param([string]$Ruta)
    return (Get-FileHash -LiteralPath $Ruta -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Save-Download {
    param([string]$Url, [string]$Destino, [string]$Referer = '')
    $parte = "$Destino.part"
    if (Test-Path -LiteralPath $parte) { Remove-Item -LiteralPath $parte -Force }
    $cliente = New-Object System.Net.WebClient
    $cliente.Headers.Add('User-Agent', 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)')
    if ($Referer) { $cliente.Headers.Add('Referer', $Referer) }
    try {
        $cliente.DownloadFile($Url, $parte)
    } finally {
        $cliente.Dispose()
    }
    Move-Item -LiteralPath $parte -Destination $Destino -Force
}

function Test-Zip {
    param([string]$Ruta)
    if (-not (Test-Path -LiteralPath $Ruta)) { return $false }
    $stream = [System.IO.File]::OpenRead($Ruta)
    try {
        $cabecera = New-Object byte[] 2
        [void]$stream.Read($cabecera, 0, 2)
        return ($cabecera[0] -eq 0x50 -and $cabecera[1] -eq 0x4b)
    } finally {
        $stream.Dispose()
    }
}

# SourceForge responde con una página intermedia ("descargando en 5 s") en vez del archivo:
# si lo descargado no es un zip, se sigue el enlace de esa página.
function Save-SourceForge {
    param([string]$Url, [string]$Destino)
    Save-Download $Url $Destino 'https://sourceforge.net/'
    if (Test-Zip $Destino) { return }
    $html = Get-Content -LiteralPath $Destino -Raw -Encoding UTF8
    $coincidencia = [regex]::Match($html, 'content="5;\s*url=([^"]+)"')
    if (-not $coincidencia.Success) { throw 'SourceForge no devolvió el archivo ni el enlace de descarga.' }
    $directa = $coincidencia.Groups[1].Value.Replace('&amp;', '&')
    Save-Download $directa $Destino 'https://sourceforge.net/'
    if (-not (Test-Zip $Destino)) { throw 'SourceForge no devolvió un zip válido.' }
}

function Get-WorkspaceVersion {
    $lineas = Get-Content -LiteralPath (Join-Path $repoRoot 'Cargo.toml') -Encoding UTF8
    $enSeccion = $false
    foreach ($linea in $lineas) {
        $limpia = $linea.Trim()
        if ($limpia -eq '[workspace.package]') { $enSeccion = $true; continue }
        if ($enSeccion -and $limpia.StartsWith('[')) { break }
        if ($enSeccion -and $limpia -match '^version\s*=\s*"([^"]+)"$') { return $Matches[1] }
    }
    throw 'No se encontró [workspace.package] version en Cargo.toml'
}

# NSIS portable propio del proyecto (no se reutiliza el de Tauri/GDR ni una instalación global).
$nsisVersion = '3.11'
$nsisUrl = 'https://sourceforge.net/projects/nsis/files/NSIS%203/3.11/nsis-3.11.zip/download'
$nsisSha = 'c7d27f780ddb6cffb4730138cd1591e841f4b7edb155856901cdf5f214394fa1'

function Get-Makensis {
    $nsisDir = Join-Path $vendorDir 'nsis'
    $makensis = Join-Path $nsisDir 'makensis.exe'
    if (Test-Path -LiteralPath $makensis) { return $makensis }

    Write-Paso "Descargando NSIS $nsisVersion portable a vendor\nsis"
    $zip = Join-Path $cacheDir "nsis-$nsisVersion.zip"
    New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
    if ((Test-Zip $zip) -and (Get-Sha256 $zip) -eq $nsisSha) {
        # Ya está descargado y verificado.
    } else {
        Save-SourceForge $nsisUrl $zip
    }
    $hash = Get-Sha256 $zip
    if ($hash -ne $nsisSha) {
        throw "El SHA-256 de NSIS no coincide (esperado $nsisSha, obtenido $hash)."
    }
    $tmp = Join-Path $vendorDir 'nsis-tmp'
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    Expand-Archive -LiteralPath $zip -DestinationPath $tmp -Force
    $root = $null
    if ((Test-Path -LiteralPath (Join-Path $tmp 'makensis.exe')) -and (Test-Path -LiteralPath (Join-Path $tmp 'Include'))) {
        $root = Get-Item -LiteralPath $tmp
    } else {
        $root = Get-ChildItem -LiteralPath $tmp -Recurse -Directory |
            Where-Object {
                (Test-Path -LiteralPath (Join-Path $_.FullName 'makensis.exe')) -and
                (Test-Path -LiteralPath (Join-Path $_.FullName 'Include'))
            } |
            Select-Object -First 1
    }
    if (-not $root) { throw 'El zip de NSIS no contiene una carpeta con makensis.exe e Include.' }
    if (Test-Path -LiteralPath $nsisDir) { Remove-Item -LiteralPath $nsisDir -Recurse -Force }
    Move-Item -LiteralPath $root.FullName -Destination $nsisDir
    if ($root.FullName -ne $tmp) {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (-not (Test-Path -LiteralPath $makensis)) { throw 'No quedó makensis.exe en vendor\nsis.' }
    return $makensis
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$vendorDir = Join-Path $repoRoot 'vendor'
$cacheDir = Join-Path $vendorDir 'cache'
$binDir = Join-Path $vendorDir 'bin'
$resourcesDir = Join-Path $repoRoot 'resources'
$distDir = Join-Path $repoRoot 'dist'
$stageDir = Join-Path $distDir 'stage'
$version = Get-WorkspaceVersion

$requeridos = @(
    'ffmpeg.exe', 'ffprobe.exe', 'yt-dlp.exe', 'gallery-dl.exe', 'pdfium.dll',
    'frameview\fv-fps.exe', 'presentmon\PresentMon.exe'
)
$faltan = @($requeridos | Where-Object { -not (Test-Path -LiteralPath (Join-Path $binDir $_)) })
if ($faltan.Count -gt 0) {
    throw ("Faltan sidecars en vendor\bin: " + ($faltan -join ', ') +
        ". Ejecuta scripts\fetch-deps.ps1, scripts\fetch-presentmon.ps1 y scripts\build-fps-helper.ps1.")
}

Push-Location $repoRoot
try {
    if (-not $SkipBuild) {
        Write-Paso "Compilando DUX $version en release (LTO; puede tardar varios minutos)"
        & cargo build --release -p dux
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release falló ($LASTEXITCODE)." }
    }
    $exe = Join-Path $repoRoot 'target\release\dux.exe'
    if (-not (Test-Path -LiteralPath $exe)) {
        throw 'No existe target\release\dux.exe; ejecuta el script sin -SkipBuild.'
    }

    Write-Paso "Preparando contenido en dist\stage"
    if (Test-Path -LiteralPath $stageDir) { Remove-Item -LiteralPath $stageDir -Recurse -Force }
    $stageBin = Join-Path $stageDir 'bin'
    $stageDocs = Join-Path $stageDir 'docs'
    $stageLic = Join-Path $stageDocs 'licenses'
    New-Item -ItemType Directory -Force -Path $stageBin, $stageLic | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $stageDir 'dux.exe') -Force
    Copy-Item -Path (Join-Path $binDir '*') -Destination $stageBin -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination (Join-Path $stageDocs 'LICENSE') -Force
    Copy-Item -LiteralPath (Join-Path $resourcesDir 'THIRD_PARTY.md') -Destination (Join-Path $stageDocs 'THIRD_PARTY.md') -Force
    Copy-Item -Path (Join-Path $resourcesDir 'licenses\*') -Destination $stageLic -Force

    Write-Paso 'Listando licencias de las crates de Rust'
    # cargo metadata se redirige a un archivo para leer su UTF-8 sin depender de la consola.
    $jsonCrates = Join-Path ([System.IO.Path]::GetTempPath()) "dux-cargo-metadata-$PID.json"
    $errCrates = "$jsonCrates.err"
    try {
        $metaProceso = Start-Process -FilePath 'cargo' -WorkingDirectory $repoRoot -Wait -PassThru -NoNewWindow `
            -ArgumentList @('metadata', '--format-version', '1', '--offline') `
            -RedirectStandardOutput $jsonCrates -RedirectStandardError $errCrates
        if ($metaProceso.ExitCode -ne 0) {
            throw "cargo metadata falló ($($metaProceso.ExitCode)): $(Get-Content -LiteralPath $errCrates -Raw -ErrorAction SilentlyContinue)"
        }
        $json = Get-Content -LiteralPath $jsonCrates -Raw -Encoding UTF8
        # ConvertFrom-Json de PowerShell 5.1 no admite claves que solo difieren en mayúsculas
        # (cargo metadata tiene features como USB y usb): se usa un diccionario en ese caso.
        if ($PSVersionTable.PSVersion.Major -ge 6) {
            $meta = $json | ConvertFrom-Json -AsHashtable
        } else {
            Add-Type -AssemblyName System.Web.Extensions
            $serializador = New-Object System.Web.Script.Serialization.JavaScriptSerializer
            $serializador.MaxJsonLength = [int]::MaxValue
            $meta = $serializador.DeserializeObject($json)
        }
        $lineas = New-Object System.Collections.Generic.List[string]
        $lineas.Add('Rust crates distributed inside dux.exe (third-party registry packages)')
        $lineas.Add('')
        $paquetes = $meta['packages'] |
            Where-Object { $_['source'] -and $_['source'] -like 'registry+*' } |
            Sort-Object { $_['name'] }, { $_['version'] }
        foreach ($paquete in $paquetes) {
            $licencia = if ($paquete['license']) { $paquete['license'] } else { 'see package' }
            $origen = if ($paquete['repository']) { $paquete['repository'] } else { $paquete['homepage'] }
            $linea = "{0} {1} | {2}" -f $paquete['name'], $paquete['version'], $licencia
            if ($origen) { $linea = "$linea | $origen" }
            $lineas.Add($linea)
        }
        Set-Content -LiteralPath (Join-Path $stageLic 'rust-crates.txt') -Value $lineas -Encoding UTF8
    } catch {
        Write-Warning "No se pudieron listar las crates de Rust: $($_.Exception.Message)"
    } finally {
        Remove-Item -LiteralPath $jsonCrates, $errCrates -Force -ErrorAction SilentlyContinue
    }

    $makensis = Get-Makensis
    $nsi = Join-Path $resourcesDir 'installer.nsi'
    $icono = Join-Path $resourcesDir 'dux.ico'
    $salida = Join-Path $distDir ("DUX-{0}-x64-setup.exe" -f $version)
    if (Test-Path -LiteralPath $salida) { Remove-Item -LiteralPath $salida -Force }
    Write-Paso "Compilando instalador NSIS (LZMA; puede tardar unos minutos)"
    & $makensis "/DVERSION=$version" "/DSTAGE=$stageDir" "/DOUTFILE=$salida" "/DICON=$icono" "/DRESOURCES=$resourcesDir" $nsi
    if ($LASTEXITCODE -ne 0) { throw "makensis falló ($LASTEXITCODE)." }
    if (-not (Test-Path -LiteralPath $salida)) { throw "No se generó el instalador en $salida." }

    $hash = Get-Sha256 $salida
    Set-Content -LiteralPath "$salida.sha256" -Value ("{0}  {1}" -f $hash, (Split-Path -Leaf $salida)) -Encoding ASCII
    if (-not $KeepStage) { Remove-Item -LiteralPath $stageDir -Recurse -Force }
    $tamano = [math]::Round((Get-Item -LiteralPath $salida).Length / 1MB, 1)
    Write-Paso "Instalador listo: $salida ($tamano MB)"
    Write-Paso "SHA-256: $hash"
} finally {
    Pop-Location
}
