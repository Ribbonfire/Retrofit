//! The read-only look of a joining client's rows for settings the host makes, built from the game's own disabled look.
//! A dropdown's panel takes its skin's "disabled" state, a grey frame with no fill; its value is drawn in the grey the
//! game uses for disabled text; its arrow box is a grey copy of the game's yellow one, with the chevrons cut out the
//! same way. On an On/Off row the selected (yellow) button turns grey the same way, while the empty one keeps its look;
//! until the value is known both are grey. None of these widgets takes the mouse.
//!
//! The arrow box is the only texture the game has no grey version of. Retrofit ships one per width the game's box has
//! at the various resolutions, read through Retrofit's folder variable (`content_folder`). Without that folder the
//! arrow stays yellow, and the log reports it once.

use std::ffi::{CStr, CString, c_void};
use std::fs;
use std::mem;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game::build::{
    ClientPageSites, IconFolderSites, MyGuiSites, PieceLayerSites, WIDGET_SKIN_ITEM,
};
use crate::game::image::Image;
use crate::hooks::content_folder::{self, ContentFolders, RETROFIT_VARIABLE};
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::{self, FlagFn, MyGuiCalls, TextFn, TextureSizeFn};
use crate::log;
use retrofit_update::layout;

/// The grey of a disabled button's text in the game's skins (ActiveButton's "disabled", 0.4627, #767676).
const GREY: [f32; 4] = [0.4627, 0.4627, 0.4627, 1.0];

/// The collapsed dropdown's widgets (`DropDown_Options_Collapsed.layout`) and the On/Off row's buttons
/// (`OptionsItem_OnOff.layout`).
const PANEL_NAME: &CStr = c"MainPanel";
const ARROW_NAME: &CStr = c"Expand";
const VALUE_NAME: &CStr = c"SelectedValue";
const ON_NAME: &CStr = c"On";
const OFF_NAME: &CStr = c"Off";

/// The grey arrow boxes, keyed by the width of the game's `gui_button_dropdown_expand.png` each one replaces: the
/// game's alpha channel filled with `GREY`.
const ARROWS: [(i32, &str, &[u8]); 4] = [
    (
        60,
        layout::CLOSED_ARROW_FILES[0],
        include_bytes!("closed/arrow_60.png"),
    ),
    (
        90,
        layout::CLOSED_ARROW_FILES[1],
        include_bytes!("closed/arrow_90.png"),
    ),
    (
        120,
        layout::CLOSED_ARROW_FILES[2],
        include_bytes!("closed/arrow_120.png"),
    ),
    (
        180,
        layout::CLOSED_ARROW_FILES[3],
        include_bytes!("closed/arrow_180.png"),
    ),
];

static CLOSER: OnceLock<Closer> = OnceLock::new();

struct Closer {
    mygui: MyGuiCalls,
    /// `None` where discovery did not find it; the rows are then still closed, but keep the enabled look.
    set_enabled: Option<FlagFn>,
    arrow: Option<Arrow>,
}

struct Arrow {
    folders: ContentFolders,
    /// `DLLModules\Retrofit`, as the game reads it.
    folder: CString,
    set_texture_name: TextFn,
    texture_size: TextureSizeFn,
    /// Each grey box's path as the game reads it, keyed by the width of the game's box.
    paths: Vec<(i32, CString)>,
    /// Whether the game knows Retrofit's folder.
    registered: AtomicBool,
    /// Whether the outcome of the first arrow was logged.
    said: AtomicBool,
}

/// Prepares the closed look. The grey arrow boxes are written into `folder` (`DLLModules\Retrofit`) when `arrow_sites`
/// were found; otherwise the log says why.
///
/// # Safety
/// `image` is the loaded exe in which discovery found the sites.
pub(crate) unsafe fn install(
    image: &Image,
    mygui: &MyGuiSites,
    client: &ClientPageSites,
    arrow_sites: Result<(&PieceLayerSites, &IconFolderSites), String>,
    folder: &Path,
) -> Result<(), String> {
    const OUTSIDE: &str = "a MyGUI function lies outside the game's exe";
    // SAFETY: the caller's contract.
    let mygui = unsafe { MyGuiCalls::at(image, mygui) }.ok_or(OUTSIDE)?;
    let set_enabled = match &client.set_enabled {
        Some(site) => Some(image.place(site.rva).ok_or(OUTSIDE)?),
        None => {
            log::line(
                "client page: the closed rows keep the enabled look, MyGUI's setEnabled is not found",
            );
            None
        }
    };
    // SAFETY: `Widget::setEnabled(this, bool)`, which discovery matched against the reference body.
    let set_enabled =
        set_enabled.map(|address| unsafe { mem::transmute::<usize, FlagFn>(address) });
    // SAFETY: the caller's contract.
    let arrow =
        arrow_sites.and_then(|(layers, icons)| unsafe { Arrow::at(image, layers, icons, folder) });
    let arrow = arrow
        .inspect_err(|why| {
            log::line(&format!(
                "client page: the closed dropdowns keep the game's yellow arrow, {why}"
            ))
        })
        .ok();
    let closer = Closer {
        mygui,
        set_enabled,
        arrow,
    };
    CLOSER
        .set(closer)
        .map_err(|_| "the closed look is readied already".to_owned())
}

/// Closes the dropdown under `slot`: the panel disabled, the value and the arrow box grey, and none of them taking the
/// mouse.
///
/// # Safety
/// `slot` is a live row's slot, on the main thread.
pub(crate) unsafe fn dropdown(slot: *mut c_void) {
    let Some(closer) = CLOSER.get() else {
        return;
    };
    // SAFETY: the caller's contract; each widget found is a live one under the slot.
    unsafe {
        let panel = closer.mygui.find_named(slot, PANEL_NAME);
        if let (false, Some(set_enabled)) = (panel.is_null(), closer.set_enabled) {
            set_enabled(panel, false);
        }
        let value = closer.mygui.find_named(slot, VALUE_NAME);
        // Only a TextBox has the colour setter, so check the type: this also runs on the game's own Multiplayer row.
        if let Ok(Some(text)) = closer.mygui.find_text_box(slot, VALUE_NAME) {
            closer.mygui.set_text_colour(text, &GREY);
        }
        let arrow = closer.mygui.find_named(slot, ARROW_NAME);
        if let (false, Some(grey)) = (arrow.is_null(), &closer.arrow) {
            grey.paint(arrow);
        }
        for widget in [panel, value, arrow] {
            if !widget.is_null() {
                closer.mygui.ignore_input(widget);
            }
        }
    }
}

/// Closes the On/Off row under `slot`, whose look shows `on`, or no known value for `None`. The selected button, or
/// both while the value is unknown, is disabled and the other enabled; neither takes the mouse. SettingsButton draws
/// its "disabled" state the same whether selected or not (it has no "disabled_checked"): a grey frame with its text in
/// `GREY`. So with no known value neither button looks selected, and a re-enabled button gets its state's text colour
/// back.
///
/// # Safety
/// As for `dropdown`, called after the row's look is set.
pub(crate) unsafe fn on_off(slot: *mut c_void, on: Option<bool>) {
    let Some(closer) = CLOSER.get() else {
        return;
    };
    for (name, is_on) in [(ON_NAME, true), (OFF_NAME, false)] {
        // SAFETY: the caller's contract.
        let button = unsafe { closer.mygui.find_named(slot, name) };
        if button.is_null() {
            continue;
        }
        let grey = on.is_none_or(|on| on == is_on);
        // SAFETY: a live button under the slot.
        unsafe {
            if let Some(set_enabled) = closer.set_enabled {
                set_enabled(button, !grey);
            }
            closer.mygui.ignore_input(button);
        }
    }
}

impl Arrow {
    /// # Safety
    /// As for `install`.
    unsafe fn at(
        image: &Image,
        layers: &PieceLayerSites,
        icons: &IconFolderSites,
        folder: &Path,
    ) -> Result<Self, String> {
        let outside = || "a function of the game's lies outside its exe".to_owned();
        // SAFETY: the caller's contract.
        let folders =
            unsafe { ContentFolders::at(icons, |rva| image.place(rva)) }.ok_or_else(outside)?;
        let set_texture_name = image
            .place(layers.set_texture_name.rva)
            .ok_or_else(outside)?;
        let texture_size = image.place(layers.texture_size.rva).ok_or_else(outside)?;
        write(folder)?;
        let paths = ARROWS
            .iter()
            .map(|&(width, file, _)| {
                let path = format!("{}/{file}", RETROFIT_VARIABLE.to_string_lossy());
                (
                    width,
                    CString::new(path).expect("the key and the file names hold no NUL"),
                )
            })
            .collect();
        let folder = CString::new(content_folder::game_path(folder)?)
            .map_err(|_| format!("{} holds a NUL", folder.display()))?;
        Ok(Self {
            folders,
            folder,
            // SAFETY: the functions discovery found with the reference's bodies, of these types.
            set_texture_name: unsafe { mem::transmute::<usize, TextFn>(set_texture_name) },
            // SAFETY: as above.
            texture_size: unsafe { mem::transmute::<usize, TextureSizeFn>(texture_size) },
            paths,
            registered: AtomicBool::new(false),
            said: AtomicBool::new(false),
        })
    }

    /// Puts the grey box matching the width of the game's box on `arrow`, unless it already has it.
    ///
    /// # Safety
    /// `arrow` is a live Button of the game's dropdown layout, on the main thread, with MyGUI up.
    unsafe fn paint(&self, arrow: *mut c_void) {
        // SAFETY: the caller's contract.
        let game = unsafe { mygui::skin_texture_name(arrow) };
        if self.paths.iter().any(|(_, path)| path.to_bytes() == game) {
            return;
        }
        // SAFETY: the caller's contract.
        let painted = CString::new(game)
            .map_err(|_| "the game's box has a name with a NUL".to_owned())
            .and_then(|game| unsafe { self.grey_of(&game) });
        let said = match &painted {
            Ok(path) => {
                // SAFETY: the caller's contract. `_setTextureName` takes the widget's SkinItem base and copies the
                // name.
                unsafe {
                    (self.set_texture_name)(
                        arrow.byte_add(WIDGET_SKIN_ITEM),
                        &MsvcString::over(path),
                    )
                };
                format!(
                    "client page: the closed dropdowns' arrow is grey, {}",
                    path.to_string_lossy()
                )
            }
            Err(why) => {
                format!("client page: the closed dropdowns keep the game's yellow arrow, {why}")
            }
        };
        if !self.said.swap(true, Ordering::Relaxed) {
            log::line(&said);
        }
    }

    /// The grey box that stands in for the game's box `game`, loaded into MyGUI, or why there is none.
    ///
    /// # Safety
    /// On the main thread, with MyGUI up.
    unsafe fn grey_of(&self, game: &CStr) -> Result<&CStr, String> {
        if !self.registered.load(Ordering::Relaxed) {
            // SAFETY: the caller's contract. A `false` result means another part of Retrofit registered the folder
            // first.
            unsafe { self.folders.register(RETROFIT_VARIABLE, &self.folder) }
                .ok_or("the game has no DirectoryManager yet")?;
            self.registered.store(true, Ordering::Relaxed);
        }
        // SAFETY: the caller's contract.
        let size = unsafe { self.size(game) };
        let path = (self.paths.iter())
            .find(|(width, _)| *width == size[0])
            .map(|(_, path)| path.as_c_str())
            .ok_or_else(|| {
                format!(
                    "none is {}x{} like {}",
                    size[0],
                    size[1],
                    game.to_string_lossy()
                )
            })?;
        // SAFETY: as above.
        let ours = unsafe { self.size(path) };
        if ours != size {
            return Err(format!(
                "{} reads {}x{}, not {}x{}",
                path.to_string_lossy(),
                ours[0],
                ours[1],
                size[0],
                size[1]
            ));
        }
        Ok(path)
    }

    /// # Safety
    /// As for `grey_of`.
    unsafe fn size(&self, texture: &CStr) -> [i32; 2] {
        let name = MsvcString::over(texture);
        // SAFETY: the caller's contract. getTextureSize loads the texture by name and keeps no pointer to it; the size
        // it returns lives in MyGUI's cache and is read before anything else runs.
        unsafe { *(self.texture_size)(&name, true) }
    }
}

/// Writes each grey box into `folder` unless it is already there. Returns the reason when it cannot.
fn write(folder: &Path) -> Result<(), String> {
    for (_, file, bytes) in ARROWS {
        let path = folder.join(file);
        if fs::read(&path).ok().as_deref() != Some(bytes) {
            fs::write(&path, bytes)
                .map_err(|error| format!("{} could not be written: {error}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_grey_box_is_the_size_of_the_games_box_it_stands_in_for() {
        for (width, file, bytes) in ARROWS {
            // A PNG's IHDR: the width and the height, big-endian, at bytes 16 and 20.
            let side =
                |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{file}");
            assert_eq!(side(16), width as u32, "{file}");
            // The game's boxes keep a 90:51 aspect, rounded up to whole pixels.
            assert_eq!(side(20), (width as u32 * 51).div_ceil(90), "{file}");
        }
    }
}
