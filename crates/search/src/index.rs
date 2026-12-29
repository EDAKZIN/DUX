//! Estado compartido de los índices construidos en segundo plano.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Callback que despierta al hilo de UI; se guarda en un `Arc` para compartirlo entre hilos.
#[derive(Default)]
pub(crate) struct Wake {
    callback: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Wake {
    pub(crate) fn set(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        *self.lock() = Some(callback);
    }

    pub(crate) fn notify(&self) {
        let callback = self.lock().clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<dyn Fn() + Send + Sync>>> {
        self.callback
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

/// Estado de un índice que se construye en un hilo de fondo: indica si hay una
/// construcción en curso, cuenta las versiones publicadas y despierta a la UI al terminar.
pub struct IndexState {
    version: AtomicU64,
    indexing: AtomicBool,
    wake: Wake,
}

impl IndexState {
    pub(crate) fn new() -> Self {
        Self {
            version: AtomicU64::new(0),
            indexing: AtomicBool::new(false),
            wake: Wake::default(),
        }
    }

    /// Marca el índice como listo (para proveedores con entradas ya construidas).
    pub(crate) fn publish_ready(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
        self.indexing.store(false, Ordering::SeqCst);
    }

    /// Reserva la construcción en segundo plano; falso si ya había una en curso.
    pub(crate) fn begin(&self) -> bool {
        self.indexing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    /// Cancela una construcción que no llegó a arrancar.
    pub(crate) fn abort(&self) {
        self.indexing.store(false, Ordering::SeqCst);
    }

    /// Publica un índice nuevo y despierta a la UI.
    pub(crate) fn finish(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
        self.indexing.store(false, Ordering::SeqCst);
        self.wake.notify();
    }

    /// Verdadero mientras haya una construcción en curso.
    pub fn is_indexing(&self) -> bool {
        self.indexing.load(Ordering::SeqCst)
    }

    /// Versión publicada del índice; cambia cada vez que se publica un índice nuevo.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    pub(crate) fn set_waker(&self, waker: Arc<dyn Fn() + Send + Sync>) {
        self.wake.set(waker);
    }
}

impl std::fmt::Debug for IndexState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexState")
            .field("version", &self.version())
            .field("indexing", &self.is_indexing())
            .finish()
    }
}

/// Proveedor con un índice en memoria construido en segundo plano.
pub trait IndexedProvider {
    /// Estado compartido del índice (versión, construcción en curso y waker).
    #[doc(hidden)]
    fn index_state(&self) -> Arc<IndexState>;

    /// Pide reconstruir el índice en segundo plano; falso si ya había una en curso o el
    /// proveedor no lo admite.
    fn refresh_index(&self) -> bool {
        false
    }
}
