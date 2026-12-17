//! A stand-in World Builder: the exe's pointer to the editor, the editor, its core and the world in it.

use std::ffi::CStr;

use crate::game::build::editor_play::editor::CORE;
use crate::game::build::editor_play::{editor_core, world};
use crate::hooks::msvc::MsvcString;

/// `N` usize of zeroed memory, never freed.
pub fn memory<const N: usize>() -> *mut u8 {
    Box::leak(Box::new([0usize; N])).as_mut_ptr().cast()
}

pub struct FakeEditor {
    /// Address of the exe's pointer to the editor.
    pub cell: *mut *mut u8,
    pub editor: *mut u8,
    pub core: *mut u8,
    pub world: *mut u8,
}

impl FakeEditor {
    /// The editor with the world `path` open.
    pub fn with(path: &'static CStr) -> Self {
        let (editor, core, open) = (memory::<0x200>(), memory::<0x100>(), memory::<0x10>());
        // SAFETY: each field lies in the memory just made, which is usize-aligned as the fields are.
        unsafe {
            open.add(world::PATH)
                .cast::<MsvcString>()
                .write(MsvcString::over(path));
            let holder = Box::leak(Box::new(open)) as *mut *mut u8;
            core.add(editor_core::WORLD)
                .cast::<*mut *mut u8>()
                .write(holder);
            editor.add(CORE).cast::<*mut u8>().write(core);
        }
        Self {
            cell: Box::leak(Box::new(editor)),
            editor,
            core,
            world: open,
        }
    }

    pub fn put<T>(&self, offset: usize, value: T) {
        // SAFETY: one of the editor's fields, inside its memory.
        unsafe { self.editor.add(offset).cast::<T>().write_unaligned(value) };
    }

    pub fn get<T: Copy>(&self, offset: usize) -> T {
        // SAFETY: as above.
        unsafe { self.editor.add(offset).cast::<T>().read_unaligned() }
    }
}
