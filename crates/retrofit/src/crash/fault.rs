//! A record-only vectored exception handler.
//!
//! A hardware fault (access violation, illegal instruction, stack overflow and the like) at an address inside
//! Retrofit's own image, or inside generated code registered here, leaves the crash marker. The search then goes on to
//! the game's own handlers, so the crash stays the game's (BugSplat reports it as before) and nothing is swallowed.
//!
//! Two kinds of failure go unseen: a fault in the game's code that Retrofit caused (bad data that fails later, in the
//! game's own code), and a panic escaping an `extern` function, which Rust ends with a fast fail no handler sees. The
//! hooks catch their own panics for that reason.
//!
//! The handler takes no lock and allocates nothing, since the faulting thread may hold the heap, loader or log lock:
//! it reads the watched regions through `OnceLock::get`, formats on the stack and writes through ntdll system calls.
//! After a stack overflow it has only the guard page's margin, so the marker there is best effort.

use std::fmt::{self, Write};
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{
    EXCEPTION_ACCESS_VIOLATION, EXCEPTION_DATATYPE_MISALIGNMENT, EXCEPTION_ILLEGAL_INSTRUCTION,
    EXCEPTION_IN_PAGE_ERROR, EXCEPTION_INT_DIVIDE_BY_ZERO, EXCEPTION_PRIV_INSTRUCTION,
    EXCEPTION_STACK_OVERFLOW, NTSTATUS,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, EXCEPTION_RECORD,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::marker::MarkerPath;
use crate::module::Pinned;

// Codes that end the process when nothing handles them. C++ exceptions (Rust panics among them), breakpoints and debug
// output are ignored, and so is an in-page error: a page that could not be read from its file is the disk's fault, not
// the code's.
const FAULTS: [NTSTATUS; 6] = [
    EXCEPTION_ACCESS_VIOLATION,
    EXCEPTION_ILLEGAL_INSTRUCTION,
    EXCEPTION_PRIV_INSTRUCTION,
    EXCEPTION_INT_DIVIDE_BY_ZERO,
    EXCEPTION_STACK_OVERFLOW,
    EXCEPTION_DATATYPE_MISALIGNMENT,
];
const MODULE_NAME: &str = retrofit_update::layout::CORE_FILE;
// Retrofit's image, then one slot per piece of generated code.
const REGIONS: usize = 1 + Generated::ALL.len();

static WATCH: OnceLock<Watch> = OnceLock::new();
static RECORDED: AtomicBool = AtomicBool::new(false);

/// Each piece of code Retrofit generates, with its own slot in the watch. A new stub needs a new variant here, so it
/// can never find the watch full. A published jump (`stub::publish_jump`) is not watched: it reads only its own bytes,
/// so it cannot fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generated {
    FormationThunk,
    ActivateStub,
    WorldSwitchStub,
    SettingCheckStub,
    SizeCheckStub,
    GroundListStub,
    StreamedTerrainStub,
}

impl Generated {
    /// Every variant, in declaration order; the watch has a slot for each.
    const ALL: [Self; 7] = [
        Self::FormationThunk,
        Self::ActivateStub,
        Self::WorldSwitchStub,
        Self::SettingCheckStub,
        Self::SizeCheckStub,
        Self::GroundListStub,
        Self::StreamedTerrainStub,
    ];

    /// The name used in the log and the crash marker.
    pub const fn name(self) -> &'static str {
        match self {
            Self::FormationThunk => "formation thunk",
            Self::ActivateStub => "activate stub",
            Self::WorldSwitchStub => "world switch stub",
            Self::SettingCheckStub => "setting check stub",
            Self::SizeCheckStub => "world size check stub",
            Self::GroundListStub => "editor ground list stub",
            Self::StreamedTerrainStub => "world settings' streamed terrain stub",
        }
    }

    const fn slot(self) -> usize {
        1 + self as usize
    }
}

struct Watch {
    marker: MarkerPath,
    // The image first, then the generated code by `Generated::slot`.
    regions: [OnceLock<Region>; REGIONS],
}

// A range of code whose faults are Retrofit's, and the name the marker gives it.
#[derive(Debug, PartialEq, Eq)]
struct Region {
    name: &'static str,
    code: Range<usize>,
}

impl Watch {
    fn new(image: Range<usize>, marker: MarkerPath) -> Self {
        let watch = Self {
            marker,
            regions: Default::default(),
        };
        let _ = watch.regions[0].set(Region {
            name: MODULE_NAME,
            code: image,
        });
        watch
    }

    // False when `piece` was already added; each piece is published once.
    fn add(&self, piece: Generated, code: Range<usize>) -> bool {
        self.regions[piece.slot()]
            .set(Region {
                name: piece.name(),
                code,
            })
            .is_ok()
    }

    // The region to blame for `fault`, if it is a fault this handler records.
    fn region_of(&self, fault: &Fault) -> Option<&Region> {
        if !FAULTS.contains(&fault.code) {
            return None;
        }
        self.regions
            .iter()
            .filter_map(OnceLock::get)
            .find(|region| region.code.contains(&fault.address))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fault {
    code: NTSTATUS,
    address: usize,
    // For an access violation or in-page error: the access kind (0 read, 1 write, 8 execute) and the address touched.
    access: Option<(usize, usize)>,
}

impl Fault {
    fn of(record: &EXCEPTION_RECORD) -> Self {
        let has_access = matches!(
            record.ExceptionCode,
            EXCEPTION_ACCESS_VIOLATION | EXCEPTION_IN_PAGE_ERROR
        ) && record.NumberParameters >= 2;
        Self {
            code: record.ExceptionCode,
            address: record.ExceptionAddress as usize,
            access: has_access.then_some((
                record.ExceptionInformation[0],
                record.ExceptionInformation[1],
            )),
        }
    }
}

/// Starts recording faults at addresses in Retrofit's `image`. False when already started or Windows refused the
/// handler.
pub fn watch_faults(image: Range<usize>, marker: MarkerPath, _pinned: &Pinned) -> bool {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return false;
    }
    // SAFETY: `on_exception` stays callable for the life of the process: `_pinned` proves that Retrofit's module,
    // which contains it, is never unloaded.
    let handler = unsafe { AddVectoredExceptionHandler(0, Some(on_exception)) };
    // The watch is set only after the handler exists, so `watch_generated` can tell when the handler was refused.
    // STARTED makes this the only `set`.
    !handler.is_null() && WATCH.set(Watch::new(image, marker)).is_ok()
}

/// Also records faults in `code`, generated code that stays mapped for the life of the process, under `piece`'s
/// name. False when the watch is off or `piece` is already watched.
pub fn watch_generated(piece: Generated, code: Range<usize>) -> bool {
    WATCH.get().is_some_and(|watch| watch.add(piece, code))
}

unsafe extern "system" fn on_exception(pointers: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes a valid EXCEPTION_POINTERS, and the record inside it, for the length of the call.
    let record = unsafe { pointers.as_ref().and_then(|p| p.ExceptionRecord.as_ref()) };
    if let (Some(record), Some(watch)) = (record, WATCH.get()) {
        let fault = Fault::of(record);
        if let Some(region) = watch.region_of(&fault)
            && !RECORDED.swap(true, Ordering::Relaxed)
        {
            // SAFETY: a plain kernel32 call.
            let thread = unsafe { GetCurrentThreadId() };
            let text = describe(&fault, region, thread);
            // A failed write has no one to report to; the next start finds no marker and runs as before.
            let _ = watch.marker.write(text.as_bytes());
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

fn describe(fault: &Fault, region: &Region, thread: u32) -> StackText {
    let mut text = StackText::default();
    let offset = fault.address - region.code.start;
    // The only possible write error is a line longer than the buffer, which is then cut.
    let _ = write!(
        text,
        "fault {:#010x} at {}+{offset:#x}",
        fault.code as u32, region.name
    );
    if let Some((kind, target)) = fault.access {
        let what = match kind {
            0 => "read",
            1 => "write",
            8 => "execute",
            _ => "access",
        };
        let _ = write!(text, " ({what} of {target:#x})");
    }
    let _ = write!(text, ", thread {thread}\r\n");
    text
}

// A fixed buffer for formatting a line on the stack; output past its end is cut.
struct StackText {
    bytes: [u8; 256],
    len: usize,
}

impl Default for StackText {
    fn default() -> Self {
        Self {
            bytes: [0; 256],
            len: 0,
        }
    }
}

impl StackText {
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Write for StackText {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = self.bytes.len() - self.len;
        let take = s.len().min(room);
        self.bytes[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        if take < s.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(code: NTSTATUS, address: usize, information: &[usize]) -> EXCEPTION_RECORD {
        let mut record = EXCEPTION_RECORD {
            ExceptionCode: code,
            ExceptionAddress: address as *mut _,
            NumberParameters: information.len() as u32,
            ..Default::default()
        };
        record.ExceptionInformation[..information.len()].copy_from_slice(information);
        record
    }

    fn watch() -> Watch {
        Watch::new(
            0x1000..0x2000,
            MarkerPath::in_dir(std::path::Path::new("unused")),
        )
    }

    fn name_of(watch: &Watch, fault: &Fault) -> Option<&'static str> {
        watch.region_of(fault).map(|region| region.name)
    }

    #[test]
    fn only_a_fault_inside_the_watched_code_is_recorded() {
        let watch = watch();
        let inside = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x1800, &[0, 0x10]));
        assert_eq!(name_of(&watch, &inside), Some(MODULE_NAME));
        let outside = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x2000, &[0, 0x10]));
        assert_eq!(name_of(&watch, &outside), None);
        const CPP_EXCEPTION: NTSTATUS = 0xe06d_7363_u32 as NTSTATUS;
        let panic = Fault::of(&record(CPP_EXCEPTION, 0x1800, &[]));
        assert_eq!(name_of(&watch, &panic), None);
        let overflow = Fault::of(&record(EXCEPTION_STACK_OVERFLOW, 0x1fff, &[]));
        assert_eq!(name_of(&watch, &overflow), Some(MODULE_NAME));
    }

    #[test]
    fn generated_code_is_watched_under_its_own_name_once_added() {
        let watch = watch();
        let in_thunk = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x9_0010, &[0, 0]));
        assert_eq!(name_of(&watch, &in_thunk), None);
        assert!(watch.add(Generated::FormationThunk, 0x9_0000..0x9_0080));
        assert_eq!(name_of(&watch, &in_thunk), Some("formation thunk"));
        let past_it = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x9_0080, &[0, 0]));
        assert_eq!(name_of(&watch, &past_it), None);
    }

    #[test]
    fn every_piece_of_generated_code_fits_and_is_named_as_itself() {
        let watch = watch();
        for (index, piece) in Generated::ALL.into_iter().enumerate() {
            assert_eq!(piece as usize, index, "ALL is in declaration order");
            let start = 0x10_0000 * (index + 1);
            assert!(watch.add(piece, start..start + 0x80));
        }
        for (index, piece) in Generated::ALL.into_iter().enumerate() {
            let inside = 0x10_0000 * (index + 1) + 0x40;
            let fault = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, inside, &[0, 0]));
            assert_eq!(name_of(&watch, &fault), Some(piece.name()));
        }
    }

    #[test]
    fn a_piece_is_watched_once() {
        let watch = watch();
        assert!(watch.add(Generated::ActivateStub, 0x10_0000..0x10_0010));
        assert!(!watch.add(Generated::ActivateStub, 0x20_0000..0x20_0010));
        let second = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x20_0004, &[0, 0]));
        assert_eq!(name_of(&watch, &second), None);
    }

    #[test]
    fn the_line_names_the_code_the_offset_the_access_and_the_thread() {
        let image = Region {
            name: MODULE_NAME,
            code: 0x1000..0x2000,
        };
        let write = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x1a2b, &[1, 0x18]));
        assert_eq!(
            describe(&write, &image, 77).as_bytes(),
            b"fault 0xc0000005 at retrofit_core.dll+0xa2b (write of 0x18), thread 77\r\n"
        );
        let illegal = Fault::of(&record(EXCEPTION_ILLEGAL_INSTRUCTION, 0x1004, &[]));
        assert_eq!(
            describe(&illegal, &image, 5).as_bytes(),
            b"fault 0xc000001d at retrofit_core.dll+0x4, thread 5\r\n"
        );
        let thunk = Region {
            name: Generated::FormationThunk.name(),
            code: 0x9_0000..0x9_0080,
        };
        let read = Fault::of(&record(EXCEPTION_ACCESS_VIOLATION, 0x9_001c, &[0, 0x2f4]));
        assert_eq!(
            describe(&read, &thunk, 9).as_bytes(),
            b"fault 0xc0000005 at formation thunk+0x1c (read of 0x2f4), thread 9\r\n"
        );
    }

    #[test]
    fn a_line_longer_than_the_buffer_is_cut_not_overrun() {
        let mut text = StackText::default();
        assert!(write!(text, "{}", "y".repeat(300)).is_err());
        assert_eq!(text.as_bytes().len(), 256);
    }
}
