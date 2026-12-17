//! The game's tick as its own code computes it from three u32 counters in its .data, the ones discovery finds
//! (`HoldSites::tick_counters_rva`): `[+0] - [+8] + [+0x14] + 1`, in u32 arithmetic that wraps.

use std::sync::atomic::{AtomicU32, Ordering};

/// The tick now, read from the counters at `counters`.
///
/// # Safety
/// `counters` is where discovery found the three counters in the loaded exe: inside its .data, which stays mapped,
/// 4-aligned. The game writes them with aligned u32 stores, so a read is at worst one tick behind.
pub unsafe fn read(counters: usize) -> u32 {
    let read = |offset: usize| {
        // SAFETY: the caller's contract.
        unsafe { AtomicU32::from_ptr((counters + offset) as *mut u32) }.load(Ordering::Relaxed)
    };
    read(0)
        .wrapping_sub(read(8))
        .wrapping_add(read(0x14))
        .wrapping_add(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tick_is_the_first_counter_less_the_second_plus_the_sixth_plus_one_wrapping() {
        let mut counters = [0_u32; 6];
        counters[0] = 100;
        counters[2] = 40;
        counters[5] = 7;
        // SAFETY: six aligned u32s that outlive the read.
        assert_eq!(unsafe { read(counters.as_mut_ptr() as usize) }, 68);
        counters[0] = 1;
        counters[2] = 3;
        counters[5] = 0;
        // SAFETY: as above.
        assert_eq!(unsafe { read(counters.as_mut_ptr() as usize) }, u32::MAX);
    }
}
