//! Administrador de procesos y servicios.

pub mod sampler;

pub use sampler::{
    ProcessInfo, ProcessSampler, ProcessSort, combine_ticks, cpu_percent, process_image_path,
    sort_processes,
};
