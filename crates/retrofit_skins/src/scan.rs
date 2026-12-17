//! Finds the skins among the game's downloaded Workshop items, one folder per item id under
//! `steamapps/workshop/content/387990`.
//!
//! Steam leaves an item's folder behind after the player unsubscribes, so the caller decides which items are read.
//! Items are read in id order, so the same folder always gives the same result.

use std::io;
use std::path::{Path, PathBuf};

use crate::files::{Skin, read_skin};
use crate::limits::{ITEMS, MANIFEST_NAME};

#[derive(Debug, Default)]
pub struct Scan {
    pub skins: Vec<Skin>,
    /// Items that have a manifest but were refused, with the reason.
    pub refused: Vec<(u64, String)>,
    /// The error if the folder itself could not be read. A missing folder (no items yet) is not an error.
    pub unreadable: Option<String>,
}

/// Reads the skins in `content`. `keep` receives every item id found and returns the ones to read.
pub fn scan(content: &Path, keep: impl FnOnce(Vec<u64>) -> Vec<u64>) -> Scan {
    let mut scan = Scan::default();
    let items = match items(content) {
        Ok(items) => items,
        Err(error) => {
            scan.unreadable = Some(error.to_string());
            return scan;
        }
    };
    for item in keep(items) {
        match read_skin(item, &content.join(item.to_string())) {
            None => {}
            Some(Err(why)) => scan.refused.push((item, why)),
            Some(Ok(_)) if scan.skins.len() == ITEMS => {
                scan.refused
                    .push((item, format!("over {ITEMS} skin items; left out")));
            }
            Some(Ok(skin)) => scan.skins.push(skin),
        }
    }
    scan
}

/// Every item folder in `content` that has a manifest, valid or not. Empty if `content` cannot be read.
pub fn skin_folders(content: &Path) -> Vec<(u64, PathBuf)> {
    (items(content).unwrap_or_default().into_iter())
        .map(|item| (item, content.join(item.to_string())))
        .filter(|(_, folder)| folder.join(MANIFEST_NAME).is_file())
        .collect()
}

// Item ids in `content`, sorted. A missing folder gives an empty list.
fn items(content: &Path) -> io::Result<Vec<u64>> {
    let entries = match std::fs::read_dir(content) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut items: Vec<u64> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| item_id(&entry.file_name().to_string_lossy()))
        .collect();
    items.sort_unstable();
    Ok(items)
}

// Steam names an item's folder by its id in canonical decimal: digits only, no leading zero.
fn item_id(name: &str) -> Option<u64> {
    let digits =
        !name.is_empty() && name.len() <= 20 && name.bytes().all(|byte| byte.is_ascii_digit());
    if !digits || name.starts_with('0') {
        return None;
    }
    name.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::files::tests::{Folder, write_skin};

    #[test]
    fn only_folders_named_by_an_id_are_read_in_id_order() {
        let folder = Folder::new("scan_order");
        write_skin(
            &folder.0.join("300"),
            "00000000-0000-0000-0000-000000000003",
        );
        write_skin(&folder.0.join("20"), "00000000-0000-0000-0000-000000000002");
        write_skin(
            &folder.0.join("x100"),
            "00000000-0000-0000-0000-000000000004",
        );
        write_skin(&folder.0.join("0"), "00000000-0000-0000-0000-000000000005");
        fs::create_dir_all(folder.0.join("400")).expect("a folder for the test");
        fs::write(folder.0.join("500"), b"a file").expect("a file for the test");
        let scan = scan(&folder.0, |items| items);
        let items: Vec<u64> = scan.skins.iter().map(|skin| skin.item).collect();
        assert_eq!(items, [20, 300]);
        assert!(scan.refused.is_empty(), "{:?}", scan.refused);
        assert_eq!(scan.unreadable, None);
        assert_eq!(
            skin_folders(&folder.0),
            [(20, folder.0.join("20")), (300, folder.0.join("300"))]
        );
    }

    #[test]
    fn only_the_items_the_caller_keeps_are_read() {
        let folder = Folder::new("scan_kept");
        for item in ["1", "2", "3"] {
            write_skin(&folder.0.join(item), "0a1b2c3d-4e5f-6789-abcd-ef0123456789");
        }
        let scan = scan(&folder.0, |items| {
            assert_eq!(items, [1, 2, 3]);
            vec![1, 3]
        });
        let items: Vec<u64> = scan.skins.iter().map(|skin| skin.item).collect();
        assert_eq!(items, [1, 3], "one localId on both takes neither out");
    }

    #[test]
    fn skins_past_the_limit_are_left_out_by_id_order() {
        let folder = Folder::new("scan_limit");
        for item in 1..=ITEMS as u64 + 1 {
            write_skin(
                &folder.0.join(item.to_string()),
                &format!("00000000-0000-0000-0000-{item:012}"),
            );
        }
        let scan = scan(&folder.0, |items| items);
        assert_eq!(scan.skins.len(), ITEMS);
        assert_eq!(scan.skins.last().map(|skin| skin.item), Some(ITEMS as u64));
        assert_eq!(
            scan.refused,
            [(
                ITEMS as u64 + 1,
                format!("over {ITEMS} skin items; left out")
            )]
        );
    }

    #[test]
    fn no_folder_is_no_skins_and_no_complaint() {
        let scan = scan(Path::new("no-such-workshop-folder"), |items| items);
        assert!(scan.skins.is_empty() && scan.refused.is_empty() && scan.unreadable.is_none());
    }

    #[test]
    fn an_id_is_decimal_and_not_zero() {
        assert_eq!(item_id("3848801747"), Some(3_848_801_747));
        assert_eq!(item_id("18446744073709551615"), Some(u64::MAX));
        for name in [
            "",
            "0",
            "18446744073709551616",
            "+5",
            "5 ",
            "1e3",
            "007",
            "\u{663}",
        ] {
            assert_eq!(item_id(name), None, "{name:?}");
        }
    }
}
