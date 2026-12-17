//! The MODS panel's text and pictures for each part of Retrofit: the row's name and summary line, the card's
//! description and includes list, and the picture. The text is English, like the game's own menu captions. Each
//! description is pre-split into lines short enough for the card in the game's text font.
//!
//! A part's picture is one of the game's own GUI images, referenced by the game's file name, drawn either on top of
//! Retrofit's blueprint grid or filling its frame. Retrofit ships no copy of the game's art.

use crate::features::Part;

/// A part as the panel presents it.
#[derive(Debug)]
pub struct Entry {
    pub name: &'static str,
    /// The summary line under the row's name.
    pub line: &'static str,
    /// The card's description, line by line.
    pub description: &'static [&'static str],
    pub includes: &'static [&'static str],
    pub picture: Picture,
}

/// One of the game's GUI images: its file name, its size (in the 1920x1080 folder when each resolution has its own
/// copy), how many pixels of its height are shown from the top, and whether it fills its frame, cropped to the frame's
/// shape, or sits whole on the grid.
#[derive(Debug, PartialEq, Eq)]
pub struct Picture {
    pub texture: &'static str,
    pub size: [i32; 2],
    pub shown_height: i32,
    pub fills: bool,
}

/// One entry per part, in `Part::ALL` order.
pub static ENTRIES: [Entry; 3] = [
    Entry {
        name: "Optimization",
        line: "Faster physics and smoother frames",
        description: &[
            "Retrofit's physics solver, frame-time fixes and",
            "the faster Lua engine. Off means the game runs",
            "as it does without Retrofit.",
        ],
        includes: &[
            "Faster physics solver",
            "LuaJIT for game scripts",
            "Keep Advanced setting",
        ],
        picture: Picture {
            texture: "icon_handbook_gasengine.png",
            size: [114, 114],
            shown_height: 114,
            fills: false,
        },
    },
    Entry {
        name: "Outfit",
        line: "Community skins and a None backpack",
        description: &[
            "Outfit skins that players publish in the Steam",
            "Workshop, seen by everyone with Retrofit. Off",
            "brings back the game's own picks.",
        ],
        includes: &[
            "Community skins",
            "Other players' skins",
            "None in Backpack",
            "Male/Female button fix",
        ],
        picture: Picture {
            texture: "gui_challengemode_unlock_dress.png",
            size: [420, 420],
            shown_height: 420,
            fills: false,
        },
    },
    Entry {
        name: "Maps and Editors",
        line: "Worlds past 64 cells, editor draw distance",
        description: &[
            "Big worlds open in the World Builder only while",
            "this is on. Off, the game loads them whole: an",
            "empty 256 x 256 takes about 15 GB of memory.",
        ],
        includes: &[
            "Worlds past 64 cells a side",
            "Longer editor draw distance",
            "Play from the World Builder",
            "Tile Builder sizes and Play",
        ],
        // Below row 230 the image has the blurred band the game prints a world's name on.
        picture: Picture {
            texture: "tumb_terrain_custom.png",
            size: [310, 310],
            shown_height: 230,
            fills: true,
        },
    },
];

pub fn entry(part: Part) -> &'static Entry {
    match part {
        Part::Optimization => &ENTRIES[0],
        Part::Outfit => &ENTRIES[1],
        Part::Maps => &ENTRIES[2],
    }
}

/// The card subtitle, the same for every part.
pub fn subtitle() -> String {
    format!("Part of Retrofit {}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::mods_menu::layout::body::{DESCRIPTION_LINES, INCLUDES};

    /// The longest description line, in characters, that fits the card in the game's text font.
    const MOST_LINE_CHARS: usize = 50;

    #[test]
    fn every_part_has_its_entry_in_the_parts_order() {
        assert_eq!(ENTRIES.len(), Part::ALL.len());
        for (index, part) in Part::ALL.into_iter().enumerate() {
            assert!(std::ptr::eq(entry(part), &ENTRIES[index]), "{part:?}");
        }
    }

    #[test]
    fn every_entry_fits_its_card_and_names_its_own_pictures() {
        for entry in &ENTRIES {
            let lines = entry.description;
            assert!(
                (1..=DESCRIPTION_LINES).contains(&lines.len()),
                "{}",
                entry.name
            );
            assert!(
                lines
                    .iter()
                    .all(|line| line.len() <= MOST_LINE_CHARS && *line == line.trim()),
                "{}: {lines:?}",
                entry.name
            );
            assert!(
                (1..=INCLUDES).contains(&entry.includes.len()),
                "{}",
                entry.name
            );
            let picture = &entry.picture;
            assert!(picture.texture.ends_with(".png"), "{}", entry.name);
            assert!(
                (1..=picture.size[1]).contains(&picture.shown_height),
                "{}",
                entry.name
            );
        }
        let mut textures: Vec<&str> = ENTRIES.iter().map(|entry| entry.picture.texture).collect();
        textures.sort_unstable();
        textures.dedup();
        assert_eq!(textures.len(), ENTRIES.len(), "no picture shared");
    }

    #[test]
    #[ignore = "needs the game: RETROFIT_GAME_DIR=<the folder holding Data>"]
    fn every_picture_is_the_games_at_its_size_in_the_gui_folder_or_in_every_resolution_folder() {
        let game = std::path::PathBuf::from(
            std::env::var("RETROFIT_GAME_DIR").expect("RETROFIT_GAME_DIR"),
        );
        let gui = game.join("Data/Gui");
        let resolutions = gui.join("Resolutions");
        let size_of = |path: &std::path::Path| {
            let bytes = std::fs::read(path).expect("the picture");
            assert_eq!(&bytes[12..16], b"IHDR", "{}", path.display());
            [16, 20].map(|at: usize| {
                i32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
            })
        };
        for folder in RESOLUTIONS {
            let icon = super::super::panel::RETRY_ICON.to_str().expect("ASCII");
            let found = (walk(&resolutions.join(folder)).iter())
                .filter(|path| path.file_name().is_some_and(|name| name == icon))
                .count();
            assert_eq!(found, 1, "the RETRY UPDATE button's {icon} in {folder}");
        }
        for entry in &ENTRIES {
            let picture = &entry.picture;
            let shared = gui.join(picture.texture);
            if shared.is_file() {
                assert_eq!(size_of(&shared), picture.size, "{}", picture.texture);
                continue;
            }
            for folder in RESOLUTIONS {
                let found: Vec<std::path::PathBuf> = walk(&resolutions.join(folder))
                    .into_iter()
                    .filter(|path| path.file_name().is_some_and(|name| name == picture.texture))
                    .collect();
                assert_eq!(found.len(), 1, "{} in {folder}: {found:?}", picture.texture);
                if folder == "1920x1080" {
                    assert_eq!(size_of(&found[0]), picture.size, "{}", picture.texture);
                }
            }
        }
    }

    const RESOLUTIONS: [&str; 4] = ["1280x720", "1920x1080", "2560x1440", "3840x2160"];

    /// Every file under `folder`, at any depth.
    fn walk(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(folder).expect("a game folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                files.extend(walk(&path));
            } else {
                files.push(path);
            }
        }
        files
    }
}
