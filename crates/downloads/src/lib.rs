//! Motor de descargas de DUX: cola persistente, backends híbridos (HTTP directo, HLS, yt-dlp y
//! gallery-dl), historial, pausa/reanudación y detección de recursos en páginas web.

pub mod backends;
pub mod model;
pub mod panel;
pub mod store;

pub use backends::direct::{DirectBackend, SniffedType, sniff_bytes};
pub use backends::discover::{ResourceLink, detect_resources, extract_resources};
pub use backends::engine::{Engine, GALLERY_FORMAT_ID, MAX_CONCURRENCY, probe, probe_cancellable};
pub use backends::gallerydl::GalleryDlBackend;
pub use backends::hls::HlsBackend;
pub use backends::pagelist::PageListBackend;
pub use backends::ytdlp::{MP3_FORMAT_ID, YtDlpBackend};
pub use model::{DownloadEntry, DownloadEvent, DownloadId, DownloadState};
pub use panel::{DownloadsPanel, PanelAction, RowAction};
pub use store::{MAX_HISTORY, Store};
