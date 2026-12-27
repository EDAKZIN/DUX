//! yt-dlp simulado para pruebas sin red: crea archivos según el modo indicado en la URL.
//!
//! Modos (último segmento de la ruta de la URL):
//! - `missing-after-move`: crea `Video de prueba.mp4` sin imprimir su ruta.
//! - `unicode`: crea `Canción 🎵 ñandú.mp4` e imprime una ruta con bytes cp1252 corruptos.
//! - `webm`: crea `Clip final.webm` sin imprimir su ruta.
//! - `subfolder`: crea `subcarpeta/Video dentro.mp4`.
//! - `printed`: crea `Impreso exacto.mp4` e imprime su ruta absoluta correcta.
//! - `printed-file`: crea `Ruta en archivo.mp4` y deja su ruta en `--print-to-file`.
//! - `partonly`: solo deja un `.part` (no debe considerarse descarga completada).
//! - `nofile`: termina con éxito sin crear nada.
//! - `fail`: termina con error sin crear nada.
//! - `playlist*`: con `-J` devuelve una lista plana de 2 elementos; al descargar exige
//!   `--yes-playlist` y plantilla con `playlist_index` y crea `1 - Uno.mp4` y `2 - Dos.mp4`.
//! - `watchlist` con `list=` en la URL (vídeo dentro de una lista): con `-J` devuelve la
//!   lista si se pasa `--yes-playlist` y el vídeo si no; al descargar la lista exige
//!   `--yes-playlist` y al vídeo abierto `--no-playlist` y `-f` (crea `Video abierto.mp4`).
//! - `mp3`: exige `-f bestaudio/best -x --audio-format mp3 --audio-quality 0` y crea `Tema.mp3`.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const VIDEO_JSON: &str = r#"{"title":"Simulado","formats":[{"format_id":"137+140","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":1080,"tbr":4000},{"format_id":"140","ext":"m4a","vcodec":"none","acodec":"mp4a","abr":129}]}"#;
const PLAYLIST_JSON: &str = r#"{"_type":"playlist","id":"PL1","title":"Lista simulada","playlist_count":2,"entries":[{"_type":"url","id":"a","url":"https://fake.test/uno","title":"Uno","duration":10},{"_type":"url","id":"b","url":"https://fake.test/dos","title":"Dos","duration":20}]}"#;

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

/// Valor de `--print-to-file <plantilla> <archivo>` (el archivo es el argumento siguiente).
fn print_to_file(args: &[String]) -> Option<String> {
    args.iter()
        .position(|arg| arg == "--print-to-file")
        .and_then(|index| args.get(index + 2))
        .cloned()
}

fn url_mode(url: &str) -> &str {
    let clean = url.split(['?', '#']).next().unwrap_or(url);
    clean
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("missing-after-move")
}

/// Verdadero si la URL lleva `list=` con valor (vídeo o lista dentro de una lista).
fn has_list_query(url: &str) -> bool {
    url.split_once('?')
        .map(|(_, rest)| rest.split('#').next().unwrap_or(rest))
        .is_some_and(|query| {
            query
                .split('&')
                .any(|pair| pair.starts_with("list=") && pair.len() > "list=".len())
        })
}

fn write_file(dir: &Path, relative: &str, bytes: usize) -> io::Result<PathBuf> {
    let path = dir.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, vec![b'x'; bytes])?;
    Ok(path)
}

fn progress_lines() {
    println!("[download]  25.0% of  10.00MiB at  1.00MiB/s ETA 00:05");
    println!("[download] 100% of  10.00MiB in 00:03");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|arg| arg == "-J") {
        let url = args
            .iter()
            .rev()
            .find(|arg| arg.starts_with("http"))
            .cloned()
            .unwrap_or_default();
        let mode = url_mode(&url);
        // Lista pura, o vídeo dentro de una lista cuando se pide la lista con `--yes-playlist`.
        // `watchmix` imita las radios/mixes de YouTube: el análisis base ya devuelve la lista.
        let as_playlist = mode.starts_with("playlist")
            || (has_list_query(&url)
                && (has_flag(&args, "--yes-playlist")
                    || (mode == "watchmix" && !has_flag(&args, "--no-playlist"))));
        if as_playlist {
            if has_flag(&args, "--no-playlist") {
                eprintln!("ERROR: el análisis de listas no debe usar --no-playlist");
                return ExitCode::from(3);
            }
            println!("{PLAYLIST_JSON}");
            return ExitCode::SUCCESS;
        }
        println!("{VIDEO_JSON}");
        return ExitCode::SUCCESS;
    }
    let Some(dir) = arg_value(&args, "-P").map(PathBuf::from) else {
        eprintln!("ERROR: falta -P");
        return ExitCode::from(2);
    };
    let url = args
        .iter()
        .rev()
        .find(|arg| arg.starts_with("http"))
        .cloned()
        .unwrap_or_default();
    let mode = url_mode(&url);
    match mode {
        "unicode" => {
            progress_lines();
            let name = "Canción 🎵 ñandú.mp4";
            match write_file(&dir, name, 2048) {
                Ok(_) => {
                    // Ruta "impresa" con la ñ y la ó en cp1252, como puede ocurrir en Windows.
                    let mut raw = Vec::new();
                    raw.extend_from_slice(b"[download] Destination: ");
                    raw.extend_from_slice(dir.to_string_lossy().as_bytes());
                    raw.extend_from_slice(b"\\Canci");
                    raw.push(0xF3); // ó en cp1252
                    raw.extend_from_slice(b"n ");
                    raw.push(0xF1); // ñ en cp1252
                    raw.extend_from_slice(b"and\xfa.mp4\n");
                    let _ = io::stdout().write_all(&raw);
                    let _ = io::stdout().flush();
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("ERROR: {error}");
                    ExitCode::from(1)
                }
            }
        }
        "webm" => match write_file(&dir, "Clip final.webm", 4096) {
            Ok(_) => {
                progress_lines();
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ERROR: {error}");
                ExitCode::from(1)
            }
        },
        "subfolder" => match write_file(&dir, "subcarpeta/Video dentro.mp4", 1500) {
            Ok(_) => {
                progress_lines();
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ERROR: {error}");
                ExitCode::from(1)
            }
        },
        "printed" => match write_file(&dir, "Impreso exacto.mp4", 1200) {
            Ok(path) => {
                progress_lines();
                println!("{}", path.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ERROR: {error}");
                ExitCode::from(1)
            }
        },
        "printed-file" => match write_file(&dir, "Ruta en archivo.mp4", 1400) {
            Ok(path) => {
                progress_lines();
                if let Some(print_file) = print_to_file(&args) {
                    let _ = fs::write(print_file, format!("{}\n", path.display()));
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ERROR: {error}");
                ExitCode::from(1)
            }
        },
        "partonly" => match write_file(&dir, "Incompleto.mp4.part", 512) {
            Ok(_) => {
                progress_lines();
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ERROR: {error}");
                ExitCode::from(1)
            }
        },
        "nofile" => {
            progress_lines();
            ExitCode::SUCCESS
        }
        "fail" => {
            eprintln!("ERROR: Unsupported URL: {url}");
            ExitCode::from(1)
        }
        "mp3" => {
            let format = arg_value(&args, "-f").unwrap_or_default();
            if !has_flag(&args, "-x")
                || arg_value(&args, "--audio-format").as_deref() != Some("mp3")
                || arg_value(&args, "--audio-quality").as_deref() != Some("0")
                || format != "bestaudio/best"
            {
                eprintln!("ERROR: argumentos MP3 incorrectos: {args:?}");
                return ExitCode::from(3);
            }
            match write_file(&dir, "Tema.mp3", 1500) {
                Ok(path) => {
                    progress_lines();
                    println!("{}", path.display());
                    if let Some(print_file) = print_to_file(&args) {
                        let _ = fs::write(print_file, format!("{}\n", path.display()));
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("ERROR: {error}");
                    ExitCode::from(1)
                }
            }
        }
        mode if mode.starts_with("playlist")
            || (has_list_query(&url) && has_flag(&args, "--yes-playlist")) =>
        {
            let template = arg_value(&args, "-o").unwrap_or_default();
            if !has_flag(&args, "--yes-playlist")
                || has_flag(&args, "--no-playlist")
                || !template.contains("playlist_index")
                || has_flag(&args, "-f")
            {
                eprintln!("ERROR: argumentos de lista incorrectos: {args:?}");
                return ExitCode::from(3);
            }
            let mut paths = Vec::new();
            match (
                write_file(&dir, "1 - Uno.mp4", 1024),
                write_file(&dir, "2 - Dos.mp4", 2048),
            ) {
                (Ok(first), Ok(second)) => {
                    for (index, path) in [first, second].iter().enumerate() {
                        println!("[download] Downloading item {} of 2", index + 1);
                        println!("[download] 100% of  1.00MiB at  1.00MiB/s ETA 00:00");
                        println!("{}", path.display());
                        paths.push(path.display().to_string());
                    }
                    if let Some(print_file) = print_to_file(&args) {
                        let _ = fs::write(print_file, format!("{}\n", paths.join("\n")));
                    }
                    ExitCode::SUCCESS
                }
                (Err(error), _) | (_, Err(error)) => {
                    eprintln!("ERROR: {error}");
                    ExitCode::from(1)
                }
            }
        }
        "watchlist" | "watchmix" => {
            // Vídeo abierto de una lista: solo ese vídeo, con `--no-playlist` y `-f`.
            let format = arg_value(&args, "-f").unwrap_or_default();
            if !has_flag(&args, "--no-playlist")
                || has_flag(&args, "--yes-playlist")
                || format.is_empty()
            {
                eprintln!("ERROR: argumentos de video en lista incorrectos: {args:?}");
                return ExitCode::from(3);
            }
            match write_file(&dir, "Video abierto.mp4", 1000) {
                Ok(path) => {
                    progress_lines();
                    println!("{}", path.display());
                    if let Some(print_file) = print_to_file(&args) {
                        let _ = fs::write(print_file, format!("{}\n", path.display()));
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("ERROR: {error}");
                    ExitCode::from(1)
                }
            }
        }
        _ => match write_file(&dir, "Video de prueba.mp4", 1024) {
            Ok(_) => {
                progress_lines();
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ERROR: {error}");
                ExitCode::from(1)
            }
        },
    }
}
