//! The lift, and the game's set of the bodies on it.

use std::ptr;

use super::creation::{Body, Shared};

#[repr(C)]
pub struct Lift {
    _before: [u8; 0xa0],
    /// The block at the lift's middle, and the height of its top.
    pub middle: [i32; 3],
}

/// `std::set` of bodies. The head of the tree is a node too and serves as the end: its `left` is the first node in
/// order, its `parent` the root.
#[repr(C)]
pub struct Bodies {
    pub head: *mut Node,
    pub count: usize,
}

#[repr(C)]
pub struct Node {
    pub left: *mut Node,
    pub parent: *mut Node,
    pub right: *mut Node,
    pub colour: u8,
    pub is_head: u8,
    pub body: Shared<Body>,
}

impl Node {
    /// A node for `body` with no links.
    pub const fn alone(body: *const Body) -> Self {
        Self {
            left: ptr::null_mut(),
            parent: ptr::null_mut(),
            right: ptr::null_mut(),
            colour: 0,
            is_head: 0,
            body: Shared {
                object: body.cast_mut(),
                count: ptr::null_mut(),
            },
        }
    }
}

/// Iterates over the bodies of a set, in its order.
///
/// # Safety
/// `bodies` is a live set that does not change while the iterator is in use.
pub unsafe fn iter(bodies: &Bodies) -> impl Iterator<Item = *const Body> {
    // SAFETY: the caller's contract. Even an empty set has a head.
    let mut node = unsafe { (*bodies.head).left };
    std::iter::from_fn(move || {
        // SAFETY: the caller's contract. Every link of a node leads to a node or to the head.
        unsafe {
            if (*node).is_head != 0 {
                return None;
            }
            let body = (*node).body.object;
            node = next(node);
            Some(ptr::from_ref(&*body))
        }
    })
}

// # Safety
// `node` belongs to a live set and is not its head.
unsafe fn next(mut node: *mut Node) -> *mut Node {
    // SAFETY: as in `iter`.
    unsafe {
        if (*(*node).right).is_head == 0 {
            node = (*node).right;
            while (*(*node).left).is_head == 0 {
                node = (*node).left;
            }
            return node;
        }
        let mut above = (*node).parent;
        while (*above).is_head == 0 && node == (*above).right {
            node = above;
            above = (*above).parent;
        }
        above
    }
}

#[cfg(test)]
pub mod test_sets {
    use super::*;

    /// A set of the bodies given, in that order, as a balanced tree.
    pub struct TestSet {
        _nodes: Vec<Node>,
        pub bodies: Bodies,
    }

    impl TestSet {
        pub fn of(held: &[Body]) -> Self {
            let count = held.len();
            let mut nodes: Vec<Node> = (0..=count).map(|_| Node::alone(ptr::null())).collect();
            let head = nodes.as_mut_ptr();
            // SAFETY: all of these are nodes of the vector, with the head at 0.
            unsafe {
                for (body, number) in held.iter().zip(1..) {
                    (*head.add(number)).body.object = ptr::from_ref(body).cast_mut();
                }
                (*head).is_head = 1;
                (*head).parent = join(head, 1, count + 1, head);
                (*head).left = head.add(usize::from(count > 0));
                (*head).right = head.add(count);
            }
            Self {
                _nodes: nodes,
                bodies: Bodies { head, count },
            }
        }
    }

    // Links the nodes from `first` up to `end` into a subtree and returns its root.
    //
    // # Safety
    // The range lies within the vector that starts at `head`.
    unsafe fn join(head: *mut Node, first: usize, end: usize, parent: *mut Node) -> *mut Node {
        if first == end {
            return head;
        }
        let middle = usize::midpoint(first, end);
        // SAFETY: the caller's contract.
        unsafe {
            let node = head.add(middle);
            (*node).parent = parent;
            (*node).left = join(head, first, middle, node);
            (*node).right = join(head, middle + 1, end, node);
            node
        }
    }
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::test_sets::TestSet;
    use super::*;

    #[test]
    fn every_body_of_a_set_comes_once_and_in_order() {
        for count in 0..=12 {
            let held: Vec<Body> = (0..count).map(|_| Body::empty(0)).collect();
            let set = TestSet::of(&held);
            // SAFETY: the set is live and nothing changes it.
            let met: Vec<_> = unsafe { iter(&set.bodies) }.collect();
            assert_eq!(met, held.iter().map(ptr::from_ref).collect::<Vec<_>>());
        }
    }

    #[test]
    fn the_layouts_are_the_game_s() {
        assert_eq!(offset_of!(Lift, middle), 0xa0);
        assert_eq!(offset_of!(Node, parent), 0x8);
        assert_eq!(offset_of!(Node, right), 0x10);
        assert_eq!(offset_of!(Node, is_head), 0x19);
        assert_eq!(offset_of!(Node, body), 0x20);
        assert_eq!(size_of::<Node>(), 0x30);
    }
}
