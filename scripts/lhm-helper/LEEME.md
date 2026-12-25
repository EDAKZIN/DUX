# Helper de temperatura de CPU de DUX

`cpu-temp.exe` lee la temperatura real de la CPU (paquete/nucleo) con
**LibreHardwareMonitorLib 0.9.6** y el driver **PawnIO**, y la publica en
`<datos>\data\cpu_temp.txt` para que `dux-sensors` la muestre en
`MetricKind::CpuTemperature` (Rendimiento y HUD).

En equipos donde el firmware no expone zonas térmicas ACPI (WMI/PDH devuelven vacío,
como en este Ryzen 5 2600), esta es la única vía fiable sin depender del firmware.

**El helper es portable y no instala nada.** No instala drivers, servicios, tareas ni
toca el registro. Para leer la temperatura necesita el driver **PawnIO 2.2.0** ya
instalado en el sistema (lo instala el usuario aparte, desde
https://github.com/namazso/PawnIO.Setup/releases). Sin PawnIO el helper no escribe
temperatura y DUX muestra N/D. La activación la hace el usuario una sola vez con el
botón explícito de DUX (que pide UAC); DUX nunca lanza el helper automáticamente al
arrancar.

## Contenido

| Archivo | Tamaño | Origen / versión | Licencia |
|---|---|---|---|
| `cpu-temp.exe` | ~12 KB | Compilado de `scripts/lhm-helper/cpu-temp.cs` (csc de .NET Framework 4.8, x64) | Código de DUX |
| `LibreHardwareMonitorLib.dll` | 1 203 200 B | NuGet `LibreHardwareMonitorLib` **0.9.6**, `runtimes/win-x64/lib/net472` (commit `3d331e33`, https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) | MPL-2.0 |
| `System.Memory.dll` | 145 200 B | NuGet `System.Memory` **4.6.3**, `lib/net462` | MIT |
| `System.Runtime.CompilerServices.Unsafe.dll` | 19 256 B | NuGet `System.Runtime.CompilerServices.Unsafe` **6.1.2** (ensamblado 6.0.3.0), `lib/net462` | MIT |
| `LICENCIAS/` | — | Textos completos MPL-2.0 y MIT | — |
| `LEEME.md` | — | Este archivo | — |

SHA-256 verificados por `scripts/fetch-lhm.ps1`:

- `librehardwaremonitorlib.0.9.6.nupkg`: `60db5e0d9135f4658b385cae139d3b9eaeac0a8e867d322d20b5dbe4c4039197`
- `LibreHardwareMonitorLib.dll`: `6ebc194316536ba61af5be24508ad9fcbb2ecc685e716c12e787c79530f66bf0`
- `system.memory.4.6.3.nupkg`: `26078aeb758c9ae985e8bf851f973026061da6a5eb4837204d0c2d2204c72955`
- `System.Memory.dll`: `d5e8e4866f9cfa66f7765660f84b210198893e55335487afe5ebda342c0e913d`
- `system.runtime.compilerservices.unsafe.6.1.2.nupkg`: `5f6a7f53af3465f92beb6da873ebe0e496206c313313b98badee4355a6b25937`
- `System.Runtime.CompilerServices.Unsafe.dll`: `08cbd7278b66f1e68425a82d4b97181a4130d93e3dd91831407aba7212ccdacf`

Solo se necesitan esas tres DLL además del ejecutable: el helper abre únicamente el
hardware de CPU (`Computer.IsCpuEnabled = true`), así que HidSharp, DiskInfoToolkit,
RAMSPDToolkit, System.Management, etc. no se cargan y no se distribuyen.

Requisitos: Windows 10/11 x64 con .NET Framework 4.8 (viene de serie), sin instalar
ningún runtime .NET adicional. Para obtener lecturas reales hace falta además:
- el usuario debe haber instalado **PawnIO 2.2.0** por su cuenta; y
- el helper debe ejecutarse elevado (lo pide DUX con el verbo `runas`).

## Cómo se genera

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-lhm.ps1
```

Descarga los paquetes de NuGet, verifica los SHA-256, copia las DLL, compila
`cpu-temp.exe` con `C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe` y copia
este LEEME y las licencias a `vendor/bin/lhm/`. No pide permisos ni ejecuta nada.

## Protocolo

Uso: `cpu-temp.exe <pid_dux|0> [archivo_salida]`

- `pid_dux`: PID de DUX (el lanzador pasa `GetCurrentProcessId()`). El helper comprueba
  cada 2 s que ese proceso siga vivo; cuando desaparece, borra el archivo de salida y
  termina. Con `0` no hay proceso asociado y termina a los 10 minutos.
- `archivo_salida`: por defecto
  `<DUX_DATA_DIR o %LOCALAPPDATA%\DUX>\data\cpu_temp.txt`. DUX pasa siempre su ruta
  explícita (`dux_core::paths::Paths::from_env().data_dir().join("cpu_temp.txt")`).
- Salida: texto plano con una línea `"64.9\n"` (un decimal, cultura invariante), escrita
  de forma atómica (`.tmp` + `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`).
- Frecuencia: actualiza cada 2 s. DUX acepta el valor solo si el archivo se modificó en
  los últimos 10 s y está en rango plausible (`-40..150 °C`); si está más viejo, N/D.
- Registro: `<carpeta de salida>\cpu_temp.log` (inicio, si PawnIO está o no, sensor
  elegido, primera lectura, errores y fin; máximo 128 KiB, se reinicia al superarlo).
- Instancia única: mutex con nombre `Local\DUX.CpuTempHelper`. Si ya hay otra instancia,
  espera hasta 3,5 s a que termine (p. ej. la de un DUX anterior) y si sigue viva sale.
- Ventana: ninguna (`/target:winexe` y lanzado con `SW_HIDE`).
- Comprobaciones antes de leer: token elevado, PawnIO instalado (clave
  `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO`) y servicio
  `PawnIO` arrancado. No descarga ni instala nada.
- Sensor preferido: `Core (Tctl/Tdie)` en AMD, `CPU Package` en Intel y, como respaldo,
  el sensor de temperatura de CPU más caliente con valor `> 0.1 °C` y `<= 150 °C`.
- Códigos de salida: 0 correcto o DUX ya no existe; 2 uso incorrecto; 3 PawnIO no
  instalado; 4 fallo abriendo LibreHardwareMonitor; 5 sin elevación.

## Elevación

PawnIO solo permite abrir su dispositivo a un proceso con token elevado. Si el helper
se ejecuta sin elevar, termina con código 5 (no abre ningún diálogo). Si se ejecuta
elevado pero falta PawnIO, termina con código 3. Sin PawnIO/elevación,
LibreHardwareMonitorLib devuelve `Core (Tctl/Tdie) = 0 °C`, que el helper descarta.

Prueba manual (pide UAC una vez; solo si PawnIO ya está instalado):

```powershell
$helper = "$PWD\vendor\bin\lhm\cpu-temp.exe"
Start-Process -FilePath $helper -ArgumentList "$PID", "$env:LOCALAPPDATA\DUX\data\cpu_temp.txt" -Verb RunAs
# equivalente al botón "Activar temperatura de CPU" de DUX
Get-Content "$env:LOCALAPPDATA\DUX\data\cpu_temp.txt"
Get-Content "$env:LOCALAPPDATA\DUX\data\cpu_temp.log"
```

Instalar o desinstalar PawnIO (decisión del usuario, fuera de DUX):

```powershell
# Instalar (pide UAC): https://github.com/namazso/PawnIO.Setup/releases (2.2.0)
# Desinstalar (pide UAC):
& "C:\Program Files\PawnIO\uninstall.exe" -uninstall -silent
```

## Por qué no se instala ningún driver

En este tipo de equipos la temperatura de la CPU (Ryzen SMU / MSR) solo es accesible
desde anillo 0. No hay vía en modo usuario sin driver y el firmware no expone zonas
ACPI (WMI/PDH vacíos). Alternativas descartadas por DUX:

- **WinRing0 embebido** (LibreHardwareMonitorLib 0.9.4 y anteriores): crea un servicio
  de kernel y extrae `WinRing0x64.sys`; además Microsoft lo incluye en su lista de
  drivers vulnerables bloqueados y Defender lo marca.
- **Cargar un driver temporal con `NtLoadDriver`/servicio y borrarlo al salir**: sigue
  siendo instalar un driver de kernel en el sistema (y deja rastro si el proceso muere
  de forma anormal).

Por eso el helper no instala nada: si el usuario quiere temperatura real de CPU debe
instalar **PawnIO 2.2.0** aparte (driver firmado, MPL/GPL, usado también por
LibreHardwareMonitor, FanControl u OpenRGB) y después activar la temperatura desde DUX.
Sin PawnIO, DUX muestra N/D en `CpuTemperature` y el resto de métricas funcionan igual.

## Licencias

- **LibreHardwareMonitorLib 0.9.6**: MPL-2.0. Se distribuye la DLL sin modificar; el
  código fuente está en https://github.com/LibreHardwareMonitor/LibreHardwareMonitor
  (commit `3d331e3370efb858411f19511373eff65a218701`). Texto en
  `LICENCIAS/LibreHardwareMonitorLib-MPL-2.0.txt`.
- **System.Memory 4.6.3** y **System.Runtime.CompilerServices.Unsafe 6.1.2**: MIT
  (.NET Foundation). Texto en `LICENCIAS/dotnet-runtime-MIT.txt`.
- **PawnIO**: GPL-2.0, proyecto externo (https://github.com/namazso/PawnIO). No se
  distribuye con DUX ni se enlaza con el helper; el usuario lo instala aparte si lo
  necesita.
