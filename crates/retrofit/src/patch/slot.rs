//! Swaps a function pointer the game calls through, such as an import slot the loader filled or a vtable entry. The
//! swap is a single atomic compare-exchange and happens only while the slot still holds the expected address.

use std::fmt;
use std::io;
use std::mem::size_of;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::memory;

#[derive(Debug)]
pub enum SwapError {
    /// The slot holds another address; something else redirected it first.
    Foreign(usize),
    Misaligned,
    Protect(io::Error),
}

impl fmt::Display for SwapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Foreign(found) => write!(f, "the slot already holds {found:#x}"),
            Self::Misaligned => f.write_str("the slot is not pointer-aligned"),
            Self::Protect(error) => {
                write!(f, "the slot's page could not be made writable ({error})")
            }
        }
    }
}

/// Points `slot` at `new` if it holds `expected`.
///
/// # Safety
/// `slot` lies in mapped memory that stays mapped. Whoever calls through the slot will call `new`, so `new` has
/// `expected`'s signature and calling convention.
pub unsafe fn swap(slot: *mut usize, expected: usize, new: usize) -> Result<(), SwapError> {
    if !slot.is_aligned() {
        return Err(SwapError::Misaligned);
    }
    // Runs only inside `with_writable`, once the slot's page is writable.
    let exchange = || {
        // SAFETY: the slot is aligned, mapped and writable, and AtomicUsize has usize's size and alignment. The
        // loader and other patchers write such slots with single aligned stores, so no access is ever torn.
        let cell = unsafe { AtomicUsize::from_ptr(slot) };
        cell.compare_exchange(expected, new, Ordering::SeqCst, Ordering::SeqCst)
    };
    // SAFETY: the caller guarantees the slot is mapped.
    let swapped =
        unsafe { memory::with_writable(slot.cast_const().cast(), size_of::<usize>(), exchange) }
            .map_err(SwapError::Protect)?;
    swapped.map(drop).map_err(SwapError::Foreign)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_only_the_expected_value() {
        let mut slot = Box::new(0x1111usize);
        let address: *mut usize = &mut *slot;
        // SAFETY: a live heap cell that holds no code.
        unsafe { swap(address, 0x1111, 0x2222) }.expect("the slot held the expected value");
        assert_eq!(*slot, 0x2222);
        // SAFETY: as above.
        let refused = unsafe { swap(address, 0x1111, 0x3333) };
        assert!(
            matches!(refused, Err(SwapError::Foreign(0x2222))),
            "{refused:?}"
        );
        assert_eq!(*slot, 0x2222);
    }

    #[test]
    fn refuses_a_misaligned_slot() {
        let mut cells = [0usize; 2];
        let misaligned = cells
            .as_mut_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<usize>();
        // SAFETY: refused before any access.
        let refused = unsafe { swap(misaligned, 0, 1) };
        assert!(matches!(refused, Err(SwapError::Misaligned)), "{refused:?}");
        assert_eq!(cells, [0, 0]);
    }
}
