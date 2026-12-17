//! Gives the pieces their own icons in the character menu's grid. The game looks a tile's icon up by the item's uuid in
//! its icon map, which has no frame for ours, so their tiles would stay blank.
//!
//! The `lea` that hands the tile draw to the grid's MyGUI delegate is retargeted (`build::PieceIconSites`). The game's
//! draw runs first; when it gave the tile's "ItemIcon" ImageBox one of our uuids as its item name, the detour gives
//! that ImageBox our PNG (`skin_files`). With no frames from the icon map, MyGUI shows the whole texture. The next item
//! the game draws in that tile sets its own name, and with it the icon map's texture, again. The same detour draws the
//! tile frame for the outfit's two layers (`layers`), finding the tile by that item name.

use std::ffi::{CStr, CString, c_void};
use std::mem;
use std::sync::OnceLock;

use super::table::{self, Table};
use crate::game::build::{IMAGE_BOX_ITEM_NAME, PieceIconSites};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::{FindFn, TextFn};
use crate::kill_switch;
use crate::module::Pinned;
use crate::patch::lea;

type DrawFn = unsafe extern "C-unwind" fn(
    gui: *mut c_void,
    sender: *mut c_void,
    item: *mut c_void,
    info: *const c_void,
);
type CastFn = unsafe extern "C-unwind" fn(widget: *mut c_void, throw: bool) -> *mut c_void;

/// The tile's icon widget, as the game's layout names it.
const ICON_NAME: &CStr = c"ItemIcon";
/// The length of `<uuid>` in an icon's item name; the gender the game names the icon for follows it.
const UUID_TEXT_LEN: usize = 36;

static ICONS: OnceLock<Icons> = OnceLock::new();

struct Icons {
    draw: DrawFn,
    find: FindFn,
    cast: CastFn,
    set_texture: TextFn,
}

/// Retargets the tile draw's `lea` to the detour; `_pinned` keeps the detour loaded for good.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs the `lea` yet
/// (`lea::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PieceIconSites,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let draw = address(sites.draw.rva)?;
    let delegate = address(sites.draw_delegate.rva)?;
    // SAFETY: each address is the game function discovery matched against the reference body, of the type named.
    let icons = unsafe {
        Icons {
            draw: mem::transmute::<usize, DrawFn>(draw),
            find: mem::transmute::<usize, FindFn>(address(sites.find_widget.rva)?),
            cast: mem::transmute::<usize, CastFn>(address(sites.image_box_cast.rva)?),
            set_texture: mem::transmute::<usize, TextFn>(address(sites.set_image_texture.rva)?),
        }
    };
    ICONS
        .set(icons)
        .map_err(|_| InstallError::AlreadyInstalled)?;
    let detour: DrawFn = draw_detour;
    // SAFETY: the verified `lea` in the exe's code, which stays loaded; no thread runs it yet (the caller's
    // contract); the delegate calls the detour as it called the draw, which the detour calls first.
    unsafe { lea::retarget(delegate as *mut u8, draw, detour as usize) }
        .map_err(InstallError::at("the tile draw's delegate"))
}

// # Safety
// Called by the grid's delegate, with the tile draw's arguments, on the main thread.
unsafe extern "C-unwind" fn draw_detour(
    gui: *mut c_void,
    sender: *mut c_void,
    item: *mut c_void,
    info: *const c_void,
) {
    // The detour is reached only through the `lea` retargeted after ICONS was set.
    let icons = ICONS.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own call, passed through with its own arguments.
    unsafe { (icons.draw)(gui, sender, item, info) };
    if item.is_null() {
        return;
    }
    let name = MsvcString::over(ICON_NAME);
    // SAFETY: a live tile widget, on the main thread; findWidget keeps no pointer to the name.
    let found = unsafe { (icons.find)(item, &name) };
    if found.is_null() {
        return;
    }
    // SAFETY: a live widget; without `throw` the cast gives null for a widget that is no ImageBox.
    let image = unsafe { (icons.cast)(found, false) };
    if image.is_null() {
        return;
    }
    // SAFETY: an ImageBox, whose item name is a std::string at IMAGE_BOX_ITEM_NAME (setItemName writes it there;
    // discovery matched its body against the reference).
    let item_name = unsafe {
        (*image
            .cast::<u8>()
            .add(IMAGE_BOX_ITEM_NAME)
            .cast::<MsvcString>())
        .bytes()
    };
    // SAFETY: after the game's draw, with its menu and tile widget, on the main thread.
    unsafe { super::layers::draw(gui, item, item_name) };
    if kill_switch::tripped() {
        return;
    }
    let icon = table::get().and_then(|pieces| icon_for(&pieces.table, item_name));
    if let Some(Ok(path)) = icon.map(CString::new) {
        let texture = MsvcString::over(&path);
        // SAFETY: the live ImageBox, on the main thread; setImageTexture copies the name.
        unsafe { (icons.set_texture)(image, &texture) };
    }
}

/// The icon for an ImageBox named `<uuid>_male` or `<uuid>_female`, when the uuid is a piece's.
fn icon_for<'t>(table: &'t Table, item_name: &[u8]) -> Option<&'t str> {
    let (uuid, gender) = item_name.split_at_checked(UUID_TEXT_LEN)?;
    if gender != b"_male" && gender != b"_female" {
        return None;
    }
    let uuid = retrofit_skins::uuid::from_text(uuid)?;
    let piece = table.pieces.iter().find(|piece| piece.uuid == uuid)?;
    Some(&piece.icon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::outfit::pieces::table::tests::with_skin;

    const CAP: &str = "e2e2e2e2-e2e2-e2e2-e2e2-e2e2e2e2e2e2";

    #[test]
    fn our_uuid_with_either_gender_gets_our_icon() {
        for gender in ["male", "female"] {
            assert_eq!(
                icon_for(&with_skin(), format!("{CAP}_{gender}").as_bytes()),
                Some("$CONTENT_42/Cap.png")
            );
        }
    }

    #[test]
    fn a_vanilla_or_malformed_name_gets_none() {
        for name in [
            "e60f8e5a-5661-412d-b613-05ab1163b7e2_male",
            CAP,
            &format!("{CAP}_other"),
            &format!("{}_male", &CAP[..35]),
            "Empty",
            "",
        ] {
            assert_eq!(icon_for(&with_skin(), name.as_bytes()), None, "{name}");
        }
    }
}
