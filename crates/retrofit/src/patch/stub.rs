//! Code generated at run time and published as executable memory within 4 GB above the image that jumps to it. Each
//! stub carries unwind information that continues the frame of the function it was entered from, so an unwinder that
//! looks up function entries (exception dispatch, `RtlVirtualUnwind`, a debugger reading the dynamic function tables)
//! passes through the stub into the game's frames, as it would through the game's own code at the jump.
//! `RtlCaptureStackBackTrace` does not: it stops at the first frame outside a loaded image, whatever table covers it
//! (tested on Windows 11 build 26200 with plain, chained and growable tables).
//!
//! How the stub unwinds depends on where it is entered from. From a function's body, the unwind information of each
//! part of the stub is chained (`UNW_FLAG_CHAININFO`) to the function entry covering the jumped-from address, the way
//! MSVC describes a function split into fragments: the unwinder undoes the stub's own allocation, then the whole
//! prolog of the game's function. From the entry of a leaf function, which has no function entry at all, the stub is
//! a function of its own; the unwinder undoes its allocation and returns to the leaf's caller. From a retargeted call
//! site the stub is also a function of its own, placed within the call's reach.
//!
//! Published code is never freed: once the game jumps to it, the game may run it until the process exits.

use std::fmt;
use std::io;
use std::ops::Range;
use std::ptr;

use windows_sys::Win32::Foundation::ERROR_INVALID_ADDRESS;
use windows_sys::Win32::System::Diagnostics::Debug::{
    FlushInstructionCache, IMAGE_RUNTIME_FUNCTION_ENTRY, IMAGE_RUNTIME_FUNCTION_ENTRY_0,
    RtlAddFunctionTable, RtlLookupFunctionEntry, RtlPcToFileHeader, UNW_FLAG_CHAININFO,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_PROTECTION_FLAGS,
    PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::assembler::SUB_RSP_IMM8;
use super::code::{self, JUMP_LEN};
use super::memory;

/// A range of the stub's code with one stack layout.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Offsets into the code, `start..end`.
    pub range: Range<usize>,
    /// The frame's prolog, if it lowers the stack below the jumped-from function's.
    pub allocation: Option<Allocation>,
}

/// A `sub rsp, bytes` (`48 83 EC imm8`) whose last byte is `ends_at - 1` bytes into its frame. Instructions before it
/// in the frame must not touch rsp.
#[derive(Clone, Copy, Debug)]
pub struct Allocation {
    pub ends_at: u8,
    pub bytes: u8,
}

/// Where the game's code enters the stub from. This decides how an unwinder leaves the stub.
#[derive(Clone, Copy, Debug)]
pub enum JumpedFrom {
    /// An address inside a function that has unwind data: the stub continues that function's frame.
    Body(usize),
    /// Like `Body`, but entered by a 5-byte `jmp rel32` (`code::write_near_jump`), so the stub lies within
    /// [`NEAR_REACH`] above the image, where a rel32 from the image's code reaches it.
    NearBody(usize),
    /// The entry of a leaf function, which has no unwind data: the stub stands in for the whole function, entered
    /// by its caller's call with the return address on top of the stack.
    LeafEntry(usize),
    /// A `call rel32` in an image's code, retargeted to the stub: the stub stands in for the function the call
    /// reached, entered with the return address on top of the stack, and starts within the call's reach.
    Call(usize),
}

/// The length of `call rel32`; its displacement counts from the end of the instruction.
pub const CALL_LEN: usize = 5;
/// How far above its image near stubs and near data may lie. The image (the game's is about 30 MB) and all of them
/// fit well inside the 2 GB a rel32 reaches, so each can reach any other.
pub const NEAR_REACH: usize = 1 << 30;
const UNWIND_VERSION: u8 = 1;
const UWOP_ALLOC_SMALL: u8 = 2;
// The room for one frame's unwind information: a 4-byte header, the unwind codes (at most one, padded to an even
// count of 2-byte slots), then the chained function entry right after them.
const UNWIND_INFO_LEN: usize = 4 + 2 * 2 + size_of::<IMAGE_RUNTIME_FUNCTION_ENTRY>();

#[derive(Debug)]
pub enum PublishError {
    /// The frames do not cover the code in order, or an allocation is not one the frame's bytes perform.
    BadFrames,
    /// The code, its unwind information and its function table do not fit one page.
    TooLarge,
    /// No function entry covers the jumped-from address: its image has no unwind data there.
    NoUnwindData,
    /// A function entry covers what was taken for a leaf function's entry: the function has a frame of its own.
    NotLeaf,
    /// The jumped-from address lies in no loaded image.
    NoImage,
    /// No free memory above the jumped-from image within reach: 4 GB, [`NEAR_REACH`] for a near jump, or a
    /// retargeted call's 2 GB.
    NoRoom,
    Memory(io::Error),
    /// Windows refused the function table.
    TableRefused,
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadFrames => {
                f.write_str("the stub's frames do not describe its code (a Retrofit bug)")
            }
            Self::TooLarge => f.write_str("the stub does not fit one page (a Retrofit bug)"),
            Self::NoUnwindData => {
                f.write_str("the game has no unwind data where its code jumps to the stub")
            }
            Self::NotLeaf => f.write_str(
                "the function the stub replaces has unwind data, so it is not the leaf discovery found",
            ),
            Self::NoImage => f.write_str("the code that jumps to the stub lies in no loaded image"),
            Self::NoRoom => f.write_str(
                "no free memory above the jumping image within the stub's reach (4 GB, 1 GB from a near jump, 2 GB from a call)",
            ),
            Self::Memory(error) => write!(f, "the stub's memory could not be prepared ({error})"),
            Self::TableRefused => f.write_str("Windows refused the stub's unwind table"),
        }
    }
}

/// Publishes a jump to `target` within call reach of `site` and returns its address.
///
/// # Safety
/// `site` is in a loaded image's code that stays loaded, and whoever reaches the jump enters it as a call would, with
/// the return address on top of the stack.
pub unsafe fn publish_jump(site: usize, target: usize) -> Result<usize, PublishError> {
    let frames = [Frame {
        range: 0..JUMP_LEN,
        allocation: None,
    }];
    // SAFETY: forwarded from the caller, which also guarantees entry with the return address on top of the stack, as
    // `JumpedFrom::Call` describes; the jump itself leaves the stack alone.
    unsafe { publish(&code::jump_to(target), &frames, JumpedFrom::Call(site)) }
}

/// Publishes `code`, described by `frames`, for the game to jump to from `jumped_from`, and returns its address.
///
/// # Safety
/// `jumped_from` is an address in a loaded image's code that stays loaded. Every jump from there to the stub
/// arrives with the stack as `frames` say: rsp exactly as the function at a `Body` address has it there, or as the
/// caller's call left it at a `LeafEntry` or a `Call`.
pub unsafe fn publish(
    code: &[u8],
    frames: &[Frame],
    jumped_from: JumpedFrom,
) -> Result<usize, PublishError> {
    check_frames(code, frames)?;
    let unwind_at = code.len().next_multiple_of(4);
    let table_at = unwind_at + frames.len() * UNWIND_INFO_LEN;
    let len = table_at + frames.len() * size_of::<IMAGE_RUNTIME_FUNCTION_ENTRY>();
    let system = system_info();
    if len > system.dwPageSize as usize {
        return Err(PublishError::TooLarge);
    }
    let (image_base, chained) = match jumped_from {
        JumpedFrom::Body(address) | JumpedFrom::NearBody(address) => {
            let (image_base, entry) = covering_entry(address)?;
            (image_base, Some(entry))
        }
        JumpedFrom::LeafEntry(address) => (leaf_image(address)?, None),
        JumpedFrom::Call(site) => (image_of(site)?, None),
    };
    // Function entries address the stub with a 32-bit offset from the image base; a call's displacement counts from
    // the call's end.
    let mut limit = image_base
        .checked_add(u32::MAX as usize)
        .ok_or(PublishError::NoRoom)?;
    match jumped_from {
        JumpedFrom::Call(site) => {
            limit = limit.min((site + CALL_LEN).saturating_add(i32::MAX as usize));
        }
        JumpedFrom::NearBody(_) => limit = limit.min(image_base.saturating_add(NEAR_REACH)),
        JumpedFrom::Body(_) | JumpedFrom::LeafEntry(_) => {}
    }
    let base = allocate_above(
        image_base,
        limit,
        len,
        system.dwAllocationGranularity as usize,
    )?;
    let rva = |address: usize| (address - image_base) as u32;
    let mut bytes = vec![0; len];
    bytes[..code.len()].copy_from_slice(code);
    for (index, frame) in frames.iter().enumerate() {
        let info_at = unwind_at + index * UNWIND_INFO_LEN;
        bytes[info_at..info_at + UNWIND_INFO_LEN]
            .copy_from_slice(&unwind_info(frame, chained.as_ref()));
        let entry = IMAGE_RUNTIME_FUNCTION_ENTRY {
            BeginAddress: rva(base + frame.range.start),
            EndAddress: rva(base + frame.range.end),
            Anonymous: IMAGE_RUNTIME_FUNCTION_ENTRY_0 {
                UnwindData: rva(base + info_at),
            },
        };
        let entry_at = table_at + index * size_of::<IMAGE_RUNTIME_FUNCTION_ENTRY>();
        bytes[entry_at..entry_at + size_of::<IMAGE_RUNTIME_FUNCTION_ENTRY>()]
            .copy_from_slice(&entry_bytes(&entry));
    }
    // SAFETY: `base` is a fresh read-write allocation of at least `len` bytes.
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), base as *mut u8, len) };
    // SAFETY: `base` is the allocation above, holding `len` bytes laid out as `finish` expects; nothing else knows
    // of it yet.
    if let Err(error) = unsafe { finish(base, len, frames.len(), image_base, table_at) } {
        // SAFETY: the allocation above, which nothing references: the table was not registered.
        unsafe { VirtualFree(base as *mut _, 0, MEM_RELEASE) };
        return Err(error);
    }
    Ok(base)
}

fn check_frames(code: &[u8], frames: &[Frame]) -> Result<(), PublishError> {
    let mut next = 0;
    for frame in frames {
        let Range { start, end } = frame.range.clone();
        if start != next || end <= start {
            return Err(PublishError::BadFrames);
        }
        next = end;
        if let Some(Allocation { ends_at, bytes }) = frame.allocation {
            let ends_at = usize::from(ends_at);
            let instruction = start + ends_at.checked_sub(4).ok_or(PublishError::BadFrames)?;
            let expected = [SUB_RSP_IMM8[0], SUB_RSP_IMM8[1], SUB_RSP_IMM8[2], bytes];
            let fits =
                start + ends_at <= end && code.get(instruction..start + ends_at) == Some(&expected);
            if !fits || !(8..=128).contains(&bytes) || bytes % 8 != 0 {
                return Err(PublishError::BadFrames);
            }
        }
    }
    if next == code.len() && next > 0 {
        Ok(())
    } else {
        Err(PublishError::BadFrames)
    }
}

// The frame's unwind information, chained to `chained` when there is one.
fn unwind_info(
    frame: &Frame,
    chained: Option<&IMAGE_RUNTIME_FUNCTION_ENTRY>,
) -> [u8; UNWIND_INFO_LEN] {
    let mut info = [0; UNWIND_INFO_LEN];
    info[0] = UNWIND_VERSION;
    let mut chained_at = 4;
    if let Some(Allocation { ends_at, bytes }) = frame.allocation {
        info[1] = ends_at;
        info[2] = 1;
        info[4] = ends_at;
        info[5] = UWOP_ALLOC_SMALL | ((bytes / 8 - 1) << 4);
        chained_at += 2 * 2;
    }
    if let Some(chained) = chained {
        info[0] |= (UNW_FLAG_CHAININFO as u8) << 3;
        info[chained_at..chained_at + 12].copy_from_slice(&entry_bytes(chained));
    }
    info
}

fn entry_bytes(entry: &IMAGE_RUNTIME_FUNCTION_ENTRY) -> [u8; 12] {
    // SAFETY: both union fields are the same u32.
    let unwind_data = unsafe { entry.Anonymous.UnwindData };
    let mut bytes = [0; 12];
    let (fields, _) = bytes.as_chunks_mut::<4>();
    for (field, value) in fields
        .iter_mut()
        .zip([entry.BeginAddress, entry.EndAddress, unwind_data])
    {
        *field = value.to_le_bytes();
    }
    bytes
}

fn system_info() -> SYSTEM_INFO {
    let mut info = SYSTEM_INFO::default();
    // SAFETY: GetSystemInfo fills the struct it is given.
    unsafe { GetSystemInfo(&mut info) };
    info
}

// The image base and the function entry that cover `address`.
fn covering_entry(address: usize) -> Result<(usize, IMAGE_RUNTIME_FUNCTION_ENTRY), PublishError> {
    let mut image_base = 0u64;
    // SAFETY: the lookup only reads the loader's tables; no history table is passed.
    let entry = unsafe { RtlLookupFunctionEntry(address as u64, &mut image_base, ptr::null_mut()) };
    if entry.is_null() {
        return Err(PublishError::NoUnwindData);
    }
    // SAFETY: a non-null entry points into the loader's tables for an image the callers' contracts keep loaded.
    Ok((image_base as usize, unsafe { entry.read() }))
}

// The base of the image holding the leaf function at `entry`. Fails if a function entry covers it: a leaf has none.
fn leaf_image(entry: usize) -> Result<usize, PublishError> {
    if covering_entry(entry).is_ok() {
        return Err(PublishError::NotLeaf);
    }
    image_of(entry)
}

// The base of the image holding `address`.
fn image_of(address: usize) -> Result<usize, PublishError> {
    let mut image_base = ptr::null_mut();
    // SAFETY: the lookup only reads the loader's module list and writes the base it is given.
    unsafe { RtlPcToFileHeader(address as *const _, &mut image_base) };
    if image_base.is_null() {
        Err(PublishError::NoImage)
    } else {
        Ok(image_base as usize)
    }
}

// Allocates `len` read-write bytes above `image_base`, ending at `limit` at most. The caller picks the limit so that
// function entries can address the memory relative to that base, and so that a call or a near jump reaches it.
fn allocate_above(
    image_base: usize,
    limit: usize,
    len: usize,
    granularity: usize,
) -> Result<usize, PublishError> {
    let mut address = image_base;
    while address.checked_add(len).is_some_and(|end| end <= limit) {
        // Past the last region of the address space.
        let Ok(region) = memory::region(address as *const _) else {
            break;
        };
        let Some(region_end) = (region.BaseAddress as usize).checked_add(region.RegionSize) else {
            break;
        };
        let start = address.next_multiple_of(granularity);
        if region.State == MEM_FREE && start + len <= region_end.min(limit) {
            // SAFETY: a reservation at a free address; the result is checked.
            let base = unsafe {
                VirtualAlloc(
                    start as *const _,
                    len,
                    MEM_RESERVE | MEM_COMMIT,
                    PAGE_READWRITE,
                )
            };
            if !base.is_null() {
                return Ok(base as usize);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_INVALID_ADDRESS as i32) {
                // Out of commit or some other refusal that no other address would avoid.
                return Err(PublishError::Memory(error));
            }
            // Another thread reserved this address after the query. Retry one granule further rather than skip the
            // whole free region, which may extend to the limit.
            address = start + granularity;
            continue;
        }
        address = region_end;
    }
    Err(PublishError::NoRoom)
}

// Makes the written stub executable and registers its function table.
//
// # Safety
// `base` is this module's allocation of `len` bytes, holding a stub with `count` function entries at `table_at`.
unsafe fn finish(
    base: usize,
    len: usize,
    count: usize,
    image_base: usize,
    table_at: usize,
) -> Result<(), PublishError> {
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: the caller guarantees `base` is this module's allocation of `len` bytes.
    if unsafe { VirtualProtect(base as *const _, len, PAGE_EXECUTE_READ, &mut old) } == 0 {
        return Err(PublishError::Memory(io::Error::last_os_error()));
    }
    // SAFETY: an always-valid pseudo handle and the stub's bytes.
    unsafe { FlushInstructionCache(GetCurrentProcess(), base as *const _, len) };
    let table = (base + table_at) as *const IMAGE_RUNTIME_FUNCTION_ENTRY;
    // SAFETY: `count` entries, sorted by address, in memory that stays mapped and unchanged for the process's life,
    // each relative to `image_base`.
    if unsafe { RtlAddFunctionTable(table, count as u32, image_base as u64) } {
        Ok(())
    } else {
        Err(PublishError::TableRefused)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub mod test_unwind;
