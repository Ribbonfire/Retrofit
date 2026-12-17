//! Reads MyGUI 3.4.2's UString, which `EditBox::getCaption` returns.
//!
//! In the exe a UString starts with an MSVC `std::basic_string<u16>`: a 16-byte buffer that holds the units inline or
//! a pointer to them, then the length and the capacity, both counted in units.

/// Units in MSVC's inline buffer, terminator included. A string whose capacity is below this is stored inline.
const INLINE_UNITS: usize = 8;
const LENGTH: usize = 0x10;
const ROOM: usize = 0x18;

/// Copies out the units of a UString's text.
///
/// Returns `None` if the length exceeds `most`, or exceeds the capacity, in which case the memory is no valid string.
///
/// # Safety
/// `text` points at a live UString.
pub unsafe fn units(text: *const u8, most: usize) -> Option<Vec<u16>> {
    // SAFETY: the caller guarantees a live UString; its length and capacity are the two usizes after the buffer.
    let (length, room) = unsafe {
        (
            text.add(LENGTH).cast::<usize>().read_unaligned(),
            text.add(ROOM).cast::<usize>().read_unaligned(),
        )
    };
    if length > most || length > room {
        return None;
    }
    let first = if room < INLINE_UNITS {
        text.cast::<u16>()
    } else {
        // SAFETY: the caller's contract; once the capacity outgrows the inline buffer, its first 8 bytes point at
        // the units.
        unsafe { text.cast::<*const u16>().read_unaligned() }
    };
    // SAFETY: the string holds `length` units at `first`, and `length` is within its capacity.
    Some(unsafe { std::slice::from_raw_parts(first, length) }.to_vec())
}

#[cfg(test)]
mod tests;
