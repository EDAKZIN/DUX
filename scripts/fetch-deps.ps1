<#
.SYNOPSIS
    Descarga y verifica las dependencias externas de DUX en vendor/bin.

.DESCRIPTION
    Lee resources/sidecars.json, descarga cada archivo en vendor/cache, comprueba su
    SHA-256 y extrae o copia los binarios indicados en vendor/bin. Funciona con
    Windows PowerShell 5.1 y PowerShell 7.

    Los archivos comprimidos se borran de vendor/cache una vez instalados para no
    dejar restos grandes; use -KeepCache para conservarlos. Los ejecutables sueltos
    (archive "exe") se copian a vendor/bin y tambien se eliminan de la cache.

    El estado de lo instalado se guarda en vendor/state.json. Si un sidecar ya esta
    instalado con la misma version y hash, no se vuelve a descargar salvo -Force.

.PARAMETER Force
    Vuelve a descargar e instalar todos los sidecars ignorando la cache y el estado.

.PARAMETER KeepCache
    Conserva los archivos descargados en vendor/cache despues de instalarlos.
#>
[CmdletBinding()]
param(
    [switch]$Force,
    [switch]$KeepCache
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $repoRoot 'resources\sidecars.json'
$vendorDir = Join-Path $repoRoot 'vendor'
$cacheDir = Join-Path $vendorDir 'cache'
$binDir = Join-Path $vendorDir 'bin'
$modelsDir = Join-Path $vendorDir 'models'
$statePath = Join-Path $vendorDir 'state.json'

# Destino de un miembro: los targets con prefijo bin/ o models/ cuelgan de vendor;
# el resto va a vendor/bin como siempre.
function Get-DestinoSidecar {
    param([string]$Target)
    $relativo = $Target -replace '/', '\'
    $partes = $relativo -split '\\', 2
    if ($partes.Count -eq 2 -and ($partes[0] -eq 'bin' -or $partes[0] -eq 'models')) {
        return Join-Path $vendorDir $relativo
    }
    return Join-Path $binDir $relativo
}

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

function Write-Aviso {
    param([string]$Mensaje)
    Write-Host "    AVISO: $Mensaje" -ForegroundColor Yellow
}

function Write-ErrorDux {
    param([string]$Mensaje)
    Write-Host "    ERROR: $Mensaje" -ForegroundColor Red
}

function Get-Sha256 {
    param([string]$Ruta)
    return (Get-FileHash -LiteralPath $Ruta -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Save-Download {
    param(
        [string]$Url,
        [string]$Destino
    )
    $part = "$Destino.part"
    if (Test-Path -LiteralPath $part) {
        Remove-Item -LiteralPath $part -Force
    }
    $cliente = New-Object System.Net.WebClient
    $cliente.Headers.Add('User-Agent', 'DUX-fetch-deps/1.0')
    try {
        $cliente.DownloadFile($Url, $part)
    }
    finally {
        $cliente.Dispose()
    }
    if (-not (Test-Path -LiteralPath $part)) {
        throw "La descarga no genero el archivo $part"
    }
    Move-Item -LiteralPath $part -Destination $Destino -Force
}

function Invoke-Native {
    param(
        [string]$Exe,
        [string[]]$ExeArgs
    )
    # Evita que stderr de un proceso nativo se trate como error terminante en PS 5.1.
    $anterior = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $salida = & $Exe @ExeArgs 2>&1 | Out-String
        $codigo = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $anterior
    }
    return New-Object psobject -Property @{
        Salida = $salida.Trim()
        Codigo = $codigo
    }
}

function Read-Estado {
    if (-not (Test-Path -LiteralPath $statePath)) {
        return @{}
    }
    try {
        $texto = [System.IO.File]::ReadAllText($statePath, [System.Text.Encoding]::UTF8)
        $obj = $texto | ConvertFrom-Json
        $mapa = @{}
        foreach ($prop in $obj.PSObject.Properties) {
            $mapa[$prop.Name] = $prop.Value
        }
        return $mapa
    }
    catch {
        Write-Aviso "vendor/state.json no es valido; se reconstruira."
        return @{}
    }
}

function Save-Estado {
    param([hashtable]$Estado)
    $json = $Estado | ConvertTo-Json -Depth 6
    [System.IO.File]::WriteAllText($statePath, $json, (New-Object System.Text.UTF8Encoding($false)))
}

if (-not (Test-Path -LiteralPath $manifestPath)) {
    Write-ErrorDux "No existe el manifiesto: $manifestPath"
    exit 1
}

try {
    $manifest = [System.IO.File]::ReadAllText($manifestPath, [System.Text.Encoding]::UTF8) | ConvertFrom-Json
}
catch {
    Write-ErrorDux "No se pudo leer $manifestPath : $($_.Exception.Message)"
    exit 1
}

if (-not $manifest.sidecars -or $manifest.sidecars.Count -eq 0) {
    Write-ErrorDux "El manifiesto no contiene sidecars."
    exit 1
}

New-Item -ItemType Directory -Force -Path $vendorDir | Out-Null
New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
New-Item -ItemType Directory -Force -Path $binDir | Out-Null
New-Item -ItemType Directory -Force -Path $modelsDir | Out-Null

$tarExe = Join-Path $env:SystemRoot 'System32\tar.exe'
$estado = Read-Estado
$fallos = New-Object System.Collections.ArrayList
$total = $manifest.sidecars.Count
$indice = 0

foreach ($sidecar in $manifest.sidecars) {
    $indice++
    $nombre = [string]$sidecar.name
    $version = [string]$sidecar.version
    $hashEsperado = ([string]$sidecar.sha256).ToLowerInvariant()
    $archivo = [string]$sidecar.archive
    $url = [string]$sidecar.url
    $asset = Split-Path -Leaf ([Uri]$url).AbsolutePath
    $cachePath = Join-Path $cacheDir $asset

    Write-Paso "[$indice/$total] $nombre $version"

    # Comprobacion de idempotencia: estado, version, hash y todos los destinos presentes.
    if (-not $Force -and $estado.ContainsKey($nombre)) {
        $previo = $estado[$nombre]
        $destinosOk = $true
        foreach ($member in $sidecar.members) {
            $destino = Get-DestinoSidecar ([string]$member.target)
            if (-not (Test-Path -LiteralPath $destino)) {
                $destinosOk = $false
                break
            }
        }
        if ($destinosOk -and ([string]$previo.version -eq $version) -and ([string]$previo.sha256 -eq $hashEsperado)) {
            Write-Ok "ya instalado y sin cambios; no se descarga."
            continue
        }
    }

    try {
        # 1. Obtener el archivo en cache (o reutilizarlo si no hay -Force).
        $descargar = $true
        if (-not $Force -and (Test-Path -LiteralPath $cachePath)) {
            $hashCache = Get-Sha256 -Ruta $cachePath
            if ($hashCache -eq $hashEsperado) {
                Write-Ok "$asset ya estaba en cache con SHA-256 valido."
                $descargar = $false
            }
            else {
                Write-Aviso "El archivo en cache no coincide con el SHA-256 esperado; se descarta y se vuelve a descargar."
                Remove-Item -LiteralPath $cachePath -Force
            }
        }

        if ($descargar) {
            Write-Host "    Descargando $url"
            Save-Download -Url $url -Destino $cachePath
        }

        # 2. Verificar SHA-256 del archivo descargado.
        $hashReal = Get-Sha256 -Ruta $cachePath
        if ($hashReal -ne $hashEsperado) {
            Write-ErrorDux "SHA-256 invalido para $asset."
            Write-ErrorDux "  esperado: $hashEsperado"
            Write-ErrorDux "  obtenido: $hashReal"
            Remove-Item -LiteralPath $cachePath -Force -ErrorAction SilentlyContinue
            throw "El SHA-256 de $nombre no coincide; no se instala."
        }
        Write-Ok "SHA-256 verificado ($hashReal)."

        # 3. Extraer o copiar los miembros a vendor/bin.
        $tempDir = Join-Path $cacheDir ("_tmp_" + $nombre)
        if (Test-Path -LiteralPath $tempDir) {
            Remove-Item -LiteralPath $tempDir -Recurse -Force
        }

        try {
            if ($archivo -eq 'exe' -or $archivo -eq 'file') {
                foreach ($member in $sidecar.members) {
                    $target = [string]$member.target
                    $destino = Get-DestinoSidecar $target
                    $temporal = "$destino.part"
                    Copy-Item -LiteralPath $cachePath -Destination $temporal -Force
                    Move-Item -LiteralPath $temporal -Destination $destino -Force
                    Write-Ok "Instalado $target."
                }
            }
            elseif ($archivo -eq 'zip') {
                New-Item -ItemType Directory -Force -Path $tempDir | Out-Null
                Expand-Archive -LiteralPath $cachePath -DestinationPath $tempDir -Force
                foreach ($member in $sidecar.members) {
                    $relativo = ([string]$member.source) -replace '/', '\'
                    $origen = Join-Path $tempDir $relativo
                    if (-not (Test-Path -LiteralPath $origen)) {
                        throw "No se encontro '$($member.source)' dentro de $asset."
                    }
                    $target = [string]$member.target
                    $destino = Get-DestinoSidecar $target
                    $temporal = "$destino.part"
                    Copy-Item -LiteralPath $origen -Destination $temporal -Force
                    Move-Item -LiteralPath $temporal -Destination $destino -Force
                    Write-Ok "Instalado $target."
                }
            }
            elseif ($archivo -eq 'tgz') {
                if (-not (Test-Path -LiteralPath $tarExe)) {
                    throw "No se encontro tar.exe en $tarExe (requiere Windows 10 o superior)."
                }
                New-Item -ItemType Directory -Force -Path $tempDir | Out-Null
                $resTar = Invoke-Native -Exe $tarExe -ExeArgs @('-xzf', $cachePath, '-C', $tempDir)
                if ($resTar.Codigo -ne 0) {
                    throw "tar.exe fallo al extraer $asset (codigo $($resTar.Codigo)): $($resTar.Salida)"
                }
                foreach ($member in $sidecar.members) {
                    $relativo = ([string]$member.source) -replace '/', '\'
                    $origen = Join-Path $tempDir $relativo
                    if (-not (Test-Path -LiteralPath $origen)) {
                        throw "No se encontro '$($member.source)' dentro de $asset."
                    }
                    $target = [string]$member.target
                    $destino = Get-DestinoSidecar $target
                    $temporal = "$destino.part"
                    Copy-Item -LiteralPath $origen -Destination $temporal -Force
                    Move-Item -LiteralPath $temporal -Destination $destino -Force
                    Write-Ok "Instalado $target."
                }
            }
            else {
                throw "Tipo de archivo no soportado: '$archivo' (use exe, file, zip o tgz)."
            }
        }
        finally {
            if (Test-Path -LiteralPath $tempDir) {
                Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
            }
        }

        # 4. Guardar estado y limpiar el archivo de cache.
        $targets = @()
        foreach ($member in $sidecar.members) { $targets += [string]$member.target }
        $estado[$nombre] = [pscustomobject]@{
            version = $version
            sha256  = $hashEsperado
            targets = $targets
        }
        Save-Estado -Estado $estado

        if (-not $KeepCache) {
            # Se borra el comprimido o ejecutable descargado para no dejar restos grandes.
            Remove-Item -LiteralPath $cachePath -Force -ErrorAction SilentlyContinue
        }
    }
    catch {
        [void]$fallos.Add("$nombre : $($_.Exception.Message)")
        Write-ErrorDux $_.Exception.Message
    }
}

# Verificacion final con rutas explicitas de vendor/bin (nunca el PATH).
Write-Paso "Verificando binarios instalados en vendor/bin"

$comprobaciones = @(
    @{ Nombre = 'ffmpeg.exe'; Argumentos = @('-version') },
    @{ Nombre = 'ffprobe.exe'; Argumentos = @('-version') },
    @{ Nombre = 'yt-dlp.exe'; Argumentos = @('--version') },
    @{ Nombre = 'gallery-dl.exe'; Argumentos = @('--version') }
)

foreach ($check in $comprobaciones) {
    $exe = Join-Path $binDir $check.Nombre
    if (-not (Test-Path -LiteralPath $exe)) {
        [void]$fallos.Add("Falta $($check.Nombre) en vendor/bin.")
        Write-ErrorDux "No existe $exe"
        continue
    }
    try {
        $res = Invoke-Native -Exe $exe -ExeArgs $check.Argumentos
        if ($res.Codigo -ne 0 -or [string]::IsNullOrWhiteSpace($res.Salida)) {
            [void]$fallos.Add("$($check.Nombre) no respondio correctamente (codigo $($res.Codigo)).")
            Write-ErrorDux "$($check.Nombre) fallo (codigo $($res.Codigo))."
        }
        else {
            $primera = ($res.Salida -split "`r?`n")[0]
            Write-Ok "$($check.Nombre) $($check.Argumentos -join ' ') -> $primera"
        }
    }
    catch {
        [void]$fallos.Add("$($check.Nombre): $($_.Exception.Message)")
        Write-ErrorDux "No se pudo ejecutar $($check.Nombre): $($_.Exception.Message)"
    }
}

$pdfium = Join-Path $binDir 'pdfium.dll'
if (-not (Test-Path -LiteralPath $pdfium) -or ((Get-Item -LiteralPath $pdfium).Length -le 0)) {
    [void]$fallos.Add("Falta pdfium.dll en vendor/bin.")
    Write-ErrorDux "No existe pdfium.dll o esta vacio en vendor/bin."
}
else {
    Write-Ok "pdfium.dll presente ($((Get-Item -LiteralPath $pdfium).Length) bytes)."
}

# Motor y modelo de IA para quitar el fondo (opcionales si se usa el modo por color).
$onnx = Join-Path $binDir 'onnxruntime.dll'
if (-not (Test-Path -LiteralPath $onnx) -or ((Get-Item -LiteralPath $onnx).Length -le 0)) {
    [void]$fallos.Add("Falta onnxruntime.dll en vendor/bin.")
    Write-ErrorDux "No existe onnxruntime.dll o esta vacio en vendor/bin."
}
else {
    Write-Ok "onnxruntime.dll presente ($((Get-Item -LiteralPath $onnx).Length) bytes)."
}
$modelo = Join-Path $modelsDir 'isnet-general-use.onnx'
if (-not (Test-Path -LiteralPath $modelo) -or ((Get-Item -LiteralPath $modelo).Length -le 0)) {
    [void]$fallos.Add("Falta isnet-general-use.onnx en vendor/models.")
    Write-ErrorDux "No existe isnet-general-use.onnx o esta vacio en vendor/models."
}
else {
    Write-Ok "isnet-general-use.onnx presente ($((Get-Item -LiteralPath $modelo).Length) bytes)."
}

# Helper portable de temperatura de CPU (vendor/bin/lhm): DLLs de LibreHardwareMonitorLib,
# dependencias de ejecucion y compilacion de cpu-temp.exe. No instala drivers ni pide
# permisos; si se omite, el resto de DUX sigue funcionando y la temperatura queda en N/D.
Write-Paso "Helper de temperatura de CPU (vendor/bin/lhm)"
$lhmScript = Join-Path $PSScriptRoot 'fetch-lhm.ps1'
if (Test-Path -LiteralPath $lhmScript) {
    $anterior = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $lhmScript
        $codigoLhm = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $anterior
    }
    if ($codigoLhm -ne 0) {
        [void]$fallos.Add("cpu-temp (vendor/bin/lhm): fetch-lhm.ps1 fallo con codigo $codigoLhm.")
    }
}
else {
    [void]$fallos.Add("Falta scripts/fetch-lhm.ps1.")
}

# PresentMon portable (vendor/bin/presentmon): sidecar opcional para FPS. Solo descarga y
# verifica el ejecutable; no se ejecuta ni pide permisos. Si se omite, FPS queda en N/D.
Write-Paso "PresentMon para FPS (vendor/bin/presentmon)"
$presentmonScript = Join-Path $PSScriptRoot 'fetch-presentmon.ps1'
if (Test-Path -LiteralPath $presentmonScript) {
    $anterior = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $presentmonScript
        $codigoPresentmon = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $anterior
    }
    if ($codigoPresentmon -ne 0) {
        [void]$fallos.Add("PresentMon (vendor/bin/presentmon): fetch-presentmon.ps1 fallo con codigo $codigoPresentmon.")
    }
}
else {
    [void]$fallos.Add("Falta scripts/fetch-presentmon.ps1.")
}

if ($fallos.Count -gt 0) {
    Write-Host ''
    Write-Host "fetch-deps termino con $($fallos.Count) error(es):" -ForegroundColor Red
    foreach ($f in $fallos) {
        Write-Host "  - $f" -ForegroundColor Red
    }
    exit 1
}

Write-Host ''
Write-Host "Dependencias de DUX listas en vendor/bin y vendor/models." -ForegroundColor Green
exit 0
