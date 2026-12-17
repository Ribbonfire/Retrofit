//! The outfit in two layers in the character menu. A skin's piece is laid over the slot's vanilla pick (`under`)
//! instead of replacing it, and the tiles show which is which: the vanilla pick keeps the game's own selected frame,
//! yellow, and the piece's tile has the same frame in blue. The game has no button that takes an item off, so a click
//! on the blue tile takes the piece off and leaves the vanilla pick on. A piece worn without being the player's own (a
//! skin the player no longer has, kept for another player's look) has no tile to click, so a vanilla pick takes it
//! off.
//!
//! Two of the menu's places are hooked (`build::PieceLayerSites`):
//!
//! - the `lea` that hands the pick to the grid's delegate. The game's pick runs first and writes the clicked item into
//!   the menu's customization, then ours lays it over or under the piece. When that changed the slot, it applies the
//!   customization to the preview, and when it changed the slot or its mark, it redraws the grid as the game's pick
//!   did, since the game's redraw came before ours;
//! - the tile draw, already hooked for the icons (`icons`). After it, the piece's tile gets the selected state, with
//!   its skin's texture swapped for the blue copy of the game's own atlas so every state of the skin keeps its texture
//!   coordinates; the vanilla pick's tile gets the selected state back; any other tile gets the game's texture back,
//!   since the grid hands its tile widgets from item to item as it scrolls.

use std::ffi::{CStr, CString, c_void};
use std::mem;
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::frames;
use super::slots::{self, Character, SLOTS};
use super::table::{self, Table, Templates};
use super::under::{self, Catalogue};
use super::wire;
use crate::game::build::{
    MENU_APPLY_SLOT, MENU_CATEGORY, MENU_CHARACTER, PieceIconSites, PieceLayerSites,
    WIDGET_SKIN_ITEM,
};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::{self, FindFn, FlagFn, TextFn, TextureSizeFn};
use crate::module::Pinned;
use crate::patch::lea;
use crate::{kill_switch, log};

type PickFn = unsafe extern "C-unwind" fn(gui: *mut u8, sender: *mut c_void, index: usize);
type RedrawFn = unsafe extern "C-unwind" fn(item_box: *mut c_void);
type CastFn = unsafe extern "C-unwind" fn(widget: *mut c_void, throw: bool) -> *mut c_void;
type ApplyFn = unsafe extern "C-unwind" fn(gui: *mut u8, character: *const u8);

/// The tile's panel, the Button whose skin draws the frame, as the game's layout names it.
const PANEL_NAME: &CStr = c"MainPanel";
/// The icon the tile draw names the None tile by (`a47e35d6-a1fe-4274-a080-9ea71134679a_male`): the tile of the nil
/// uuid, which has no icon of its own.
const NONE_ICON: [u8; 16] = [
    0xa4, 0x7e, 0x35, 0xd6, 0xa1, 0xfe, 0x42, 0x74, 0xa0, 0x80, 0x9e, 0xa7, 0x11, 0x34, 0x67, 0x9a,
];

static LAYERS: OnceLock<Layers> = OnceLock::new();
/// The game's texture for the tiles' skin, learnt at the first tile the blue frame is drawn on.
static SKIN: Mutex<Option<Skin>> = Mutex::new(None);

struct Layers {
    pick: PickFn,
    redraw: RedrawFn,
    find: FindFn,
    button_cast: CastFn,
    set_selected: FlagFn,
    set_texture_name: TextFn,
    texture_size: TextureSizeFn,
    /// Each blue atlas as the game reads it (`frames`), by the height of the game's atlas it stands in for.
    blue: Vec<(i32, &'static CStr)>,
}

struct Skin {
    game: CString,
    /// The blue atlas of the game's atlas' height, once MyGUI has loaded it; `None` when it cannot.
    blue: Option<&'static CStr>,
}

/// What a tile's frame should be after the game has drawn it.
#[derive(Debug, PartialEq, Eq)]
enum Frame {
    /// The worn piece: selected, in blue.
    Blue,
    /// The vanilla item under the worn piece: selected, as the game draws it.
    Yellow,
    /// As the game drew it.
    Game,
}

/// What a pick does beyond the game's own write of the clicked item into the slot: the slot's mark half, and the slot
/// written back, which then needs the preview brought up to date.
#[derive(Debug, PartialEq, Eq, Default)]
struct Pick {
    mark: Option<u16>,
    slot: Option<[u8; 16]>,
}

impl Pick {
    /// Whether the grid the game's pick redrew from `picked` (the customization it left) shows stale frames once this
    /// pick is applied; a frame follows the mark as well as the slot.
    fn redraws(&self, picked: &Character, category: usize) -> bool {
        self.slot.is_some()
            || self
                .mark
                .is_some_and(|mark| mark != slots::mark(picked, category))
    }
}

/// Retargets the pick's `lea` to the detour; `_pinned` keeps the detour loaded for good. From then on the tile draw,
/// already hooked for the icons, draws the frames too. `icons` supplies the tile draw's own widget find.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites` and `icons`, and no other thread runs the `lea` yet
/// (`lea::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PieceLayerSites,
    icons: &PieceIconSites,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let pick = address(sites.pick.rva)?;
    let delegate = address(sites.pick_delegate.rva)?;
    let blue = frames::ATLASES
        .iter()
        .map(|&(height, file, _)| {
            let path =
                CString::new(frames::path(file)).expect("the frames' key and files hold no NUL");
            (height, &*Box::leak(path.into_boxed_c_str()))
        })
        .collect();
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let layers = unsafe {
        Layers {
            pick: mem::transmute::<usize, PickFn>(pick),
            redraw: mem::transmute::<usize, RedrawFn>(address(sites.redraw.rva)?),
            find: mem::transmute::<usize, FindFn>(address(icons.find_widget.rva)?),
            button_cast: mem::transmute::<usize, CastFn>(address(sites.button_cast.rva)?),
            set_selected: mem::transmute::<usize, FlagFn>(address(sites.set_state_selected.rva)?),
            set_texture_name: mem::transmute::<usize, TextFn>(address(sites.set_texture_name.rva)?),
            texture_size: mem::transmute::<usize, TextureSizeFn>(address(sites.texture_size.rva)?),
            blue,
        }
    };
    LAYERS
        .set(layers)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: PickFn = pick_detour;
    // SAFETY: the verified `lea` in the exe's code, which stays loaded; no thread runs it yet (the caller's
    // contract); the delegate calls the detour as it called the pick, which the detour calls first.
    unsafe { lea::retarget(delegate as *mut u8, pick, detour as usize) }
        .map_err(InstallError::at("the pick's delegate"))
}

// # Safety
// Called by the grid's pick delegate, with the pick's arguments, on the main thread: the menu, its ItemBox and the
// clicked tile's index.
unsafe extern "C-unwind" fn pick_detour(gui: *mut u8, sender: *mut c_void, index: usize) {
    // The detour is reached only through the `lea` retargeted after LAYERS was set.
    let layers = LAYERS.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the menu's category, an int the pick reads at MENU_CATEGORY (discovery matched the pick's body against
    // the reference).
    let category = unsafe { gui.add(MENU_CATEGORY).cast::<i32>().read_unaligned() };
    let category = usize::try_from(category)
        .ok()
        .filter(|&category| category < SLOTS);
    // The game's pick does nothing for no tile (`usize::MAX`), and so neither does ours.
    let (Some(category), false) = (category, index == usize::MAX || kill_switch::tripped()) else {
        // SAFETY: the game's own call, passed through with its own arguments.
        return unsafe { (layers.pick)(gui, sender, index) };
    };
    // SAFETY: the menu's customization, which the pick writes at MENU_CHARACTER; the menu lives through its handler.
    let customization = unsafe { gui.add(MENU_CHARACTER).cast::<Character>() };
    // SAFETY: as above; read whole before the game's pick writes it.
    let before = unsafe { customization.read() };
    // SAFETY: the game's own call, passed through with its own arguments.
    unsafe { (layers.pick)(gui, sender, index) };
    let Some(table::Pieces {
        table,
        templates,
        lists,
    }) = table::get()
    else {
        return;
    };
    // SAFETY: as above; borrowed only once the game's pick has returned, and nothing else writes it meanwhile.
    let character = unsafe { &mut *customization };
    let clicked = slots::uuid(character, category);
    let pick = pick(table, &before, category, clicked, lists, templates);
    let redraw = pick.redraws(character, category);
    if let Some(mark) = pick.mark {
        slots::set_mark(character, category, mark);
    }
    if let Some(slot) = pick.slot {
        slots::set_uuid(character, category, slot);
        // SAFETY: the menu's own virtual apply, called through its vtable as the pick calls it (MENU_APPLY_SLOT, read
        // from the pick's body), with the customization the pick applies.
        unsafe {
            let vtable = *gui.cast::<*const usize>();
            let apply = mem::transmute::<usize, ApplyFn>(*vtable.add(MENU_APPLY_SLOT));
            apply(gui, character.as_ptr());
        }
    }
    if redraw {
        // SAFETY: the grid's redraw, the pick's call, on the ItemBox the pick was handed: the menu's one grid, which
        // the game's pick redraws through the menu's own pointer to it.
        unsafe { (layers.redraw)(sender) };
    }
}

/// Draws the frame of tile `item`, whose icon the game named `tile_name`, right after the game drew it for menu `gui`.
///
/// # Safety
/// From the tile draw's detour, after the game's draw, with its menu and tile widget; on the main thread.
pub(super) unsafe fn draw(gui: *mut c_void, item: *mut c_void, tile_name: &[u8]) {
    let Some(layers) = LAYERS.get() else {
        return;
    };
    let frame = if kill_switch::tripped() {
        Frame::Game
    } else {
        // SAFETY: the caller's contract.
        unsafe { decide(gui.cast(), tile_name) }
    };
    let name = MsvcString::over(PANEL_NAME);
    // SAFETY: a live tile widget, on the main thread; findWidget keeps no pointer to the name.
    let found = unsafe { (layers.find)(item, &name) };
    if found.is_null() {
        return;
    }
    // SAFETY: a live widget; without `throw` the cast gives null for a widget that is no Button.
    let button = unsafe { (layers.button_cast)(found, false) };
    if button.is_null() {
        return;
    }
    // SAFETY: the tile's live Button, on the main thread.
    unsafe {
        match frame {
            Frame::Blue => {
                layers.blue_skin(button);
                (layers.set_selected)(button, true);
            }
            Frame::Yellow => {
                layers.game_skin(button);
                (layers.set_selected)(button, true);
            }
            Frame::Game => layers.game_skin(button),
        }
    }
}

fn skin() -> MutexGuard<'static, Option<Skin>> {
    SKIN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// The frame for the tile named `tile_name` in menu `gui`.
//
// # Safety
// As `draw`.
unsafe fn decide(gui: *mut u8, tile_name: &[u8]) -> Frame {
    // SAFETY: the caller's contract; the menu's fields the tile draw reads (offsets from its body).
    let (category, character) = unsafe {
        (
            gui.add(MENU_CATEGORY).cast::<i32>().read_unaligned(),
            &*gui.add(MENU_CHARACTER).cast::<Character>(),
        )
    };
    let tile = tile_uuid(tile_name);
    let category = usize::try_from(category)
        .ok()
        .filter(|&category| category < SLOTS);
    match (tile, category, table::get()) {
        (Some(tile), Some(category), Some(pieces)) => frame(
            &pieces.table,
            character,
            category,
            tile,
            &pieces.lists,
            &pieces.templates,
        ),
        _ => Frame::Game,
    }
}

impl Layers {
    /// Gives `button` the blue atlas of its skin's height, learning the game's texture first.
    ///
    /// # Safety
    /// `button` is a live tile Button; on the main thread.
    unsafe fn blue_skin(&self, button: *mut c_void) {
        // SAFETY: the caller's contract.
        let current = unsafe { mygui::skin_texture_name(button) };
        if self.is_blue(&current) {
            return;
        }
        // The lock is never held across a call into MyGUI.
        let known = skin()
            .as_ref()
            .filter(|skin| skin.game.as_bytes() == current)
            .map(|skin| skin.blue);
        let blue = match known {
            Some(blue) => blue,
            None => {
                // SAFETY: as above.
                let learnt = unsafe { self.learn(current) };
                let blue = learnt.as_ref().and_then(|skin| skin.blue);
                *skin() = learnt;
                blue
            }
        };
        if let Some(blue) = blue {
            // SAFETY: as above.
            unsafe { self.set_texture(button, blue) };
        }
    }

    /// Gives `button` the game's texture back if it has ours.
    ///
    /// # Safety
    /// As `blue_skin`.
    unsafe fn game_skin(&self, button: *mut c_void) {
        // SAFETY: the caller's contract.
        if !self.is_blue(&unsafe { mygui::skin_texture_name(button) }) {
            return;
        }
        let game = skin().as_ref().map(|skin| skin.game.clone());
        if let Some(game) = game {
            // SAFETY: as above.
            unsafe { self.set_texture(button, &game) };
        }
    }

    // Learns the game's texture `game` and loads the blue atlas of its height into MyGUI, logging the result.
    //
    // # Safety
    // On the main thread, with MyGUI up.
    unsafe fn learn(&self, game: Vec<u8>) -> Option<Skin> {
        let game = CString::new(game).ok()?;
        // SAFETY: the caller's contract; getTextureSize loads the texture by its name and keeps no pointer to it.
        let [width, height] = unsafe { self.size(&game) };
        let blue = nearest(height, self.blue.iter().map(|&(height, _)| height))
            .and_then(|height| self.blue.iter().find(|(blue, _)| *blue == height))
            .map(|&(_, path)| path)
            // SAFETY: as above.
            .filter(|path| unsafe { self.size(path) }[1] > 0);
        log::line(&match blue {
            Some(path) => format!(
                "outfit layers: the tiles' skin is {} ({width}x{height}), its blue copy {}",
                game.to_string_lossy(),
                path.to_string_lossy()
            ),
            None => format!(
                "outfit layers: no blue copy for the tiles' skin {} ({width}x{height}); the worn piece keeps the \
                 yellow frame",
                game.to_string_lossy()
            ),
        });
        Some(Skin { game, blue })
    }

    // # Safety
    // As `learn`.
    unsafe fn size(&self, texture: &CStr) -> [i32; 2] {
        let name = MsvcString::over(texture);
        // SAFETY: the caller's contract; the size lives in MyGUI's cache, read before anything else runs.
        unsafe { *(self.texture_size)(&name, true) }
    }

    // # Safety
    // As `blue_skin`; `texture` is one MyGUI has loaded.
    unsafe fn set_texture(&self, button: *mut c_void, texture: &CStr) {
        let name = MsvcString::over(texture);
        // SAFETY: the caller's contract; the widget's SkinItem base, which `_setTextureName` takes (setImageTexture's
        // call), copies the name.
        unsafe { (self.set_texture_name)(button.byte_add(WIDGET_SKIN_ITEM), &name) };
    }

    fn is_blue(&self, texture: &[u8]) -> bool {
        self.blue.iter().any(|(_, path)| path.to_bytes() == texture)
    }
}

/// The height in `heights` nearest `height`; `None` when there is no texture.
fn nearest(height: i32, heights: impl IntoIterator<Item = i32>) -> Option<i32> {
    (height > 0)
        .then(|| {
            heights
                .into_iter()
                .min_by_key(|known| known.abs_diff(height))
        })
        .flatten()
}

/// The uuid of the item a tile shows, from the name the tile draw gives its icon: the item's uuid text, or the None
/// icon's for the nil uuid.
fn tile_uuid(tile_name: &[u8]) -> Option<[u8; 16]> {
    let uuid = tile_name
        .get(..36)
        .and_then(retrofit_skins::uuid::from_text)?;
    Some(if uuid == NONE_ICON { under::NIL } else { uuid })
}

/// The vanilla item under the piece worn in `category`'s slot: the one its mark names, else the piece's template.
fn under_worn(
    table: &Table,
    character: &Character,
    category: usize,
    catalogue: &impl Catalogue,
    templates: &Templates,
) -> Option<[u8; 16]> {
    let (at, _) = under::worn(table, character, category)?;
    under::under(table, character, category, catalogue)
        .or_else(|| templates.get(at).copied().flatten())
}

/// The frame of the tile of `tile` while the menu shows `category`'s slot of `character`.
fn frame(
    table: &Table,
    character: &Character,
    category: usize,
    tile: [u8; 16],
    catalogue: &impl Catalogue,
    templates: &Templates,
) -> Frame {
    match under::worn(table, character, category) {
        Some((_, piece)) if piece.uuid == tile => Frame::Blue,
        Some(_) if under_worn(table, character, category, catalogue, templates) == Some(tile) => {
            Frame::Yellow
        }
        _ => Frame::Game,
    }
}

/// What a click on `clicked` in `category`'s grid does, `before` being the menu's customization before the game's pick
/// wrote `clicked` into the slot.
fn pick(
    table: &Table,
    before: &Character,
    category: usize,
    clicked: [u8; 16],
    catalogue: &impl Catalogue,
    templates: &Templates,
) -> Pick {
    let clicked_piece = table.piece(category, &clicked).map(|(at, _)| at);
    match (under::worn(table, before, category), clicked_piece) {
        // The worn piece again: it comes off, and the item under it goes back in the slot.
        (Some((worn, _)), Some(again)) if worn == again => Pick {
            mark: Some(0),
            slot: under_worn(table, before, category, catalogue, templates),
        },
        // Another piece of the category: the game's pick wrote it into the slot, and the vanilla item under the worn
        // one stays under it.
        (Some(_), Some(_)) => Pick::default(),
        // A piece over the vanilla pick, which stays under it.
        (None, Some(_)) => Pick {
            mark: Some(under::mark(
                table,
                catalogue,
                category,
                &slots::uuid(before, category),
            )),
            slot: None,
        },
        // A vanilla item replacing a piece that has no tile to take it off with.
        (Some((_, piece)), None) if piece.seen => Pick {
            mark: Some(0),
            slot: None,
        },
        // A vanilla item under the worn piece, which stays on.
        (Some((_, piece)), None) => Pick {
            mark: Some(under::mark(table, catalogue, category, &clicked)),
            slot: Some(piece.uuid),
        },
        // Vanilla over vanilla, the game's own pick. A leftover mark is cleared, and so is any other tag: the item it
        // came with is gone, so it names nothing the player wears, and a skin the player no longer has is let go here
        // too. The tag of one of the player's own pieces that is not worn (skins shown plain, or no template) stays
        // over the new pick, as it would under the worn piece.
        (None, None) => Pick {
            mark: {
                let half = slots::mark(before, category);
                let stray_tag =
                    wire::is_tag(half) && !wire::names_a_held_skin(table, before, category);
                (under::is_mark(half) || stray_tag).then_some(0)
            },
            slot: None,
        },
    }
}

#[cfg(test)]
mod tests;
