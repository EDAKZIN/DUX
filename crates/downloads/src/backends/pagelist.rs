//! Backend de la opción «Lista» para páginas con varios recursos descubiertos (HTML/XHR):
//! vuelve a descubrir los recursos de la página y descarga cada uno con su backend
//! (directo o HLS), informando del avance total de la lista.

use std::fs;
use std::path::PathBuf;

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;

use super::direct::DirectBackend;
use super::discover::{self, ResourceLink};
use super::hls::HlsBackend;
use super::{is_hls_url, is_http_url};

/// Backend que descarga todos los recursos descubiertos en una página.
#[derive(Clone, Debug, Default)]
pub struct PageListBackend;

impl PageListBackend {
    pub fn new() -> Self {
        Self
    }
}

/// Recursos descargables de una página (excluye la propia opción de lista).
fn downloadable_links(links: Vec<ResourceLink>) -> Vec<ResourceLink> {
    links
        .into_iter()
        .filter(|link| link.kind != DownloadKind::Playlist && is_http_url(&link.url))
        .collect()
}

fn item_format(link: &ResourceLink) -> DownloadFormat {
    DownloadFormat::new(
        format!("res:{}", link.url),
        link.label.clone(),
        link.extension.clone().unwrap_or_default(),
        link.kind,
    )
}

impl DownloadBackend for PageListBackend {
    fn name(&self) -> &'static str {
        "page-list"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_http_url(url)
    }

    fn formats(&self, url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError> {
        let links = downloadable_links(discover::detect_resources(url, ctx)?);
        if links.is_empty() {
            return Err(DownloadError::new(
                "la página no tiene archivos descargables",
            ));
        }
        let count = links.len();
        Ok(vec![DownloadFormat::new(
            format!("list:{url}"),
            format!("Lista ({count})"),
            "mp4",
            DownloadKind::Playlist,
        )])
    }

    fn run(
        &self,
        request: &DownloadRequest,
        ctx: &dyn Progress,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, DownloadError> {
        if ctx.is_cancelled() {
            return Err(DownloadError::new("cancelado"));
        }
        let links = downloadable_links(discover::detect_resources(&request.url, ctx)?);
        if links.is_empty() {
            return Err(DownloadError::new(
                "la página no tiene archivos descargables",
            ));
        }
        fs::create_dir_all(&request.output_dir).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear la carpeta {}: {error}",
                request.output_dir.display()
            ))
        })?;
        let total = links.len();
        let mut first_path: Option<PathBuf> = None;
        for (index, link) in links.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(DownloadError::new("cancelado"));
            }
            let item_request = DownloadRequest {
                url: link.url.clone(),
                output_dir: request.output_dir.clone(),
                format: item_format(link),
                referer: None,
            };
            let mut item_progress = |progress: DownloadProgress| {
                // Progreso agregado: cada elemento ocupa una fracción igual del total.
                let fraction = progress
                    .fraction
                    .map(|value| ((index as f32) + value.clamp(0.0, 1.0)) / total as f32);
                on_progress(DownloadProgress {
                    fraction,
                    downloaded_bytes: progress.downloaded_bytes,
                    total_bytes: progress.total_bytes,
                    speed_bytes_per_sec: progress.speed_bytes_per_sec,
                    eta_secs: progress.eta_secs,
                    message: progress.message,
                });
            };
            let path = if is_hls_url(&link.url) {
                HlsBackend::new().run(&item_request, ctx, &mut item_progress)?
            } else {
                DirectBackend::new().run(&item_request, ctx, &mut item_progress)?
            };
            if first_path.is_none() {
                first_path = Some(path);
            }
            on_progress(DownloadProgress {
                fraction: Some((index + 1) as f32 / total as f32),
                ..DownloadProgress::default()
            });
        }
        first_path.ok_or_else(|| DownloadError::new("no se descargó ningún archivo de la lista"))
    }
}
