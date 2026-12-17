//! Detects whether Retrofit was loaded before the game started its threads. The fast path's code patches are 14-byte
//! writes that no other thread may run through while they land, which holds only before the game's threads exist. A
//! DLL loaded into a running game limits itself to vtable slots, each an atomic 8-byte swap, and to replacing a single
//! opcode byte with another of the same length (`patch::byte`).

use std::mem::size_of;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};

// Above this many threads the game is already running. At the normal load point the process has its main thread,
// the loader's workers and whatever injected tools started; the game's job pool alone adds about 96.
const MOST_THREADS_AT_LOAD: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadTime {
    Early,
    /// Too many threads, or Windows could not count them. Either way the load is assumed late.
    Late,
}

pub fn judge(threads: Option<usize>) -> LoadTime {
    match threads {
        Some(count) if count <= MOST_THREADS_AT_LOAD => LoadTime::Early,
        _ => LoadTime::Late,
    }
}

/// Returns the current number of threads in this process. Toolhelp is kernel32 work, so DllMain may call this.
pub fn thread_count() -> Option<usize> {
    let process = std::process::id();
    // SAFETY: a plain kernel32 call; the handle it returns is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    let mut count = 0;
    // SAFETY: `snapshot` is a live thread snapshot and `entry` a THREADENTRY32 with its size set.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        count += usize::from(entry.th32OwnerProcessID == process);
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot handle from above, closed once.
    unsafe { CloseHandle(snapshot) };
    // The calling thread is always in the snapshot, so a count of 0 means the walk failed, not an empty process.
    (count > 0).then_some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_to_the_limit_is_early_and_past_it_or_unknown_is_late() {
        assert_eq!(judge(Some(1)), LoadTime::Early);
        assert_eq!(judge(Some(MOST_THREADS_AT_LOAD)), LoadTime::Early);
        assert_eq!(judge(Some(MOST_THREADS_AT_LOAD + 1)), LoadTime::Late);
        assert_eq!(judge(Some(96)), LoadTime::Late);
        assert_eq!(judge(None), LoadTime::Late);
    }

    #[test]
    fn counts_the_threads_this_test_starts() {
        let (started, stop) = (std::sync::Barrier::new(9), std::sync::Barrier::new(9));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    started.wait();
                    stop.wait();
                });
            }
            started.wait();
            let with_eight = thread_count().expect("a snapshot of this process");
            stop.wait();
            assert!(with_eight >= 9, "{with_eight}");
        });
    }
}
