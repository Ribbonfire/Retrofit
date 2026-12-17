//! Spare records for skins brought in while a world runs (`seen`). The game's logic and its drawing read the item map
//! and the category lists on threads of their own, so nothing can be added to them after startup. The loader therefore
//! puts `SPARES` records into the map (and into no list, so the menu has no tile for them), and a skin brought in later
//! is written into some of them before anything names their uuids. Until then a spare is a copy of a vanilla item. The
//! uuids are random at each start, so no other player and no saved file can name one; only the table can.

use std::collections::hash_map::RandomState;
use std::ffi::CString;
use std::hash::{BuildHasher, Hasher};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::records::{self, Record};
use super::slots::SLOTS;
use super::table::{Piece, Templates};

/// The most pieces that skins brought in later may have in total.
pub const SPARES: usize = 512;
/// How many characters each rend path of a spare has room for.
const ROOM: usize = 300;

static SPARE: Mutex<Vec<Spare>> = Mutex::new(Vec::new());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Spare {
    uuid: [u8; 16],
    /// The record's address in the game's map.
    entry: usize,
}

fn spares() -> MutexGuard<'static, Vec<Spare>> {
    SPARE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts the spare records into `manager`'s map through `insert`, which returns a record's address there. Returns how
/// many went in.
///
/// # Safety
/// `manager` is the filled customization manager, used only on this thread; `insert` copies the record.
pub unsafe fn fill(manager: *mut u8, insert: impl FnMut(&Record) -> Option<usize>) -> usize {
    // SAFETY: the caller's contract.
    let made = unsafe { make(manager, insert) };
    let count = made.len();
    *spares() = made;
    count
}

/// Writes `pieces` into spare records, each piece taking its record's uuid. Returns each piece's template, `None` for
/// a piece whose template the game does not have. Fails without taking any spare when too few are left.
///
/// # Safety
/// `manager` is the customization manager `fill` had, whose lists no longer change.
pub unsafe fn bind(manager: *mut u8, pieces: &mut [Piece]) -> Result<Templates, String> {
    // SAFETY: the caller's contract.
    unsafe { take(&mut spares(), manager, pieces) }
}

// # Safety
// As `fill`.
unsafe fn make(manager: *mut u8, mut insert: impl FnMut(&Record) -> Option<usize>) -> Vec<Spare> {
    // SAFETY: the caller's contract.
    let first = (0..SLOTS).find_map(|slot| unsafe { records::category(manager, slot) }.first());
    let (Some(&template), Ok(room)) = (first, CString::new([b' '; ROOM])) else {
        return Vec::new();
    };
    let mut made = Vec::with_capacity(SPARES);
    for _ in 0..SPARES {
        let uuid = random_uuid();
        // SAFETY: a live record of the manager's; `room` outlives the insert.
        let record = unsafe { records::spare(template, &uuid, &room) };
        // SAFETY: the record just put in, which nothing names yet.
        let entry = insert(&record)
            .filter(|&entry| unsafe { records::bind(entry as *mut u8, template, None, None) });
        made.extend(entry.map(|entry| Spare { uuid, entry }));
    }
    made
}

// # Safety
// As `bind`; `spares` are records `make` put into the manager's map.
unsafe fn take(
    spares: &mut Vec<Spare>,
    manager: *mut u8,
    pieces: &mut [Piece],
) -> Result<Templates, String> {
    let left = spares.len();
    if pieces.len() > left {
        return Err(format!(
            "it has {} pieces, and the game has room for {left} more this time",
            pieces.len()
        ));
    }
    let mut templates = Vec::with_capacity(pieces.len());
    for piece in pieces {
        // SAFETY: the caller's contract: a category's list of live records.
        let template = unsafe {
            let listed = records::category(manager, piece.category);
            records::find_template(listed, piece.template.as_bytes())
        };
        let Some((template, spare)) = template.and_then(|at| Some((at, spares.pop()?))) else {
            templates.push(None);
            continue;
        };
        piece.uuid = spare.uuid;
        // SAFETY: a spare no table has named yet; the template is a live record, which starts with its uuid.
        templates.push(unsafe {
            records::bind(
                spare.entry as *mut u8,
                template,
                Some(&piece.female),
                piece.male.as_deref(),
            )
            .then(|| records::uuid(template))
        });
    }
    Ok(templates)
}

// 16 random bytes: each `RandomState` hashes with keys seeded from the system's random source.
fn random_uuid() -> [u8; 16] {
    let half = || RandomState::new().build_hasher().finish().to_le_bytes();
    let mut uuid = [0; 16];
    uuid[..8].copy_from_slice(&half());
    uuid[8..].copy_from_slice(&half());
    uuid
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use super::*;
    use crate::game::build::{CATEGORY_LIST_SIZE, CATEGORY_LISTS, item};
    use crate::hooks::msvc::MsvcString;
    use crate::hooks::outfit::pieces::records::tests::game_record;
    use crate::hooks::outfit::pieces::table::tests::skin_piece;

    const JACKET: usize = 3;
    const FEMALE: &CStr = c"$GAME_DATA/Character/char_female_body_jacket.rend";
    const MALE: &CStr = c"$GAME_DATA/Character/char_male_body_jacket.rend";

    /// A manager with one jacket, and the spares in a map of the test's own.
    struct Game {
        words: Vec<usize>,
        _list: Box<[*const u8; 1]>,
        jacket: Box<Record>,
        _map: Vec<(Record, [Vec<u8>; 2])>,
        spares: Vec<Spare>,
    }

    impl Game {
        fn new() -> Self {
            let mut jacket = Box::new(game_record(FEMALE, 0x77));
            records::put_string(&mut jacket, item::MALE, MALE);
            jacket.0[item::CATEGORY..][..4].copy_from_slice(&3_u32.to_le_bytes());
            let list = Box::new([jacket.0.as_ptr()]);
            let mut words = vec![0; (CATEGORY_LISTS + SLOTS * CATEGORY_LIST_SIZE) / 8];
            let at = (CATEGORY_LISTS + JACKET * CATEGORY_LIST_SIZE) / 8;
            words[at] = list.as_ptr() as usize;
            words[at + 1] = words[at] + 8;
            words[at + 2] = words[at + 1];
            // Never grown past its room, so no record in it moves.
            let mut map = Vec::with_capacity(SPARES);
            // SAFETY: a manager laid out as the game's, its one list live.
            let spares = unsafe {
                make(words.as_mut_ptr().cast(), |record| {
                    map.push(copied(record));
                    (map.last_mut()).map(|(kept, _)| kept.0.as_mut_ptr() as usize)
                })
            };
            Self {
                words,
                _list: list,
                jacket,
                _map: map,
                spares,
            }
        }

        fn take(&mut self, pieces: &mut [Piece]) -> Result<Templates, String> {
            // SAFETY: as in `new`; the spares are in the map kept here.
            unsafe { take(&mut self.spares, self.words.as_mut_ptr().cast(), pieces) }
        }
    }

    /// What the game's copy constructor makes of `record`'s paths: text of its own, as long as the copied text.
    fn copied(record: &Record) -> (Record, [Vec<u8>; 2]) {
        let text = |at| {
            let mut text = string(record.0.as_ptr() as usize, at).into_bytes();
            text.push(0);
            text
        };
        let (mut kept, mut texts) = (Record(record.0), [text(item::FEMALE), text(item::MALE)]);
        for (at, text) in [item::FEMALE, item::MALE].into_iter().zip(&mut texts) {
            kept.0[at..][..8].copy_from_slice(&(text.as_mut_ptr() as u64).to_le_bytes());
        }
        (kept, texts)
    }

    fn string(entry: usize, at: usize) -> String {
        // SAFETY: a record of the test's, whose strings are alive.
        let bytes = unsafe { (*((entry + at) as *const MsvcString)).bytes() };
        String::from_utf8(bytes.to_vec()).expect("text")
    }

    #[test]
    fn a_spare_is_a_vanilla_item_under_a_uuid_nobody_can_guess() {
        let game = Game::new();
        assert_eq!(game.spares.len(), SPARES);
        for spare in &game.spares {
            assert_eq!(
                string(spare.entry, item::FEMALE).as_bytes(),
                FEMALE.to_bytes()
            );
            assert_eq!(string(spare.entry, item::MALE).as_bytes(), MALE.to_bytes());
            assert_eq!(string(spare.entry, item::NAME), "");
        }
        let mut uuids: Vec<_> = game.spares.iter().map(|spare| spare.uuid).collect();
        uuids.sort_unstable();
        uuids.dedup();
        assert_eq!(uuids.len(), SPARES);
        assert_ne!(Game::new().spares[0].uuid, game.spares[0].uuid);
    }

    #[test]
    fn a_manager_with_no_item_gets_no_spares() {
        let mut words = vec![0_usize; (CATEGORY_LISTS + SLOTS * CATEGORY_LIST_SIZE) / 8];
        // SAFETY: a manager laid out as the game's, its lists empty.
        let made = unsafe { make(words.as_mut_ptr().cast(), |_| panic!("nothing to put in")) };
        assert!(made.is_empty());
    }

    #[test]
    fn a_piece_takes_a_spares_uuid_and_its_template_s_values_with_its_own_rends() {
        let mut game = Game::new();
        let last = game.spares[SPARES - 1];
        // SAFETY: the spare's record, in the map kept here; its preview's rotation, changed to check that it is copied.
        unsafe { *((last.entry + item::VALUES) as *mut u8) = 0 };
        let mut pieces = [
            skin_piece(1, JACKET, "Coat", 42, 0),
            Piece {
                male: Some("$CONTENT_rends/male.rend".to_owned()),
                ..skin_piece(2, JACKET, "Vest", 42, 1)
            },
        ];
        let templates = game.take(&mut pieces).expect("room for both");
        assert_eq!(templates, [Some([0x77; 16]); 2]);
        assert_eq!(game.spares.len(), SPARES - 2);
        assert_eq!(pieces[0].uuid, last.uuid);
        assert_ne!(pieces[1].uuid, last.uuid);
        assert_eq!(string(last.entry, item::FEMALE), "$CONTENT_rends/Coat.rend");
        assert_eq!(
            string(last.entry, item::MALE).as_bytes(),
            MALE.to_bytes(),
            "a man wears the template"
        );
        // SAFETY: as above; a record's plain values.
        let bytes = unsafe { std::slice::from_raw_parts(last.entry as *const u8, item::SIZE) };
        assert_eq!(bytes[item::CATEGORY..][..4], 3_u32.to_le_bytes());
        assert_eq!(bytes[item::VALUES], 0x77);
        assert_eq!(bytes[item::ALWAYS_UNLOCKED], 1);
        assert_eq!(
            game.jacket.0[item::ALWAYS_UNLOCKED],
            0x77,
            "the template stays"
        );
    }

    #[test]
    fn a_piece_without_a_template_or_room_for_its_path_is_left_out_alone() {
        let mut game = Game::new();
        let mut pieces = [
            Piece {
                template: "no_such.rend".to_owned(),
                ..skin_piece(1, JACKET, "Coat", 42, 0)
            },
            skin_piece(2, JACKET, &"x".repeat(ROOM), 42, 1),
            skin_piece(3, JACKET, "Vest", 42, 2),
        ];
        let templates = game.take(&mut pieces).expect("room");
        assert_eq!(templates, [None, None, Some([0x77; 16])]);
    }

    #[test]
    fn a_skin_with_more_pieces_than_spares_left_takes_none() {
        let mut game = Game::new();
        game.spares.truncate(1);
        let mut pieces = [
            skin_piece(1, JACKET, "Coat", 42, 0),
            skin_piece(2, JACKET, "Vest", 42, 1),
        ];
        assert_eq!(
            game.take(&mut pieces),
            Err("it has 2 pieces, and the game has room for 1 more this time".to_owned())
        );
        assert_eq!(game.spares.len(), 1);
    }
}
