//! Canonical simulation-state hashing.
//!
//! Replays record periodic checkpoints of the full simulation state. Every
//! system writes its gameplay-relevant fields into a [`StateHasher`] in a
//! fixed order; two simulations are in sync exactly when their hashes match.

use std::fmt;

/// Incremental BLAKE3 hasher with typed, little-endian writes.
pub struct StateHasher(blake3::Hasher);

impl Default for StateHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl StateHasher {
    pub fn new() -> Self {
        StateHasher(blake3::Hasher::new())
    }

    #[inline]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    #[inline]
    pub fn write_u8(&mut self, v: u8) {
        self.0.update(&[v]);
    }

    #[inline]
    pub fn write_u32(&mut self, v: u32) {
        self.0.update(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_i32(&mut self, v: i32) {
        self.0.update(&v.to_le_bytes());
    }

    #[inline]
    pub fn write_u64(&mut self, v: u64) {
        self.0.update(&v.to_le_bytes());
    }

    pub fn finish(&self) -> StateHash {
        StateHash(*self.0.finalize().as_bytes())
    }
}

/// A 256-bit digest of simulation state.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct StateHash(pub [u8; 32]);

impl fmt::Display for StateHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in &self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for StateHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The first 8 bytes are plenty to tell checkpoints apart in logs.
        for byte in &self.0[..8] {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}
