//! `btCollisionObject::activate` in this test binary's code, a leaf without unwind data like the game's, written from
//! Bullet's source and assembled to the bytes MSVC produced for it; an ignored test compares them with the stored
//! exes. The hold's tests patch its entry and run the stub's copy of it.

use std::arch::global_asm;
use std::slice;
use std::sync::OnceLock;

// activate(this, forceActivation): unless forced, a static or kinematic object (collision flags 0x3) is left alone;
// otherwise the activation state becomes ACTIVE_TAG (1) unless it is DISABLE_DEACTIVATION (4) or DISABLE_SIMULATION
// (5), and the deactivation time is reset to 0.
global_asm!(
    ".globl retrofit_test_activate",
    ".globl retrofit_test_activate_end",
    ".p2align 4",
    "retrofit_test_activate:",
    "test dl, dl",
    "jne retrofit_test_activate_state",
    "test byte ptr [rcx + 0xe8], 3",
    "jne retrofit_test_activate_return",
    "retrofit_test_activate_state:",
    "mov eax, dword ptr [rcx + 0xf8]",
    "sub eax, 4",
    "cmp eax, 1",
    "jbe retrofit_test_activate_time",
    "mov dword ptr [rcx + 0xf8], 1",
    "retrofit_test_activate_time:",
    "mov dword ptr [rcx + 0xfc], 0",
    "retrofit_test_activate_return:",
    "ret",
    "retrofit_test_activate_end:",
);

unsafe extern "C" {
    static retrofit_test_activate: u8;
    static retrofit_test_activate_end: u8;
}

pub fn entry() -> usize {
    &raw const retrofit_test_activate as usize
}

/// The leaf's bytes as assembled, read once. Every test that patches the entry calls this first, so the bytes are read
/// before any patch.
pub fn bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let len = &raw const retrofit_test_activate_end as usize - entry();
        // SAFETY: the leaf's own code, between its two labels in this binary's .text.
        unsafe { slice::from_raw_parts(entry() as *const u8, len) }.to_vec()
    })
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_leaf_is_activate_as_every_known_build_has_it() {
    for exe in crate::game::stored_exe::stored() {
        assert_eq!(bytes(), exe.hold().activate.bytes, "{}", exe.version);
    }
}
