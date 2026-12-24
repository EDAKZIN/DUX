# DUX

Aplicación nativa para Windows 10 y 11 escrita en Rust: Dynamic Island, herramientas y módulos de productividad, sin webview.

## Desarrollo

Requisitos: Rust 1.94 o superior (edition 2024, toolchain MSVC).

```powershell
cargo test --workspace
cargo run -p dux
```

### Dependencias externas

Los binarios que necesita la app (ffmpeg, ffprobe, yt-dlp, gallery-dl, PDFium) son propios del proyecto y se descargan a `vendor/bin`, que no se versiona:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\fetch-deps.ps1
```

En desarrollo la app los busca en `vendor/bin`; en la versión instalada, en `bin` junto al ejecutable. Nunca se usa una instalación global del sistema.

## Datos

La configuración, los datos de los módulos y los logs viven en `%LOCALAPPDATA%\DUX`. La variable `DUX_DATA_DIR` permite usar otra carpeta en pruebas.
