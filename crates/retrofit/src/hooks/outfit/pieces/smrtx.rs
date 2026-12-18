//! The outfit under SM RTX, a path tracer that replaces the game's `dxgi.dll`. SM RTX loads every character part again
//! by its path, and resolves a `$CONTENT_<id>` path only among the mods it was told are active: those of the world it
//! reads, none in the main menu. Our pieces, registered with the game alone, would be missing under it (a floating
//! head).
//!
//! SM RTX learns its list in one place, `AssetLibrary::ActivateContents`, once per world restart, the menu included,
//! before it asks for any part. Both of its calls are retargeted to `activate_detour`, which passes SM RTX the caller's
//! list with our content folders added, each as a local mod's entry. SM RTX copies what it needs into its own memory
//! during the call; our entries are only read, and freed after it. The menu's call comes before the game loads its
//! items and the skins with them, so the folders it gets are every skin folder on disk, the player's own or not.
//!
//! Only an SM RTX build Retrofit was checked against is hooked, recognised by the PDB signature its `dxgi.dll` carries:
//! a new build may lay out its list differently under the same name. Any other build is left alone and logged.

use std::ffi::c_void;
use std::fmt;
use std::mem;
use std::path::Path;
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::table;
use crate::game::image::{Codeview, Image};
use crate::hooks::msvc::MsvcString;
use crate::module::Pinned;
use crate::patch::call::{self, RetargetError};
use crate::smrtx::{self, Dll};
use crate::{kill_switch, log};

/// What our entry says it is, as a mod's description would.
const CONTENT_TYPE: &[u8] = b"Blocks and Parts\0";
const CONTENT_TITLE: &[u8] = b"Retrofit skins\0";

/// An SM RTX build Retrofit was checked against.
#[derive(Debug)]
struct Build {
    name: &'static str,
    signature: Codeview,
    /// The RVA of `smrtx::mirror::AssetLibrary::ActivateContents`, from SM RTX's own symbol table (`dxgi.symbols`).
    activate: u32,
    /// Its first bytes, a plain MSVC prolog.
    entry: [u8; 16],
    /// The RVAs of the two `call rel32`s to it, both in `SceneMirror::Update`.
    calls: [u32; 2],
}

const BUILDS: [Build; 3] = [
    // Beta 3.75, commit f36890b: beta 3.5's code 0x20 bytes further on, both calls included.
    Build {
        name: "beta 3.75 (f36890b)",
        signature: Codeview {
            guid: [
                0x6e, 0xf0, 0xb3, 0x17, 0x12, 0x0c, 0xcb, 0x4e, 0xbe, 0xea, 0x89, 0xdb, 0xed, 0xd8,
                0x29, 0xba,
            ],
            age: 430,
        },
        activate: 0x0050_bc00,
        entry: [
            0x48, 0x8b, 0xc4, 0x48, 0x89, 0x58, 0x20, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55,
            0x41, 0x56,
        ],
        calls: [0x0069_076e, 0x0069_6a52],
    },
    // Beta 3.5, commit 0c3c87d: ActivateContents has beta 3's size and entry, and both calls sit in the same lambdas of
    // SceneMirror::Update, each dividing by 0x90 and passing the span by pointer.
    Build {
        name: "beta 3.5 (0c3c87d)",
        signature: Codeview {
            guid: [
                0x6e, 0xf0, 0xb3, 0x17, 0x12, 0x0c, 0xcb, 0x4e, 0xbe, 0xea, 0x89, 0xdb, 0xed, 0xd8,
                0x29, 0xba,
            ],
            age: 428,
        },
        activate: 0x0050_bbe0,
        entry: [
            0x48, 0x8b, 0xc4, 0x48, 0x89, 0x58, 0x20, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55,
            0x41, 0x56,
        ],
        calls: [0x0069_074e, 0x0069_6a32],
    },
    // Beta 3, commit 9ecdcc5 (Workshop 3810075045).
    Build {
        name: "beta 3 (9ecdcc5)",
        signature: Codeview {
            guid: [
                0x6e, 0xf0, 0xb3, 0x17, 0x12, 0x0c, 0xcb, 0x4e, 0xbe, 0xea, 0x89, 0xdb, 0xed, 0xd8,
                0x29, 0xba,
            ],
            age: 425,
        },
        activate: 0x0050_51b0,
        entry: [
            0x48, 0x8b, 0xc4, 0x48, 0x89, 0x58, 0x20, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55,
            0x41, 0x56,
        ],
        calls: [0x0068_6dbe, 0x0068_d0a2],
    },
];

/// `world::Content` (`World/Content.h`): the mod's local id, its Workshop id, type and title, its folder as a
/// `std::filesystem::path` and whether it is local. The callers divide by its size.
const CONTENT_SIZE: usize = 0x90;
const LOCAL_ID: usize = 0x00;
const TYPE: usize = 0x28;
const TITLE: usize = 0x48;
const ROOT: usize = 0x68;
const LOCAL: usize = 0x88;
/// An MSVC `std::basic_string`: 16 bytes holding the text or a pointer to it, then the size and the capacity. Text
/// past 15 chars (7 wide) is behind the pointer.
const STRING_SIZE: usize = 0x20;

#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Content([u8; CONTENT_SIZE]);

/// `std::span<const world::Content>`, passed by pointer.
#[repr(C)]
struct Span {
    data: *const Content,
    len: usize,
}

type ActivateFn = unsafe extern "C-unwind" fn(
    library: *mut c_void,
    contents: *const Span,
    builtin: *const c_void,
);

static HOOK: OnceLock<ActivateFn> = OnceLock::new();
/// Whether the first call has been logged.
static SAID: AtomicBool = AtomicBool::new(false);
/// Whether SM RTX has asked for its list, which it does at the menu and at each world when it draws the scene. An SM
/// RTX `dxgi.dll` that never asks draws nothing of its own, and the game draws the skins; a game can keep beta 3's
/// `dxgi.dll` after SM RTX itself is removed.
static ACTIVATED: AtomicBool = AtomicBool::new(false);
static FOLDERS: Mutex<Vec<Folder>> = Mutex::new(Vec::new());

/// A content folder SM RTX must be told about.
struct Folder {
    content: table::Content,
    /// Whether an ActivateContents call has been given it.
    given: bool,
}

/// What `install` found.
#[derive(Debug)]
pub enum Outcome {
    /// No SM RTX `dxgi.dll` beside the exe.
    Absent,
    /// A known build, now hooked.
    In(&'static str),
}

#[derive(Debug)]
pub enum InstallError {
    NoExeFolder,
    NoHeaders,
    UnknownBuild(Option<Codeview>),
    /// The function's first bytes are not the build's.
    Entry,
    AlreadyInstalled,
    Calls(RetargetError),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExeFolder => f.write_str("the exe's folder is unknown"),
            Self::NoHeaders => f.write_str("its dxgi.dll's headers do not read"),
            Self::UnknownBuild(Some(signature)) => write!(
                f,
                "an SM RTX build Retrofit was not checked against (dxgi.dll PDB {} age {})",
                hex(&signature.guid),
                signature.age
            ),
            Self::UnknownBuild(None) => f.write_str("its dxgi.dll carries no PDB signature"),
            Self::Entry => {
                f.write_str("ActivateContents does not start as in the build Retrofit knows")
            }
            Self::AlreadyInstalled => f.write_str("it is in already"),
            Self::Calls(error) => write!(f, "the calls of ActivateContents: {error}"),
        }
    }
}

/// If SM RTX's `dxgi.dll` is loaded beside `exe`, retargets its two calls of ActivateContents to the detour (`_pinned`
/// keeps it loaded for good), so SM RTX takes each of `contents` as an active mod's folder. `contents` is called only
/// in that case.
///
/// # Safety
/// No other thread runs those calls yet (`call::retarget`): Retrofit installs at process attach, and SM RTX makes
/// them from its first Present.
pub unsafe fn install(
    _pinned: &Pinned,
    exe: &Path,
    contents: impl FnOnce() -> Vec<table::Content>,
) -> Result<Outcome, InstallError> {
    if exe.parent().is_none() {
        return Err(InstallError::NoExeFolder);
    }
    let image = match smrtx::loaded(exe) {
        Dll::Absent => return Ok(Outcome::Absent),
        Dll::NoHeaders => return Err(InstallError::NoHeaders),
        Dll::Loaded(image) => image,
    };
    let build = known_build(&image)?;
    let address = |rva| image.address(rva).ok_or(InstallError::Entry);
    let activate = address(build.activate)? as usize;
    let calls = [
        address(build.calls[0])?.cast_mut(),
        address(build.calls[1])?.cast_mut(),
    ];
    for content in contents() {
        add(&mut folders(), content);
    }
    // SAFETY: the build's ActivateContents, of that type.
    let activate_fn = unsafe { mem::transmute::<usize, ActivateFn>(activate) };
    HOOK.set(activate_fn)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: ActivateFn = activate_detour;
    // SAFETY: both calls are in the loaded dxgi.dll's code, each checked to reach ActivateContents; no thread runs
    // them yet (the caller's contract); the detour takes its arguments and calls it.
    unsafe { call::retarget_all(&calls, activate, detour as usize) }
        .map_err(InstallError::Calls)?;
    Ok(Outcome::In(build.name))
}

fn folders() -> MutexGuard<'static, Vec<Folder>> {
    FOLDERS.lock().unwrap_or_else(PoisonError::into_inner)
}

// Each key once, keeping its first folder, as the game does.
fn add(folders: &mut Vec<Folder>, content: table::Content) {
    if folders.iter().all(|known| known.content.key != content.key) {
        folders.push(Folder {
            content,
            given: false,
        });
    }
}

/// Whether SM RTX finds the files in `content`: it was given the folder, is not hooked, or has never asked for its
/// list. (With an SM RTX build Retrofit does not know, seen skins are off altogether.) A folder new to it goes on the
/// list it gets at its next world restart.
pub fn finds(content: &table::Content) -> bool {
    if HOOK.get().is_none() {
        return true;
    }
    // Read under the list's lock, where the detour sets it: if no ask has happened yet, the folder is on the list
    // before the first one.
    let mut folders = folders();
    let asked = ACTIVATED.load(Ordering::Acquire);
    offered(&mut folders, content, asked)
}

fn offered(folders: &mut Vec<Folder>, content: &table::Content, asked: bool) -> bool {
    add(folders, content.clone());
    !asked || (folders.iter()).any(|known| known.given && known.content == *content)
}

/// The known build `image` is, by its PDB signature, provided ActivateContents starts with that build's bytes.
fn known_build(image: &Image) -> Result<&'static Build, InstallError> {
    let signature = image.codeview();
    let build = BUILDS
        .iter()
        .find(|build| Some(build.signature) == signature)
        .ok_or(InstallError::UnknownBuild(signature))?;
    if image.read_at::<[u8; 16]>(build.activate) != Some(build.entry) {
        return Err(InstallError::Entry);
    }
    Ok(build)
}

// # Safety
// Called from SM RTX's two call sites, with ActivateContents' arguments, on the thread that presents.
unsafe extern "C-unwind" fn activate_detour(
    library: *mut c_void,
    contents: *const Span,
    builtin: *const c_void,
) {
    // The detour is reached only through the calls retargeted after HOOK was set.
    let activate = HOOK.get().unwrap_or_else(|| std::process::abort());
    if kill_switch::tripped() {
        // SAFETY: the caller's own call, passed through.
        return unsafe { activate(library, contents, builtin) };
    }
    let ours: Vec<Entry> = {
        let mut folders = folders();
        ACTIVATED.store(true, Ordering::Release);
        (folders.iter_mut())
            .map(|folder| {
                folder.given = true;
                Entry::new(&folder.content)
            })
            .collect()
    };
    // SAFETY: the caller's span, live for the call.
    let given = unsafe { elements(&*contents) };
    let all = with_ours(given, &ours);
    let widened = Span {
        data: all.as_ptr(),
        len: all.len(),
    };
    // SAFETY: ActivateContents reads the span during the call only; `all`, and the text in `ours` it points at, outlive
    // it.
    unsafe { activate(library, &widened, builtin) };
    if !SAID.swap(true, Ordering::Relaxed) {
        log::line(&format!(
            "outfit under SM RTX: it was given {} of our folders",
            all.len() - given.len()
        ));
    }
}

/// The NUL-terminated text of one of our entries.
struct Entry {
    id: Vec<u8>,
    root: Vec<u16>,
}

impl Entry {
    fn new(content: &table::Content) -> Self {
        Self {
            id: content.key.bytes().chain([0]).collect(),
            root: (content.folder.replace('/', "\\").encode_utf16())
                .chain([0])
                .collect(),
        }
    }

    // A local mod's entry whose strings point at this text.
    fn content(&self) -> Content {
        let mut content = Content([0; CONTENT_SIZE]);
        let mut put = |at, text: *const u8, units: usize, long_from| {
            put_string(&mut content, at, text, units - 1, long_from);
        };
        put(LOCAL_ID, self.id.as_ptr(), self.id.len(), 16);
        put(TYPE, CONTENT_TYPE.as_ptr(), CONTENT_TYPE.len(), 16);
        put(TITLE, CONTENT_TITLE.as_ptr(), CONTENT_TITLE.len(), 16);
        put(ROOT, self.root.as_ptr().cast(), self.root.len(), 8);
        content.0[LOCAL] = 1;
        content
    }
}

/// The caller's list followed by our entries, skipping any the world has already ticked. The caller's entries are
/// bitwise copies, which is sound for MSVC strings: a short text sits inside the string with no pointer back to it, and
/// a long one stays behind the caller's pointer. Nothing here drops or frees them.
fn with_ours(given: &[Content], ours: &[Entry]) -> Vec<Content> {
    let ticked = |id: &[u8]| given.iter().any(|content| local_id(content) == id);
    let missing = (ours.iter())
        .filter(|entry| !ticked(&entry.id[..entry.id.len() - 1]))
        .map(Entry::content);
    given.iter().copied().chain(missing).collect()
}

/// The span's elements.
///
/// # Safety
/// `span` is a live span of `world::Content`.
unsafe fn elements(span: &Span) -> &[Content] {
    if span.len == 0 || span.data.is_null() {
        return &[];
    }
    // SAFETY: the caller's contract.
    unsafe { slice::from_raw_parts(span.data, span.len) }
}

fn local_id(content: &Content) -> &[u8] {
    // SAFETY: a live element's local id, a std::string at its offset, its text alive with the element.
    unsafe { (*content.0.as_ptr().add(LOCAL_ID).cast::<MsvcString>()).bytes() }
}

/// Writes an MSVC string at `at` over `len` units of NUL-terminated text that outlives it. The text always goes behind
/// the pointer: the capacity is at least `long_from`, one more than the units the string can keep inside itself.
fn put_string(content: &mut Content, at: usize, text: *const u8, len: usize, long_from: usize) {
    let capacity = len.max(long_from);
    let field = &mut content.0[at..at + STRING_SIZE];
    field[..8].copy_from_slice(&(text as u64).to_le_bytes());
    field[8..16].fill(0);
    field[16..24].copy_from_slice(&(len as u64).to_le_bytes());
    field[24..32].copy_from_slice(&(capacity as u64).to_le_bytes());
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string_at(content: &Content, at: usize) -> (u64, u64, u64) {
        let word = |from: usize| {
            u64::from_le_bytes(content.0[at + from..at + from + 8].try_into().expect("8"))
        };
        (word(0), word(16), word(24))
    }

    const KEY: &str = "5be7e26d-036f-4476-94f7-fce2fd86a3fa";
    const OTHER: &str = "0f2b1e3a-0000-4000-8000-000000000000";

    fn entry(key: &str, folder: &str) -> Entry {
        Entry::new(&table::Content {
            key: key.to_owned(),
            folder: folder.to_owned(),
        })
    }

    #[test]
    fn our_entry_is_a_local_mod_of_our_id_whose_strings_point_at_their_text() {
        let entry = entry(KEY, "C:/Game/Release/DLLModules/Retrofit");
        let content = entry.content();
        assert_eq!(local_id(&content), KEY.as_bytes());
        assert_eq!(string_at(&content, LOCAL_ID).2, 36);
        assert_eq!(string_at(&content, TYPE).1, 16);
        assert_eq!(string_at(&content, TYPE).2, 16);
        assert_eq!(string_at(&content, TITLE).1, 14);
        assert_eq!(string_at(&content, TITLE).2, 16);
        let (root, root_len, root_cap) = string_at(&content, ROOT);
        let wide: Vec<u16> = r"C:\Game\Release\DLLModules\Retrofit"
            .encode_utf16()
            .collect();
        assert_eq!((root_len, root_cap), (wide.len() as u64, wide.len() as u64));
        // SAFETY: the root's text is the entry's, NUL-terminated.
        let root_text = unsafe { slice::from_raw_parts(root as *const u16, wide.len() + 1) };
        assert_eq!(&root_text[..wide.len()], &wide[..]);
        assert_eq!(root_text[wide.len()], 0);
        assert_eq!(content.0[0x20..0x28], [0; 8], "no Workshop id");
        assert_eq!(content.0[LOCAL], 1);
    }

    #[test]
    fn a_short_wide_root_still_goes_behind_its_pointer() {
        let entry = entry(KEY, "C:");
        let content = entry.content();
        assert_eq!(string_at(&content, ROOT).1, 2);
        assert_eq!(string_at(&content, ROOT).2, 8);
    }

    #[test]
    fn the_callers_mods_go_first_and_ours_after_but_for_one_ticked() {
        let (own, skin) = (entry(KEY, "C:/x"), entry(OTHER, "C:/y"));
        let given = [entry("another", "C:/z")];
        let given = given.each_ref().map(Entry::content);
        let ids = |all: &[Content]| -> Vec<Vec<u8>> {
            all.iter()
                .map(|content| local_id(content).to_vec())
                .collect()
        };
        let ours = [own, skin];
        let all = with_ours(&given, &ours);
        assert_eq!(all[0].0, given[0].0);
        assert_eq!(
            ids(&all),
            [&b"another"[..], KEY.as_bytes(), OTHER.as_bytes()]
        );
        assert_eq!(
            ids(&with_ours(&[], &ours)),
            [KEY.as_bytes(), OTHER.as_bytes()],
            "the menu's empty list"
        );
        let ticked = [ours[1].content()];
        assert_eq!(
            ids(&with_ours(&ticked, &ours)),
            [OTHER.as_bytes(), KEY.as_bytes()]
        );
    }

    #[test]
    fn a_folder_offered_in_a_world_is_found_once_sm_rtx_was_given_it() {
        let content = table::Content {
            key: KEY.to_owned(),
            folder: "D:/workshop/7".to_owned(),
        };
        let mut folders = Vec::new();
        assert!(!offered(&mut folders, &content, true));
        assert!(!offered(&mut folders, &content, true));
        assert_eq!(folders.len(), 1);
        folders[0].given = true;
        assert!(offered(&mut folders, &content, true));
        let elsewhere = table::Content {
            folder: "D:/skins_dev/7".to_owned(),
            ..content
        };
        assert!(
            !offered(&mut folders, &elsewhere, true),
            "the key names another folder"
        );
    }

    // A vanilla game can keep SM RTX beta 3's dxgi.dll after SM RTX is removed. It never asks for its list, and a seen
    // skin must not wait for it through every world.
    #[test]
    fn a_folder_is_found_at_once_while_sm_rtx_has_never_asked_and_is_given_when_it_does() {
        let content = table::Content {
            key: KEY.to_owned(),
            folder: "D:/workshop/7".to_owned(),
        };
        let mut folders = Vec::new();
        assert!(offered(&mut folders, &content, false));
        assert_eq!(folders.len(), 1, "on the list for SM RTX's first ask");
        assert!(!folders[0].given);
    }

    #[test]
    fn a_key_is_taken_once() {
        let mut folders = Vec::new();
        for folder in ["D:/skins_dev/7", "D:/workshop/7"] {
            add(
                &mut folders,
                table::Content {
                    key: KEY.to_owned(),
                    folder: folder.to_owned(),
                },
            );
        }
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].content.folder, "D:/skins_dev/7");
    }

    #[test]
    fn an_image_of_another_build_is_refused_by_its_signature() {
        let image = crate::game::stored_exe::map(
            &std::fs::read(std::env::current_exe().expect("path")).expect("read"),
        )
        .expect("the test binary maps");
        let refused = known_build(&Image::over(&image));
        assert!(
            matches!(refused, Err(InstallError::UnknownBuild(Some(_)))),
            "{refused:?}"
        );
    }

    /// Names a known build's `dxgi.dll`; the test that needs it is ignored by default, like those on the game's exes.
    const DLL_VARIABLE: &str = "RETROFIT_SMRTX_DLL";

    #[test]
    #[ignore = "needs SM RTX's dxgi.dll: RETROFIT_SMRTX_DLL=<file>"]
    fn the_known_build_starts_activate_contents_where_both_its_calls_land() {
        let path =
            std::env::var_os(DLL_VARIABLE).expect("RETROFIT_SMRTX_DLL names SM RTX's dxgi.dll");
        let mapped = crate::game::stored_exe::map(&std::fs::read(path).expect("the dll reads"))
            .expect("the dll maps");
        let image = Image::over(&mapped);
        let build = known_build(&image).expect("a known build");
        for call in build.calls {
            assert_eq!(
                image.read_at::<u8>(call),
                Some(0xe8),
                "{call:#x} is a call rel32"
            );
            let rel = image.read_at::<i32>(call + 1).expect("its displacement");
            let lands = i64::from(call) + 5 + i64::from(rel);
            assert_eq!(lands, i64::from(build.activate), "{call:#x}");
        }
    }

    #[test]
    fn a_process_without_sm_rtx_has_it_absent() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let exe = std::env::current_exe().expect("the test binary's path");
        // SAFETY: the test binary has no SM RTX dxgi.dll beside it, so nothing is patched.
        let outcome = unsafe { install(&pinned, &exe, Vec::new) };
        assert!(matches!(outcome, Ok(Outcome::Absent)), "{outcome:?}");
    }
}
