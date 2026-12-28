//! Finds the first shape of each kind in a body.
//!
//! The game's flags for a shape depend only on its kind and on the body it names, so within one body a single shape of
//! each kind stands for all of them. A shape in the list that names another body has the flags that go with that one.

use crate::game::creation::Kind;

/// How many kinds are remembered at once. The big creations measured have fewer than a hundred.
pub const KINDS: usize = 256;

/// The kinds met so far, each in a slot chosen by its hash. Two kinds with the same slot evict each other, so a kind
/// can be new more than once but is never missed.
pub struct Met([Option<Kind>; KINDS]);

impl Met {
    pub const fn new() -> Self {
        Self([None; KINDS])
    }

    pub fn forget(&mut self) {
        self.0.fill(None);
    }

    /// Whether `kind` is not remembered yet. From now on it is.
    pub fn is_new(&mut self, kind: Kind) -> bool {
        let mixed = kind[0] ^ kind[1];
        let place = (mixed ^ (mixed >> 32)) as usize % KINDS;
        if self.0[place] == Some(kind) {
            return false;
        }
        self.0[place] = Some(kind);
        true
    }
}

/// Has the processor fetch the memory at `from` before its turn.
pub fn fetch<T>(from: *const T) {
    use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
    // SAFETY: SSE is part of every x86-64 processor, and a prefetch has no effect the program can see.
    unsafe { _mm_prefetch::<_MM_HINT_T0>(from.cast()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_new_once_and_again_after_another_took_its_place_or_all_were_forgotten() {
        let (wood, as_wood) = ([1, 0], [1 + KINDS as u64, 0]);
        let mut met = Met::new();
        assert!(met.is_new(wood) && !met.is_new(wood));
        assert!(met.is_new(as_wood) && met.is_new(wood));
        met.forget();
        assert!(met.is_new(wood));
    }

    #[test]
    fn a_kind_with_the_number_nought_is_a_kind_like_any_other() {
        let mut met = Met::new();
        assert!(met.is_new([0, 0]) && !met.is_new([0, 0]));
    }
}
