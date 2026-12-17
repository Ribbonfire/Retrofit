use std::sync::Mutex as StdMutex;

use super::*;

const GAME_RADII: Radii = [1.0; LEVELS * SIZES];
const GAME_CELLS: Cells = [23, 47, 69, 93];
/// The last argument that makes the fake window simulate an exception thrown by the game's window.
const THROWS: u8 = 2;

// What the fake window saw at each call: the part, the huge radius and cell count in the tables, the centre and the
// last argument.
type Call = (usize, f32, i32, [f32; 2], u8);

static SEEN: StdMutex<Vec<Call>> = StdMutex::new(Vec::new());

unsafe extern "C-unwind" fn fake_window(part: *mut u8, _centre: *mut u8, x: f32, y: f32, now: u8) {
    let tables = &game().tables;
    // SAFETY: the stand-in tables `game` leaked, read while the detour holds the lock.
    let (radius, cells) = unsafe {
        (
            ptr::read_volatile((tables.radii + 4 * (LEVELS * SIZES - 1)) as *const f32).sqrt(),
            ptr::read_volatile((tables.cells + 4 * (LEVELS - 1)) as *const i32),
        )
    };
    SEEN.lock()
        .unwrap()
        .push((part as usize, radius, cells, [x, y], now));
    assert!(now != THROWS, "the window throws");
}

// GAME with the fake window and stand-ins for the exe's tables, which stay allocated for the process.
fn game() -> &'static Game {
    GAME.get_or_init(|| Game {
        window: fake_window,
        tables: Tables {
            radii: Box::leak(Box::new(GAME_RADII)).as_mut_ptr() as usize,
            cells: Box::leak(Box::new(GAME_CELLS)).as_mut_ptr() as usize,
        },
    })
}

fn call(part: usize) {
    call_with(part, 1);
}

fn call_with(part: usize, now: u8) {
    game();
    // SAFETY: the detour with GAME set to the fake window, which reads only the stand-in tables.
    unsafe { detour(part as *mut u8, ptr::null_mut(), 10.0, -20.0, now) };
}

fn rows() -> (Radii, Cells) {
    let tables = &game().tables;
    // SAFETY: the stand-in tables, read between calls.
    unsafe {
        (
            ptr::read(tables.radii as *const Radii),
            ptr::read(tables.cells as *const Cells),
        )
    }
}

fn set_cells(cells: Cells) {
    // SAFETY: the stand-in cells, written between calls.
    unsafe { ptr::write(game().tables.cells as *mut Cells, cells) };
}

const TOP: [f32; SIZES] = [78_400.0, 348_100.0, 1_562_500.0, 8_667_136.0];

// A single test, because the editor's part and GAME are process-wide.
#[test]
fn only_the_editors_part_reads_its_rows_and_the_rows_found_are_back_after_every_call() {
    const EDITOR: usize = 0x5000;
    const OTHER: usize = 0x6000;
    call(EDITOR);
    follow(EDITOR, Reach::at(4000, TOP));
    call(EDITOR);
    call(OTHER);
    follow(0, Reach::at(4000, TOP));
    call(EDITOR);
    follow(EDITOR, Reach::at(1000, TOP));
    call(EDITOR);

    let thrown = std::panic::catch_unwind(|| call_with(EDITOR, THROWS));
    assert!(thrown.is_err());
    assert_eq!(
        rows(),
        (GAME_RADII, GAME_CELLS),
        "the rows are back after a throw"
    );

    let changed = [7; LEVELS];
    set_cells(changed);
    call(EDITOR);
    assert_eq!(
        rows().1,
        changed,
        "the rows found are put back, not the start's"
    );
    set_cells(GAME_CELLS);

    forget();
    call(EDITOR);
    let seen = SEEN.lock().unwrap().clone();
    assert_eq!(
        seen.iter()
            .map(|&(part, radius, cells, ..)| (part, radius.round(), cells))
            .collect::<Vec<_>>(),
        [
            (EDITOR, 1.0, 93),
            (EDITOR, 4000.0, 126),
            (OTHER, 1.0, 93),
            (EDITOR, 1.0, 93),
            (EDITOR, 1000.0, 33),
            (EDITOR, 1000.0, 33),
            (EDITOR, 1000.0, 33),
            (EDITOR, 1.0, 93),
        ],
        "the window's view of the tables at each call"
    );
    assert!(
        seen.iter().all(|&(.., centre, _)| centre == [10.0, -20.0]),
        "the arguments pass through"
    );
    assert_eq!(rows(), (GAME_RADII, GAME_CELLS), "the game's rows are back");
}
