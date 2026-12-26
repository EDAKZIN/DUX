//! Puertos TCP en escucha y endpoints UDP con el proceso que los usa.

pub mod panel;
pub mod sampler;

pub use panel::{
    CLEAR, CONFIRM_WINDOW, KILL, MAX_ROWS, NOTICE_WINDOW, PanelAction, PortsPanel, REFRESH,
    REFRESH_INTERVAL, ROW, SEARCH, count_processes, filter_entries, normalize_query,
    search_matches, summarize,
};
pub use sampler::{
    Family, KillError, PortEntry, Protocol, UNKNOWN_PROCESS, decode_port, format_ipv4, format_ipv6,
    is_protected_pid, kill_pid, list_ports, normalize_entries, terminate_process,
};
