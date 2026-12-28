//! Finds the first shape of each kind in a body.
//!
//! The game's flags for a shape depend only on its kind and on the body it names, so within one body a single shape of
//! each kind stands for all of them. A shape in the list that names another body has the flags that go with that one.

use std::ptr;

use crate::game::creation::{Body, Kind, Shape, Shared};

/// How many shapes ahead a part record is prefetched. The shape itself, which holds the pointer to the record, is
/// prefetched twice as far ahead.
pub const AHEAD: usize = 16;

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

/// Calls `first` with the first shape of each kind in `body`, and again for a kind that `met` has evicted. Returns
/// false as soon as a shape has no part record or names another body.
///
/// # Safety
/// `body` is live and its list does not change during the call.
pub unsafe fn each_kind(
    body: *const Body,
    met: &mut Met,
    mut first: impl FnMut(&Shared<Shape>),
) -> bool {
    met.forget();
    // SAFETY: the caller's contract.
    let all = unsafe { (*body).shapes() };
    for (number, shape) in all.iter().enumerate() {
        if let Some(far) = all.get(number + 2 * AHEAD) {
            // SAFETY: a shape in a body's list is live. Only the addresses of its fields are taken.
            let (part, body) =
                unsafe { (&raw const (*far.object).part, &raw const (*far.object).body) };
            fetch(part);
            fetch(body);
        }
        if let Some(near) = all.get(number + AHEAD) {
            // SAFETY: as above.
            fetch(unsafe { (*near.object).part });
        }
        // SAFETY: as above.
        let (part, holder) = unsafe { ((*shape.object).part, (*shape.object).body.object) };
        if part.is_null() || !ptr::eq(holder, body) {
            return false;
        }
        // SAFETY: a live shape owns its part record.
        if met.is_new(unsafe { (*part).kind }) {
            first(shape);
        }
    }
    true
}

pub fn fetch<T>(from: *const T) {
    use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
    // SAFETY: SSE is part of every x86-64 processor, and a prefetch has no effect the program can see.
    unsafe { _mm_prefetch::<_MM_HINT_T0>(from.cast()) };
}

#[cfg(test)]
mod tests {
    use std::mem::zeroed;

    use super::*;
    use crate::game::creation::Part;

    #[test]
    fn a_kind_is_new_once_and_again_after_another_took_its_place_or_all_were_forgotten() {
        let (wood, as_wood) = ([1, 0], [1 + KINDS as u64, 0]);
        let mut met = Met::new();
        assert!(met.is_new(wood) && !met.is_new(wood));
        assert!(met.is_new(as_wood) && met.is_new(wood));
        met.forget();
        assert!(met.is_new(wood));
    }

    /// Runs `each_kind` over three shapes of two kinds, after `change`. Returns its result and the indices of the
    /// shapes it passed on.
    fn handed_over(change: fn(&mut [Shape; 3])) -> (bool, Vec<usize>) {
        // SAFETY: numbers and raw pointers, for which zero bytes are valid.
        let (mut parts, mut shapes): ([Part; 3], [Shape; 3]) = unsafe { zeroed() };
        for (part, kind) in parts.iter_mut().zip([1, 2, 1]) {
            part.kind = [kind, 7];
        }
        let mut body = Body::empty(0);
        let at = &raw mut body;
        for (shape, part) in shapes.iter_mut().zip(&parts) {
            shape.part = part;
            shape.body.object = at;
        }
        change(&mut shapes);
        let list = shapes.each_mut().map(|shape| Shared {
            object: ptr::from_mut(shape),
            count: ptr::null_mut(),
        });
        let ends = list.as_ptr_range();
        (body.first, body.end) = (ends.start, ends.end);
        let mut handed = Vec::new();
        // SAFETY: the body and its shapes are live, and nothing changes them during the call.
        let whole = unsafe {
            each_kind(&raw const body, &mut Met::new(), |shape| {
                handed.push(list.iter().position(|one| one.object == shape.object));
            })
        };
        (whole, handed.into_iter().flatten().collect())
    }

    #[test]
    fn the_first_of_each_kind_is_handed_over_once() {
        assert_eq!(handed_over(|_| ()), (true, vec![0, 1]));
    }

    #[test]
    fn a_shape_with_no_record_or_of_another_body_ends_the_walk() {
        assert_eq!(
            handed_over(|shapes| shapes[1].part = ptr::null()),
            (false, vec![0])
        );
        assert_eq!(
            handed_over(|shapes| shapes[2].body.object = ptr::null_mut()),
            (false, vec![0, 1])
        );
    }

    #[test]
    fn a_kind_with_the_number_nought_is_a_kind_like_any_other() {
        let mut met = Met::new();
        assert!(met.is_new([0, 0]) && !met.is_new([0, 0]));
    }
}
