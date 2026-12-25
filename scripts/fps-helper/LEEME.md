# Sidecar de FPS con NVIDIA FrameView SDK (`fv-fps.exe`)

`fv_fps.cpp` es el codigo fuente del sidecar que usa DUX para leer FPS reales por proceso
**sin privilegios de administrador** cuando la maquina tiene instalado NVIDIA App con su
NVIDIA FrameView SDK. `crates/sensors/src/fps.rs` lo lanza como backend primario y deja
PresentMon como respaldo.

## Como funciona

1. DUX ejecuta `fv-fps.exe <pid_dux>` con `CREATE_NO_WINDOW` y le pasa por `stdin` una
   tuberia que mantiene abierta mientras la captura esta activa.
2. El sidecar llama a `FvSDK_Initialize`, `FvSDK_CreateSession` y `FvSDK_StartSession`.
   El SDK dispara el arranque del servicio `FvSvc` ("NVIDIA FrameView SDK service",
   LocalSystem) mediante su trigger ETW; **no hace falta UAC ni que el overlay Alt+R este
   abierto**. El servicio lanza su contenedor y `PresentMon_x64.exe` como SYSTEM, que es
   quien captura ETW y la telemetria.
   - `FvSDK_StartSession` devuelve `0x14` (`FV_SDK_SESSION_IN_PROGRESS`) en el flujo normal:
     es un resultado **valido** (la sesion queda iniciada); no hay que abortar. Si
     `CreateSession`/`StartSession` fallan por una carrera con el arranque del servicio, se
     reintenta la creacion completa (hasta 12 intentos, 300 ms entre ellos).
3. Con `FvSDK_EnableMetrics` se suscriben `eAvgFPS`, `eFPSLow` (1 % low), `eFPS99`,
   `eRenderPresentLatency` y `eProcessName`.
4. Cada ~400 ms llama a `FvSDK_SampleData(DONOTWAIT)` y lee las metricas con
   `FvSDK_ReadData` (primera llamada para contar, segunda con buffer; el campo `version` de
   `Samples` debe ser el que pone el constructor del header). Descarta:
   - `dwm.exe` (el compositor de Windows aparece siempre con el refresco del monitor);
   - el propio sidecar y el PID de DUX;
   - procesos de otra sesion de Windows (`ProcessIdToSessionId`);
   - `fps` no finito, `<= 0` o `>= 9000` (el SDK usa `9999` como centinela de "sin datos").
   Si un proceso tiene varios swapchains, se queda con el de mas FPS.
5. Escribe por **stdout**, una linea por proceso y ciclo:
   ```
   fps,<pid>,<nombre>,<avg_fps>,<low1_fps>,<p99_fps>,<latencia_ms>
   ```
   y al terminar cada ciclo escribe `tick`. Antes del primer ciclo escribe `ready`.
   Cualquier otro texto va a `stderr` (errores del SDK).
6. La seleccion final (PID en primer plano si tiene datos; si no, el de mas FPS) y el
   filtrado de frescura los hace `crates/sensors/src/fps.rs` sobre esas lineas.
7. El sidecar termina de forma ordenada (`FvSDK_StopSession`, `FvSDK_DestroySession`,
   `FvSDK_Shutdown`) cuando:
   - DUX cierra su extremo de `stdin` (EOF) al pulsar desactivar FPS o al salir;
   - muere el proceso `<pid_dux>` (se vigila con `OpenProcess(SYNCHRONIZE)`);
   - `stdout` deja de poder escribirse (DUX murio).
   Al cerrar la sesion, el SDK emite el evento `StopSession` y `FvSvc` se detiene solo
   (unos segundos despues). Si el sidecar muere de golpe (sin `StopSession`) `FvSvc` puede
   quedar arrancada hasta que el SDK/servicio la paran; por eso DUX cierra `stdin` antes de
   matarlo.

## Compilacion

Desde la raiz del repo:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-fps-helper.ps1
```

- Requiere **NVIDIA App / FrameView SDK instalado en la maquina de compilacion**: usa
  `C:\Program Files\NVIDIA Corporation\FrameViewSDK\SDK\Public_Release\FvSDK.h` y
  `FvSDK_x64.lib` (se puede pasar otra carpeta con `-SdkDir`). El SDK se instala con NVIDIA
  App 11.x (paquete `FrameViewSdk`); no se descarga ni se instala desde este script.
- Requiere **MSVC x64** (Visual Studio Build Tools, `cl.exe` + `vcvars64.bat`). En esta
  maquina: `C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat`
  (MSVC 14.50). El script localiza `vcvars64.bat` con `vswhere` o rutas conocidas.
- Flags: `/EHsc /O2 /MT /W3 /utf-8 /DUNICODE /D_UNICODE`. Con `/MT` el ejecutable no depende
  de VC++ Redistributable. El enlazado contra `FvSDK_x64.lib` solo deja dependencia de
  `KERNEL32.dll`; el envoltorio C++ de NVIDIA carga `FvSDK_x64.dll` en tiempo de ejecucion
  (en `C:\Windows\System32\FvSDK_x64.dll`, instalado por NVIDIA App).
- Salida: `vendor\bin\frameview\fv-fps.exe`, `LEEME.md` y `ORIGEN.txt` (SHA-256 del fuente,
  `FvSDK_x64.lib`, `FvSDK_x64.dll` y del ejecutable). `vendor/` esta ignorado por git.
- El script es idempotente: si `fv-fps.exe` es mas nuevo que el fuente y que la libreria no
  recompila (usar `-Force` para forzar).

## Requisitos en ejecucion

- Windows x64.
- NVIDIA App 11.x (o FrameView SDK) instalado: servicio `FvSvc` existente y no deshabilitado
  (`HKLM\SYSTEM\CurrentControlSet\Services\FvSvc`, `Start != 4`) y
  `C:\Windows\System32\FvSDK_x64.dll` presente. No hace falta que el overlay Alt+R este
  activo ni iniciar sesion en NVIDIA App.
- Si `FvSvc` esta deshabilitado, `FvSDK_Initialize`/`StartSession` fallan (`FV_SERVICE_ERROR`
  0x7 u otro) y `fps.rs` cae a PresentMon o a N/D con el mensaje de error.
- Solo NVIDIA. En equipos AMD/Intel o sin NVIDIA App, este sidecar no se usa.

## Licencia y atribucion

- `fv_fps.cpp`, `LEEME.md` y `scripts/build-fps-helper.ps1` son codigo propio de DUX.
- `FvSDK.h`, `FvSDK_x64.lib`, `FvSDK_x64.dll`, `nvfvsdksvc_x64.exe` y el resto de
  FrameView SDK son propiedad de **NVIDIA Corporation** y se rigen por el
  *NVIDIA Software Developer License Agreement* y el *FrameView Supplement* que NVIDIA
  App instala en `C:\Program Files\NVIDIA Corporation\FrameViewSDK\EULA.txt`
  (`...\FrameView SDK License (3Sept2020).docx`). No son open source.
- El repositorio de DUX **no** incluye ni redistribuye archivos del SDK: solo el codigo
  fuente del sidecar y el script que lo compila contra el SDK ya instalado. El
  `fv-fps.exe` generado en `vendor/bin/frameview/` enlaza los envoltorios estaticos de
  `FvSDK_x64.lib` y usa el `FvSDK_x64.dll` instalado por NVIDIA App. Si DUX se distribuye
  fuera de esta maquina, revisar el EULA de NVIDIA antes de empaquetar el ejecutable;
  el suplemento FrameView declara que las partes del SDK son distribuibles bajo el acuerdo
  ("The following portions of the SDK are distributable under the Agreement: any part of
  the SDK", version 3 sept 2020), con las obligaciones de atribucion y uso del acuerdo.
- No se ha hecho ingenieria inversa del SDK: la integracion usa solo `FvSDK.h` y el
  comportamiento publico del cliente de pruebas de NVIDIA.

## Limitaciones conocidas

- El SDK es de NVIDIA y propietario; cambios de version de NVIDIA App/FrameView SDK pueden
  cambiar cabeceras o comportamiento. El DLL/header se toma de la instalacion local; si
  NVIDIA App se actualiza, recompilar con `-Force`.
- El sidecar necesita que el servicio `FvSvc` pueda arrancar por trigger. Si el usuario lo
  deshabilito o una politica del sistema lo impide, no hay FPS por esta via.
- Mientras la captura esta activa el servicio mantiene varios procesos de NVIDIA
  (`nvfvsdksvc_x64`, `FvContainer`, `FvContainer.System`, `PresentMon_x64`); al parar la
  captura se cierran solos.
- El primer dato tarda ~1,5-2,5 s desde que se lanza el sidecar (arranque de `FvSvc` por
  trigger + primer `SampleData` con datos). `ready` se emite al completar la suscripcion.
