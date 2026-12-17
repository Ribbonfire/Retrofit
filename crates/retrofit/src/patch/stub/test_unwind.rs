//! Test helpers that unwind frames the way Windows exception dispatch does, to check published code.

use std::mem;
use std::ptr;

use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, RtlCaptureContext, RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER,
};

#[repr(C, align(16))]
struct AlignedContext(CONTEXT);

/// Returns the context `RtlVirtualUnwind` leaves after unwinding one frame from `pc` with `rsp`. `rsp` must point
/// into a stack that holds every slot the unwind codes for `pc` read.
pub fn unwound(pc: usize, rsp: usize) -> CONTEXT {
    // SAFETY: CONTEXT is plain data; zero is a valid value.
    let mut context = AlignedContext(unsafe { mem::zeroed() });
    context.0.Rip = pc as u64;
    context.0.Rsp = rsp as u64;
    // SAFETY: every caller passes an `rsp` into a live buffer that holds the slots the unwind codes read, as the
    // doc comment requires.
    assert!(unsafe { step(&mut context) }, "{pc:#x}: no entry");
    context.0
}

/// Unwinds this thread's stack frame by frame until it leaves a frame in the page at `stub`, and returns the rip and
/// rsp after that frame. Returns `None` if a frame without a function entry comes first.
///
/// `RtlCaptureStackBackTrace` cannot do this: it stops at the first frame outside a loaded image, whatever function
/// table covers the frame.
pub fn unwind_out_of(stub: usize) -> Option<(u64, u64)> {
    const FRAMES: usize = 8;
    const PAGE: usize = 0x1000;
    // SAFETY: CONTEXT is plain data; zero is a valid value.
    let mut context = AlignedContext(unsafe { mem::zeroed() });
    // SAFETY: fills a 16-aligned CONTEXT with this thread's registers.
    unsafe { RtlCaptureContext(&mut context.0) };
    for _ in 0..FRAMES {
        let pc = context.0.Rip as usize;
        // SAFETY: the context was captured from this thread's live stack, and every frame being unwound lies above it.
        if !unsafe { step(&mut context) } {
            return None;
        }
        if (stub..stub + PAGE).contains(&pc) {
            return Some((context.0.Rip, context.0.Rsp));
        }
    }
    None
}

// Unwinds one frame. Returns false and leaves the context alone when its rip has no function entry.
//
// # Safety
// The context's rsp points into a stack that holds every slot the unwind codes for its rip read.
unsafe fn step(context: &mut AlignedContext) -> bool {
    let pc = context.0.Rip;
    let mut image_base = 0u64;
    // SAFETY: the lookup only reads the loader's and the dynamic function tables; no history table is passed.
    let entry = unsafe { RtlLookupFunctionEntry(pc, &mut image_base, ptr::null_mut()) };
    if entry.is_null() {
        return false;
    }
    let mut handler_data = ptr::null_mut();
    let mut establisher = 0u64;
    // SAFETY: `entry` is the function entry for `pc`, and the caller guarantees the stack holds the slots it reads.
    unsafe {
        RtlVirtualUnwind(
            UNW_FLAG_NHANDLER,
            image_base,
            pc,
            entry,
            &mut context.0,
            &mut handler_data,
            &mut establisher,
            ptr::null_mut(),
        )
    };
    true
}
