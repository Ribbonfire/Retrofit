use std::ptr;

use super::*;

const SQUARE: Square = Square { x: 3, y: -2 };

/// A grid with one square, and what the stand-ins for the game's functions record.
#[repr(C)]
struct World {
    grid: Grid,
    _between: [u8; CHANGED - size_of::<Grid>()],
    changed: u32,
    by_game: u32,
    node: *mut Node,
    list: Vec<Entry>,
}

fn entry(kind: u8, id: u32) -> Entry {
    u64::from(kind) | u64::from(id) << 32
}

unsafe extern "C-unwind" fn hash(square: *const Square, size: usize) -> u64 {
    assert_eq!(size, 8);
    // SAFETY: the test's square.
    unsafe { (*square).x as u64 }
}

unsafe extern "C-unwind" fn find(
    squares: *mut Squares,
    square: *const Square,
    hash: u64,
) -> *mut Node {
    // SAFETY: the map is the one in a `World`, at its offset in the grid.
    unsafe {
        assert_eq!(hash, (*square).x as u64);
        let world = squares
            .byte_sub(mem::offset_of!(Grid, squares))
            .cast::<World>();
        let node = (*world).node;
        if (*node).square == *square {
            node
        } else {
            (*squares).end
        }
    }
}

unsafe extern "C-unwind" fn push(parts: *mut Parts, part: *const Entry, world: *const c_void) {
    // SAFETY: the tests pass their world as the box.
    unsafe {
        let list = &mut (*world.cast_mut().cast::<World>()).list;
        list.push(*part);
        *parts = ends(list);
    }
}

unsafe extern "C-unwind" fn mark(
    changed: *mut c_void,
    marked: *mut Marked,
    square: *const Square,
) -> *mut Marked {
    // SAFETY: the counter in the world, which lies where the grid has its set.
    unsafe {
        assert_eq!(*square, SQUARE);
        *changed.cast::<u32>() += 1;
    }
    marked
}

/// The game's function, comparing one entry at a time.
unsafe extern "C-unwind" fn add(
    grid: *mut Grid,
    square: *const Square,
    part: *const Entry,
    bounds: *const c_void,
) {
    // SAFETY: as in the functions above.
    unsafe {
        let world = grid.cast::<World>();
        (*world).by_game += 1;
        let node = (*world).node;
        if (*node).square == *square && !one_by_one(&(*world).list, *part) {
            push(&raw mut (*node).parts, part, bounds);
            (*world).changed += 1;
        }
    }
}

/// A faulty game that puts a part at the front of the list, even one that is already there.
unsafe extern "C-unwind" fn add_first(
    grid: *mut Grid,
    _: *const Square,
    part: *const Entry,
    _: *const c_void,
) {
    // SAFETY: as in the functions above.
    unsafe {
        let world = grid.cast::<World>();
        let list = &mut (*world).list;
        list.insert(0, *part);
        (*(*world).node).parts = ends(list);
    }
}

const GAME: Game = Game {
    add,
    hash,
    find,
    push,
    mark,
};

fn ends(list: &[Entry]) -> Parts {
    let ends = list.as_ptr_range();
    Parts {
        first: ends.start,
        last: ends.end,
    }
}

fn one_by_one(entries: &[Entry], part: Entry) -> bool {
    entries
        .iter()
        .any(|entry| *entry as u8 == part as u8 && entry >> 32 == part >> 32)
}

/// Adds a part and returns the list, how many times the square was marked and the game's function ran, and the counters
/// (searches, entries, equal, differed).
fn enter_in(
    list: &[Entry],
    square: Square,
    part: Entry,
    mode: LeverMode,
) -> (Vec<Entry>, [u32; 2], [u64; 4]) {
    enter_by(&GAME, list, square, part, mode)
}

fn enter_by(
    game: &Game,
    list: &[Entry],
    square: Square,
    part: Entry,
    mode: LeverMode,
) -> (Vec<Entry>, [u32; 2], [u64; 4]) {
    let list = list.to_vec();
    let mut node = Node {
        links: [ptr::null_mut(); 2],
        square: SQUARE,
        parts: ends(&list),
    };
    let mut end = Node {
        links: [ptr::null_mut(); 2],
        square: SQUARE,
        parts: ends(&[]),
    };
    let mut world = World {
        grid: Grid {
            _table: 0,
            squares: Squares {
                max_load: 1.0,
                _padding: 0,
                end: &raw mut end,
            },
        },
        _between: [0; CHANGED - size_of::<Grid>()],
        changed: 0,
        by_game: 0,
        node: &raw mut node,
        list,
    };
    let counters = CellSearchCounters::new();
    let world_at = &raw mut world;
    // SAFETY: a test world that lives on this frame, and functions that expect one.
    unsafe {
        enter(
            game,
            mode,
            &counters,
            (world_at.cast(), &square, &part, world_at.cast()),
        );
    }
    let counted = [
        &counters.searches,
        &counters.entries,
        &counters.equal,
        &counters.differed,
    ]
    .map(|counter| counter.get());
    (world.list, [world.changed, world.by_game], counted)
}

#[test]
fn the_search_finds_what_one_look_after_another_finds() {
    let list: Vec<Entry> = (0..23).map(|id| entry((id % 3) as u8, id / 2)).collect();
    for len in 0..=list.len() {
        for kind in 0..4 {
            for id in 0..13 {
                let part = entry(kind, id);
                assert_eq!(
                    holds(&list[..len], part),
                    one_by_one(&list[..len], part),
                    "{len} entries, kind {kind}, id {id}"
                );
            }
        }
    }
}

#[test]
fn the_padding_of_an_entry_does_not_count_and_halves_of_two_entries_are_no_part() {
    let padding = 0x00ab_cd00;
    for at in 0..5 {
        let mut list = [entry(1, 100); 5];
        list[at] = entry(2, 7) | padding;
        assert!(holds(&list, entry(2, 7)));
        assert!(holds(&list, entry(2, 7) | 0x0011_0000));
        assert!(!holds(&list, entry(2, 100)));
        assert!(!holds(&list, entry(1, 7)));
    }
}

#[test]
fn a_part_that_is_not_there_is_entered_once_and_its_square_marked() {
    let list = [
        entry(1, 1),
        entry(1, 2),
        entry(1, 3),
        entry(1, 4),
        entry(1, 5),
    ];
    let (after, noted, counted) = enter_in(&list, SQUARE, entry(1, 6), LeverMode::On);
    assert_eq!(after, [&list[..], &[entry(1, 6)]].concat());
    assert_eq!((noted, counted), ([1, 0], [1, 5, 0, 0]));

    let (after, noted, counted) = enter_in(&list, SQUARE, entry(1, 3), LeverMode::On);
    assert_eq!(after, list);
    assert_eq!((noted, counted), ([0, 0], [1, 5, 0, 0]));

    let (after, noted, _) = enter_in(&[], SQUARE, entry(1, 3), LeverMode::On);
    assert_eq!((after, noted), (vec![entry(1, 3)], [1, 0]));
}

#[test]
fn a_square_with_no_list_and_the_lever_off_are_left_to_the_game() {
    let elsewhere = Square { x: 9, y: 9 };
    let list = [entry(1, 1)];
    let (_, noted, counted) = enter_in(&list, elsewhere, entry(1, 6), LeverMode::On);
    assert_eq!((noted, counted), ([0, 1], [0; 4]));
    let (after, noted, counted) = enter_in(&list, SQUARE, entry(1, 6), LeverMode::Off);
    assert_eq!((after.len(), noted, counted), (2, [1, 1], [0; 4]));
}

#[test]
fn check_mode_lets_the_game_enter_the_part_and_compares() {
    let list = [entry(1, 1), entry(1, 2)];
    for (part, len) in [(entry(1, 6), 3), (entry(1, 2), 2)] {
        let (after, noted, counted) = enter_in(&list, SQUARE, part, LeverMode::Check);
        assert_eq!((after.len(), noted[1], counted), (len, 1, [1, 2, 1, 0]));
    }
}

#[test]
fn check_mode_counts_a_part_entered_elsewhere_or_twice() {
    let game = Game {
        add: add_first,
        ..GAME
    };
    let list = [entry(1, 1), entry(1, 2)];
    for part in [entry(1, 6), entry(1, 2)] {
        let (after, _, counted) = enter_by(&game, &list, SQUARE, part, LeverMode::Check);
        assert_eq!((after.len(), counted), (3, [1, 2, 0, 1]));
    }
}
