//! A fast hasher for the reader's maps: FNV-1a (G. Fowler, L. C. Noll and K.-P. Vo,
//! <http://www.isthe.com/chongo/tech/comp/fnv/>), a multiply and an exclusive or a byte. The
//! standard library's SipHash costs many times that, and in WebAssembly every instruction is paid
//! for from the tool's fuel. A file crafted to collide only slows its own read, which the fuel
//! budget ends.

use std::hash::{BuildHasherDefault, Hasher};

pub struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn write_usize(&mut self, n: usize) {
        self.0 = (self.0 ^ n as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Fnv>>;
pub type HashSet<K> = std::collections::HashSet<K, BuildHasherDefault<Fnv>>;
