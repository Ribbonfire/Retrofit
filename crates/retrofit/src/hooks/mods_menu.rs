//! The MODS button in the main menu and the panel it opens, which lists Retrofit's parts and the player's Workshop
//! subscriptions.
//!
//! After each main menu update (`hooks::main_menu`), `after_update` finds the game's button panel under the menu root
//! (`build::mods_menu`). The first time, it creates a Button in EXIT GAME's place with the game's MenuButton skin and
//! EXIT GAME's caption and icon layout, then moves EXIT GAME one step down in a panel one step taller. A click
//! (`mygui::clicks`) shows the panel along the right side of the view, created on first use and kept. CLOSE and Escape
//! (`keys`) hide it; the panel swallows that Escape (`escape_guard`) so the game's EXIT dialog does not open too, while
//! an Escape pressed in the Steam overlay (`steam::overlay`) leaves the panel alone. The panel slides in over a dimmer
//! and out the same way (`motion`), and its text is fitted to the fonts so no glyph shows as a box (`glyphs`). A
//! rebuilt menu gets a new button.
//!
//! While an update is offered for a retry (`update::retry`), a RETRY UPDATE button built the same way sits under MODS,
//! with EXIT GAME one more step down. It goes away once nothing is offered.
//!
//! Each frame finds the menu (`game_menu`), decides what to change (`plan`) and applies it (`carry_out`). While the
//! panel is open it also reads the search text, clicks, wheel and drags (`redraw`, over `scene`) and redraws what
//! changed in the body (`body`). Part switches go through `part_switches`, as on the options page, and Workshop
//! requests through `subscriptions`, both after the plan and outside its `catch_unwind`; the card shows their effect
//! from the next frame.
//!
//! The button is given up for the run, logged once, when the menu holds widgets of unexpected classes or a MODS button
//! this run did not create, when MyGUI creates something other than requested, when the button's click slot is not
//! the empty one Retrofit replaces, or when our code panics. Any added buttons and the panel are then hidden and EXIT
//! GAME goes back to its place. A menu whose button panel does not exist yet is waited for, also logged once.

mod body;
mod carry_out;
mod catalogue;
mod escape_guard;
#[cfg(test)]
mod fixtures;
mod game_menu;
mod glyphs;
mod keys;
mod layout;
mod motion;
mod panel;
mod picture_folder;
mod plan;
mod redraw;
mod scene;
mod view;
mod workshop;

use std::ffi::{CStr, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use self::body::{Look, Spec, Takes};
use self::game_menu::NoMenu;
use self::glyphs::Fitted;
use self::keys::Presses;
use self::layout::PanelPlaces;
use self::layout::list::WORKSHOP_SLOTS;
use self::motion::Motion;
use self::panel::{ButtonDress, PanelWidgets};
pub use self::picture_folder::PictureFolder;
use self::plan::{Input, plan};
use self::scene::Choices;
use self::view::Target;
use crate::features::Part;
use crate::game::build::ModsMenuSites;
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::main_menu;
use crate::hooks::mygui::clicks::Drag;
use crate::hooks::mygui::{
    AlphaFn, BaseCreateFn, CaptionFn, ColourFn, CoordFn, MyGuiCalls, TextFn, clicks,
};
use crate::hooks::outfit::pieces;
use crate::hooks::part_switches::{self, Status};
use crate::log;
use crate::module::Pinned;
use crate::pictures::{self, InSight};
use crate::steam::overlay;
use crate::subscriptions::{self, Ask, Listing, Snapshot};
use crate::update::retry;

/// Seconds after the Steam overlay closes during which an Escape is still treated as the one that closed it. The
/// overlay hides the key from the game, and nothing guarantees the key is visible again in the frame the close is
/// reported.
const OVERLAYS_ESCAPE: f32 = 0.2;

static HOOK: OnceLock<Hook> = OnceLock::new();

struct Hook {
    mygui: MyGuiCalls,
    widget_vtable: usize,
    button_vtable: usize,
    image_box_vtable: usize,
    edit_box_vtable: usize,
    /// `EditBox::getCaption`, for the search text.
    get_caption: CaptionFn,
    set_coord: CoordFn,
    set_colour: ColourFn,
    set_alpha: AlphaFn,
    set_image_texture: TextFn,
    /// `Widget::baseCreateWidget`, for the dimmer, the panel and its show/sort menu, each on its own layer node.
    base_create: BaseCreateFn,
    /// Input, Escape guard, font and picture functions, with the real ones set in `install`. Tests swap in fakes for
    /// these and for the functions in `Parts`, `Workshop` and `Retry`.
    watch: unsafe fn(*mut c_void) -> Result<(), String>,
    take_click: fn() -> Option<*mut c_void>,
    take_wheel: fn() -> Option<(*mut c_void, i32)>,
    take_drag: fn() -> Option<Drag>,
    escape_down: fn() -> bool,
    focused: fn() -> Option<*mut c_void>,
    overlay_up: fn() -> bool,
    guard: unsafe fn(),
    take_escape: fn(bool),
    fit: fn(&str, &CStr) -> Fitted,
    refresh_fonts: fn(),
    open_pictures: unsafe fn(),
    parts: Parts,
    workshop: Workshop,
    retry: Retry,
    state: Mutex<MenuState>,
    /// Set once the menu or a created widget turned out different from what was expected; no button for the rest of
    /// the run.
    given_up: AtomicBool,
    /// Set once the Escape guard has been installed on the game's window, or failed to install.
    guarded: AtomicBool,
}

/// The state of Retrofit's parts and how the panel switches them (`part_switches`), plus the number of community skins
/// (`pieces`) and whether they are shown.
struct Parts {
    status: fn(Part) -> Status,
    switch: fn(Part, bool),
    all_on: fn(),
    skins: fn() -> Option<usize>,
    skins_shown: fn() -> bool,
    show_skins: fn(bool),
}

/// The panel's view of the Workshop and how it requests more (`subscriptions`), which items are community skins
/// (`pieces`), the items' preview pictures (`pictures`), and the current Unix time.
struct Workshop {
    snapshot: fn() -> Snapshot,
    ask: fn(Ask),
    is_skin: fn(u64) -> bool,
    pictures: InSight,
    clock: fn() -> u32,
}

/// Whether an update is offered for a retry, and how the button restarts it (`update::retry`).
struct Retry {
    offered: fn() -> bool,
    press: fn(),
    /// Withdraws the offer when the button cannot be shown in this run.
    withdraw: fn(),
}

/// State the buttons and the panel keep between frames, on the main thread.
#[derive(Debug, Default)]
struct MenuState {
    /// The MODS button; `None` before it is first created and after the menu is rebuilt.
    button: Option<MadeButton>,
    /// The RETRY UPDATE button, present while an update is offered for a retry.
    retry: Option<MadeButton>,
    /// The panel and its last layout; `None` until the first click.
    panel: Option<Panel>,
    open: bool,
    /// Progress of the slide in or out.
    motion: Motion,
    escape: Presses,
    /// Whether the pictures for the first rows have been requested.
    readied: bool,
    /// Whether the Escape that closed the panel is still held. The game gets neither that press, which may still be in
    /// its window's message queue, nor its auto-repeats.
    escape_closed: bool,
    /// Seconds left during which Escape still belongs to the Steam overlay.
    overlays_escape: f32,
    /// Whether the Steam overlay was up in the last frame.
    overlay_up: bool,
    choices: Choices,
    /// Whether the wait has been logged.
    wait_said: bool,
}

/// One of Retrofit's menu buttons, with its caption and icon.
#[derive(Clone, Copy, Debug)]
struct MadeButton {
    widget: *mut c_void,
    dress: ButtonDress,
    /// Whether it is highlighted because the mouse is over it.
    lit: bool,
}

#[derive(Debug)]
struct Panel {
    widgets: PanelWidgets,
    places: PanelPlaces,
    /// What each body widget is, and how it currently looks.
    specs: Vec<Spec>,
    looks: Vec<Look>,
}

impl Panel {
    fn search(&self) -> Option<*mut c_void> {
        let index = self
            .specs
            .iter()
            .position(|spec| spec.takes == Takes::Typing)?;
        self.widgets.body.get(index).copied()
    }

    /// The target of a click on `widget`, if it is one of the body's buttons.
    fn target_of(&self, widget: *mut c_void) -> Option<Target> {
        let index = self.widgets.body.iter().position(|&made| made == widget)?;
        match self.specs.get(index)?.takes {
            Takes::Click(target) => Some(target),
            Takes::Nothing | Takes::Typing => None,
        }
    }
}

// SAFETY: the widgets are only passed to MyGUI on the game's main thread, from the menu update. The state sits behind
// a lock only so it can live in a static.
unsafe impl Send for MenuState {}

/// Hooks the main menu update at `sites` (`main_menu::install`; `pinned` keeps the DLL loaded for good) to run the
/// button and the panel. Workshop preview pictures are stored in `picture_folder`, if given.
///
/// # Safety
/// `image` is the loaded exe that discovery found `sites` in.
pub unsafe fn install(
    pinned: &Pinned,
    image: &Image,
    sites: &ModsMenuSites,
    picture_folder: Option<PictureFolder>,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    // SAFETY: the caller's contract.
    let mygui = unsafe { MyGuiCalls::at(image, &sites.mygui) }.ok_or(InstallError::OutsideImage)?;
    let (set_coord, set_colour, set_alpha, set_image_texture, base_create) = (
        address(sites.set_coord.rva)?,
        address(sites.set_colour.rva)?,
        address(sites.set_alpha.rva)?,
        address(sites.set_image_texture.rva)?,
        address(sites.base_create.rva)?,
    );
    HOOK.set(Hook {
        mygui,
        widget_vtable: address(sites.widget_vtable_rva)?,
        button_vtable: address(sites.button_vtable_rva)?,
        image_box_vtable: address(sites.image_box_vtable_rva)?,
        edit_box_vtable: address(sites.edit_box_vtable_rva)?,
        // SAFETY: MyGUI's `EditBox::getCaption()`, matched by discovery against the reference body.
        get_caption: unsafe {
            mem::transmute::<usize, CaptionFn>(address(sites.edit_caption.rva)?)
        },
        // SAFETY: MyGUI's `Widget::setCoord(int x4)`, matched the same way.
        set_coord: unsafe { mem::transmute::<usize, CoordFn>(set_coord) },
        // SAFETY: MyGUI's `Widget::setColour(const Colour&)`, matched the same way.
        set_colour: unsafe { mem::transmute::<usize, ColourFn>(set_colour) },
        // SAFETY: MyGUI's `Widget::setAlpha(float)`, matched the same way.
        set_alpha: unsafe { mem::transmute::<usize, AlphaFn>(set_alpha) },
        // SAFETY: MyGUI's `ImageBox::setImageTexture(const std::string&)`, matched the same way.
        set_image_texture: unsafe { mem::transmute::<usize, TextFn>(set_image_texture) },
        // SAFETY: MyGUI's `Widget::baseCreateWidget`, found as the call inside createWidgetT.
        base_create: unsafe { mem::transmute::<usize, BaseCreateFn>(base_create) },
        watch: clicks::watch,
        take_click: clicks::take,
        take_wheel: clicks::take_wheel,
        take_drag: clicks::take_drag,
        escape_down: keys::escape_down,
        focused: clicks::focused,
        overlay_up: overlay::is_up,
        guard: keep_escape,
        take_escape: escape_guard::take,
        fit: glyphs::fit,
        refresh_fonts: glyphs::refresh,
        open_pictures: picture_folder::open,
        parts: Parts {
            status: part_switches::status,
            switch: part_switches::switch,
            all_on: part_switches::all_on,
            skins: pieces::skin_items,
            skins_shown: part_switches::skins_shown,
            show_skins: part_switches::show_skins,
        },
        workshop: Workshop {
            snapshot: subscriptions::snapshot,
            ask: subscriptions::ask,
            is_skin: pieces::is_skin_item,
            pictures: pictures::in_sight,
            clock: unix_now,
        },
        retry: Retry {
            offered: retry::is_offered,
            press: retry::press,
            withdraw: retry::withdraw,
        },
        state: Mutex::new(MenuState::default()),
        given_up: AtomicBool::new(false),
        guarded: AtomicBool::new(false),
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    if let Some(folder) = picture_folder {
        picture_folder::set(folder);
    }
    // SAFETY: the caller's contract. HOOK is set first, so the menu update always finds it.
    unsafe {
        main_menu::install(
            pinned,
            image,
            sites.menu_update_slot_rva,
            &sites.menu_update,
        )
    }
}

/// Installs the Escape guard and the overlay watch, so Escape goes to the panel while it is open and to the Steam
/// overlay while that is up.
///
/// # Safety
/// Called once, on the main thread, from the main menu's update.
unsafe fn keep_escape() {
    // SAFETY: the caller's contract. The game initializes Steam before its main menu and dispatches Steam callbacks on
    // its main thread.
    unsafe {
        escape_guard::install();
        if let Err(why) = overlay::watch() {
            log::line(&format!(
                "mods panel: an Escape in the Steam overlay closes it too, {why}"
            ));
        }
    }
}

/// Runs after each main menu update of `dt` seconds, on the main thread (`main_menu`). Does nothing until `install`
/// has run.
///
/// # Safety
/// `menu` is the live MainMenuRootGui whose update just ran.
pub unsafe fn after_update(menu: *mut c_void, dt: f32) {
    if let Some(hook) = HOOK.get() {
        // SAFETY: the caller's contract.
        unsafe { hook.follow(menu, dt) };
    }
}

impl Hook {
    /// Creates the button and opens or closes the panel as needed. The pure decision step, `plan`, runs inside
    /// `catch_unwind`, so a panic there costs only the button; MyGUI calls run outside it (`hooks::mygui`).
    ///
    /// # Safety
    /// As for `after_update`.
    unsafe fn follow(&self, menu: *mut c_void, seconds: f32) {
        if self.given_up.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut state) = self.state.try_lock() else {
            return;
        };
        if !self.guarded.swap(true, Ordering::Relaxed) {
            // SAFETY: called once, on the main thread, from the menu update.
            unsafe { (self.guard)() };
        }
        // Drain input every frame so a click or key press is never carried over to a later frame.
        let clicked = (self.take_click)();
        let wheel = (self.take_wheel)();
        let drag = (self.take_drag)();
        let overlay_up = (self.overlay_up)();
        let overlay_closed = std::mem::replace(&mut state.overlay_up, overlay_up) && !overlay_up;
        state.overlays_escape = if overlay_up {
            OVERLAYS_ESCAPE
        } else {
            (state.overlays_escape - seconds).max(0.0)
        };
        let escape = if state.overlays_escape > 0.0 {
            state.escape.look_away();
            false
        } else {
            state.escape.pressed((self.escape_down)())
        };
        state.escape_closed &= state.escape.is_down();
        // Refreshed every frame, so the guard lapses once the menu is gone.
        (self.take_escape)(state.open || state.escape_closed);
        // SAFETY: the caller's contract.
        let found = match unsafe { self.menu(menu) } {
            Ok(found) => found,
            Err(NoMenu::NotReady) => return,
            Err(NoMenu::Wait(why)) => return wait(&mut state, &why),
            Err(NoMenu::Foreign(why)) => return self.give_up(&why),
        };
        if !state.readied
            && let Listing::Ready(listed) = (self.workshop.snapshot)().listing
        {
            state.readied = true;
            // SAFETY: the caller's contract.
            unsafe { (self.open_pictures)() };
            let first: Vec<&str> = (listed.items.iter().take(WORKSHOP_SLOTS))
                .filter_map(|item| item.preview_url.as_deref())
                .collect();
            (self.workshop.pictures)(&[], &first);
        }
        // Read the search only from an open panel in this frame's menu.
        let typed = match &state.panel {
            Some(panel) if state.open && found.panel == Some(panel.widgets.panel) => panel
                .search()
                // SAFETY: the open panel's live EditBox, in the menu found in this update.
                .and_then(|search| unsafe { self.typed(search) }),
            _ => None,
        };
        let input = Input {
            clicked,
            wheel,
            drag,
            escape,
            overlay_closed,
            focused: (self.focused)(),
            typed,
            offered: (self.retry.offered)(),
            seconds,
        };
        let plan = || plan(&mut state, &found, input, &self.parts, &self.workshop);
        let why = match panic::catch_unwind(AssertUnwindSafe(plan)) {
            // SAFETY: this frame's change, in the menu found in this update; the caller's contract.
            Ok(Ok(Some(change))) => return unsafe { self.carry_out(&mut state, &found, change) },
            Ok(Ok(None) | Err(NoMenu::NotReady)) => return,
            Ok(Err(NoMenu::Wait(why))) => return wait(&mut state, &why),
            Ok(Err(NoMenu::Foreign(why))) => why,
            Err(_) => "it panicked".to_owned(),
        };
        if found.button.is_some() && found.button == state.button.map(|button| button.widget) {
            // SAFETY: the buttons kept are this update's menu's; the caller's contract.
            unsafe { self.retreat(&state, &found, &why) };
        } else {
            // A button from an older menu may have been destroyed with it, so leave it alone.
            // SAFETY: the panel is hidden only when it is the one found in this update's menu.
            unsafe { self.hide_panel(&state, &found) };
            self.give_up(&why);
        }
    }

    fn give_up(&self, why: &str) {
        (self.take_escape)(false);
        (self.retry.withdraw)();
        if !self.given_up.swap(true, Ordering::Relaxed) {
            log::line(&format!("mods button: off for this run, {why}"));
        }
    }
}

/// Skips this frame, logging `why` the first time.
fn wait(state: &mut MenuState, why: &str) {
    if !state.wait_said {
        state.wait_said = true;
        log::line(&format!("mods button: waits, {why}"));
    }
}

/// The current Unix time in seconds, used for a Workshop row's "2 days ago".
fn unix_now() -> u32 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    u32::try_from(since).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
