# DUX

<p align="center">
  <img src="capturas/en/isla-inicio.png" alt="DUX island open on Home" width="640">
</p>

DUX is a dynamic island for Windows 10 and 11 with a toolbox and a few productivity modules built around it. It's written in Rust and draws everything with Win32, Direct2D and Windows.UI.Composition — no webview, no browser engine inside.

I built it to have the things I reach for all day in one place instead of scattered across ten different programs: the island up top for the time and whatever is going on, plus search, downloads, performance, music, notes, calendar and a pile of small utilities. It's not a finished product and it has its limits (I list them below), but it is exactly what I wanted on my own machine.

Spanish version: [README.md](../README.md)

## What it can do

- **A real dynamic island:** sits along the top edge (as a notch or as a pill), opens with a click or the global hotkey, and tucks itself away when you click outside, switch apps or a window covers that area. On fullscreen apps it steps aside, never steals focus, and sits above other topmost windows without fighting them.
- **Home:** greeting, clock and date, a quick system summary (CPU, RAM, GPU, disk and network), weather, upcoming calendar events and running tasks — each block can be toggled in Settings.
- **Tabs on your terms:** Home is always there; the rest (Tasks, Tools, Notes, Calendar, Search, Music, Performance, Downloads, Screen Time, Ports and Extras) can be shown or hidden in Settings → Tabs.
- **Over 120 tools** in ten categories: image, video, audio, PDF and documents, files, text, development, network, calculations and misc. Some of them open a separate preview window (images, PDF, video and audio).
- **Downloads:** direct links, HLS streams, yt-dlp, gallery-dl and media found on web pages; pick format and quality, pause and resume, keep a history and choose the destination folder.
- **Performance:** CPU, frequency, RAM, GPU (NVIDIA via NVML, with PDH/DXGI as fallback), VRAM, swap, disk, network, battery, processes, ping and FPS; Overview, Processes and Storage tabs, plus a floating HUD with the metrics you pick and their order, size and transparency.
- **FPS:** reads from NVIDIA App's FrameView SDK with no admin rights when it's installed; otherwise it falls back to PresentMon.
- **Music:** cover art, title, artist and a smooth progress bar from the system media session (Spotify, Opera, etc.), with playback controls.
- **Search:** Start menu apps, files, settings and tools; each result lets you choose what to do (open, show in Explorer, copy path...).
- **Notes and calendar:** searchable notes and a calendar with events, ICS support and recurring entries.
- **Screen Time:** how long you spend in each app (including audio playing in the background), hidden apps, the last 7 days and real app icons.
- **Ports:** which process owns each listening TCP port and UDP endpoint, with filters and an option to close the process.
- **Extras:** weather, stopwatch, shortcuts, reminders and shutdown timer.
- **Settings:** language (Spanish/English), launch with Windows, tray icon, island behaviour, shortcuts, visible tabs, Extras widgets, Screen Time and About (with the repository link and third-party licenses).

## Screenshots

<details>
<summary>Show island screenshots (click to expand)</summary>

| Running tasks | Tools |
| --- | --- |
| ![Running tasks](capturas/en/isla-tareas.png) | ![Tools](capturas/en/isla-herramientas.png) |

| Notes | Calendar |
| --- | --- |
| ![Notes](capturas/en/isla-notas.png) | ![Calendar](capturas/en/isla-calendario.png) |

| Downloads | Search |
| --- | --- |
| ![Downloads](capturas/en/isla-descargas.png) | ![Search](capturas/en/isla-buscar.png) |

</details>

More island shots (pill, slim, notch...) live in `capturas/en/`.

## Heads-up about Tools (read this, it matters)

The **Tools** section isn't finished or fully tested yet. It's the part that's changing fastest, so some tools may fail in unexpected ways, produce odd results on certain files, or have views that don't fit the island properly yet. If you're going to use them on something important, keep a backup first.

## Your data (read this, it matters)

Everything DUX stores stays on your machine. Settings, module data and logs live under `%LOCALAPPDATA%\DUX`:

| What         | Where          | Notes                                                              |
| ------------ | -------------- | ------------------------------------------------------------------ |
| Settings     | `config.toml`  | You can edit it by hand and it reloads live                        |
| Module data  | `data\`        | Notes, calendar, history, downloads, screen time...                |
| Logs         | `logs\dux.log` | App diagnostics                                                    |

`DUX_DATA_DIR` points to a different folder (handy for testing). The installer puts the app in `%LOCALAPPDATA%\Programs\DUX` and leaves this data folder alone; the uninstaller asks whether to keep it (in silent mode it always does). The network is only used by features that need it: downloads, weather, the speed test, ping and network checks.

## Installation

1. Grab the installer from [GitHub Releases](https://github.com/EDAKZIN/DUX/releases) (`DUX-<version>-x64-setup.exe`; the `.sha256` file sits next to it if you want to verify the download).
2. Run it. It installs for your user only, no admin needed, and lets you choose a desktop shortcut, start with Windows and the optional "Allow FPS capture without administrator" box (adds your user to the Performance Log Users group; it asks for UAC once and the uninstaller removes you from it if it added you).
3. If you already have an older version, the installer compares versions and offers to update in place, keeping your data.
4. Uninstalling from Installed apps lets you keep your data or remove it.

You need 64-bit Windows 10 or 11; there is no 32-bit build. Neither the installer nor the executable is code-signed, so SmartScreen may warn about an "unknown publisher" — that's expected and you can continue (or check the SHA-256).

## Development

You need Rust 1.94 or newer (edition 2024, MSVC toolchain) and 64-bit Windows 10/11. You don't need to install NSIS for the installer: the script downloads its own portable copy if it's missing.

```powershell
git clone https://github.com/EDAKZIN/DUX.git
cd DUX
powershell -ExecutionPolicy Bypass -File scripts\fetch-deps.ps1
powershell -ExecutionPolicy Bypass -File scripts\fetch-presentmon.ps1
powershell -ExecutionPolicy Bypass -File scripts\build-fps-helper.ps1
cargo run -p dux
```

- `fetch-deps.ps1` downloads and verifies ffmpeg/ffprobe, yt-dlp, gallery-dl and PDFium into `vendor\bin` (manifest in `resources\sidecars.json`).
- `fetch-presentmon.ps1` downloads PresentMon, the FPS fallback.
- `build-fps-helper.ps1` builds our own `fv-fps.exe` sidecar (needs MSVC build tools and the FrameView SDK that NVIDIA App installs; if you skip it, FPS only works through PresentMon).

Nothing comes from a system-wide install: in development the app looks in `vendor\bin`, in the installed build in `bin` next to the executable, and `DUX_SIDECARS` overrides the folder.

| Command                                                        | What for                                                          |
| -------------------------------------------------------------- | ----------------------------------------------------------------- |
| `cargo run -p dux`                                             | Run the app in development                                        |
| `cargo build -p dux`                                           | Build a debug binary (`target\debug\dux.exe`)                     |
| `cargo build --release -p dux`                                 | Build the release binary (`target\release\dux.exe`)              |
| `cargo test --workspace`                                       | Run the whole test suite                                          |
| `cargo run -p dux -- --smoke`                                  | Quick start-and-exit check (smoke mode)                           |
| `powershell -ExecutionPolicy Bypass -File scripts\package.ps1` | Build the release and the installer into `dist\` (`-SkipBuild` reuses the executable, `-KeepStage` keeps the staging folder) |

## How it's organized

```
DUX/
├── crates/
│   ├── app/            # Entry point, island and module coordination
│   ├── platform/       # Win32/Composition overlay, windows, tray, hotkeys, clipboard, dialogs
│   ├── ui/             # Direct2D painter, widgets, themes and the island
│   ├── core/           # Config, storage, i18n, tasks, sidecars and logging
│   ├── contracts/      # Domain traits and types
│   ├── settings/       # Settings window
│   ├── tools/          # Tools and their panel
│   ├── downloads/      # Download engine and backends
│   ├── sensors/        # System sensors (CPU, GPU/NVML, disk, network, ping and FPS)
│   ├── performance/    # Performance monitor, panel and HUD
│   ├── search/         # Search across apps, files, settings and tools
│   ├── music/          # System media session (GSMTC)
│   ├── calendar/       # Events, ICS and recurrence
│   ├── notes/          # Notes
│   ├── taskmanager/    # Processes and services
│   ├── screentime/     # Screen Time
│   ├── ports/          # Ports and endpoints per process
│   ├── utilities/      # Extras: weather, stopwatch, shortcuts, reminders and shutdown
│   └── preview/        # Preview for images, PDF, video and audio
├── resources/          # Icons, NSIS template, licenses and THIRD_PARTY.md
├── scripts/            # Sidecar download, FPS helper build and packaging
├── docs/               # Language guide (es/en) and this English README
└── vendor/             # Downloaded sidecars and NSIS (not versioned)
```

Each module lives in its own crate; `platform` and `ui` hold everything that touches Win32 and drawing.

## Languages

The UI ships in Spanish and English and switches on the fly from Settings → General. All strings live in `crates/core/locales/es.txt` and `en.txt` with exactly the same keys (a test enforces it). For changing texts or adding a new language, see [docs/languages.md](languages.md); in Spanish, [docs/idiomas.md](idiomas.md).

## Licenses

DUX is free software under the [MIT](../LICENSE) license. The third-party binaries it uses (FFmpeg/FFprobe LGPL-3.0, yt-dlp Unlicense, gallery-dl GPL-2.0, PDFium BSD-3-Clause and PresentMon MIT) run as separate programs and keep their own licenses; versions, notices and source links are in [resources/THIRD_PARTY.md](../resources/THIRD_PARTY.md) and the full texts in `resources/licenses/`. The installer copies them to `docs\licenses\` along with a list of the Rust crates compiled into the executable. `fv-fps.exe` is our own sidecar (MIT) that uses NVIDIA's FrameView SDK when it's installed; nothing from NVIDIA is redistributed.

## Notes

- 64-bit Windows 10/11 only; no 32-bit or native ARM64 build.
- There is no CPU temperature: Windows doesn't expose it without a kernel driver, and I chose not to ship one. The rest of the metrics (including NVIDIA GPU data via NVML) are real and fall back to "N/A" when the machine doesn't report them.
- FrameView FPS needs NVIDIA App with its SDK; without it DUX uses PresentMon, which needs the Performance Log Users group or running as administrator.
- The installer isn't code-signed, so SmartScreen will warn about an unknown publisher.
- Tested mainly on 64-bit Windows 11 with an NVIDIA GPU; on AMD/Intel, GPU usage falls back to whatever PDH/DXGI provide.
- There's no auto-updater: new versions come from Releases and install on top.
- The idea for DUX came from seeing PixelPerch: the concept caught my attention and I used it as a starting point to build my own from scratch, with different approaches.
