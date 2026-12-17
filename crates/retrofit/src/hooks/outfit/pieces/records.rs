//! The customization manager's item records: its lists of them, and ours made from one of the game's.

use std::ffi::{CStr, CString};
use std::mem;
use std::ptr;

use super::table::Piece;
use crate::game::build::{CATEGORY_LIST_SIZE, CATEGORY_LISTS, item};
use crate::hooks::msvc::MsvcString;

pub type GrowFn =
    unsafe extern "C-unwind" fn(list: *mut u8, at: *mut usize, value: *const usize) -> *mut usize;

/// A record as the loader fills it, aligned as the game's own are.
#[repr(C, align(16))]
pub struct Record(pub [u8; item::SIZE]);

/// The strings a piece's record points at.
pub struct Strings {
    name: CString,
    female: CString,
    /// `None` keeps the template's male rend.
    male: Option<CString>,
}

impl Strings {
    /// `piece`'s strings, unless one holds a NUL, which the game could not read.
    pub fn of(piece: &Piece) -> Option<Self> {
        Some(Self {
            name: CString::new(piece.name.as_str()).ok()?,
            female: CString::new(piece.female.as_str()).ok()?,
            male: (piece.male.as_deref()).map(CString::new).transpose().ok()?,
        })
    }
}

/// A piece's record, the strings it points at, and the uuid of the vanilla record it was copied from.
pub struct Planned {
    pub record: Record,
    pub template: [u8; 16],
    _strings: Strings,
}

/// `piece`'s record, copied from its template in the manager's lists, or `None` when the template is not there.
///
/// # Safety
/// `manager` is the filled customization manager, whose lists nothing changes meanwhile.
pub unsafe fn plan(manager: *mut u8, piece: &Piece) -> Option<Planned> {
    let strings = Strings::of(piece)?;
    // SAFETY: the caller's contract; each category's list is a live `vector<Item*>` of live records, and a record
    // starts with its uuid.
    unsafe {
        let template = find_template(category(manager, piece.category), piece.template.as_bytes())?;
        Some(Planned {
            record: record(template, piece, &strings),
            template: uuid(template),
            _strings: strings,
        })
    }
}

/// The manager's list for `category`: its begin, end and capacity words.
pub fn list(manager: *mut u8, category: usize) -> *mut u8 {
    manager.wrapping_add(CATEGORY_LISTS + category * CATEGORY_LIST_SIZE)
}

/// The records in `category`'s list.
///
/// # Safety
/// `manager` is a filled customization manager.
pub unsafe fn category<'a>(manager: *mut u8, category: usize) -> &'a [*const u8] {
    let words = list(manager, category).cast::<usize>();
    // SAFETY: the caller's contract: begin and end, aligned words of the manager's.
    let (begin, end) = unsafe { (*words, *words.add(1)) };
    let count = end.saturating_sub(begin) / mem::size_of::<usize>();
    if count == 0 {
        // An empty vector may hold null pointers, which no slice may start at.
        return &[];
    }
    // SAFETY: the caller's contract: begin and end bound the list's live elements.
    unsafe { std::slice::from_raw_parts(begin as *const *const u8, count) }
}

/// `entry`'s uuid.
///
/// # Safety
/// `entry` is a live record.
pub unsafe fn uuid(entry: *const u8) -> [u8; 16] {
    // SAFETY: the caller's contract; a record starts with its uuid.
    unsafe { *entry.add(item::UUID).cast::<[u8; 16]>() }
}

/// The record whose female rend path ends with `template`.
///
/// # Safety
/// Each of `entries` is a live record.
pub unsafe fn find_template(entries: &[*const u8], template: &[u8]) -> Option<*const u8> {
    entries.iter().copied().find(|&entry| {
        // SAFETY: the caller's contract; the female rend is a std::string at its offset.
        let path = unsafe { (*entry.add(item::FEMALE).cast::<MsvcString>()).bytes() };
        path.ends_with(template)
    })
}

/// `template` with `piece`'s uuid, no Steam item, its `strings`, no preview, and always unlocked, since a skin is
/// anyone's to pick.
///
/// # Safety
/// `template` is a live record; the copy shares the text of its strings and of `strings`, which only the game's copy
/// constructor reads, while both live.
unsafe fn record(template: *const u8, piece: &Piece, strings: &Strings) -> Record {
    let mut record = Record([0; item::SIZE]);
    // SAFETY: the caller's contract; a record is SIZE bytes.
    unsafe { ptr::copy_nonoverlapping(template, record.0.as_mut_ptr(), item::SIZE) };
    record.0[item::UUID..item::UUID + 16].copy_from_slice(&piece.uuid);
    record.0[item::STEAM_ITEM..item::STEAM_ITEM + 4].fill(0);
    put_string(&mut record, item::NAME, &strings.name);
    put_string(&mut record, item::FEMALE, &strings.female);
    if let Some(male) = &strings.male {
        put_string(&mut record, item::MALE, male);
    }
    put_string(&mut record, item::PREVIEW, c"");
    record.0[item::PREVIEW_RENDERABLE..item::PREVIEW_RENDERABLE + 16].fill(0);
    record.0[item::ALWAYS_UNLOCKED] = 1;
    record
}

/// A record to be filled in later (`bind`): `template` with `uuid` and `room` as both rend paths, so that the game's
/// copy keeps that much room for them.
///
/// # Safety
/// `template` is a live record; `room` is read by the game's copy constructor alone, and outlives it.
pub unsafe fn spare(template: *const u8, uuid: &[u8; 16], room: &CStr) -> Record {
    let mut record = Record([0; item::SIZE]);
    // SAFETY: the caller's contract; a record is SIZE bytes.
    unsafe { ptr::copy_nonoverlapping(template, record.0.as_mut_ptr(), item::SIZE) };
    record.0[item::UUID..item::UUID + 16].copy_from_slice(uuid);
    record.0[item::STEAM_ITEM..item::STEAM_ITEM + 4].fill(0);
    put_string(&mut record, item::NAME, c"");
    put_string(&mut record, item::FEMALE, room);
    put_string(&mut record, item::MALE, room);
    put_string(&mut record, item::PREVIEW, c"");
    record.0[item::PREVIEW_RENDERABLE..item::PREVIEW_RENDERABLE + 16].fill(0);
    record.0[item::ALWAYS_UNLOCKED] = 1;
    record
}

/// Turns the spare record at `entry` into one like `template`, with the rends `female` and `male` (the template's own
/// where `None`). Returns false when a path does not fit.
///
/// # Safety
/// `entry` is the game's copy of a `spare`, which no other thread reads yet; `template` is another live record.
pub unsafe fn bind(
    entry: *mut u8,
    template: *const u8,
    female: Option<&str>,
    male: Option<&str>,
) -> bool {
    for (at, path) in [(item::FEMALE, female), (item::MALE, male)] {
        // SAFETY: the caller's contract; both records hold a std::string there, and the spare's has room of its own.
        let written = unsafe {
            let own = (*template.add(at).cast::<MsvcString>()).bytes();
            (*entry.add(at).cast::<MsvcString>()).rewrite(path.map_or(own, str::as_bytes))
        };
        if !written {
            return false;
        }
    }
    for (at, size) in [
        (item::CATEGORY, 4),
        (item::VALUES, item::SIZE - item::VALUES),
    ] {
        // SAFETY: the caller's contract; plain values inside both records.
        unsafe { ptr::copy_nonoverlapping(template.add(at), entry.add(at), size) };
    }
    // SAFETY: as above.
    unsafe { entry.add(item::ALWAYS_UNLOCKED).write(1) };
    true
}

/// A std::string over `text` at `at` in `record`; `text` outlives every read of it.
pub fn put_string(record: &mut Record, at: usize, text: &CStr) {
    let string = MsvcString::over(text);
    // SAFETY: a std::string is `size_of::<MsvcString>()` bytes at `at`, inside the record.
    unsafe {
        ptr::copy_nonoverlapping(
            (&raw const string).cast::<u8>(),
            record.0.as_mut_ptr().add(at),
            mem::size_of::<MsvcString>(),
        );
    }
}

/// Appends `entry` to the `vector<Item*>` at `list`: a plain store while there is room, the game's growth when full.
///
/// # Safety
/// `list` is a live vector of the game's; `grow` is the game's `_Emplace_reallocate` for it.
pub unsafe fn push(list: *mut u8, entry: usize, grow: GrowFn) {
    let words = list.cast::<usize>();
    // SAFETY: the caller's contract: begin, end and capacity, one after another.
    unsafe {
        let end = *words.add(1) as *mut usize;
        if end as usize == *words.add(2) {
            grow(list, end, &entry);
        } else {
            *end = entry;
            *words.add(1) = end.add(1) as usize;
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::hooks::outfit::pieces::fixture::PIECES;
    use crate::hooks::outfit::pieces::table::tests::santa;

    /// A record of the game's as the loader leaves it: `fill` in every byte but its female rend.
    pub fn game_record(female: &'static CStr, fill: u8) -> Record {
        let mut record = Record([fill; item::SIZE]);
        put_string(&mut record, item::FEMALE, female);
        record
    }

    /// The Santa hat's template: the end of the golf hat's female rend.
    fn golf_hat() -> &'static [u8] {
        PIECES[0].template.as_bytes()
    }

    fn string_at(record: &Record, at: usize) -> Vec<u8> {
        // SAFETY: every string in a record made here is over text still alive.
        unsafe { (*record.0.as_ptr().add(at).cast::<MsvcString>()).bytes() }.to_vec()
    }

    #[test]
    fn the_template_is_found_by_the_end_of_its_female_rend() {
        let golf = game_record(
            c"$GAME_DATA/Character/Char_Female/Outfit/char_female_outfit_golf_hat.rend",
            1,
        );
        let other = game_record(c"$GAME_DATA/Character/char_female_outfit_cap.rend", 2);
        let short = game_record(c"golf_hat.rend", 3);
        let entries = [other.0.as_ptr(), short.0.as_ptr(), golf.0.as_ptr()];
        // SAFETY: each entry is a live record made above.
        let found = unsafe { find_template(&entries, golf_hat()) };
        assert_eq!(found, Some(golf.0.as_ptr()));
        // SAFETY: as above.
        let without_golf = unsafe { find_template(&entries[..2], golf_hat()) };
        assert_eq!(without_golf, None);
        // SAFETY: no entries are read.
        assert_eq!(unsafe { find_template(&[], golf_hat()) }, None);
    }

    #[test]
    fn a_record_is_its_template_with_our_uuid_name_rends_and_no_preview() {
        let template = game_record(c"$GAME_DATA/char_female_body_gloves.rend", 0x5a);
        for male in [None, Some("$CONTENT_x/santa_gloves_male.rend")] {
            let mut piece = santa().pieces[3].clone();
            piece.male = male.map(str::to_owned);
            let strings = Strings::of(&piece).expect("no NUL");
            // SAFETY: the template is a live record made above.
            let made = unsafe { record(template.0.as_ptr(), &piece, &strings) };
            assert_eq!(made.0[..16], piece.uuid);
            assert_eq!(made.0[item::STEAM_ITEM..item::STEAM_ITEM + 4], [0; 4]);
            assert_eq!(string_at(&made, item::NAME), b"Santa gloves");
            assert_eq!(string_at(&made, item::FEMALE), piece.female.as_bytes());
            assert_eq!(string_at(&made, item::PREVIEW), b"");
            assert_eq!(
                made.0[item::PREVIEW_RENDERABLE..item::PREVIEW_RENDERABLE + 16],
                [0; 16]
            );
            assert_eq!(made.0[item::ALWAYS_UNLOCKED], 1);
            if let Some(male) = male {
                assert_eq!(string_at(&made, item::MALE), male.as_bytes());
            }
            // Everything else stays the template's: the male rend without ours, the category, the flags.
            let male_len = if male.is_some() { 32 } else { 0 };
            let ours = [
                item::MALE..item::MALE + male_len,
                item::UUID..item::UUID + 16,
                item::STEAM_ITEM..item::STEAM_ITEM + 4,
                item::NAME..item::NAME + 32,
                item::FEMALE..item::FEMALE + 32,
                item::PREVIEW..item::PREVIEW + 32,
                item::PREVIEW_RENDERABLE..item::PREVIEW_RENDERABLE + 16,
                item::ALWAYS_UNLOCKED..item::ALWAYS_UNLOCKED + 1,
            ];
            for at in (0..item::SIZE).filter(|at| !ours.iter().any(|range| range.contains(at))) {
                assert_eq!(made.0[at], template.0[at], "byte {at:#x}");
            }
        }
    }

    #[test]
    fn a_text_with_a_nul_makes_no_record() {
        let mut piece = santa().pieces[0].clone();
        assert!(Strings::of(&piece).is_some());
        piece.name = "Ha\0t".to_owned();
        assert!(Strings::of(&piece).is_none());
    }

    thread_local! {
        static GROWN: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
    }

    unsafe extern "C-unwind" fn fake_grow(
        list: *mut u8,
        at: *mut usize,
        value: *const usize,
    ) -> *mut usize {
        // SAFETY: `push` passes its own entry.
        GROWN.set(Some((list as usize, at as usize, unsafe { *value })));
        at
    }

    #[test]
    fn an_entry_is_stored_while_the_list_has_room_and_grown_by_the_game_when_full() {
        let mut storage = [0_usize; 3];
        let begin = storage.as_mut_ptr() as usize;
        // Begin, end and capacity: two of three used.
        let mut words = [begin, begin + 16, begin + 24];
        let list = words.as_mut_ptr().cast::<u8>();
        GROWN.set(None);
        // SAFETY: the list's words bound `storage`.
        unsafe { push(list, 0xabc, fake_grow) };
        assert_eq!(storage[2], 0xabc);
        assert_eq!(words[1], begin + 24);
        assert_eq!(GROWN.get(), None);
        // SAFETY: full now: only the fake growth is called.
        unsafe { push(list, 0xdef, fake_grow) };
        assert_eq!(GROWN.get(), Some((list as usize, begin + 24, 0xdef)));
        assert_eq!(words[1], begin + 24);
    }

    #[test]
    fn a_category_is_read_from_the_managers_lists_and_a_piece_planned_from_its_template() {
        let first = game_record(c"a.rend", 0);
        let second = game_record(c"char_female_body_gloves.rend", 7);
        let mut entries = [first.0.as_ptr(), second.0.as_ptr()];
        let begin = entries.as_mut_ptr() as usize;
        // In words, as the game's manager is aligned; every list but the Gloves' is empty, with null pointers.
        let word = mem::size_of::<usize>();
        let mut manager = vec![0_usize; (CATEGORY_LISTS + 9 * CATEGORY_LIST_SIZE) / word];
        let at = (CATEGORY_LISTS + 4 * CATEGORY_LIST_SIZE) / word;
        manager[at..at + 3].copy_from_slice(&[begin, begin + 2 * word, begin + 2 * word]);
        let base = manager.as_mut_ptr().cast::<u8>();
        // SAFETY: category 4's words bound `entries`; every other category is empty.
        let (gloves, hats) = unsafe { (category(base, 4), category(base, 7)) };
        assert_eq!(gloves, entries);
        assert!(hats.is_empty());
        let table = santa();
        // SAFETY: as above.
        let (planned, none) =
            unsafe { (plan(base, &table.pieces[3]), plan(base, &table.pieces[0])) };
        let planned = planned.expect("the gloves' template is listed");
        assert_eq!(planned.template, [7; 16]);
        assert_eq!(string_at(&planned.record, item::NAME), b"Santa gloves");
        assert!(none.is_none(), "no hat is listed");
    }
}
