//! Our walk: the game's traversal with each pair tested when it is pushed instead of when it is popped.
//!
//! The game pops a pair of nodes, moves node b's box into tree 0's frame and tests it against node a's; a passing pair
//! pushes its children's pairs, or calls the leaf callback when both nodes are leaves. A failing pair is popped and
//! dropped with nothing else done, so never pushing it keeps every other pair where it was: the passing pairs pop in
//! the game's order, and the leaf pairs come out in its order too.
//!
//! The test is the game's, lane by lane. For lane r, with the transform's basis m and origin o, and node b's center c
//! and half extent e:
//! - c = (max + min) * 0.5 and e = (max - min) * 0.5;
//! - c' = (cz * m[r][2] + m[r][0] * cx) + (cy * m[r][1] + o[r]);
//! - e' = (|m[r][0]| * ex + |m[r][1]| * ey) + |m[r][2]| * ez;
//! - min' = (c' - e') - t and max' = (e' + c') + t;
//! - the pair fails if, in x, y or z, a.max < min' or max' < a.min (a NaN fails no comparison, so it passes).
//!
//! The four lanes run side by side in SSE, each doing the game's scalar operations in the game's order, with no fused
//! multiply-add; the fourth lane is ignored, as the game ignores it. Swapping the operands of a product or a sum gives
//! the same value; only a NaN's payload could differ, and no NaN survives the comparisons. Node b's moved box is
//! computed once when its pairs are pushed and carried on the stack, so a pair with the same node b reuses it.

use std::arch::x86_64::{
    __m128, _mm_add_ps, _mm_and_ps, _mm_castsi128_ps, _mm_cmplt_ps, _mm_loadu_ps, _mm_movemask_ps,
    _mm_mul_ps, _mm_or_ps, _mm_set1_epi32, _mm_set1_ps, _mm_setr_ps, _mm_shuffle_ps, _mm_sub_ps,
};

use crate::game::bullet::dbvt::{DbvtNode, Transform};

/// Two leaves, in the order the game passes them to its leaf callback.
pub type LeafPair = (*const DbvtNode, *const DbvtNode);

/// A pair that passed its test, with node b's box moved into tree 0's frame.
#[derive(Clone, Copy)]
pub struct Entry {
    moved: Moved,
    a: *const DbvtNode,
    b: *const DbvtNode,
}

#[derive(Clone, Copy)]
struct Moved {
    min: __m128,
    max: __m128,
}

/// An internal node with a null first child, which the game's traversal would read through.
#[derive(Debug, PartialEq, Eq)]
pub struct NullChild;

/// Fills `pairs` with the leaf pairs the game's traversal passes to its leaf callback for these arguments, in its
/// order. `stack` is scratch space.
///
/// # Safety
/// The roots are null or live nodes, every internal node below them has live children (a null first child is
/// refused), `transform` is live, and nothing writes any of them meanwhile.
#[target_feature(enable = "sse2")]
pub unsafe fn collect(
    roots: [*const DbvtNode; 2],
    transform: *const Transform,
    threshold: f32,
    stack: &mut Vec<Entry>,
    pairs: &mut Vec<LeafPair>,
) -> Result<(), NullChild> {
    pairs.clear();
    stack.clear();
    let [root0, root1] = roots;
    if root0.is_null() || root1.is_null() {
        return Ok(());
    }
    // SAFETY: the caller's contract.
    let frame = unsafe { Frame::new(transform, threshold) };
    // SAFETY: live roots (the caller's contract).
    let moved = unsafe { frame.moved(root1) };
    // SAFETY: as above.
    if !unsafe { passes(root0, moved) } {
        return Ok(());
    }
    stack.push(Entry {
        moved,
        a: root0,
        b: root1,
    });
    while let Some(Entry { moved, a, b }) = stack.pop() {
        // SAFETY: every entry's nodes are the roots or live children of internal nodes.
        let (a_children, b_children) = unsafe { (children(a)?, children(b)?) };
        let mut depth = stack.len();
        stack.reserve(4);
        let top = stack.as_mut_ptr();
        // Writes the pair on top of the stack and keeps it only if it passes, so there is no branch on the test.
        let mut push = |a: *const DbvtNode, b: *const DbvtNode, moved: Moved| {
            // SAFETY: `a` is a node of an entry or a live child of one.
            let keep = unsafe { passes(a, moved) };
            // SAFETY: at most four writes per pop, each at most three past the popped length, within the four slots
            // reserved above.
            unsafe { top.add(depth).write(Entry { moved, a, b }) };
            depth += usize::from(keep);
        };
        match (a_children, b_children) {
            (Some([a0, a1]), Some([b0, b1])) => {
                // SAFETY: an internal node's live children.
                let (moved0, moved1) = unsafe { (frame.moved(b0), frame.moved(b1)) };
                push(a0, b0, moved0);
                push(a1, b0, moved0);
                push(a0, b1, moved1);
                push(a1, b1, moved1);
            }
            (Some([a0, a1]), None) => {
                push(a0, b, moved);
                push(a1, b, moved);
            }
            (None, Some([b0, b1])) => {
                // SAFETY: as above.
                let (moved0, moved1) = unsafe { (frame.moved(b0), frame.moved(b1)) };
                push(a, b0, moved0);
                push(a, b1, moved1);
            }
            (None, None) => pairs.push((a, b)),
        }
        // SAFETY: the entries below `depth` are the old ones and the kept writes above them.
        unsafe { stack.set_len(depth) };
    }
    Ok(())
}

// An internal node's two children, or `None` for a leaf.
//
// # Safety
// `node` is live.
unsafe fn children(node: *const DbvtNode) -> Result<Option<[*const DbvtNode; 2]>, NullChild> {
    // SAFETY: the caller's contract.
    match unsafe { (*node).children } {
        [_, second] if second.is_null() => Ok(None),
        [first, _] if first.is_null() => Err(NullChild),
        both => Ok(Some(both)),
    }
}

// The transform's columns, their absolute values, the origin and the threshold, one row per lane.
struct Frame {
    columns: [__m128; 3],
    absolute: [__m128; 3],
    origin: __m128,
    threshold: __m128,
    half: __m128,
}

impl Frame {
    // # Safety
    // `transform` is live.
    #[target_feature(enable = "sse2")]
    unsafe fn new(transform: *const Transform, threshold: f32) -> Self {
        // SAFETY: the caller's contract.
        let Transform { basis, origin } = unsafe { transform.read() };
        let columns = [0, 1, 2].map(|j| _mm_setr_ps(basis[0][j], basis[1][j], basis[2][j], 0.0));
        let sign_cleared = _mm_castsi128_ps(_mm_set1_epi32(0x7fff_ffff));
        Self {
            absolute: columns.map(|column| _mm_and_ps(column, sign_cleared)),
            columns,
            origin: _mm_setr_ps(origin[0], origin[1], origin[2], 0.0),
            threshold: _mm_set1_ps(threshold),
            half: _mm_set1_ps(0.5),
        }
    }

    // Node b's box moved into tree 0's frame, widened by the threshold on both sides.
    //
    // # Safety
    // `node` is live.
    #[target_feature(enable = "sse2")]
    unsafe fn moved(&self, node: *const DbvtNode) -> Moved {
        // SAFETY: the caller's contract; unaligned loads, so nothing depends on the game's allocator alignment.
        let (min, max) = unsafe {
            (
                _mm_loadu_ps((&raw const (*node).min).cast()),
                _mm_loadu_ps((&raw const (*node).max).cast()),
            )
        };
        let center = _mm_mul_ps(_mm_add_ps(max, min), self.half);
        let extent = _mm_mul_ps(_mm_sub_ps(max, min), self.half);
        let [cx, cy, cz] = [
            _mm_shuffle_ps::<0x00>(center, center),
            _mm_shuffle_ps::<0x55>(center, center),
            _mm_shuffle_ps::<0xaa>(center, center),
        ];
        let [ex, ey, ez] = [
            _mm_shuffle_ps::<0x00>(extent, extent),
            _mm_shuffle_ps::<0x55>(extent, extent),
            _mm_shuffle_ps::<0xaa>(extent, extent),
        ];
        let [m0, m1, m2] = self.columns;
        let [abs0, abs1, abs2] = self.absolute;
        let center = _mm_add_ps(
            _mm_add_ps(_mm_mul_ps(cz, m2), _mm_mul_ps(m0, cx)),
            _mm_add_ps(_mm_mul_ps(cy, m1), self.origin),
        );
        let extent = _mm_add_ps(
            _mm_add_ps(_mm_mul_ps(abs0, ex), _mm_mul_ps(abs1, ey)),
            _mm_mul_ps(abs2, ez),
        );
        Moved {
            min: _mm_sub_ps(_mm_sub_ps(center, extent), self.threshold),
            max: _mm_add_ps(_mm_add_ps(extent, center), self.threshold),
        }
    }
}

// Whether node a's box overlaps a moved box in x, y and z.
//
// # Safety
// `a` is live.
#[target_feature(enable = "sse2")]
unsafe fn passes(a: *const DbvtNode, moved: Moved) -> bool {
    // SAFETY: the caller's contract.
    let (min, max) = unsafe {
        (
            _mm_loadu_ps((&raw const (*a).min).cast()),
            _mm_loadu_ps((&raw const (*a).max).cast()),
        )
    };
    let fails = _mm_or_ps(_mm_cmplt_ps(max, moved.min), _mm_cmplt_ps(moved.max, min));
    _mm_movemask_ps(fails) & 0b111 == 0
}
