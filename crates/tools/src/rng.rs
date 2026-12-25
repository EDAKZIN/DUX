//! Generador pseudoaleatorio mínimo (xorshift64*) para herramientas sin dependencias externas.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Mezcla una semilla con splitmix64 para que cualquier entrada produzca bits útiles.
fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    let value = z ^ (z >> 31);
    if value == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        value
    }
}

/// Semilla nueva a partir del reloj, el proceso y un contador global.
pub fn seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    mix(nanos ^ (pid << 32) ^ count.wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

/// Generador xorshift64*.
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn from_seed(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    /// Generador con semilla nueva (reloj + proceso + contador).
    pub fn seeded() -> Self {
        Self::from_seed(seed())
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut value = self.state;
        value ^= value >> 12;
        value ^= value << 25;
        value ^= value >> 27;
        self.state = value;
        value.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Entero uniforme aproximado en `0..limit`; con `limit == 0` devuelve 0.
    pub fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            0
        } else {
            (self.next_u64() % limit as u64) as usize
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/rng_tests.rs"]
mod tests;
