//! Lets a Rust function stand in for a small function of the game's own. The game is built with link-time code
//! generation, so a caller may know which registers such a function leaves alone and keep values in them across the
//! call, volatile ones included, while an `extern "C"` function may clobber them all. A body lookup written as a plain
//! Rust function would crash the game this way: the seats' collision sweep keeps r11 live across the lookup.

/// Expands to the body of the naked function `$entry`, which calls `$function` with the registers it received and
/// then restores every volatile register except rax. `$function` takes at most four arguments, none on the stack, and
/// returns in rax.
macro_rules! call_keeping_registers {
    ($entry:path => $function:path) => {
        // rsp is 8 below a multiple of 16 at the entry: 0xb8 bytes align it and hold the callee's home space (0x20),
        // xmm0-xmm5 and the six integer registers.
        ::std::arch::naked_asm!(
            ".seh_proc {entry}",
            "sub rsp, 0xb8",
            ".seh_stackalloc 0xb8",
            ".seh_endprologue",
            "movups [rsp + 0x20], xmm0",
            "movups [rsp + 0x30], xmm1",
            "movups [rsp + 0x40], xmm2",
            "movups [rsp + 0x50], xmm3",
            "movups [rsp + 0x60], xmm4",
            "movups [rsp + 0x70], xmm5",
            "mov [rsp + 0x80], rcx",
            "mov [rsp + 0x88], rdx",
            "mov [rsp + 0x90], r8",
            "mov [rsp + 0x98], r9",
            "mov [rsp + 0xa0], r10",
            "mov [rsp + 0xa8], r11",
            "call {function}",
            "movups xmm0, [rsp + 0x20]",
            "movups xmm1, [rsp + 0x30]",
            "movups xmm2, [rsp + 0x40]",
            "movups xmm3, [rsp + 0x50]",
            "movups xmm4, [rsp + 0x60]",
            "movups xmm5, [rsp + 0x70]",
            "mov rcx, [rsp + 0x80]",
            "mov rdx, [rsp + 0x88]",
            "mov r8, [rsp + 0x90]",
            "mov r9, [rsp + 0x98]",
            "mov r10, [rsp + 0xa0]",
            "mov r11, [rsp + 0xa8]",
            "add rsp, 0xb8",
            "ret",
            ".seh_endproc",
            entry = sym $entry,
            function = sym $function,
        )
    };
}

pub(crate) use call_keeping_registers;

#[cfg(test)]
pub mod tests;
