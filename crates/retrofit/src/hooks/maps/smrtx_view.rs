//! The editors under SM RTX.
//!
//! SM RTX renders its own picture from a mirror of the game's world, which it fills for the main menu and for a game.
//! The World Builder and the Tile Editor are neither, so it path traces an empty scene, just its sky, while the game's
//! own 3D pass, which would draw the editor's ground, is skipped. F9 switches SM RTX to the game's own picture and
//! back through `ShowOriginal(bool)`, which only sets the flag its next frames read. While an editor is open Retrofit
//! asks SM RTX for the game's picture, and when the editor closes asks for its own again, unless the player switched
//! back in the meantime.
//!
//! The function is looked up by name in SM RTX's own symbol table for the loaded build, and is used only while its
//! body is the two flag stores it was in beta 3; anything else is left alone and logged.
//!
//! An editor counts as closed on the frame its state answers with a next state (Play, Exit). An exit path that never
//! gives that answer would leave the game's picture on until F9 or the next editor visit closes; none is known. Both
//! editors are game states, so only one is open at a time, and the menu always comes between them.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::game::image::Section;
use crate::kill_switch;
use crate::smrtx::{self, Dll, SymbolsError};

const NAME: &str = "smrtx::host::`anonymous namespace'::ShowOriginal";

/// `mov [requested], cl; mov byte [until_traced], 0; ret`. The bytes not checked are the two displacements.
const BODY_SIZE: usize = 14;

type ShowOriginalFn = unsafe extern "C" fn(bool);

struct View {
    show: ShowOriginalFn,
    /// SM RTX's `g_originalRequested`: whether the game's picture is requested, by F9 or by us.
    requested: *const u8,
}

// SAFETY: both point into SM RTX's loaded dxgi.dll, which stays loaded; the flag is a byte read whole.
unsafe impl Send for View {}
// SAFETY: as above.
unsafe impl Sync for View {}

static VIEW: OnceLock<View> = OnceLock::new();
static SWITCH: Mutex<Switch> = Mutex::new(Switch {
    open: false,
    ours: false,
});

#[derive(Debug)]
pub enum Outcome {
    /// No SM RTX `dxgi.dll` next to the exe.
    Absent,
    On,
}

#[derive(Debug)]
pub enum InstallError {
    NoHeaders,
    NoSignature,
    Read(PathBuf, io::ErrorKind),
    Symbols(SymbolsError),
    /// The function is not the two flag stores Retrofit expects.
    Shape,
    AlreadyInstalled,
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHeaders => f.write_str("its dxgi.dll's headers do not read"),
            Self::NoSignature => f.write_str("its dxgi.dll carries no PDB signature"),
            Self::Read(path, kind) => write!(f, "{} does not read ({kind})", path.display()),
            Self::Symbols(error) => write!(f, "{error}"),
            Self::Shape => f.write_str("its ShowOriginal is not the one Retrofit knows"),
            Self::AlreadyInstalled => f.write_str("it is in already"),
        }
    }
}

/// If SM RTX's `dxgi.dll` is loaded next to `exe`, finds its `ShowOriginal` for `editor_frame`.
pub fn install(exe: &Path) -> Result<Outcome, InstallError> {
    // SM RTX is the dxgi.dll next to the exe, so without a folder there is none.
    let Some(folder) = exe.parent() else {
        return Ok(Outcome::Absent);
    };
    let image = match smrtx::loaded(exe) {
        Dll::Absent => return Ok(Outcome::Absent),
        Dll::NoHeaders => return Err(InstallError::NoHeaders),
        Dll::Loaded(image) => image,
    };
    let signature = image.codeview().ok_or(InstallError::NoSignature)?;
    let path = smrtx::symbols_file(folder);
    let table = std::fs::read(&path).map_err(|error| InstallError::Read(path, error.kind()))?;
    let rva = smrtx::function_rva(&table, signature, NAME).map_err(InstallError::Symbols)?;
    if !image.within(rva, BODY_SIZE, Section::is_executable) {
        return Err(InstallError::Shape);
    }
    let body = image
        .read_at::<[u8; BODY_SIZE]>(rva)
        .ok_or(InstallError::Shape)?;
    let (requested, until_traced) = flag_rvas(rva, &body).ok_or(InstallError::Shape)?;
    if !image.within(requested, 1, Section::is_writable)
        || !image.within(until_traced, 1, Section::is_writable)
    {
        return Err(InstallError::Shape);
    }
    let show = image.address(rva).ok_or(InstallError::Shape)?;
    let requested = image.address(requested).ok_or(InstallError::Shape)?;
    // SAFETY: the function named by the build's own symbol table, in an executable section, checked to be exactly
    // `mov [rip+a], cl; mov byte [rip+b], 0; ret`. It reads only cl, where the Win64 `extern "C"` convention passes a
    // Rust bool (0 or 1), and cannot unwind. The dll stays loaded because the exe imports it.
    let show = unsafe { std::mem::transmute::<*const u8, ShowOriginalFn>(show) };
    VIEW.set(View { show, requested })
        .map_err(|_| InstallError::AlreadyInstalled)?;
    Ok(Outcome::On)
}

/// Called on each frame of an editor state (World Builder or Tile Editor) from the loop's thread: `open` is true while
/// the editor stays and false on the frame it asks for the next state. Once the kill switch trips the editor counts as
/// closed, so SM RTX's picture comes back.
pub fn editor_frame(open: bool) {
    let Some(view) = VIEW.get() else {
        return;
    };
    let open = open && !kill_switch::tripped();
    // SAFETY: SM RTX's flag byte, in its loaded image. Its F9 handler writes it from the window thread; a byte read
    // cannot tear on x86-64, and an F9 between this read and the call below ends in the same state.
    let requested = unsafe { ptr::read_volatile(view.requested) } != 0;
    let ask = SWITCH
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .frame(open, requested);
    if let Some(original) = ask {
        // SAFETY: SM RTX's ShowOriginal (`install`), which sets two flags its Present reads.
        unsafe { (view.show)(original) };
    }
}

/// Whether an editor is open, and whether the game's picture currently shown was our request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Switch {
    open: bool,
    ours: bool,
}

impl Switch {
    /// What to ask SM RTX for on this frame, given whether the game's picture is currently requested. Once the player
    /// switches back to SM RTX's picture with F9 inside the editor, any later F9 there is left to them.
    fn frame(&mut self, open: bool, requested: bool) -> Option<bool> {
        if open == self.open {
            if open && !requested {
                self.ours = false;
            }
            return None;
        }
        self.open = open;
        if open {
            self.ours = !requested;
            return self.ours.then_some(true);
        }
        let ours = std::mem::take(&mut self.ours);
        (ours && requested).then_some(false)
    }
}

/// The RVAs of the two flags, if `body` at `rva` is `mov [rip+a], cl; mov byte [rip+b], 0; ret`.
fn flag_rvas(rva: u32, body: &[u8; BODY_SIZE]) -> Option<(u32, u32)> {
    let shape =
        body[..2] == [0x88, 0x0d] && body[6..8] == [0xc6, 0x05] && body[12..] == [0x00, 0xc3];
    if !shape {
        return None;
    }
    let target = |next: u32, at: usize| {
        let displacement = i32::from_le_bytes(body[at..at + 4].try_into().ok()?);
        u32::try_from(i64::from(rva) + i64::from(next) + i64::from(displacement)).ok()
    };
    Some((target(6, 2)?, target(13, 8)?))
}

#[cfg(test)]
mod tests;
