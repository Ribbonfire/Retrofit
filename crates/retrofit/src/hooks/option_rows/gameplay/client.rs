//! A joining client's Gameplay page, which the game itself does not give a client. The pause menu's call that makes
//! its options is retargeted to `options_in_game`, which makes them "in a game" as on the host, so the client gets the
//! Gameplay page too. On a client the page's build makes only the Multiplayer row; the call that takes that row's slot
//! is retargeted to `client_rows_then_slot`, which first adds the client's rows: Physics Quality at the level this game
//! runs at (`host_set`) and Keep Advanced as the host keeps it (`physics_level::host_row`), both read-only, then the
//! speed-up row, live, since each PC runs its own physics. On the host both calls behave exactly as the game's.
//!
//! A game is a client by the game's own tests: the pause menu's flag was "not in a game" when it made the options,
//! and the page's build finds no server object. The game builds the Gameplay page nowhere else.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::super::{AddFn, Page, PageError, Row, RowAdds, StackAddFn, address, host_set};
use crate::game::build::{ClientPageSites, PageRowSites};
use crate::game::image::Image;
use crate::module::Pinned;
use crate::patch::call;

/// `make(menu, kind, &parent, &in_game)`: the pause menu's function that makes its options. "C-unwind" because its
/// allocation may throw; the exception passes through the detour as it would through the game's own call.
type OptionsMakeFn =
    unsafe extern "C-unwind" fn(*mut c_void, usize, *const c_void, *const bool) -> *mut c_void;

static CLIENT_ADDED: RowAdds<3> = RowAdds::new([Row::HostPhysics, Row::HostLevel, Row::SpeedUp]);
// Set before the calls are retargeted.
static CLIENT: OnceLock<Client> = OnceLock::new();
/// Whether the pause menu's own flag was "not in a game" the last time it made its options, as it is on a client.
static OPTIONS_FOR_A_CLIENT: AtomicBool = AtomicBool::new(false);

struct Client {
    page: Page,
    /// The game's pointer to its server object, which only the host's game sets.
    server: usize,
    make_options: OptionsMakeFn,
}

/// Claims `row` for a client's page. `add` runs each time a client's page is built, after the rows listed before it.
pub(crate) fn add_row(row: Row, add: AddFn) -> Result<(), String> {
    CLIENT_ADDED.claim(row, add, || Ok(()))
}

/// Gives a joining client's options the Gameplay page with its rows. `server` is where the game keeps its server
/// object's pointer (`ClientPageSites::server_rva`). Returns the reason when it cannot.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `page_sites` and `sites`, and no other thread runs their calls
/// yet (`call::retarget`): the load is early, before the game builds any menu.
pub(crate) unsafe fn open(
    _pinned: &Pinned,
    image: &Image,
    page_sites: &PageRowSites,
    sites: &ClientPageSites,
    server: usize,
) -> Result<(), String> {
    let functions = &page_sites.functions;
    let page = Page::at(
        image,
        functions,
        page_sites.rows_offset(),
        page_sites.slot_offset(),
    )
    .map_err(|error| error.to_string())?;
    let maker = (sites.options_call.call_target())
        .and_then(|rva| image.place(rva))
        .ok_or("the pause menu's options call reaches no code in the exe (a Retrofit bug)")?;
    let place = |site| address(image, site).map_err(|error| error.to_string());
    let (stack_add, slot_call) = (
        place(&functions.stack_add)?,
        place(&sites.multiplayer_slot_call)?,
    );
    let options_call = place(&sites.options_call)?;
    // SAFETY: the function the call reaches, which discovery matched against the reference body, of this type.
    let make_options = unsafe { std::mem::transmute::<usize, OptionsMakeFn>(maker) };
    CLIENT
        .set(Client {
            page,
            server,
            make_options,
        })
        .map_err(|_| "opened twice (a Retrofit bug)")?;
    let slot_detour: StackAddFn = client_rows_then_slot;
    let options_detour: OptionsMakeFn = options_in_game;
    // SAFETY: verified calls in the exe's code, which stays loaded; no thread runs them yet (the caller's contract);
    // each detour takes its call's arguments.
    unsafe {
        call::retarget(slot_call as *mut u8, stack_add, slot_detour as usize)
            .map_err(|error| PageError::Call("Multiplayer row's slot call", error).to_string())?;
        call::retarget(options_call as *mut u8, maker, options_detour as usize)
            .map_err(|error| PageError::Call("pause menu's options call", error).to_string())
    }
}

fn client() -> &'static Client {
    // The detours run only once CLIENT is set.
    CLIENT.get().unwrap_or_else(|| std::process::abort())
}

// # Safety
// Called from the pause menu's options call, with its arguments, on the main thread.
unsafe extern "C-unwind" fn options_in_game(
    menu: *mut c_void,
    kind: usize,
    parent: *const c_void,
    in_game: *const bool,
) -> *mut c_void {
    // SAFETY: the game's flag, a bool it passes by pointer for the call.
    OPTIONS_FOR_A_CLIENT.store(!unsafe { in_game.read() }, Ordering::Relaxed);
    // SAFETY: the game's own call, with "in a game" as the host's game makes it.
    unsafe { (client().make_options)(menu, kind, parent, &true) }
}

// # Safety
// Called from the Multiplayer row's slot call, with the page's slot stack, on the thread building the page.
unsafe extern "C" fn client_rows_then_slot(stack: *mut c_void) -> *mut c_void {
    let client = client();
    // SAFETY: the caller's contract.
    unsafe {
        rows_then_slot(
            &client.page,
            stack,
            on_a_client(client.server),
            &CLIENT_ADDED,
        )
    }
}

/// Whether this game joined another's, i.e. the game's server object pointer is null. False before `open`.
pub(crate) fn joined() -> bool {
    CLIENT.get().is_some_and(|client| no_server(client.server))
}

fn no_server(server: usize) -> bool {
    // SAFETY: the game's pointer in its image, which stays mapped. The main thread sets it, the same thread that builds
    // the page and steps the world.
    unsafe { (server as *const *const c_void).read_volatile() }.is_null()
}

/// Whether the page is a joining client's: the pause menu made its options as not in a game, and the game's server
/// object pointer at `server` is null.
fn on_a_client(server: usize) -> bool {
    OPTIONS_FOR_A_CLIENT.load(Ordering::Relaxed) && no_server(server)
}

// # Safety
// As for `client_rows_then_slot`, and `page` holds the game's functions and offsets (`open`).
unsafe fn rows_then_slot<const N: usize>(
    page: &Page,
    stack: *mut c_void,
    client: bool,
    added: &RowAdds<N>,
) -> *mut c_void {
    if client {
        let rows = stack
            .wrapping_byte_sub(page.slot_stack_offset)
            .wrapping_byte_add(page.rows_offset);
        // SAFETY: the page's row vector, at the offset its own code uses; the caller's contract.
        unsafe { added.add_all(page, rows) };
    }
    // SAFETY: the game's own call with its original arguments.
    let slot = unsafe { (page.stack_add)(stack) };
    if client {
        host_set::multiplayer_slot(slot);
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{Event, Seen, add_level, add_readout, events};
    use super::*;
    use crate::hooks::option_rows::test_page::{PageCall, fake_page, page_memory};

    // Runs the detour's body over a stand-in page with the level and readout rows claimed. Returns the events and the
    // stack it was given.
    fn run(client: bool) -> (Vec<Event>, usize) {
        let added = RowAdds::new([Row::Level, Row::Readout]);
        for (row, add) in [
            (Row::Level, add_level as AddFn),
            (Row::Readout, add_readout),
        ] {
            assert!(added.claim(row, add, || Ok(())).is_ok());
        }
        let (_memory, rows) = page_memory();
        let page = fake_page::<Seen>();
        let stack = rows
            .wrapping_byte_sub(page.rows_offset)
            .wrapping_byte_add(page.slot_stack_offset);
        // SAFETY: fakes of the game's functions over a stand-in page.
        unsafe { rows_then_slot(&page, stack, client, &added) };
        (events(), stack as usize)
    }

    #[test]
    fn a_clients_rows_go_before_the_multiplayer_slot() {
        let (seen, stack) = run(true);
        assert_eq!(
            seen,
            [
                Event::Added(Row::Level),
                Event::Added(Row::Readout),
                Event::Page(PageCall::StackAdd(stack))
            ]
        );
    }

    #[test]
    fn the_hosts_page_gets_the_slot_alone() {
        let (seen, stack) = run(false);
        assert_eq!(seen, [Event::Page(PageCall::StackAdd(stack))]);
    }
}
