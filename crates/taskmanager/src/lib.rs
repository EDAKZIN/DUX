//! Administrador de procesos y servicios.

pub mod panel;
pub mod sampler;

pub use panel::{PanelAction, TaskManagerPanel};
pub use sampler::{
    ProcessInfo, ProcessSampler, ProcessSort, combine_ticks, cpu_percent, disk_rate,
    process_image_path, sort_processes,
};
