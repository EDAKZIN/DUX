use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use dux_contracts::result::{FileItemView, FilesView, KeyValuesView, ResultView};
use dux_contracts::task::CancelToken;
use dux_contracts::tool::{Category, FieldKind, Tool, ToolError, ToolInput, ToolOutput};
use dux_core::i18n::t;
use dux_core::process::{self, CommandSpec};
use dux_core::sidecars;

use super::ffmpeg::{AudioStream, MediaInfo, VideoStream, probe};
use super::*;
use crate::SimpleContext;

// -----------------------------------------------------------------------
// Catálogo e i18n
// -----------------------------------------------------------------------

const RUNTIME_KEYS: &[&str] = &[
    "tools.video.convert.progress",
    "tools.video.trim.progress",
    "tools.video.split.progress",
    "tools.video.split.out.parts",
    "tools.video.concat.progress",
    "tools.video.extract_audio.progress",
    "tools.video.resize.progress",
    "tools.video.rotate.progress",
    "tools.video.flip.progress",
    "tools.video.gif_to_video.progress",
    "tools.video.to_gif.progress",
    "tools.video.to_gif.progress.palette",
    "tools.video.make_gif.progress",
    "tools.video.scale.progress",
    "tools.video.remove_audio.progress",
    "tools.video.add_audio.progress",
    "tools.video.speed.progress",
    "tools.video.probe.out.file",
    "tools.video.probe.out.container",
    "tools.video.probe.out.unknown",
    "tools.video.probe.out.duration",
    "tools.video.probe.out.resolution",
    "tools.video.probe.out.fps",
    "tools.video.probe.out.video_codec",
    "tools.video.probe.out.audio_codec",
    "tools.video.probe.out.no_video",
    "tools.video.probe.out.no_audio",
    "tools.video.probe.out.channels",
    "tools.video.probe.out.sample_rate",
    "tools.video.probe.out.bitrate",
    "tools.video.strip_metadata.progress",
    "tools.video.strip_metadata.out.saved",
    "tools.audio.convert.progress",
    "tools.audio.trim.progress",
    "tools.audio.concat.progress",
    "tools.audio.split.progress",
    "tools.audio.split.out.parts",
    "tools.audio.channels.progress",
    "tools.audio.volume.progress",
    "tools.audio.normalize.progress",
    "tools.audio.normalize.progress.analyze",
    "tools.audio.speed.progress",
    "tools.audio.convert_channels.progress",
    "tools.audio.strip_metadata.progress",
    "tools.audio.strip_metadata.out.saved",
];

fn md_keys() -> BTreeSet<String> {
    crate::locale_keys()
}

#[test]
fn catalogo_de_media_respeta_la_nomenclatura() {
    let tools = tools();
    assert_eq!(tools.len(), 27, "herramientas de audio y vídeo registradas");
    let mut ids = BTreeSet::new();
    let mut video_count = 0;
    let mut audio_count = 0;
    for tool in &tools {
        let descriptor = tool.descriptor();
        assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
        assert!(!descriptor.custom_view);
        assert!(
            !descriptor.fields.is_empty(),
            "{} sin campos",
            descriptor.id
        );
        assert_eq!(
            descriptor.name_key,
            format!("tools.{}.title", descriptor.id)
        );
        assert_eq!(
            descriptor.description_key,
            format!("tools.{}.description", descriptor.id)
        );
        if descriptor.id.starts_with("video.") {
            video_count += 1;
            assert_eq!(descriptor.categories, &[Category::Video]);
        } else {
            assert!(
                descriptor.id.starts_with("audio."),
                "prefijo inesperado: {}",
                descriptor.id
            );
            audio_count += 1;
            assert_eq!(descriptor.categories, &[Category::Audio]);
        }
        let mut field_keys = BTreeSet::new();
        for field in descriptor.fields {
            assert!(
                field_keys.insert(field.key),
                "campo repetido en {}",
                descriptor.id
            );
            assert_eq!(
                field.label_key,
                format!("tools.{}.field.{}", descriptor.id, field.key)
            );
            if let Some(hint) = field.hint_key {
                assert!(
                    crate::field_aux_key_matches(hint, descriptor.id, field.key, "hint"),
                    "hint fuera de nomenclatura en {}: {hint}",
                    descriptor.id
                );
            }
            if let Some(placeholder) = field.placeholder_key {
                assert!(
                    crate::field_aux_key_matches(
                        placeholder,
                        descriptor.id,
                        field.key,
                        "placeholder"
                    ),
                    "placeholder fuera de nomenclatura en {}: {placeholder}",
                    descriptor.id
                );
            }
            if let FieldKind::Choice(choices) = field.kind {
                assert!(!choices.is_empty(), "choice vacío en {}", descriptor.id);
                for choice in choices {
                    assert_eq!(
                        choice.label_key,
                        format!("tools.{}.opt.{}", descriptor.id, choice.value),
                        "opción de {}",
                        descriptor.id
                    );
                }
                if let Some(default) = field.default {
                    assert!(
                        choices.iter().any(|choice| choice.value == default),
                        "valor por defecto inválido en {}.{}",
                        descriptor.id,
                        field.key
                    );
                }
            }
            if let FieldKind::Bool = field.kind
                && let Some(default) = field.default
            {
                assert!(matches!(default, "true" | "false"));
            }
        }
    }
    assert_eq!(video_count, 17);
    assert_eq!(audio_count, 10);
    for id in [
        "video.convert",
        "video.trim",
        "video.split",
        "video.concat",
        "video.extract_audio",
        "video.resize",
        "video.rotate",
        "video.flip",
        "video.gif_to_video",
        "video.to_gif",
        "video.make_gif",
        "video.scale",
        "video.remove_audio",
        "video.strip_metadata",
        "video.add_audio",
        "video.speed",
        "video.probe",
        "audio.convert",
        "audio.trim",
        "audio.concat",
        "audio.split",
        "audio.channels",
        "audio.volume",
        "audio.normalize",
        "audio.speed",
        "audio.convert_channels",
        "audio.strip_metadata",
    ] {
        assert!(ids.contains(id), "falta la herramienta {id}");
    }
}

#[test]
fn claves_i18n_de_media_estan_documentadas() {
    let documented = md_keys();
    let mut required = BTreeSet::new();
    for filter in [FILTER_VIDEO, FILTER_GIF, FILTER_AUDIO, FILTER_AUDIO_OUT] {
        for item in filter {
            required.insert(item.name_key.to_string());
        }
    }
    for tool in tools() {
        let descriptor = tool.descriptor();
        required.insert(descriptor.name_key.to_string());
        required.insert(descriptor.description_key.to_string());
        for field in descriptor.fields {
            required.insert(field.label_key.to_string());
            if let Some(hint) = field.hint_key {
                required.insert(hint.to_string());
            }
            if let Some(placeholder) = field.placeholder_key {
                required.insert(placeholder.to_string());
            }
            if let FieldKind::Choice(choices) = field.kind {
                for choice in choices {
                    required.insert(choice.label_key.to_string());
                }
            }
        }
    }
    required.extend(RUNTIME_KEYS.iter().map(|key| (*key).to_string()));
    let missing: Vec<&String> = required.difference(&documented).collect();
    assert!(missing.is_empty(), "claves sin traducir: {missing:?}");
}

// -----------------------------------------------------------------------
// Utilidades de pruebas funcionales (ffmpeg/ffprobe de vendor/bin)
// -----------------------------------------------------------------------

fn media_available() -> bool {
    sidecars::resolve("ffmpeg").is_some() && sidecars::resolve("ffprobe").is_some()
}

use crate::temp_dir;

fn fixture(args: &[&str], output: &Path) {
    let ffmpeg = sidecars::resolve("ffmpeg").expect("ffmpeg de vendor/bin");
    let spec = CommandSpec::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args.iter().map(|arg| (*arg).to_string()))
        .arg(output.to_string_lossy().into_owned());
    let out = process::run(&spec, &CancelToken::new(), &mut |_, _| {}).unwrap();
    assert!(out.success, "fixture {}: {}", output.display(), out.stderr);
}

struct Fixtures {
    clip: PathBuf,
    clip_short: PathBuf,
    clip_silent: PathBuf,
    clip_big: PathBuf,
    tone_mp3: PathBuf,
    tone_wav: PathBuf,
    tone_stereo_wav: PathBuf,
    img_a: PathBuf,
    img_b: PathBuf,
}

fn fixtures() -> &'static Fixtures {
    static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
    FIXTURES.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("dux-media-fixtures-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("clip.mp4");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=44100:duration=2",
                "-c:v",
                "libopenh264",
                "-b:v",
                "200k",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-shortest",
            ],
            &clip,
        );
        let clip_short = dir.join("corto.mp4");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=660:sample_rate=44100:duration=1",
                "-c:v",
                "libopenh264",
                "-b:v",
                "200k",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-shortest",
            ],
            &clip_short,
        );
        let clip_silent = dir.join("mudo.mp4");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10:duration=2",
                "-c:v",
                "libopenh264",
                "-b:v",
                "200k",
                "-pix_fmt",
                "yuv420p",
            ],
            &clip_silent,
        );
        let clip_big = dir.join("grande.mp4");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=550:sample_rate=44100:duration=1",
                "-c:v",
                "libopenh264",
                "-b:v",
                "300k",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-shortest",
            ],
            &clip_big,
        );
        let tone_mp3 = dir.join("tono.mp3");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=44100:duration=2",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "128k",
            ],
            &tone_mp3,
        );
        let tone_wav = dir.join("tono.wav");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=44100:duration=2",
                "-ac",
                "1",
                "-c:a",
                "pcm_s16le",
            ],
            &tone_wav,
        );
        let tone_stereo_wav = dir.join("tono_estereo.wav");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=44100:duration=2",
                "-ac",
                "2",
                "-c:a",
                "pcm_s16le",
            ],
            &tone_stereo_wav,
        );
        let img_a = dir.join("rojo.png");
        fixture(
            &["-f", "lavfi", "-i", "color=c=red:s=64x48", "-frames:v", "1"],
            &img_a,
        );
        let img_b = dir.join("azul.png");
        fixture(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=64x48",
                "-frames:v",
                "1",
            ],
            &img_b,
        );
        Fixtures {
            clip,
            clip_short,
            clip_silent,
            clip_big,
            tone_mp3,
            tone_wav,
            tone_stereo_wav,
            img_a,
            img_b,
        }
    })
}

fn find_tool(id: &str) -> Box<dyn Tool> {
    tools()
        .into_iter()
        .find(|tool| tool.descriptor().id == id)
        .unwrap_or_else(|| panic!("herramienta no encontrada: {id}"))
}

fn run(id: &str, input: ToolInput) -> Result<ToolOutput, ToolError> {
    let ctx = SimpleContext::new(std::env::temp_dir());
    find_tool(id).run(&input, &ctx)
}

fn path_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn duration_of(path: &Path) -> f64 {
    probe(path).unwrap().duration.expect("duración")
}

fn assert_duration(path: &Path, expected: f64, tolerance: f64) {
    let actual = duration_of(path);
    assert!(
        (actual - expected).abs() <= tolerance,
        "{}: duración {actual:.3} s, esperada {expected:.3} ± {tolerance:.3} s",
        path.display()
    );
}

/// Filas de la vista `Files` del resultado; la carpeta, si existe, va en `output.folder`.
fn files_items(output: &ToolOutput) -> &[FileItemView] {
    match output.view.as_ref() {
        Some(ResultView::Files(view)) => {
            assert!(view.folder.is_none(), "la vista Files no repite la carpeta");
            &view.items
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
}

/// Comprueba que la vista lista todos los archivos generados con nombre, tamaño y formato.
fn assert_files_view(output: &ToolOutput, expected_extra: Option<&str>, format: &str) {
    let items = files_items(output);
    assert_eq!(items.len(), output.files.len(), "filas de la vista Files");
    for (item, path) in items.iter().zip(&output.files) {
        assert_eq!(item.name, file_name(path));
        assert_eq!(item.glyph, None);
        let size = dux_core::format::human_bytes(
            fs::metadata(path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
                .len(),
        );
        assert!(
            item.detail.contains(&size),
            "{} sin tamaño legible '{size}': {}",
            item.name,
            item.detail
        );
        assert!(
            item.detail.ends_with(format),
            "{} sin formato {format}: {}",
            item.name,
            item.detail
        );
        if let Some(extra) = expected_extra {
            assert!(
                item.detail.starts_with(extra),
                "{}: detalle '{}' no empieza por '{extra}'",
                item.name,
                item.detail
            );
        }
        assert!(
            item.detail.contains(" · "),
            "{}: {}",
            item.name,
            item.detail
        );
    }
}

// -----------------------------------------------------------------------
// Vídeo
// -----------------------------------------------------------------------

#[test]
fn video_convert_genera_contenedores_y_codecs() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vconvert");
    let local = dir.path().join("clip.mp4");
    fs::copy(&fx.clip, &local).unwrap();

    // Copia sin recodificar a MKV con nombre por defecto junto al original.
    let out = run(
        "video.convert",
        ToolInput::new()
            .with("file", path_arg(&local))
            .with("format", "mkv")
            .with("video_codec", "copy")
            .with("audio_codec", "copy"),
    )
    .unwrap();
    let mkv = dir.path().join("clip.mkv");
    assert_eq!(out.files, vec![mkv.clone()]);
    assert_files_view(&out, None, "MKV");
    let info = probe(&mkv).unwrap();
    assert_eq!(info.video.unwrap().codec, "h264");
    assert_eq!(info.audio.unwrap().codec, "aac");
    assert_duration(&mkv, 2.0, 0.2);

    // WebM con códecs automáticos: VP9 + Opus.
    let webm = dir.path().join("salida.webm");
    let out = run(
        "video.convert",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("format", "webm")
            .with("output", path_arg(&webm)),
    )
    .unwrap();
    assert_eq!(out.files, vec![webm.clone()]);
    assert_files_view(&out, None, "WEBM");
    let info = probe(&webm).unwrap();
    assert_eq!(info.video.unwrap().codec, "vp9");
    assert_eq!(info.audio.unwrap().codec, "opus");

    // AVI con códecs automáticos: MPEG-4 + MP3.
    let avi = dir.path().join("salida.avi");
    let avi_out = run(
        "video.convert",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("format", "avi")
            .with("output", path_arg(&avi)),
    )
    .unwrap();
    assert_files_view(&avi_out, None, "AVI");
    let info = probe(&avi).unwrap();
    assert_eq!(info.video.unwrap().codec, "mpeg4");
    assert_eq!(info.audio.unwrap().codec, "mp3");

    // Silent: sin pista de audio.
    let silent = dir.path().join("mudo.mp4");
    run(
        "video.convert",
        ToolInput::new()
            .with("file", path_arg(&fx.clip_silent))
            .with("format", "mp4")
            .with("output", path_arg(&silent)),
    )
    .unwrap();
    assert!(!probe(&silent).unwrap().has_audio());

    // Combinaciones no admitidas.
    assert!(matches!(
        run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "webm")
                .with("video_codec", "h264")
                .with("output", path_arg(&dir.path().join("mal.webm"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "mp4")
                .with("output", path_arg(&dir.path().join("mal.webm"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("format", "mp4")
                .with("output", path_arg(&dir.path().join("audio.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn video_trim_recorta_y_valida_rango() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vtrim");
    let out = dir.path().join("recorte.mp4");
    let result = run(
        "video.trim",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("start", "0.5")
            .with("end", "1.5")
            .with("output", path_arg(&out)),
    )
    .unwrap();
    assert_eq!(result.files, vec![out.clone()]);
    assert_files_view(&result, None, "MP4");
    assert!(
        result
            .view
            .as_ref()
            .is_some_and(|view| matches!(view, ResultView::Files(_)))
    );
    let detail = files_items(&result)[0].detail.clone();
    assert!(detail.contains("1 s"), "detalle sin duración: {detail}");
    assert_duration(&out, 1.0, 0.15);
    let info = probe(&out).unwrap();
    assert_eq!(info.video.unwrap().codec, "h264");
    assert_eq!(info.audio.unwrap().codec, "aac");

    // Copia sin recodificar.
    let copy_out = dir.path().join("copia.mp4");
    run(
        "video.trim",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("start", "0")
            .with("end", "1")
            .with("copy", "true")
            .with("output", path_arg(&copy_out)),
    )
    .unwrap();
    assert_duration(&copy_out, 1.0, 0.25);

    // Nombre por defecto junto al original.
    let local = dir.path().join("clip.mp4");
    fs::copy(&fx.clip, &local).unwrap();
    let out = run(
        "video.trim",
        ToolInput::new()
            .with("file", path_arg(&local))
            .with("start", "00:00:00.200")
            .with("end", "00:00:00.800"),
    )
    .unwrap();
    assert_eq!(out.files, vec![dir.path().join("clip-recortado.mp4")]);
    assert_files_view(&out, None, "MP4");
    assert_duration(&dir.path().join("clip-recortado.mp4"), 0.6, 0.15);

    // Rangos inválidos.
    for (start, end) in [("1.5", "0.5"), ("0", "10"), ("2.5", ""), ("abc", "1")] {
        let result = run(
            "video.trim",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("start", start)
                .with("end", end)
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        );
        assert!(
            matches!(result, Err(ToolError::Invalid(_))),
            "{start}..{end}"
        );
    }
    assert!(matches!(
        run(
            "video.trim",
            ToolInput::new()
                .with("file", path_arg(&dir.path().join("no-existe.mp4")))
                .with("end", "1"),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn video_split_por_duracion_y_cortes() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vsplit");
    let folder = dir.path().join("partes");
    let result = run(
        "video.split",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("mode", "duration")
            .with("part_duration", "0.8")
            .with("output_folder", path_arg(&folder)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 3);
    assert_eq!(result.folder, Some(folder.clone()));
    assert!(result.text.as_deref().unwrap_or("").contains("3"));
    assert_files_view(&result, None, "MP4");
    assert!(files_items(&result)[0].detail.starts_with(&part_label(1)));
    assert!(files_items(&result)[1].detail.starts_with(&part_label(2)));
    assert!(files_items(&result)[0].detail.contains("0.8 s"));
    for part in &result.files {
        assert!(part.exists(), "{}", part.display());
        assert_eq!(probe(part).unwrap().video.unwrap().codec, "h264");
    }
    assert_eq!(result.files[0], folder.join("clip-parte01.mp4"));
    let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
    assert!((sum - 2.0).abs() <= 0.3, "suma {sum}");

    let cuts_folder = dir.path().join("cortes");
    let result = run(
        "video.split",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("mode", "cuts")
            .with("cuts", "0.7\n1.3")
            .with("output_folder", path_arg(&cuts_folder)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 3);
    assert_files_view(&result, None, "MP4");
    assert!(files_items(&result)[2].detail.starts_with(&part_label(3)));
    let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
    assert!((sum - 2.0).abs() <= 0.3, "suma {sum}");

    // Cortes inválidos.
    for cuts in ["", "1.5\n0.5", "2.5", "0"] {
        let result = run(
            "video.split",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("mode", "cuts")
                .with("cuts", cuts)
                .with("output_folder", path_arg(&dir.path().join("mal"))),
        );
        assert!(matches!(result, Err(ToolError::Invalid(_))), "{cuts:?}");
    }

    // Cancelación previa: la herramienta no lanza ffmpeg y devuelve Cancelled.
    let ctx = SimpleContext::new(dir.path());
    ctx.cancel_token().cancel();
    let input = ToolInput::new()
        .with("file", path_arg(&fx.clip))
        .with("mode", "duration")
        .with("part_duration", "0.5")
        .with("output_folder", path_arg(&dir.path().join("cancel")));
    let result = find_tool("video.split").run(&input, &ctx);
    assert!(matches!(result, Err(ToolError::Cancelled)));
}

#[test]
fn video_concat_une_por_copia_y_recodificando() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vconcat");

    // Copia: dos clips iguales.
    let union = dir.path().join("union.mp4");
    let files = format!("{}\n{}", path_arg(&fx.clip_short), path_arg(&fx.clip_short));
    let out = run(
        "video.concat",
        ToolInput::new()
            .with("files", files)
            .with("output", path_arg(&union)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    assert_duration(&union, 2.0, 0.25);
    let info = probe(&union).unwrap();
    assert_eq!(info.video.unwrap().codec, "h264");
    assert_eq!(info.audio.unwrap().codec, "aac");

    // Resolución distinta: recodifica con escala y relleno.
    let mix = dir.path().join("mix.mp4");
    let files = format!("{}\n{}", path_arg(&fx.clip_short), path_arg(&fx.clip_big));
    let out = run(
        "video.concat",
        ToolInput::new()
            .with("files", files)
            .with("copy", "true")
            .with("output", path_arg(&mix)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let info = probe(&mix).unwrap();
    let video = info.video.clone().unwrap();
    assert_eq!((video.width, video.height), (160, 120));
    assert!(info.has_audio());
    assert_duration(&mix, 2.0, 0.3);

    // Uno con audio y otro mudo: añade silencio al mudo.
    let mixed_audio = dir.path().join("mixto.mp4");
    let files = format!(
        "{}\n{}",
        path_arg(&fx.clip_short),
        path_arg(&fx.clip_silent)
    );
    run(
        "video.concat",
        ToolInput::new()
            .with("files", files)
            .with("output", path_arg(&mixed_audio)),
    )
    .unwrap();
    let info = probe(&mixed_audio).unwrap();
    assert!(info.has_audio());
    assert_eq!(info.video.unwrap().width, 160);
    assert_duration(&mixed_audio, 3.0, 0.4);

    assert!(matches!(
        run(
            "video.concat",
            ToolInput::new()
                .with("files", path_arg(&fx.clip_short))
                .with("output", path_arg(&dir.path().join("uno.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run("video.concat", ToolInput::new().with("files", "  \n ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn video_extrae_audio_en_varios_formatos() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vextract");
    let local = dir.path().join("clip.mp4");
    fs::copy(&fx.clip, &local).unwrap();

    let out = run(
        "video.extract_audio",
        ToolInput::new()
            .with("file", path_arg(&local))
            .with("format", "mp3"),
    )
    .unwrap();
    let mp3 = dir.path().join("clip.mp3");
    assert_eq!(out.files, vec![mp3.clone()]);
    assert_files_view(&out, None, "MP3");
    assert!(files_items(&out)[0].detail.starts_with("2 s"));
    let info = probe(&mp3).unwrap();
    assert!(!info.has_video());
    assert_eq!(info.audio.unwrap().codec, "mp3");
    assert_duration(&mp3, 2.0, 0.2);

    let wav = dir.path().join("audio.wav");
    let out = run(
        "video.extract_audio",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("format", "wav")
            .with("quality", "high")
            .with("output", path_arg(&wav)),
    )
    .unwrap();
    assert_files_view(&out, None, "WAV");
    let info = probe(&wav).unwrap();
    assert_eq!(info.audio.unwrap().codec, "pcm_s16le");
    assert_duration(&wav, 2.0, 0.2);

    let m4a = dir.path().join("audio.m4a");
    run(
        "video.extract_audio",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("format", "m4a")
            .with("output", path_arg(&m4a)),
    )
    .unwrap();
    assert_eq!(probe(&m4a).unwrap().audio.unwrap().codec, "aac");

    // Vídeo sin audio.
    assert!(matches!(
        run(
            "video.extract_audio",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_silent))
                .with("format", "mp3")
                .with("output", path_arg(&dir.path().join("nada.mp3"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    // Extensión que no coincide con el formato.
    assert!(matches!(
        run(
            "video.extract_audio",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("format", "mp3")
                .with("output", path_arg(&dir.path().join("mal.wav"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn video_redimensiona_escala_rota_y_voltea() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vgeometry");

    // Mantener proporción dentro de 80x80 -> 80x60.
    let fit = dir.path().join("fit.mp4");
    let out = run(
        "video.resize",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("width", "80")
            .with("height", "80")
            .with("output", path_arg(&fit)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    assert!(files_items(&out)[0].detail.starts_with("2 s"));
    let video = probe(&fit).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (80, 60));

    // Forzar 80x80.
    let stretch = dir.path().join("stretch.mp4");
    let out = run(
        "video.resize",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("width", "80")
            .with("height", "80")
            .with("keep_aspect", "false")
            .with("output", path_arg(&stretch)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let video = probe(&stretch).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (80, 80));

    // Solo ancho: calcula alto manteniendo proporción y par.
    let wide = dir.path().join("wide.mp4");
    run(
        "video.resize",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("width", "100")
            .with("output", path_arg(&wide)),
    )
    .unwrap();
    let video = probe(&wide).unwrap().video.unwrap();
    assert_eq!(video.width, 100);
    assert!(video.height.is_multiple_of(2) && (74..=76).contains(&video.height));

    // Sin dimensiones.
    assert!(matches!(
        run(
            "video.resize",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("output", path_arg(&dir.path().join("nada.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Escala por porcentaje: 50% de 160x120 -> 80x60.
    let half = dir.path().join("half.mp4");
    let out = run(
        "video.scale",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("percent", "50")
            .with("output", path_arg(&half)),
    )
    .unwrap();
    assert_files_view(&out, Some("80x60"), "MP4");
    let video = probe(&half).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (80, 60));
    assert!(matches!(
        run(
            "video.scale",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("percent", "0")
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Rotar 90: intercambia dimensiones.
    let rotated = dir.path().join("rotado.mp4");
    let out = run(
        "video.rotate",
        ToolInput::new()
            .with("file", path_arg(&fx.clip_short))
            .with("angle", "90")
            .with("output", path_arg(&rotated)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let video = probe(&rotated).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (120, 160));
    assert!(matches!(
        run(
            "video.rotate",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_short))
                .with("angle", "45")
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Voltear vertical mantiene dimensiones.
    let flipped = dir.path().join("volteado.mp4");
    let out = run(
        "video.flip",
        ToolInput::new()
            .with("file", path_arg(&fx.clip_short))
            .with("direction", "vertical")
            .with("output", path_arg(&flipped)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let video = probe(&flipped).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (160, 120));
}

#[test]
fn video_gif_ida_y_vuelta_y_generador() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vgif");

    // Vídeo a GIF (1 s, 5 fps, 80 px).
    let gif = dir.path().join("clip.gif");
    let out = run(
        "video.to_gif",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("fps", "5")
            .with("width", "80")
            .with("start", "0")
            .with("end", "1")
            .with("output", path_arg(&gif)),
    )
    .unwrap();
    assert_files_view(&out, None, "GIF");
    assert!(files_items(&out)[0].detail.contains("1 s"));
    let info = probe(&gif).unwrap();
    let video = info.video.clone().unwrap();
    assert_eq!(video.codec, "gif");
    assert_eq!(video.width, 80);
    assert!(!info.has_audio());
    assert_duration(&gif, 1.0, 0.35);

    // GIF a MP4 y a WebM.
    let mp4 = dir.path().join("vuelta.mp4");
    let out = run(
        "video.gif_to_video",
        ToolInput::new()
            .with("file", path_arg(&gif))
            .with("format", "mp4")
            .with("output", path_arg(&mp4)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let video = probe(&mp4).unwrap().video.unwrap();
    assert_eq!(video.codec, "h264");
    assert_eq!(video.width, 80);
    assert_duration(&mp4, 1.0, 0.4);

    let webm = dir.path().join("vuelta.webm");
    let out = run(
        "video.gif_to_video",
        ToolInput::new()
            .with("file", path_arg(&gif))
            .with("format", "webm")
            .with("output", path_arg(&webm)),
    )
    .unwrap();
    assert_files_view(&out, None, "WEBM");
    assert_eq!(probe(&webm).unwrap().video.unwrap().codec, "vp9");

    // GIF desde dos imágenes a 200 ms cada una -> 0.4 s.
    let images_gif = dir.path().join("imagenes.gif");
    let files = format!("{}\n{}", path_arg(&fx.img_a), path_arg(&fx.img_b));
    let out = run(
        "video.make_gif",
        ToolInput::new()
            .with("files", files)
            .with("frame_ms", "200")
            .with("width", "64")
            .with("output", path_arg(&images_gif)),
    )
    .unwrap();
    assert_files_view(&out, None, "GIF");
    assert!(files_items(&out)[0].detail.contains("0.4 s"));
    let info = probe(&images_gif).unwrap();
    assert_eq!(info.video.unwrap().codec, "gif");
    assert_duration(&images_gif, 0.4, 0.25);

    // GIF desde un vídeo de 1 s a 10 fps (100 ms por fotograma).
    let video_gif = dir.path().join("video.gif");
    let out = run(
        "video.make_gif",
        ToolInput::new()
            .with("files", path_arg(&fx.clip_short))
            .with("frame_ms", "100")
            .with("width", "80")
            .with("output", path_arg(&video_gif)),
    )
    .unwrap();
    assert_files_view(&out, None, "GIF");
    let info = probe(&video_gif).unwrap();
    assert_eq!(info.video.unwrap().codec, "gif");
    assert_duration(&video_gif, 1.0, 0.35);

    // Errores de entrada.
    assert!(matches!(
        run("video.make_gif", ToolInput::new().with("files", " ")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            "video.to_gif",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("output", path_arg(&dir.path().join("mal.png"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn video_quita_anade_audio_y_cambia_velocidad() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("vaudio");

    // Quitar audio.
    let removed = dir.path().join("sin_audio.mp4");
    let out = run(
        "video.remove_audio",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("output", path_arg(&removed)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let info = probe(&removed).unwrap();
    assert!(!info.has_audio());
    assert_duration(&removed, 2.0, 0.2);

    // Añadir audio reemplazando (recodificado).
    let added = dir.path().join("con_audio.mp4");
    let out = run(
        "video.add_audio",
        ToolInput::new()
            .with("video", path_arg(&fx.clip_silent))
            .with("audio", path_arg(&fx.tone_mp3))
            .with("mode", "replace")
            .with("output", path_arg(&added)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP4");
    let info = probe(&added).unwrap();
    assert_eq!(info.video.unwrap().codec, "h264");
    assert_eq!(info.audio.unwrap().codec, "aac");

    // Añadir audio copiando la pista (MP3 en MP4).
    let copied = dir.path().join("copiado.mp4");
    run(
        "video.add_audio",
        ToolInput::new()
            .with("video", path_arg(&fx.clip_silent))
            .with("audio", path_arg(&fx.tone_mp3))
            .with("mode", "replace")
            .with("audio_codec", "copy")
            .with("output", path_arg(&copied)),
    )
    .unwrap();
    assert_eq!(probe(&copied).unwrap().audio.unwrap().codec, "mp3");

    // Mezclar con el audio original.
    let mixed = dir.path().join("mezcla.mp4");
    run(
        "video.add_audio",
        ToolInput::new()
            .with("video", path_arg(&fx.clip))
            .with("audio", path_arg(&fx.tone_mp3))
            .with("mode", "mix")
            .with("output", path_arg(&mixed)),
    )
    .unwrap();
    let info = probe(&mixed).unwrap();
    assert!(info.has_audio());
    assert_eq!(info.audio.unwrap().codec, "aac");

    assert!(matches!(
        run(
            "video.add_audio",
            ToolInput::new()
                .with("video", path_arg(&fx.clip_silent))
                .with("audio", path_arg(&fx.tone_mp3))
                .with("mode", "mix")
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Velocidad x2: 2 s -> 1 s.
    let fast = dir.path().join("rapido.mp4");
    let out = run(
        "video.speed",
        ToolInput::new()
            .with("file", path_arg(&fx.clip))
            .with("speed", "2")
            .with("output", path_arg(&fast)),
    )
    .unwrap();
    assert_files_view(&out, Some("2x"), "MP4");
    assert!(files_items(&out)[0].detail.contains("1 s"));
    assert_duration(&fast, 1.0, 0.2);
    let info = probe(&fast).unwrap();
    assert_eq!(info.video.unwrap().codec, "h264");
    assert_eq!(info.audio.unwrap().codec, "aac");

    assert!(matches!(
        run(
            "video.speed",
            ToolInput::new()
                .with("file", path_arg(&fx.clip))
                .with("speed", "5")
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn video_probe_presenta_ficha_legible() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let out = run(
        "video.probe",
        ToolInput::new().with("file", path_arg(&fx.clip)),
    )
    .unwrap();
    let text = out.text.unwrap();
    assert!(out.files.is_empty());
    for expected in ["h264", "aac", "160x120", "00:00:02", "10", "mp4"] {
        assert!(text.contains(expected), "falta '{expected}' en:\n{text}");
    }
    let Some(ResultView::KeyValues(view)) = out.view.as_ref() else {
        panic!("video.probe debe devolver KeyValues");
    };
    assert_eq!(view.groups.len(), 3);
    assert_eq!(view.groups[0].title, t("tools.media.view.general"));
    assert_eq!(view.groups[1].title, t("tools.category.video"));
    assert_eq!(view.groups[2].title, t("tools.category.audio"));
    let video_rows = &view.groups[1].rows;
    assert!(
        video_rows
            .iter()
            .any(|row| row.value == "160x120" && row.mono),
        "{video_rows:?}"
    );
    let audio_rows = &view.groups[2].rows;
    assert!(
        audio_rows.iter().any(|row| {
            row.key == t("tools.video.probe.out.channels")
                && row.mono
                && row.value.parse::<u32>().is_ok()
        }),
        "{audio_rows:?}"
    );
    assert!(
        audio_rows
            .iter()
            .any(|row| row.value.ends_with("Hz") && row.mono),
        "{audio_rows:?}"
    );
    let audio = run(
        "video.probe",
        ToolInput::new().with("file", path_arg(&fx.tone_mp3)),
    )
    .unwrap();
    let text = audio.text.unwrap();
    assert!(text.contains("mp3"));
    assert!(text.contains("00:00:02"));
    let Some(ResultView::KeyValues(view)) = audio.view.as_ref() else {
        panic!("video.probe debe devolver KeyValues");
    };
    let audio_rows = &view.groups[2].rows;
    assert!(
        audio_rows
            .iter()
            .any(|row| row.value.starts_with("mp3") && row.mono),
        "{audio_rows:?}"
    );
    assert!(
        view.groups[1]
            .rows
            .iter()
            .any(|row| row.value == t("tools.video.probe.out.no_video")),
        "sin pista de vídeo"
    );
    assert!(matches!(
        run(
            "video.probe",
            ToolInput::new().with(
                "file",
                path_arg(&std::env::temp_dir().join("dux-no-existe.mp4"))
            ),
        ),
        Err(ToolError::Invalid(_))
    ));
}

// -----------------------------------------------------------------------
// Audio
// -----------------------------------------------------------------------

#[test]
fn audio_convierte_formatos_y_bitrate() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("aconvert");
    let cases = [
        ("wav", "pcm_s16le"),
        ("flac", "flac"),
        ("m4a", "aac"),
        ("ogg", "vorbis"),
        ("aac", "aac"),
    ];
    for (format, codec) in cases {
        let out = dir.path().join(format!("salida.{format}"));
        let result = run(
            "audio.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("format", format)
                .with("bitrate", "128")
                .with("output", path_arg(&out)),
        )
        .unwrap_or_else(|error| panic!("{format}: {error}"));
        assert_eq!(result.files, vec![out.clone()]);
        assert_files_view(&result, None, &format.to_uppercase());
        if format != "wav" && format != "flac" {
            assert!(
                files_items(&result)[0].detail.contains("128 kb/s"),
                "{}: {}",
                format,
                files_items(&result)[0].detail
            );
        }
        let info = probe(&out).unwrap();
        assert!(!info.has_video());
        assert_eq!(info.audio.as_ref().unwrap().codec, codec, "{format}");
        assert_duration(&out, 2.0, 0.25);
    }

    // Nombre por defecto junto al original y bitrate por defecto.
    let local = dir.path().join("tono.wav");
    fs::copy(&fx.tone_wav, &local).unwrap();
    let result = run(
        "audio.convert",
        ToolInput::new()
            .with("file", path_arg(&local))
            .with("format", "mp3"),
    )
    .unwrap();
    assert_eq!(result.files, vec![dir.path().join("tono.mp3")]);
    assert_files_view(&result, None, "MP3");
    assert!(files_items(&result)[0].detail.contains("192 kb/s"));
    assert_eq!(
        probe(&dir.path().join("tono.mp3"))
            .unwrap()
            .audio
            .unwrap()
            .codec,
        "mp3"
    );

    // Extensión incoherente o desconocida.
    for output in ["mal.wav", "mal.xyz"] {
        assert!(
            matches!(
                run(
                    "audio.convert",
                    ToolInput::new()
                        .with("file", path_arg(&fx.tone_mp3))
                        .with("format", "mp3")
                        .with("output", path_arg(&dir.path().join(output))),
                ),
                Err(ToolError::Invalid(_))
            ),
            "{output}"
        );
    }
    // Archivo sin audio.
    assert!(matches!(
        run(
            "audio.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.clip_silent))
                .with("format", "mp3")
                .with("output", path_arg(&dir.path().join("mudo.mp3"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    // Vídeo con audio: extrae solo el audio.
    let from_video = dir.path().join("desde_video.mp3");
    let result = run(
        "audio.convert",
        ToolInput::new()
            .with("file", path_arg(&fx.clip_short))
            .with("format", "mp3")
            .with("output", path_arg(&from_video)),
    )
    .unwrap();
    assert_files_view(&result, None, "MP3");
    let info = probe(&from_video).unwrap();
    assert!(!info.has_video());
    assert_eq!(info.audio.unwrap().codec, "mp3");
}

#[test]
fn audio_recorta_y_divide() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("atrim");

    let trimmed = dir.path().join("recorte.mp3");
    let out = run(
        "audio.trim",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("start", "0.5")
            .with("end", "1.5")
            .with("output", path_arg(&trimmed)),
    )
    .unwrap();
    assert_files_view(&out, None, "MP3");
    assert!(files_items(&out)[0].detail.contains("1 s"));
    let info = probe(&trimmed).unwrap();
    assert_eq!(info.audio.unwrap().codec, "mp3");
    assert_duration(&trimmed, 1.0, 0.2);

    let trimmed_wav = dir.path().join("recorte.wav");
    let out = run(
        "audio.trim",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("start", "0.5")
            .with("output", path_arg(&trimmed_wav)),
    )
    .unwrap();
    assert_files_view(&out, None, "WAV");
    assert!(files_items(&out)[0].detail.contains("1.5 s"));
    assert_eq!(
        probe(&trimmed_wav).unwrap().audio.unwrap().codec,
        "pcm_s16le"
    );
    assert_duration(&trimmed_wav, 1.5, 0.15);

    // Errores de rango y campos vacíos.
    for input in [
        ToolInput::new().with("file", path_arg(&fx.tone_mp3)),
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("start", "1.8")
            .with("end", "0.5"),
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("start", "0")
            .with("end", "10"),
    ] {
        assert!(matches!(
            run(
                "audio.trim",
                input.with("output", path_arg(&dir.path().join("mal.mp3")))
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    let folder = dir.path().join("partes");
    let result = run(
        "audio.split",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("mode", "duration")
            .with("part_duration", "0.8")
            .with("output_folder", path_arg(&folder)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 3);
    assert_eq!(result.files[0], folder.join("tono-parte01.mp3"));
    assert_eq!(result.folder, Some(folder.clone()));
    assert_files_view(&result, None, "MP3");
    assert!(files_items(&result)[0].detail.starts_with(&part_label(1)));
    assert!(files_items(&result)[0].detail.contains("0.8 s"));
    for part in &result.files {
        assert_eq!(probe(part).unwrap().audio.unwrap().codec, "mp3");
    }
    let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
    assert!((sum - 2.0).abs() <= 0.3, "suma {sum}");

    let cuts_folder = dir.path().join("cortes");
    let result = run(
        "audio.split",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("mode", "cuts")
            .with("cuts", "0.6\n1.2")
            .with("output_folder", path_arg(&cuts_folder)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 3);
    assert_files_view(&result, None, "WAV");
    assert!(files_items(&result)[2].detail.starts_with(&part_label(3)));
    assert!(result.files.iter().all(|part| part.exists()));
    let sum: f64 = result.files.iter().map(|p| duration_of(p)).sum();
    assert!((sum - 2.0).abs() <= 0.25, "suma {sum}");

    assert!(matches!(
        run(
            "audio.split",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("mode", "cuts")
                .with("cuts", " ")
                .with("output_folder", path_arg(&dir.path().join("mal"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn audio_une_por_copia_y_filtro() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("aconcat");

    // Copia: mismo formato y códec.
    let union = dir.path().join("union.mp3");
    let files = format!("{}\n{}", path_arg(&fx.tone_mp3), path_arg(&fx.tone_mp3));
    let result = run(
        "audio.concat",
        ToolInput::new()
            .with("files", files)
            .with("output", path_arg(&union)),
    )
    .unwrap();
    assert_files_view(&result, None, "MP3");
    assert!(files_items(&result)[0].detail.contains("4 s"));
    assert_eq!(probe(&union).unwrap().audio.unwrap().codec, "mp3");
    assert_duration(&union, 4.0, 0.4);

    // Filtro: formatos distintos (MP3 + WAV) hacia MP3.
    let mixed = dir.path().join("mezcla.mp3");
    let files = format!("{}\n{}", path_arg(&fx.tone_mp3), path_arg(&fx.tone_wav));
    let result = run(
        "audio.concat",
        ToolInput::new()
            .with("files", files)
            .with("output", path_arg(&mixed)),
    )
    .unwrap();
    assert_files_view(&result, None, "MP3");
    assert_eq!(probe(&mixed).unwrap().audio.unwrap().codec, "mp3");
    assert_duration(&mixed, 4.0, 0.4);

    // Filtro: WAV + WAV hacia WAV.
    let wav_union = dir.path().join("wavs.wav");
    let files = format!("{}\n{}", path_arg(&fx.tone_wav), path_arg(&fx.tone_wav));
    let result = run(
        "audio.concat",
        ToolInput::new()
            .with("files", files)
            .with("output", path_arg(&wav_union)),
    )
    .unwrap();
    assert_files_view(&result, None, "WAV");
    assert_eq!(probe(&wav_union).unwrap().audio.unwrap().codec, "pcm_s16le");
    assert_duration(&wav_union, 4.0, 0.3);

    // Nombre por defecto.
    let local = dir.path().join("tono.mp3");
    fs::copy(&fx.tone_mp3, &local).unwrap();
    let files = format!("{}\n{}", path_arg(&local), path_arg(&fx.tone_mp3));
    let result = run("audio.concat", ToolInput::new().with("files", files)).unwrap();
    assert_eq!(result.files, vec![dir.path().join("tono-unido.mp3")]);
    assert_files_view(&result, None, "MP3");

    assert!(matches!(
        run(
            "audio.concat",
            ToolInput::new().with("files", path_arg(&fx.tone_mp3)),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run("audio.concat", ToolInput::new().with("files", "")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn audio_canales_y_enrutado() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("achannels");

    let mono = dir.path().join("mono.wav");
    let out = run(
        "audio.channels",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_stereo_wav))
            .with("channels", "mono")
            .with("output", path_arg(&mono)),
    )
    .unwrap();
    assert_files_view(&out, Some(&channels_label(1)), "WAV");
    let info = probe(&mono).unwrap();
    assert_eq!(info.audio.unwrap().channels, 1);
    assert_duration(&mono, 2.0, 0.2);

    let stereo = dir.path().join("estereo.wav");
    let out = run(
        "audio.channels",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("channels", "stereo")
            .with("output", path_arg(&stereo)),
    )
    .unwrap();
    assert_files_view(&out, Some(&channels_label(2)), "WAV");
    assert_eq!(probe(&stereo).unwrap().audio.unwrap().channels, 2);
    assert!(matches!(
        run(
            "audio.channels",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("channels", "5.1")
                .with("output", path_arg(&dir.path().join("mal.wav"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Enrutado: izquierdo, derecho e intercambio sobre estéreo.
    for (mode, channels) in [("left", 1), ("right", 1), ("swap", 2)] {
        let out = dir.path().join(format!("{mode}.wav"));
        let result = run(
            "audio.convert_channels",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_stereo_wav))
                .with("mode", mode)
                .with("output", path_arg(&out)),
        )
        .unwrap_or_else(|error| panic!("{mode}: {error}"));
        assert_files_view(&result, Some(&channels_label(channels)), "WAV");
        let info = probe(&out).unwrap();
        assert_eq!(info.audio.unwrap().channels, channels, "{mode}");
    }
    // Sobre mono: izquierdo funciona; derecho e intercambio fallan.
    let left_mono = dir.path().join("izq_mono.wav");
    let result = run(
        "audio.convert_channels",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("mode", "left")
            .with("output", path_arg(&left_mono)),
    )
    .unwrap();
    assert_files_view(&result, Some(&channels_label(1)), "WAV");
    assert_eq!(probe(&left_mono).unwrap().audio.unwrap().channels, 1);
    for mode in ["right", "swap"] {
        assert!(
            matches!(
                run(
                    "audio.convert_channels",
                    ToolInput::new()
                        .with("file", path_arg(&fx.tone_wav))
                        .with("mode", mode)
                        .with("output", path_arg(&dir.path().join("mal.wav"))),
                ),
                Err(ToolError::Invalid(_))
            ),
            "{mode}"
        );
    }
    assert!(matches!(
        run(
            "audio.convert_channels",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_stereo_wav))
                .with("mode", "inventado")
                .with("output", path_arg(&dir.path().join("mal.wav"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn audio_volumen_normaliza_y_velocidad() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("afilters");

    // Volumen en porcentaje y en dB.
    let half = dir.path().join("mitad.wav");
    let out = run(
        "audio.volume",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("amount", "50")
            .with("unit", "percent")
            .with("output", path_arg(&half)),
    )
    .unwrap();
    assert_files_view(&out, Some("50 %"), "WAV");
    assert_eq!(probe(&half).unwrap().audio.unwrap().codec, "pcm_s16le");
    assert_duration(&half, 2.0, 0.2);

    let db = dir.path().join("menos6.mp3");
    let out = run(
        "audio.volume",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("amount", "-6")
            .with("unit", "db")
            .with("output", path_arg(&db)),
    )
    .unwrap();
    assert_files_view(&out, Some("-6 dB"), "MP3");
    assert_eq!(probe(&db).unwrap().audio.unwrap().codec, "mp3");

    assert!(matches!(
        run(
            "audio.volume",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("amount", "2000")
                .with("unit", "percent")
                .with("output", path_arg(&dir.path().join("mal.mp3"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            "audio.volume",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("amount", "abc")
                .with("output", path_arg(&dir.path().join("mal.mp3"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Normalizar EBU R128 (loudnorm) y pico.
    let loud = dir.path().join("loud.mp3");
    let out = run(
        "audio.normalize",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("mode", "loudnorm")
            .with("output", path_arg(&loud)),
    )
    .unwrap();
    assert_eq!(out.files, vec![loud.clone()]);
    let Some(ResultView::Stats(stats)) = out.view.as_ref() else {
        panic!(
            "audio.normalize loudnorm debe devolver Stats: {:?}",
            out.view
        );
    };
    assert_eq!(stats.items.len(), 2);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].value, "-16");
    assert_eq!(stats.items[0].unit.as_deref(), Some("LUFS"));
    assert_eq!(stats.items[1].unit.as_deref(), Some("LUFS"));
    assert!(
        stats.items[1].value.parse::<f64>().is_ok(),
        "sonoridad medida: {}",
        stats.items[1].value
    );
    assert_eq!(probe(&loud).unwrap().audio.unwrap().codec, "mp3");
    assert_duration(&loud, 2.0, 0.3);

    let peak = dir.path().join("pico.wav");
    let out = run(
        "audio.normalize",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("mode", "peak")
            .with("output", path_arg(&peak)),
    )
    .unwrap();
    assert_eq!(out.files, vec![peak.clone()]);
    let Some(ResultView::Stats(stats)) = out.view.as_ref() else {
        panic!("audio.normalize peak debe devolver Stats: {:?}", out.view);
    };
    assert_eq!(stats.items.len(), 3);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].value, "-1");
    assert_eq!(stats.items[0].unit.as_deref(), Some("dB"));
    assert_eq!(stats.items[1].unit.as_deref(), Some("dB"));
    assert_eq!(stats.items[2].unit.as_deref(), Some("dB"));
    assert!(
        stats.items[2].value.starts_with('+') || stats.items[2].value.starts_with('-'),
        "ganancia con signo: {}",
        stats.items[2].value
    );
    assert_eq!(probe(&peak).unwrap().audio.unwrap().codec, "pcm_s16le");
    assert_duration(&peak, 2.0, 0.2);

    assert!(matches!(
        run(
            "audio.normalize",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("mode", "rms")
                .with("output", path_arg(&dir.path().join("mal.mp3"))),
        ),
        Err(ToolError::Invalid(_))
    ));

    // Velocidad x2 y x0.5.
    let fast = dir.path().join("rapido.mp3");
    let out = run(
        "audio.speed",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_mp3))
            .with("speed", "2")
            .with("output", path_arg(&fast)),
    )
    .unwrap();
    assert_files_view(&out, Some("2x"), "MP3");
    assert!(files_items(&out)[0].detail.contains("1 s"));
    assert_duration(&fast, 1.0, 0.25);

    let slow = dir.path().join("lento.wav");
    let out = run(
        "audio.speed",
        ToolInput::new()
            .with("file", path_arg(&fx.tone_wav))
            .with("speed", "0.5")
            .with("output", path_arg(&slow)),
    )
    .unwrap();
    assert_files_view(&out, Some("0.5x"), "WAV");
    assert!(files_items(&out)[0].detail.contains("4 s"));
    assert_duration(&slow, 4.0, 0.35);

    assert!(matches!(
        run(
            "audio.speed",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_wav))
                .with("speed", "5")
                .with("output", path_arg(&dir.path().join("mal.wav"))),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn errores_de_entrada_y_sidecars() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("errores");
    let missing = dir.path().join("no-existe.mp3");
    for (id, key) in [
        ("video.probe", "file"),
        ("audio.convert", "file"),
        ("video.trim", "file"),
        ("audio.trim", "file"),
    ] {
        let input = ToolInput::new().with(key, path_arg(&missing));
        assert!(matches!(run(id, input), Err(ToolError::Invalid(_))), "{id}");
    }
    let directory_input = ToolInput::new().with("file", path_arg(dir.path()));
    assert!(matches!(
        run("audio.convert", directory_input),
        Err(ToolError::Invalid(_))
    ));
    // Un audio en herramientas de vídeo.
    assert!(matches!(
        run(
            "video.convert",
            ToolInput::new()
                .with("file", path_arg(&fx.tone_mp3))
                .with("format", "mp4")
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    // Añadir audio con archivo inexistente.
    assert!(matches!(
        run(
            "video.add_audio",
            ToolInput::new()
                .with("video", path_arg(&fx.clip))
                .with("audio", path_arg(&missing))
                .with("output", path_arg(&dir.path().join("mal.mp4"))),
        ),
        Err(ToolError::Invalid(_))
    ));
    // Resolución de sidecars: ffmpeg/ffprobe propios disponibles y error claro si falta.
    assert!(super::ffmpeg::sidecar("ffmpeg").is_ok());
    assert!(super::ffmpeg::sidecar("ffprobe").is_ok());
    assert!(matches!(
        super::ffmpeg::sidecar("sidecar-inexistente-dux"),
        Err(ToolError::Failed(_))
    ));
}

// -----------------------------------------------------------------------
// Vistas propias (pruebas puras, sin ffmpeg)
// -----------------------------------------------------------------------

#[test]
fn helpers_de_vista_construyen_lista_de_archivos() {
    let dir = temp_dir("views");
    let path = dir.path().join("clip.MP4");
    fs::write(&path, vec![0u8; 2048]).unwrap();
    assert_eq!(file_name(&path), "clip.MP4");
    assert_eq!(format_label(&path), "MP4");
    assert_eq!(format_label(&dir.path().join("sin_extension")), "");
    assert_eq!(short_duration(0.84), "0.8 s");
    assert_eq!(short_duration(12.34), "12.3 s");
    assert_eq!(short_duration(80.3), "00:01:20.300");
    assert_eq!(short_duration(f64::NAN), "00:00:00.000");
    assert_eq!(short_duration(-1.0), "00:00:00.000");
    assert_eq!(file_detail(&path, Some(1.0), None), "1 s · 2 KB · MP4");
    let part = part_label(2);
    assert!(!part.contains("{n}"));
    assert!(part.contains('2'));
    assert_eq!(
        file_detail(&path, Some(0.84), Some(&part)),
        format!("{part} · 0.8 s · 2 KB · MP4")
    );
    assert_eq!(
        file_detail(&dir.path().join("no-existe.mp4"), None, None),
        "MP4"
    );
    assert_eq!(resolution_label(80, 60), "80x60");
    assert_eq!(volume_label(50.0, "percent"), "50 %");
    assert_eq!(volume_label(-6.0, "db"), "-6 dB");
    assert_eq!(speed_label(1.5), "1.5x");
    assert!(channels_label(2).contains('2'));

    let single = single_file_view(&path, "detalle".to_string());
    assert_eq!(
        single,
        ResultView::Files(FilesView {
            items: vec![FileItemView {
                name: "clip.MP4".to_string(),
                detail: "detalle".to_string(),
                glyph: None,
            }],
            folder: None,
        })
    );
    let multi = files_view(
        &[path.clone(), dir.path().join("otro.mp3")],
        vec!["uno".to_string(), "dos".to_string()],
    );
    assert_eq!(
        multi,
        ResultView::Files(FilesView {
            items: vec![
                FileItemView {
                    name: "clip.MP4".to_string(),
                    detail: "uno".to_string(),
                    glyph: None,
                },
                FileItemView {
                    name: "otro.mp3".to_string(),
                    detail: "dos".to_string(),
                    glyph: None,
                },
            ],
            folder: None,
        })
    );
}

fn sample_info() -> MediaInfo {
    MediaInfo {
        container: "mov,mp4,m4a,3gp,3g2,mj2".to_string(),
        container_long: Some("QuickTime / MOV".to_string()),
        duration: Some(2.0),
        bit_rate: Some(100_000),
        video: Some(VideoStream {
            codec: "h264".to_string(),
            width: 160,
            height: 120,
            fps: Some(10.0),
            bit_rate: Some(80_000),
            pix_fmt: Some("yuv420p".to_string()),
        }),
        audio: Some(AudioStream {
            codec: "aac".to_string(),
            channels: 2,
            sample_rate: Some(44_100),
            bit_rate: Some(96_000),
        }),
    }
}

#[test]
fn texto_y_vista_de_probe_comparten_los_mismos_valores() {
    let info = sample_info();
    let path = Path::new("C:/media/clip.mp4");
    let text = super::video::format_probe(&info, path);
    let expected = [
        format!("{}: C:/media/clip.mp4", t("tools.video.probe.out.file")),
        format!(
            "{}: mov,mp4,m4a,3gp,3g2,mj2 (QuickTime / MOV)",
            t("tools.video.probe.out.container")
        ),
        format!(
            "{}: 00:00:02.000 (2 s)",
            t("tools.video.probe.out.duration")
        ),
        format!("{}: 160x120", t("tools.video.probe.out.resolution")),
        format!("{}: 10", t("tools.video.probe.out.fps")),
        format!("{}: h264 (80 kb/s)", t("tools.video.probe.out.video_codec")),
        format!(
            "{}: aac ({}: 2, {}: 44100 Hz, 96 kb/s)",
            t("tools.video.probe.out.audio_codec"),
            t("tools.video.probe.out.channels"),
            t("tools.video.probe.out.sample_rate")
        ),
        format!("{}: 100 kb/s", t("tools.video.probe.out.bitrate")),
    ]
    .join("\n");
    assert_eq!(text, expected);

    let ResultView::KeyValues(KeyValuesView { groups }) = super::video::probe_view(&info, path)
    else {
        panic!("video.probe debe devolver KeyValues");
    };
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].title, t("tools.media.view.general"));
    assert_eq!(groups[1].title, t("tools.category.video"));
    assert_eq!(groups[2].title, t("tools.category.audio"));
    // Las etiquetas son las del catálogo (se comparan por clave para no depender del idioma).
    let keys: Vec<&str> = groups[0].rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            t("tools.video.probe.out.file"),
            t("tools.video.probe.out.container"),
            t("tools.video.probe.out.duration"),
            t("tools.video.probe.out.bitrate"),
        ]
    );
    let general: Vec<(&str, bool)> = groups[0]
        .rows
        .iter()
        .map(|row| (row.value.as_str(), row.mono))
        .collect();
    assert_eq!(
        general,
        vec![
            ("C:/media/clip.mp4", true),
            ("mov,mp4,m4a,3gp,3g2,mj2 (QuickTime / MOV)", false),
            ("00:00:02.000 (2 s)", true),
            ("100 kb/s", true),
        ]
    );
    let video: Vec<(&str, bool)> = groups[1]
        .rows
        .iter()
        .map(|row| (row.value.as_str(), row.mono))
        .collect();
    assert_eq!(
        video,
        vec![("160x120", true), ("10", true), ("h264 (80 kb/s)", true)]
    );
    let audio: Vec<(&str, bool)> = groups[2]
        .rows
        .iter()
        .map(|row| (row.value.as_str(), row.mono))
        .collect();
    assert_eq!(
        audio,
        vec![("aac (96 kb/s)", true), ("2", true), ("44100 Hz", true)]
    );
    assert_eq!(groups[1].rows[0].key, t("tools.video.probe.out.resolution"));
    assert_eq!(
        groups[1].rows[2].key,
        t("tools.video.probe.out.video_codec")
    );
    assert_eq!(groups[2].rows[1].key, t("tools.video.probe.out.channels"));
    assert_eq!(
        groups[2].rows[2].key,
        t("tools.video.probe.out.sample_rate")
    );
}

#[test]
fn vista_de_probe_sin_pistas_muestra_avisos() {
    let info = MediaInfo::default();
    let ResultView::KeyValues(KeyValuesView { groups }) =
        super::video::probe_view(&info, Path::new("vacio.bin"))
    else {
        panic!("se esperaba KeyValues");
    };
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].rows.len(), 2);
    assert_eq!(groups[0].rows[1].value, t("tools.video.probe.out.unknown"));
    assert_eq!(groups[1].rows.len(), 1);
    assert_eq!(groups[1].rows[0].value, t("tools.video.probe.out.no_video"));
    assert!(!groups[1].rows[0].mono);
    assert_eq!(groups[2].rows.len(), 1);
    assert_eq!(groups[2].rows[0].value, t("tools.video.probe.out.no_audio"));
    assert!(!groups[2].rows[0].mono);
}

#[test]
fn vistas_de_normalizacion_muestran_niveles_y_ganancia() {
    let Some(ResultView::Stats(stats)) = super::audio::loudnorm_result_view(" -21.50 ") else {
        panic!("loudnorm debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 2);
    assert_eq!(stats.items[0].label, t("tools.media.view.after"));
    assert_eq!(stats.items[0].value, "-16");
    assert_eq!(stats.items[0].unit.as_deref(), Some("LUFS"));
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[1].label, t("tools.media.view.before"));
    assert_eq!(stats.items[1].value, "-21.5");
    assert_eq!(stats.items[1].unit.as_deref(), Some("LUFS"));
    assert!(!stats.items[1].hero);
    assert!(super::audio::loudnorm_result_view("nan").is_none());
    assert!(super::audio::loudnorm_result_view("").is_none());

    let Some(ResultView::Stats(stats)) = super::audio::peak_result_view(-6.0) else {
        panic!("pico debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 3);
    assert_eq!(stats.items[0].label, t("tools.media.view.after"));
    assert_eq!(stats.items[0].value, "-1");
    assert_eq!(stats.items[0].unit.as_deref(), Some("dB"));
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[1].label, t("tools.media.view.before"));
    assert_eq!(stats.items[1].value, "-6");
    assert_eq!(stats.items[1].unit.as_deref(), Some("dB"));
    assert_eq!(stats.items[2].label, t("tools.media.view.gain"));
    assert_eq!(stats.items[2].value, "+5");
    assert_eq!(stats.items[2].unit.as_deref(), Some("dB"));
    assert!(!stats.items[1].hero);
    assert!(!stats.items[2].hero);
    assert!(super::audio::peak_result_view(f64::NAN).is_none());
}

// -----------------------------------------------------------------------
// Limpiar metadatos de vídeo y audio
// -----------------------------------------------------------------------

fn ffprobe_json(path: &Path) -> serde_json::Value {
    let ffprobe = sidecars::resolve("ffprobe").expect("ffprobe de vendor/bin");
    let spec = CommandSpec::new(ffprobe)
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path.to_string_lossy().into_owned());
    let output = process::run(&spec, &CancelToken::new(), &mut |_, _| {}).unwrap();
    assert!(output.success, "ffprobe: {}", output.stderr);
    serde_json::from_str(&output.stdout).unwrap()
}

fn tag_keys(value: &serde_json::Value) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(tags) = value
        .get("format")
        .and_then(|format| format.get("tags"))
        .and_then(|tags| tags.as_object())
    {
        keys.extend(tags.keys().cloned());
    }
    if let Some(streams) = value.get("streams").and_then(|streams| streams.as_array()) {
        for stream in streams {
            if let Some(tags) = stream.get("tags").and_then(|tags| tags.as_object()) {
                keys.extend(tags.keys().cloned());
            }
        }
    }
    keys.into_iter()
        .map(|key| key.to_ascii_lowercase())
        .collect()
}

fn stream_kinds(value: &serde_json::Value) -> Vec<String> {
    value
        .get("streams")
        .and_then(|streams| streams.as_array())
        .map(|streams| {
            streams
                .iter()
                .filter_map(|stream| {
                    stream
                        .get("codec_type")
                        .and_then(|kind| kind.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn video_strip_metadata_quita_etiquetas_y_conserva_pistas() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("strip_video");
    let clip = fx.clip.to_string_lossy().into_owned();
    let dirty = dir.path().join("sucia.mp4");
    fixture(
        &[
            "-i",
            &clip,
            "-c",
            "copy",
            "-metadata",
            "title=Título secreto",
            "-metadata",
            "artist=Artista",
            "-metadata",
            "comment=Nota privada",
        ],
        &dirty,
    );
    let before = ffprobe_json(&dirty);
    assert!(
        tag_keys(&before).contains(&"title".to_string()),
        "el fixture debe tener título: {:?}",
        tag_keys(&before)
    );
    assert_eq!(stream_kinds(&before), vec!["video", "audio"]);

    let result = run(
        "video.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty)),
    )
    .unwrap();
    let output = dir.path().join("sucia-sin-metadatos.mp4");
    assert_eq!(result.files, vec![output.clone()]);
    assert_eq!(
        result.text.as_deref(),
        Some(
            format!(
                "{}: {}",
                t("tools.video.strip_metadata.out.saved"),
                output.display()
            )
            .as_str()
        )
    );
    let items = files_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "sucia-sin-metadatos.mp4");
    assert!(items[0].detail.ends_with(" · MP4"), "{}", items[0].detail);

    let after = ffprobe_json(&output);
    let tags = tag_keys(&after);
    for forbidden in ["title", "artist", "comment"] {
        assert!(
            !tags.contains(&forbidden.to_string()),
            "queda la etiqueta {forbidden}: {tags:?}"
        );
    }
    assert_eq!(stream_kinds(&after), vec!["video", "audio"]);
    let info = probe(&output).unwrap();
    assert!(info.has_video() && info.has_audio());
    let duration = info.duration.unwrap();
    assert!((duration - 2.0).abs() < 0.3, "duración {duration}");
    assert_eq!(info.video.unwrap().codec, "h264");
    assert_eq!(info.audio.unwrap().codec, "aac");

    // Otro contenedor de salida (mkv) y ruta explícita.
    let mkv = dir.path().join("limpio.mkv");
    let other = run(
        "video.strip_metadata",
        ToolInput::new()
            .with("file", path_text(&dirty))
            .with("output", path_text(&mkv)),
    )
    .unwrap();
    assert_eq!(other.files, vec![mkv.clone()]);
    let mkv_json = ffprobe_json(&mkv);
    let format_name = mkv_json["format"]["format_name"].as_str().unwrap();
    assert!(format_name.contains("matroska"), "{format_name}");
    let mkv_tags = tag_keys(&mkv_json);
    assert!(!mkv_tags.contains(&"title".to_string()));
    assert_eq!(stream_kinds(&mkv_json), vec!["video", "audio"]);

    // La salida no puede pisar la entrada.
    assert!(matches!(
        run(
            "video.strip_metadata",
            ToolInput::new()
                .with("file", path_text(&dirty))
                .with("output", path_text(&dirty))
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn audio_strip_metadata_quita_etiquetas_y_caratula() {
    if !media_available() {
        return;
    }
    let fx = fixtures();
    let dir = temp_dir("strip_audio");
    let tone = fx.tone_mp3.to_string_lossy().into_owned();
    let cover = fx.img_a.to_string_lossy().into_owned();
    let dirty = dir.path().join("sucia.mp3");
    fixture(
        &[
            "-i",
            &tone,
            "-i",
            &cover,
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-c",
            "copy",
            "-id3v2_version",
            "3",
            "-metadata:s:v",
            "title=Portada",
            "-metadata:s:v",
            "comment=Cover (front)",
            "-metadata",
            "title=Canción secreta",
            "-metadata",
            "artist=Artista",
            "-metadata",
            "album=Álbum",
        ],
        &dirty,
    );
    let before = ffprobe_json(&dirty);
    assert!(
        tag_keys(&before).contains(&"title".to_string()),
        "el fixture debe tener título: {:?}",
        tag_keys(&before)
    );
    assert_eq!(
        stream_kinds(&before).len(),
        2,
        "el fixture debe llevar carátula: {:?}",
        stream_kinds(&before)
    );

    let result = run(
        "audio.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty)),
    )
    .unwrap();
    let output = dir.path().join("sucia-sin-metadatos.mp3");
    assert_eq!(result.files, vec![output.clone()]);
    assert_eq!(
        result.text.as_deref(),
        Some(
            format!(
                "{}: {}",
                t("tools.audio.strip_metadata.out.saved"),
                output.display()
            )
            .as_str()
        )
    );
    let items = files_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "sucia-sin-metadatos.mp3");
    assert!(items[0].detail.ends_with(" · MP3"), "{}", items[0].detail);

    let after = ffprobe_json(&output);
    assert_eq!(stream_kinds(&after), vec!["audio"]);
    let tags = tag_keys(&after);
    for forbidden in ["title", "artist", "album", "comment"] {
        assert!(
            !tags.contains(&forbidden.to_string()),
            "queda la etiqueta {forbidden}: {tags:?}"
        );
    }
    let info = probe(&output).unwrap();
    assert!(info.has_audio() && !info.has_video());
    let duration = info.duration.unwrap();
    assert!((duration - 2.0).abs() < 0.3, "duración {duration}");
    // Los bytes no deben arrastrar el título ni el ID3 antiguo.
    let bytes = fs::read(&output).unwrap();
    assert!(bytes.len() > 1000);
    let text = String::from_utf8_lossy(&bytes);
    assert!(!text.contains("Canción secreta"));
    assert!(!text.contains("Artista"));

    // M4A: también pierde las etiquetas.
    let dirty_m4a = dir.path().join("sucia.m4a");
    fixture(
        &[
            "-i",
            &tone,
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-metadata",
            "title=Título M4A",
            "-metadata",
            "artist=Artista M4A",
        ],
        &dirty_m4a,
    );
    assert!(tag_keys(&ffprobe_json(&dirty_m4a)).contains(&"title".to_string()));
    let m4a = run(
        "audio.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty_m4a)),
    )
    .unwrap();
    let output_m4a = dir.path().join("sucia-sin-metadatos.m4a");
    assert_eq!(m4a.files, vec![output_m4a.clone()]);
    let m4a_json = ffprobe_json(&output_m4a);
    assert_eq!(stream_kinds(&m4a_json), vec!["audio"]);
    let m4a_tags = tag_keys(&m4a_json);
    for forbidden in ["title", "artist"] {
        assert!(
            !m4a_tags.contains(&forbidden.to_string()),
            "queda la etiqueta {forbidden}: {m4a_tags:?}"
        );
    }
    assert!(files_items(&m4a)[0].detail.ends_with(" · M4A"));

    // Entrada obligatoria.
    assert!(matches!(
        run("audio.strip_metadata", ToolInput::new()),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
#[ignore = "genera artefactos de muestra si DUX_SNAPSHOT_DIR está definida"]
fn snapshot_ronda_18_strip_metadata() {
    let Some(dir) = std::env::var_os("DUX_SNAPSHOT_DIR").map(PathBuf::from) else {
        return;
    };
    if !media_available() {
        return;
    }
    fs::create_dir_all(&dir).unwrap();
    let fx = fixtures();
    let clip = fx.clip.to_string_lossy().into_owned();
    let tone = fx.tone_mp3.to_string_lossy().into_owned();
    let cover = fx.img_a.to_string_lossy().into_owned();
    let dirty_video = dir.join("video-sucio.mp4");
    fixture(
        &[
            "-i",
            &clip,
            "-c",
            "copy",
            "-metadata",
            "title=Vídeo de ejemplo",
            "-metadata",
            "artist=DUX",
            "-metadata",
            "comment=Metadatos de prueba",
        ],
        &dirty_video,
    );
    let dirty_audio = dir.join("audio-sucio.mp3");
    fixture(
        &[
            "-i",
            &tone,
            "-i",
            &cover,
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-c",
            "copy",
            "-id3v2_version",
            "3",
            "-metadata:s:v",
            "title=Portada",
            "-metadata:s:v",
            "comment=Cover (front)",
            "-metadata",
            "title=Canción de ejemplo",
            "-metadata",
            "artist=DUX",
            "-metadata",
            "album=Álbum de prueba",
        ],
        &dirty_audio,
    );
    let video = run(
        "video.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty_video)),
    )
    .unwrap();
    let audio = run(
        "audio.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty_audio)),
    )
    .unwrap();
    for (name, path, original) in [
        ("video-ffprobe-antes.json", &video.files[0], &dirty_video),
        ("video-ffprobe-despues.json", &video.files[0], &dirty_video),
        ("audio-ffprobe-antes.json", &audio.files[0], &dirty_audio),
        ("audio-ffprobe-despues.json", &audio.files[0], &dirty_audio),
    ] {
        let target = if name.contains("antes") {
            original
        } else {
            path
        };
        let json = ffprobe_json(target);
        fs::write(dir.join(name), serde_json::to_string_pretty(&json).unwrap()).unwrap();
    }
    fs::write(
        dir.join("resultados.txt"),
        format!(
            "{}\n{}\n",
            video.text.unwrap_or_default(),
            audio.text.unwrap_or_default()
        ),
    )
    .unwrap();
}
