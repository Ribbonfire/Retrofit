//! The pieces' names in the character menu. The grid labels an item with its title from the game's customization
//! descriptions (`CustomizationDescriptions.json`), a `std::map<uuid, {title, description}>` the game fills at startup
//! and again on a reload. It never uses the name in the item's record, so a piece without a title has an empty label.
//!
//! The four calls of the descriptions' load (`build::PieceNameSites`: two in the constructor, two in the reload) are
//! retargeted. After the game's load, every piece's title goes into the map through the game's own insert-or-find,
//! string copy and move assignment, so its text is allocated and freed by the game's heap. A title is the piece's name
//! in the game's language at the time of the load (`crate::language`), or its English name when the skin has none in
//! that language. A piece seen only on another player has no tile and needs no title.

use std::ffi::{CStr, CString};
use std::mem::{self, MaybeUninit};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::table::{self, Table};
use crate::game::build::PieceNameSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::MsvcString;
use crate::module::Pinned;
use crate::patch::call;
use crate::{kill_switch, language, log};

type LoadFn = unsafe extern "C-unwind" fn(descriptions: *mut u8, path: *const MsvcString);
/// `map::try_emplace(map, pair<iterator, bool>* out, const uuid* key)`: finds the node of `key`, or adds one with empty
/// strings; returns `out`, whose first word is the node.
type InsertFn = unsafe extern "C-unwind" fn(
    map: *mut u8,
    out: *mut [usize; 2],
    key: *const [u8; 16],
) -> *mut [usize; 2];
type CopyFn =
    unsafe extern "C-unwind" fn(to: *mut MsvcString, from: *const MsvcString) -> *mut MsvcString;
type AssignFn =
    unsafe extern "C-unwind" fn(to: *mut MsvcString, from: *mut MsvcString) -> *mut MsvcString;
type DestroyFn = unsafe extern "C-unwind" fn(string: *mut MsvcString);

/// The offset of a node's title, past the tree's links and colour (0x20) and the uuid key.
const NODE_TITLE: usize = 0x30;

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Whether the first load's titles have been logged.
static SAID: AtomicBool = AtomicBool::new(false);

struct Hook {
    load: LoadFn,
    insert: InsertFn,
    copy: CopyFn,
    assign: AssignFn,
    destroy: DestroyFn,
}

/// The uuid and title in `language` of each piece with a tile, in the table's order.
fn titles(table: &Table, language: Option<&str>) -> Vec<([u8; 16], CString)> {
    (table.pieces.iter())
        .filter(|piece| !piece.seen)
        .filter_map(|piece| {
            let name = (piece.names.iter())
                .find(|(folder, _)| Some(folder.as_str()) == language)
                .map_or(&piece.name, |(_, name)| name);
            // MyGUI reads a lone '#' as the start of a colour or a tag.
            Some((piece.uuid, CString::new(name.replace('#', "##")).ok()?))
        })
        .collect()
}

/// Retargets the descriptions' four loads to the detour that titles the process' pieces (`table::get`); `_pinned`
/// keeps the detour loaded for good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs those calls yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PieceNameSites,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let load = address(sites.load.rva)?;
    let calls = (sites.load_calls.iter())
        .map(|site| address(site.rva).map(|at| at as *mut u8))
        .collect::<Result<Vec<_>, _>>()?;
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let hook = unsafe {
        Hook {
            load: mem::transmute::<usize, LoadFn>(load),
            insert: mem::transmute::<usize, InsertFn>(address(sites.insert.rva)?),
            copy: mem::transmute::<usize, CopyFn>(address(sites.copy.rva)?),
            assign: mem::transmute::<usize, AssignFn>(address(sites.assign.rva)?),
            destroy: mem::transmute::<usize, DestroyFn>(address(sites.destroy.rva)?),
        }
    };
    HOOK.set(hook).map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: LoadFn = load_detour;
    // SAFETY: verified calls in the exe's code, which stays loaded; no thread runs them yet (the caller's contract);
    // the detour takes the load's arguments and passes them on.
    unsafe { call::retarget_all(&calls, load, detour as usize) }
        .map_err(InstallError::at("the descriptions' loads"))
}

// # Safety
// Called from one of the load's call sites, with its arguments: the descriptions and the file's path.
unsafe extern "C-unwind" fn load_detour(descriptions: *mut u8, path: *const MsvcString) {
    // The detour is reached only through calls retargeted after HOOK was set.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own call, passed through with its own arguments.
    unsafe { (hook.load)(descriptions, path) };
    let Some(pieces) = table::get().filter(|_| !kill_switch::tripped()) else {
        return;
    };
    let titles = titles(&pieces.table, language::saved().as_deref());
    for (uuid, title) in &titles {
        // SAFETY: the descriptions the game just loaded, on its thread.
        unsafe { hook.title(descriptions, uuid, title) };
    }
    if !SAID.swap(true, Ordering::SeqCst) {
        log::line(&format!(
            "outfit names: {} pieces titled in the character menu",
            titles.len()
        ));
    }
}

impl Hook {
    // Sets the title of `uuid`'s node to a game-heap copy of `title`.
    //
    // # Safety
    // `descriptions` is the game's live descriptions map, on the thread that owns it.
    unsafe fn title(&self, descriptions: *mut u8, uuid: &[u8; 16], title: &CStr) {
        let mut out = [0usize; 2];
        // SAFETY: the caller's contract; the insert's own arguments, with the key copied into its node.
        let node = unsafe { (*(self.insert)(descriptions, &mut out, uuid))[0] } as *mut u8;
        let ours = MsvcString::over(title);
        let mut copy = MaybeUninit::<MsvcString>::uninit();
        // SAFETY: the copy constructor fills the uninitialised string from ours, whose text outlives the call; the
        // move assignment frees the node's old title and takes the copy's text, leaving the copy empty for its
        // destructor, as the game's load does with its own.
        unsafe {
            (self.copy)(copy.as_mut_ptr(), &ours);
            (self.assign)(node.add(NODE_TITLE).cast(), copy.as_mut_ptr());
            (self.destroy)(copy.as_mut_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::outfit::pieces::table::tests::with_skin;

    #[test]
    fn each_piece_with_a_tile_is_titled_by_its_name_in_the_tables_order() {
        let mut table = with_skin();
        table.pieces[6].seen = true;
        let titles = titles(&table, None);
        assert_eq!(titles.len(), table.pieces.len() - 1);
        assert_eq!(titles[0], (table.pieces[0].uuid, c"Santa hat".to_owned()));
        assert_eq!(titles[6], ([0xe2; 16], c"Cap".to_owned()));
    }

    #[test]
    fn a_title_is_in_the_games_language_where_the_skin_has_it_and_shows_a_hash_as_written() {
        let mut table = with_skin();
        table.pieces[7].names = vec![("German".to_owned(), "Kappe #1".to_owned())];
        let cap = |language| titles(&table, language)[7].1.clone();
        assert_eq!(cap(Some("German")), c"Kappe ##1".to_owned());
        assert_eq!(cap(Some("French")), c"Cap".to_owned());
        assert_eq!(cap(None), c"Cap".to_owned());
    }
}
