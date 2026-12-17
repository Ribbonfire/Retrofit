//! Forces the world's save to write its file.
//!
//! The game writes a world only when it differs from the copy it keeps of the last save, and treats that save as done
//! even when the write failed (a full disk, a locked file). The next save then finds nothing to write and the file
//! stays behind what the editor shows; since Play leaves the editor for the game, that difference would be lost. So
//! for the duration of Play's save the game finds an empty value in place of its copy, which no world equals, and
//! writes the file. Whether the write succeeded is checked on the file (`on_disk`). After a failed write the world is
//! left with no copy, like a world never saved, so the editor's own Save writes it as well.

use crate::game::build::editor_play::{data, world};

/// `void Free(Value*)`: frees the value's contents.
pub type FreeFn = unsafe extern "C-unwind" fn(value: *mut Value);

/// A value of the game's data (`build::editor_play::data`).
#[repr(C)]
pub struct Value {
    kind: u8,
    held: [u64; 2],
    names: u64,
}

const _: () = {
    assert!(std::mem::offset_of!(Value, held) == data::HELD);
    assert!(std::mem::offset_of!(Value, names) == data::NAMES);
    assert!(size_of::<Value>() == data::SIZE);
};

/// Runs `save`, the editor's save of `world`, with the world's copy of its last save swapped out. `save` returns
/// whether the file was written.
///
/// # Safety
/// `world` is the editor's live world, on the editor's GUI update; `save` saves it and leaves it in place, and `free`
/// is the game's.
pub unsafe fn written(world: *mut u8, free: FreeFn, save: impl FnOnce() -> bool) {
    // SAFETY: the caller's contract; the world's pointer to its copy.
    let slot = unsafe { world.add(world::SAVED).cast::<*mut Value>() };
    // SAFETY: as above.
    let kept = unsafe { slot.read() };
    // Without a copy the game always writes, and creates its first copy.
    if kept.is_null() {
        if !save() {
            // SAFETY: the slot, with the copy the save made, if any; the game's free.
            unsafe { forget(slot, free) };
        }
        return;
    }
    let mut stand_in = Value {
        kind: data::EMPTY,
        held: [0; 2],
        // SAFETY: the world's live copy.
        names: unsafe { (*kept).names },
    };
    let stand_in: *mut Value = &raw mut stand_in;
    let mut back = PutBack {
        slot,
        kept,
        stand_in,
        free,
        took: false,
    };
    // SAFETY: `back` restores the copy to the slot before the stand-in goes out of scope, even if the game throws.
    unsafe { slot.write(stand_in) };
    back.took = save();
}

struct PutBack {
    slot: *mut *mut Value,
    kept: *mut Value,
    stand_in: *mut Value,
    free: FreeFn,
    took: bool,
}

impl Drop for PutBack {
    fn drop(&mut self) {
        // SAFETY: the world's slot, its copy and `written`'s stand-in are all alive, on the thread that saved.
        // The game put its new copy into the stand-in; move it into the world's own copy, where it would otherwise
        // have gone. A failed save, or one that threw, leaves the world with no copy.
        unsafe {
            self.slot.write(self.kept);
            if self.took && (*self.stand_in).kind == data::EMPTY {
                return;
            }
            if self.took {
                std::mem::swap(&mut (*self.kept).kind, &mut (*self.stand_in).kind);
                std::mem::swap(&mut (*self.kept).held, &mut (*self.stand_in).held);
            } else {
                forget(self.slot, self.free);
            }
            empty(self.stand_in, self.free);
        }
    }
}

// Leaves the world with no copy of its last save, like a world never saved, so its next save writes. Only the copy's
// contents are freed; the value itself is a few bytes and is left allocated.
//
// # Safety
// `slot` is the world's, on the thread that saved, with its copy or null; `free` is the game's.
unsafe fn forget(slot: *mut *mut Value, free: FreeFn) {
    // SAFETY: the caller's contract.
    unsafe {
        let copy = slot.replace(std::ptr::null_mut());
        if !copy.is_null() {
            empty(copy, free);
        }
    }
}

// Frees the contents of `value`, if any, and leaves it empty.
//
// # Safety
// `value` is the world's copy or the stand-in, alive, on the thread that saved; `free` is the game's.
unsafe fn empty(value: *mut Value, free: FreeFn) {
    // SAFETY: the caller's contract.
    unsafe {
        if (*value).kind != data::EMPTY {
            free(value);
            (*value).kind = data::EMPTY;
            (*value).held = [0; 2];
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::super::test_editor::FakeEditor;
    use super::*;

    const TABLE: u8 = 1;

    thread_local! {
        /// The contents of each freed value, in order.
        static FREED: RefCell<Vec<(u8, [u64; 2])>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "C-unwind" fn free(value: *mut Value) {
        // SAFETY: the value `written` passes, alive.
        let value = unsafe { &*value };
        FREED.with_borrow_mut(|freed| freed.push((value.kind, value.held)));
    }

    /// A copy of a world's last save, never freed.
    fn copy(held: u64) -> *mut Value {
        Box::leak(Box::new(Value {
            kind: TABLE,
            held: [held, 0],
            names: 77,
        }))
    }

    fn slot(world: *mut u8) -> *mut *mut Value {
        // SAFETY: a stand-in's world, which has room for the pointer.
        unsafe { world.add(world::SAVED).cast() }
    }

    /// The world of a stand-in editor, with `kept` as its copy.
    fn world_with(kept: *mut Value) -> *mut u8 {
        let world = FakeEditor::with(c"$CONTENT_retrofit-test/hills.world").world;
        // SAFETY: as above.
        unsafe { slot(world).write(kept) };
        world
    }

    #[test]
    fn the_game_finds_an_empty_copy_and_the_worlds_own_takes_the_new_one() {
        let kept = copy(1);
        let world = world_with(kept);
        // SAFETY: the stand-in's world and the copies, alive in this test.
        unsafe {
            written(world, free, || {
                let found = slot(world).read();
                assert_ne!(found, kept);
                assert_eq!(((*found).kind, (*found).held), (data::EMPTY, [0, 0]));
                assert_eq!((*found).names, 77, "the copy's own");
                // What the game does when it swaps its new copy in.
                (*found).kind = TABLE;
                (*found).held = [2, 3];
                true
            });
            assert_eq!(slot(world).read(), kept);
            assert_eq!(((*kept).kind, (*kept).held), (TABLE, [2, 3]));
        }
        assert_eq!(FREED.take(), [(TABLE, [1, 0])], "what the old copy held");
    }

    #[test]
    fn a_save_that_made_no_copy_leaves_the_worlds_own() {
        let kept = copy(1);
        let world = world_with(kept);
        // SAFETY: as above.
        unsafe {
            written(world, free, || true);
            assert_eq!(slot(world).read(), kept);
            assert_eq!(((*kept).kind, (*kept).held), (TABLE, [1, 0]));
        }
        assert!(FREED.take().is_empty());
    }

    #[test]
    fn after_a_save_that_failed_the_world_has_no_copy_so_the_next_save_writes() {
        for new in [None, Some(2)] {
            let world = world_with(copy(1));
            // SAFETY: as above.
            unsafe {
                written(world, free, || {
                    if let Some(held) = new {
                        let found = slot(world).read();
                        (*found).kind = TABLE;
                        (*found).held = [held, 0];
                    }
                    false
                });
                assert!(slot(world).read().is_null());
            }
            let freed: Vec<u64> = FREED.take().iter().map(|(_, held)| held[0]).collect();
            assert_eq!(freed, [1].into_iter().chain(new).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_first_save_that_failed_leaves_no_copy_either() {
        let world = world_with(std::ptr::null_mut());
        // SAFETY: as above.
        unsafe {
            written(world, free, || {
                slot(world).write(copy(2));
                false
            });
            assert!(slot(world).read().is_null());
        }
        assert_eq!(FREED.take(), [(TABLE, [2, 0])]);
    }

    #[test]
    fn a_world_with_no_copy_is_saved_as_it_is() {
        let world = world_with(std::ptr::null_mut());
        let mut saved = false;
        // SAFETY: as above.
        unsafe {
            written(world, free, || {
                saved = true;
                assert!(slot(world).read().is_null());
                true
            });
        }
        assert!(saved && FREED.take().is_empty());
    }

    #[test]
    fn a_throw_in_the_save_is_a_save_that_failed() {
        let world = world_with(copy(1));
        // SAFETY: as above.
        let thrown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            written(world, free, || std::panic::resume_unwind(Box::new(())));
        }));
        assert!(thrown.is_err());
        // SAFETY: as above.
        assert!(unsafe { slot(world).read() }.is_null());
        assert_eq!(FREED.take(), [(TABLE, [1, 0])]);
    }
}
