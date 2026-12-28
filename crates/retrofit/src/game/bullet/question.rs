//! The callback that collects contacts when the game tests whether something touches anything.
//!
//! The layout was read from its addSingleResult, whose digest covers the field offsets.

use std::ffi::c_void;
use std::mem::offset_of;
use std::ptr;

/// `PenetrationAnyContactResultCallback`: records whether there was a deep enough contact with an object that is not on
/// its ignore list.
#[repr(C)]
pub struct AnyContact {
    pub table: usize,
    _filter: [u8; 0x10],
    /// The ignored objects: a `std::set` of pointers.
    left_out: *const Node,
    _size: usize,
    pub touched: bool,
}

/// A node of the set's tree. The head node's `parent` is the root.
#[repr(C)]
pub struct Node {
    left: *const Node,
    parent: *const Node,
    right: *const Node,
    colour: u8,
    is_head: u8,
    object: *const c_void,
}

const _: () = {
    assert!(offset_of!(AnyContact, left_out) == 0x18);
    assert!(offset_of!(AnyContact, touched) == 0x28);
    assert!(offset_of!(Node, is_head) == 0x19);
    assert!(offset_of!(Node, object) == 0x20);
};

impl AnyContact {
    /// Whether the callback ignores every contact with `object`.
    ///
    /// # Safety
    /// The set is the game's, and nothing changes it during the call.
    pub unsafe fn leaves_out(&self, object: *const c_void) -> bool {
        // SAFETY: the caller's contract: the set's head is live, and so is every node reached from it.
        unsafe {
            let mut node = (*self.left_out).parent;
            while (*node).is_head == 0 {
                if ptr::eq((*node).object, object) {
                    return true;
                }
                node = if (*node).object < object {
                    (*node).right
                } else {
                    (*node).left
                };
            }
        }
        false
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Returns a callback with this vtable that ignores `objects`, and the set's nodes, which have to outlive it.
    pub fn leaving_out(table: usize, objects: [usize; 3]) -> (AnyContact, Box<[Node; 4]>) {
        let node = |is_head, object: usize| Node {
            left: ptr::null(),
            parent: ptr::null(),
            right: ptr::null(),
            colour: 1,
            is_head,
            object: ptr::without_provenance(object),
        };
        let mut sorted = objects;
        sorted.sort_unstable();
        let [low, middle, high] = sorted;
        let mut nodes = Box::new([node(1, 0), node(0, low), node(0, middle), node(0, high)]);
        let at: [*const Node; 4] = std::array::from_fn(|number| &raw const nodes[number]);
        for node in nodes.iter_mut() {
            (node.left, node.right) = (at[0], at[0]);
        }
        nodes[0].parent = at[2];
        (nodes[2].left, nodes[2].right) = (at[1], at[3]);
        let callback = AnyContact {
            table,
            _filter: [0; 0x10],
            left_out: at[0],
            _size: 3,
            touched: false,
        };
        (callback, nodes)
    }

    #[test]
    fn only_the_things_of_the_set_are_left_out() {
        let (callback, _nodes) = leaving_out(0, [0x30, 0x10, 0x20]);
        let found: Vec<usize> = (0..0x40)
            .filter(|&object| {
                // SAFETY: the set lives on this frame and does not change.
                unsafe { callback.leaves_out(ptr::without_provenance(object)) }
            })
            .collect();
        assert_eq!(found, [0x10, 0x20, 0x30]);
    }
}
