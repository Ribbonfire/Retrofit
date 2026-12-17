//! Finding the player's community skins. First every skin item in `DLLModules\Retrofit\skins_dev`, a skin maker's own
//! folder that is never published, then the subscribed ones among the Workshop items Steam keeps for the game. Both
//! folders hold items by Workshop id, as Steam's does. Steam also keeps items the player unsubscribed from and items
//! downloaded for another player's look; those are not the player's.

use std::path::{Path, PathBuf};

use retrofit_skins::files::Skin;
use retrofit_skins::scan::{self, Scan};
use retrofit_update::{layout, workshop};

use crate::{log, steam};

const DEV_FOLDER: &str = "skins_dev";

/// The player's skins, in the order their folders are read. `modules_dir` is `DLLModules`. Call only after the game
/// has initialized Steam.
pub fn find(modules_dir: &Path) -> Vec<Skin> {
    let [dev, workshop] = folders(modules_dir);
    let read = |folder: Option<PathBuf>, keep: fn(Vec<u64>) -> Vec<u64>| {
        folder.map_or_else(Vec::new, |folder| {
            let scan = scan::scan(&folder, keep);
            for line in lines(&folder, &scan) {
                log::line(&line);
            }
            scan.skins
        })
    };
    let dev = read(dev, |items| items);
    let workshop = read(workshop, |items| subscribed(items, steam::item_state));
    let (skins, passed) = without_copies(dev, workshop);
    for item in passed {
        log::line(&format!(
            "skins: item {item} passed over: {DEV_FOLDER} has a copy of it, by its localId"
        ));
    }
    skins
}

/// Every skin folder on disk, the player's or not, with its Workshop item, in `find`'s order.
pub fn on_disk(modules_dir: &Path) -> Vec<(u64, PathBuf)> {
    (folders(modules_dir).into_iter().flatten())
        .flat_map(|folder| scan::skin_folders(&folder))
        .collect()
}

// The skin maker's own folder, and the Workshop's when the game is installed in a Steam library.
fn folders(modules_dir: &Path) -> [Option<PathBuf>; 2] {
    [
        Some(layout::folder(modules_dir).join(DEV_FOLDER)),
        modules_dir.parent().and_then(workshop::content_folder),
    ]
}

// The items the player is subscribed to, by Steam's `EItemState` bits. If Steam knows none of them (it answers 0 or
// nothing), it cannot tell, and every item is kept.
fn subscribed(items: Vec<u64>, state: impl Fn(u64) -> Result<Option<u32>, String>) -> Vec<u64> {
    let states: Vec<u32> = (items.iter())
        .map(|&item| state(item).ok().flatten().unwrap_or_default())
        .collect();
    if states.iter().all(|&state| state == 0) {
        return items;
    }
    (items.into_iter().zip(states))
        .filter(|(_, state)| state & steam::SUBSCRIBED != 0)
        .map(|(item, _)| item)
        .collect()
}

// `dev`'s skins, then `workshop`'s minus those `dev` has a copy of (same item id or localId), so a skin maker can test
// a new version while subscribed to the published one. Also returns the items passed over.
fn without_copies(dev: Vec<Skin>, workshop: Vec<Skin>) -> (Vec<Skin>, Vec<u64>) {
    let (copies, others): (Vec<_>, Vec<_>) = workshop.into_iter().partition(|skin| {
        (dev.iter())
            .any(|own| own.item == skin.item || own.local_id.eq_ignore_ascii_case(&skin.local_id))
    });
    let passed = copies.iter().map(|skin| skin.item).collect();
    (dev.into_iter().chain(others).collect(), passed)
}

// One log line per finding of a scan of `folder`; none for a folder with no skins.
fn lines(folder: &Path, scan: &Scan) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(why) = &scan.unreadable {
        lines.push(format!(
            "skins: {} could not be read: {why}",
            folder.display()
        ));
    }
    for skin in &scan.skins {
        lines.push(format!(
            "skins: item {} with {} piece{} from {}",
            skin.item,
            skin.pieces.len(),
            if skin.pieces.len() == 1 { "" } else { "s" },
            skin.folder.display()
        ));
        lines.extend((skin.notes.iter()).map(|note| format!("skins: item {}: {note}", skin.item)));
    }
    lines.extend(
        (scan.refused.iter()).map(|(item, why)| format!("skins: item {item} refused, {why}")),
    );
    lines
}

#[cfg(test)]
mod tests {
    use retrofit_skins::scan::Scan;

    use super::*;

    const KEY: &str = "0b0c0d0e-0000-4000-8000-000000000001";
    const OTHER: &str = "0b0c0d0e-0000-4000-8000-000000000002";

    fn skin(item: u64, local_id: &str) -> Skin {
        Skin {
            item,
            folder: PathBuf::from(format!(r"D:\workshop\{item}")),
            local_id: local_id.to_owned(),
            pieces: Vec::new(),
            notes: Vec::new(),
            stamp: 0,
        }
    }

    #[test]
    fn the_skin_makers_folder_comes_before_the_workshops() {
        let modules = Path::new(r"D:\Steam\steamapps\common\Scrap Mechanic\Release\DLLModules");
        assert_eq!(
            folders(modules),
            [
                Some(layout::folder(modules).join("skins_dev")),
                Some(PathBuf::from(r"D:\Steam\steamapps\workshop\content\387990")),
            ]
        );
        let copy = Path::new(r"D:\Copies\Scrap Mechanic\Release\DLLModules");
        assert_eq!(
            folders(copy),
            [Some(layout::folder(copy).join("skins_dev")), None]
        );
    }

    #[test]
    fn of_the_items_steam_keeps_only_the_subscribed_are_the_players() {
        // Steam's answers: subscribed and installed, installed for another player's look, unsubscribed long ago, and
        // one it fails on.
        let state = |item| match item {
            1 => Ok(Some(5)),
            2 => Ok(Some(4)),
            3 => Ok(Some(0)),
            _ => Err("no Steam".to_owned()),
        };
        assert_eq!(subscribed(vec![1, 2, 3, 4], state), [1]);
        assert!(
            subscribed(vec![2, 3], state).is_empty(),
            "an installed one tells that Steam knows"
        );
        assert_eq!(subscribed(vec![3, 4], state), [3, 4]);
        assert_eq!(subscribed(vec![3, 4], |_| Ok(None)), [3, 4]);
    }

    #[test]
    fn a_workshop_skin_gives_way_to_the_skin_makers_copy_by_id_or_local_id() {
        let dev = vec![skin(1, KEY)];
        let workshop = vec![skin(1, OTHER), skin(2, &KEY.to_uppercase()), skin(3, OTHER)];
        let (skins, passed) = without_copies(dev, workshop);
        let kept: Vec<(u64, &str)> = (skins.iter())
            .map(|skin| (skin.item, skin.local_id.as_str()))
            .collect();
        assert_eq!(kept, [(1, KEY), (3, OTHER)]);
        assert_eq!(passed, [1, 2]);
        let (skins, passed) = without_copies(Vec::new(), vec![skin(2, KEY), skin(3, KEY)]);
        assert_eq!(
            (skins.len(), passed.len()),
            (2, 0),
            "two items, one localId"
        );
    }

    #[test]
    fn a_folder_with_no_skin_says_nothing() {
        assert!(lines(Path::new("D:/none"), &Scan::default()).is_empty());
    }

    #[test]
    fn each_skin_its_notes_and_each_refusal_are_said() {
        let scan = Scan {
            skins: vec![Skin {
                notes: vec!["piece 2 left out: no icon".to_owned()],
                ..skin(42, KEY)
            }],
            refused: vec![(7, "no description.json".to_owned())],
            unreadable: Some("access denied".to_owned()),
        };
        assert_eq!(
            lines(Path::new(r"D:\workshop"), &scan),
            [
                r"skins: D:\workshop could not be read: access denied",
                r"skins: item 42 with 0 pieces from D:\workshop\42",
                "skins: item 42: piece 2 left out: no icon",
                "skins: item 7 refused, no description.json",
            ]
        );
    }
}
