use std::sync::atomic::{AtomicUsize, Ordering};

use super::{NextFn, PLAY_STATE_NEXT, RETURN_TO, at_menu, play_state_next, return_to, start_game};
use crate::game::build::editor_play::culling::{JOB, NODES};
use crate::game::build::editor_play::state;
use crate::game::build::{CullingSites, Site};
use crate::hooks::maps::editor_play::back::{self, Back, TEST_STATICS, TileBack};
use crate::hooks::maps::editor_play::culling;
use crate::hooks::maps::editor_play::spawn::Spot;

const ID: u32 = 0x0300_0017;
const GAMES_NODES: usize = 0x1c4_f57c_0d00;
const REGISTRY_RVA: u32 = 0x10;
const ID_RVA: u32 = 0x20;
const LOOKUP_RVA: u32 = 0x30;

static COMPONENT: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C-unwind" fn lookup(_registry: *mut u8, id: u32) -> *mut u8 {
    if id == ID {
        COMPONENT.load(Ordering::SeqCst) as *mut u8
    } else {
        std::ptr::null_mut()
    }
}

// The game's Exit, which asks PlayState for the menu.
unsafe extern "C-unwind" fn exit_to_menu(_play: *mut u8) -> u32 {
    state::MENU
}

// A game ending into a state other than the menu.
unsafe extern "C-unwind" fn exit_elsewhere(_play: *mut u8) -> u32 {
    7
}

fn site(rva: u32) -> Site {
    Site { rva, bytes: vec![] }
}

#[test]
fn the_way_back_to_the_editor_lets_the_culling_go_of_the_games_nodes() {
    let _statics = TEST_STATICS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let job = Box::leak(vec![0usize; NODES / 8 + 1].into_boxed_slice());
    let component = Box::leak(vec![0usize; JOB / 8 + 1].into_boxed_slice());
    component[JOB / 8] = job.as_mut_ptr() as usize;
    COMPONENT.store(component.as_mut_ptr() as usize, Ordering::SeqCst);
    let registry: &'static usize =
        Box::leak(Box::new(Box::leak(Box::new(0u64)) as *mut u64 as usize));
    let id: &'static u32 = Box::leak(Box::new(ID));
    let sites = CullingSites {
        id_read: site(0),
        id_rva: ID_RVA,
        registry_read: site(0),
        registry_rva: REGISTRY_RVA,
        lookup: site(LOOKUP_RVA),
    };
    let address = |rva| {
        Ok(match rva {
            REGISTRY_RVA => std::ptr::from_ref(registry) as usize,
            ID_RVA => std::ptr::from_ref(id) as usize,
            _ => lookup as culling::LookupFn as usize,
        })
    };
    // SAFETY: the test's own memory and lookup, of the lookup's type.
    unsafe { culling::set(&sites, address) }.expect("set once, here alone");
    let exit: NextFn = exit_to_menu;
    PLAY_STATE_NEXT.store(exit as usize, Ordering::SeqCst);
    let play = std::ptr::null_mut();

    // A game that ends into the menu on its own: the menu's world sets its own list.
    job[NODES / 8] = GAMES_NODES;
    // SAFETY: the fake Exit reads nothing of the state.
    assert_eq!(unsafe { play_state_next(play) }, state::MENU);
    assert_eq!(job[NODES / 8], GAMES_NODES);

    // A game started by Play: its Exit returns to the editor, which culls none of the game's nodes.
    return_to(state::WORLD_EDITOR);
    // SAFETY: as above.
    assert_eq!(unsafe { play_state_next(play) }, state::WORLD_EDITOR);
    assert_eq!(job[NODES / 8], 0);

    // The same from the Tile Builder, once: the next game's Exit goes to the menu again.
    job[NODES / 8] = GAMES_NODES;
    return_to(state::TILE_EDITOR);
    // SAFETY: as above.
    assert_eq!(unsafe { play_state_next(play) }, state::TILE_EDITOR);
    assert_eq!(job[NODES / 8], 0);
    // SAFETY: as above.
    assert_eq!(unsafe { play_state_next(play) }, state::MENU);

    // A game started by Play that ends somewhere else goes there, and the way back is forgotten.
    return_to(state::TILE_EDITOR);
    let elsewhere: NextFn = exit_elsewhere;
    PLAY_STATE_NEXT.store(elsewhere as usize, Ordering::SeqCst);
    // SAFETY: as above.
    assert_eq!(unsafe { play_state_next(play) }, 7);
    PLAY_STATE_NEXT.store(exit as usize, Ordering::SeqCst);
    // SAFETY: as above.
    assert_eq!(unsafe { play_state_next(play) }, state::MENU);

    // A Play the state answers without a game sets no way back: the next game, from the menu, ends in the menu with no
    // editor camera waiting.
    let spot = Spot {
        x: 1.0,
        y: 2.0,
        yaw: 0.0,
    };
    let tile = || {
        Back::Tile(TileBack {
            tile: "$CONTENT_x/a.tile".to_owned(),
            camera: [0.0; 14],
        })
    };
    assert_eq!(start_game(state::WORLD_EDITOR, spot, tile(), || 0), 0);
    assert_eq!(RETURN_TO.load(Ordering::SeqCst), 0);
    back::returning();
    back::settle_with(
        Back::tile,
        |_| panic!("a way back kept for no game"),
        |_| (),
    );
    // The game started: it returns to that editor, with its way back.
    assert_eq!(
        start_game(state::TILE_EDITOR, spot, tile(), || state::GAME),
        state::GAME
    );
    assert_eq!(RETURN_TO.load(Ordering::SeqCst), state::TILE_EDITOR);
    back::returning();
    let mut kept = false;
    back::settle_with(
        Back::tile,
        |_| {
            kept = true;
            true
        },
        |_| (),
    );
    assert!(kept);
    // That game never started and the menu runs: nothing is left over for the next one.
    assert_eq!(
        start_game(state::TILE_EDITOR, spot, tile(), || state::GAME),
        state::GAME
    );
    at_menu();
    assert_eq!(RETURN_TO.load(Ordering::SeqCst), 0);
    back::returning();
    back::settle_with(
        Back::tile,
        |_| panic!("a way back kept past the menu"),
        |_| (),
    );
}
