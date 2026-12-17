//! The MODS button in the main menu, which opens Retrofit's panel. It takes EXIT GAME's place and moves EXIT GAME one
//! step down.

use std::path::Path;

use retrofit_update::layout;

use super::Game;
use crate::hooks::content_folder::ContentFolders;
use crate::hooks::mods_menu::{self, PictureFolder};
use crate::log;
use crate::module::Pinned;

/// Puts the button into the main menu, logs whether it went in and returns that. The Workshop items' pictures go into
/// Retrofit's folder in `modules_dir`.
pub fn install(pinned: &Pinned, game: &Game, modules_dir: &Path) -> bool {
    let installed = game
        .places
        .mods_menu
        .as_ref()
        .map_err(super::missing_reason)
        .and_then(|sites| {
            let pictures = picture_folder(game, modules_dir)
                .inspect_err(|why| log::line(&format!("workshop pictures: none, {why}")))
                .ok();
            // SAFETY: discovery found the sites in the loaded exe.
            unsafe { mods_menu::install(pinned, &game.image, sites, pictures) }
                .map_err(|error| error.to_string())
        });
    log::line(&match &installed {
        Ok(()) => "mods button: in the main menu, in EXIT GAME's place".to_owned(),
        Err(why) => format!("mods button: none, {why}"),
    });
    installed.is_ok()
}

/// The pictures' folder, registered through the same game function as the editor's Play icon.
fn picture_folder(game: &Game, modules_dir: &Path) -> Result<PictureFolder, String> {
    let sites = game
        .places
        .editor_play
        .as_ref()
        .and_then(|play| play.icon_folder.as_ref())
        .map_err(super::missing_reason)?;
    let address = |rva| game.image.place(rva);
    // SAFETY: discovery found the sites in the loaded exe.
    let folders = unsafe { ContentFolders::at(sites, address) }
        .ok_or("the game's folder registration lies outside its exe")?;
    let folder = layout::folder(modules_dir).join(layout::PICTURES_FOLDER);
    PictureFolder::new(folders, &folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_binary_has_no_menu_so_it_says_none_and_why() {
        let pinned = crate::module::pin_self().expect("the test binary pins itself");
        let (in_the_menu, lines) = log::capture::lines(|| {
            install(&pinned, &super::super::test_game(), Path::new("DLLModules"))
        });
        assert!(!in_the_menu);
        assert!(
            matches!(&lines[..], [line] if line.starts_with("mods button: none, ")),
            "{lines:?}"
        );
    }
}
