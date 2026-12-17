//! Retrofit's Steam Workshop item: where Steam keeps it and whether it is on disk.
//!
//! The core runs only while the item is on disk, and the setup waits for it after sending the player to its page.
//!
//! ```text
//! <library>\steamapps\common\Scrap Mechanic\Release\ScrapMechanic.exe   the game
//! <library>\steamapps\workshop\content\387990\<item>\                    a subscribed item, as Steam keeps it
//! <library>\steamapps\workshop\downloads\387990\<item>\                  an item Steam is downloading
//! ```
//!
//! Steam keeps a game's items in the library the game is installed in, so the folder is found from the game's own
//! path, the same way SM RTX finds its item. The item is recognised by its contents, a manifest signed under this
//! build's key (the same `retrofit-update.txt` and signature a feed publishes), never by its folder name alone. Any
//! version passes, since an item Steam has not updated yet is still the player's subscription. So does an item Steam is
//! downloading, which is how an update right after a publish looks when the game starts.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::manifest::{self, Manifest};
use crate::{disk, verify};

/// Scrap Mechanic's Steam app id.
pub const APP_ID: u32 = 387_990;

/// The item this build is bound to, from `RETROFIT_WORKSHOP_ITEM` at build time (xtask sets it for the builds published
/// to the Workshop items). Local development builds have none and run without an item.
pub const ITEM: Option<u64> = item_id(option_env!("RETROFIT_WORKSHOP_ITEM"));

const _: () = assert!(
    ITEM.is_none() || (verify::CARRIES_KEY && !verify::UNDER_TEST_KEY),
    "a build bound to a Workshop item needs the DEV key or a release key: without one it never finds its item, and the \
     test key is open"
);

/// What is on disk for an item.
#[derive(Debug, PartialEq, Eq)]
pub enum Presence {
    /// The item's folder holds a manifest signed under this build's key.
    Present { folder: PathBuf, manifest: Manifest },
    /// Steam is downloading the item: a new subscription, or an update.
    Downloading,
    /// Nothing on disk for the item; the string says why, for the log.
    Absent(String),
    /// The item's folder exists but holds no manifest signed under this build's key; the string says why, for the log.
    Refused(String),
}

/// What is on disk for `item`, for the game whose `Release` folder is `release`.
pub fn presence(release: &Path, item: u64) -> Presence {
    let Some(steamapps) = steamapps(release) else {
        return Presence::Absent(format!(
            "the game in {} is not in a Steam library",
            release.display()
        ));
    };
    let folder = content_dir(steamapps, item);
    let refusal = match signed_manifest(&folder) {
        Ok(manifest) => return Presence::Present { folder, manifest },
        Err(refusal) => refusal,
    };
    if download_dir(steamapps, item).is_dir() {
        return Presence::Downloading;
    }
    match fs::metadata(&folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Presence::Absent(format!("{} does not exist", folder.display()))
        }
        Err(error) => Presence::Refused(format!("{}: {error}", folder.display())),
        Ok(found) if !found.is_dir() => {
            Presence::Refused(format!("{} is not a folder", folder.display()))
        }
        Ok(_) => Presence::Refused(format!("{}: {refusal}", folder.display())),
    }
}

/// Whether the game whose `Release` folder is `release` sits where a Steam library installs it, so its Workshop items
/// can be found next to it.
pub fn in_library(release: &Path) -> bool {
    steamapps(release).is_some()
}

/// Where Steam keeps `item` for the game whose `Release` folder is `release`, whatever the folder holds, or `None` when
/// the game is not in a Steam library. Files the item carries besides the core are read from here.
pub fn item_folder(release: &Path, item: u64) -> Option<PathBuf> {
    steamapps(release).map(|steamapps| content_dir(steamapps, item))
}

/// Where Steam keeps every Workshop item of the game whose `Release` folder is `release`, one folder per item named by
/// its id, or `None` when the game is not in a Steam library.
pub fn content_folder(release: &Path) -> Option<PathBuf> {
    steamapps(release).map(|steamapps| workshop_root(steamapps, "content"))
}

/// `<library>\steamapps` for the game whose `Release` folder is `release`, when the game is where Steam installs it.
fn steamapps(release: &Path) -> Option<&Path> {
    let common = release.parent()?.parent()?;
    let steamapps = common.parent()?;
    let named = |path: &Path, name: &str| {
        path.file_name()
            .is_some_and(|found| found.eq_ignore_ascii_case(name))
    };
    (named(common, "common") && named(steamapps, "steamapps")).then_some(steamapps)
}

fn content_dir(steamapps: &Path, item: u64) -> PathBuf {
    workshop_dir(steamapps, "content", item)
}

fn download_dir(steamapps: &Path, item: u64) -> PathBuf {
    workshop_dir(steamapps, "downloads", item)
}

fn workshop_dir(steamapps: &Path, kind: &str, item: u64) -> PathBuf {
    workshop_root(steamapps, kind).join(item.to_string())
}

fn workshop_root(steamapps: &Path, kind: &str) -> PathBuf {
    steamapps
        .join("workshop")
        .join(kind)
        .join(APP_ID.to_string())
}

// The manifest in `folder`, once its signature verifies; nothing in it is parsed before that.
fn signed_manifest(folder: &Path) -> Result<Manifest, String> {
    let read = |name: &str, most: usize| {
        disk::read_at_most(&folder.join(name), most as u64)
            .map_err(|error| format!("{name}: {error}"))
    };
    let manifest = read(manifest::FILE, manifest::MOST_BYTES)?;
    if manifest.len() > manifest::MOST_BYTES {
        return Err(format!(
            "{} is longer than {} bytes",
            manifest::FILE,
            manifest::MOST_BYTES
        ));
    }
    let signature = read(verify::FILE, verify::MOST_BYTES)?;
    verify::check(&manifest, &signature).map_err(|error| format!("{}: {error}", manifest::FILE))?;
    Manifest::parse(&manifest).map_err(|error| error.to_string())
}

// Parses `RETROFIT_WORKSHOP_ITEM` as a decimal id; anything else fails the build.
const fn item_id(text: Option<&str>) -> Option<u64> {
    let Some(text) = text else {
        return None;
    };
    let digits = text.as_bytes();
    assert!(
        !digits.is_empty(),
        "RETROFIT_WORKSHOP_ITEM is empty, not a Workshop item id"
    );
    let mut id: u64 = 0;
    let mut at = 0;
    while at < digits.len() {
        let digit = digits[at];
        assert!(
            digit.is_ascii_digit(),
            "RETROFIT_WORKSHOP_ITEM holds a character that is not a digit"
        );
        id = match id.checked_mul(10) {
            Some(id) => id,
            None => panic!("RETROFIT_WORKSHOP_ITEM is longer than a Workshop item id"),
        };
        id = match id.checked_add((digit - b'0') as u64) {
            Some(id) => id,
            None => panic!("RETROFIT_WORKSHOP_ITEM is longer than a Workshop item id"),
        };
        at += 1;
    }
    assert!(
        id != 0,
        "RETROFIT_WORKSHOP_ITEM is 0, not a Workshop item id"
    );
    Some(id)
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    const ITEM: u64 = 3_810_075_046;

    /// A Steam library in the temp folder with Scrap Mechanic installed; removed when dropped.
    struct Library(TestFolder);

    impl Library {
        fn new(name: &str) -> Self {
            let root = TestFolder::new(name);
            let library = Self(root);
            fs::create_dir_all(library.release()).expect("a temp game folder");
            library
        }

        fn steamapps(&self) -> PathBuf {
            self.0.join("steamapps")
        }

        fn release(&self) -> PathBuf {
            self.steamapps()
                .join("common")
                .join("Scrap Mechanic")
                .join("Release")
        }

        fn item(&self, item: u64) -> PathBuf {
            let folder = content_dir(&self.steamapps(), item);
            fs::create_dir_all(&folder).expect("an item folder");
            folder
        }

        fn downloading(&self, item: u64) {
            fs::create_dir_all(download_dir(&self.steamapps(), item)).expect("a download folder");
        }
    }

    // Tests in a DEV-key build sign nothing: the DEV private key is not available to them.
    #[cfg(any(feature = "test-key", not(feature = "dev-key")))]
    const MANIFEST: &str = "product retrofit\r\nversion 0.4.1\r\nloader_abi 1\r\n\
        file retrofit_core.dll 734208 0000000000000000000000000000000000000000000000000000000000000000\r\n\
        asset retrofit_core-0.4.1.dll\r\n";

    #[test]
    fn the_library_is_found_from_the_release_folder_whatever_the_case() {
        let release = Path::new(r"D:\Games\SteamApps\Common\Scrap Mechanic\Release");
        assert_eq!(steamapps(release), Some(Path::new(r"D:\Games\SteamApps")));
        assert!(in_library(release));
        assert_eq!(
            content_dir(Path::new(r"D:\Games\steamapps"), ITEM),
            Path::new(r"D:\Games\steamapps\workshop\content\387990\3810075046")
        );
        assert_eq!(
            item_folder(release, ITEM),
            Some(PathBuf::from(
                r"D:\Games\SteamApps\workshop\content\387990\3810075046"
            ))
        );
        assert_eq!(
            content_folder(release),
            Some(PathBuf::from(r"D:\Games\SteamApps\workshop\content\387990"))
        );
    }

    #[test]
    fn a_game_outside_a_steam_library_has_no_item() {
        for release in [
            r"D:\Copies\Scrap Mechanic\Release",
            r"D:\steamapps\Scrap Mechanic\Release",
            r"D:\Release",
            r"Release",
        ] {
            assert_eq!(steamapps(Path::new(release)), None, "{release}");
            assert!(!in_library(Path::new(release)), "{release}");
            assert_eq!(item_folder(Path::new(release), ITEM), None, "{release}");
            assert_eq!(content_folder(Path::new(release)), None, "{release}");
        }
        let library = Library::new("outside");
        let copy = library.0.join("Scrap Mechanic").join("Release");
        assert!(
            matches!(presence(&copy, ITEM), Presence::Absent(why) if why.contains("not in a Steam library"))
        );
    }

    #[test]
    fn an_unsubscribed_item_is_absent_even_beside_another_items_folder() {
        let library = Library::new("absent");
        assert!(
            matches!(presence(&library.release(), ITEM), Presence::Absent(why) if why.contains("does not exist"))
        );
        library.item(ITEM + 1);
        assert!(matches!(
            presence(&library.release(), ITEM),
            Presence::Absent(_)
        ));
    }

    #[test]
    fn an_item_steam_is_downloading_counts_whatever_its_folder_holds() {
        let library = Library::new("downloading");
        library.downloading(ITEM);
        assert_eq!(presence(&library.release(), ITEM), Presence::Downloading);
        fs::write(library.item(ITEM).join(manifest::FILE), b"half written").expect("a manifest");
        assert_eq!(presence(&library.release(), ITEM), Presence::Downloading);
    }

    #[test]
    fn a_folder_without_a_manifest_or_a_file_in_its_place_is_refused() {
        let library = Library::new("empty");
        let folder = library.item(ITEM);
        assert!(
            matches!(presence(&library.release(), ITEM), Presence::Refused(why) if why.contains(manifest::FILE))
        );
        fs::remove_dir(&folder).expect("the folder removed");
        fs::write(&folder, b"").expect("a file in its place");
        assert!(
            matches!(presence(&library.release(), ITEM), Presence::Refused(why) if why.contains("is not a folder"))
        );
    }

    #[test]
    fn the_id_is_read_from_digits_only() {
        assert_eq!(item_id(None), None);
        assert_eq!(item_id(Some("3810075045")), Some(3_810_075_045));
        assert_eq!(item_id(Some("18446744073709551615")), Some(u64::MAX));
    }

    #[test]
    #[should_panic(expected = "not a digit")]
    fn an_id_with_a_letter_stops_the_build() {
        item_id(Some("38100x5045"));
    }

    #[test]
    #[should_panic(expected = "longer than a Workshop item id")]
    fn an_id_past_u64_stops_the_build() {
        item_id(Some("18446744073709551616"));
    }

    #[test]
    #[should_panic(expected = "is empty")]
    fn an_empty_id_stops_the_build() {
        item_id(Some(""));
    }

    #[test]
    #[should_panic(expected = "is 0")]
    fn a_zero_id_stops_the_build() {
        item_id(Some("0"));
    }

    #[cfg(not(any(feature = "test-key", feature = "dev-key")))]
    #[test]
    fn a_release_refuses_an_item_the_open_test_key_signs() {
        let library = Library::new("release");
        let folder = library.item(ITEM);
        fs::write(folder.join(manifest::FILE), MANIFEST).expect("a manifest");
        let signature = verify::test_key::sign(verify::Purpose::Manifest, MANIFEST.as_bytes());
        fs::write(folder.join(verify::FILE), signature).expect("a signature");
        assert!(matches!(
            presence(&library.release(), ITEM),
            Presence::Refused(_)
        ));
    }

    #[cfg(feature = "test-key")]
    mod signed {
        use super::*;
        use crate::verify::test_key;

        fn publish(folder: &Path, manifest: &str) {
            fs::write(folder.join(manifest::FILE), manifest).expect("a manifest");
            let signature = test_key::sign(verify::Purpose::Manifest, manifest.as_bytes());
            fs::write(folder.join(verify::FILE), signature).expect("a signature");
        }

        #[test]
        fn a_signed_item_is_present_with_its_manifest() {
            let library = Library::new("present");
            let folder = library.item(ITEM);
            publish(&folder, MANIFEST);
            assert_eq!(
                presence(&library.release(), ITEM),
                Presence::Present {
                    folder,
                    manifest: Manifest::parse(MANIFEST.as_bytes()).expect("parsed"),
                }
            );
        }

        #[test]
        fn a_library_path_beyond_ascii_is_read() {
            let library = Library::new("Бібліотека Стім ゲーム");
            publish(&library.item(ITEM), MANIFEST);
            assert!(matches!(
                presence(&library.release(), ITEM),
                Presence::Present { .. }
            ));
        }

        #[test]
        fn a_tampered_manifest_or_signature_is_refused() {
            let library = Library::new("tampered");
            let folder = library.item(ITEM);
            publish(&folder, MANIFEST);
            fs::write(
                folder.join(manifest::FILE),
                MANIFEST.replace("0.4.1", "0.4.2"),
            )
            .expect("a changed manifest");
            assert!(
                matches!(presence(&library.release(), ITEM), Presence::Refused(why) if why.contains("does not sign"))
            );
            publish(&folder, MANIFEST);
            fs::write(folder.join(verify::FILE), "0".repeat(64)).expect("a changed signature");
            assert!(matches!(
                presence(&library.release(), ITEM),
                Presence::Refused(_)
            ));
            fs::remove_file(folder.join(verify::FILE)).expect("the signature removed");
            assert!(
                matches!(presence(&library.release(), ITEM), Presence::Refused(why) if why.contains(verify::FILE))
            );
        }

        #[test]
        fn a_signed_file_that_is_not_our_manifest_is_refused() {
            let library = Library::new("foreign");
            publish(
                &library.item(ITEM),
                &MANIFEST.replace("product retrofit", "product other"),
            );
            assert!(
                matches!(presence(&library.release(), ITEM), Presence::Refused(why) if why.contains("'other'"))
            );
        }

        #[test]
        fn an_oversized_manifest_is_refused_unread() {
            let library = Library::new("oversized");
            let long = format!("{MANIFEST}{}", "#".repeat(manifest::MOST_BYTES));
            publish(&library.item(ITEM), &long);
            assert!(
                matches!(presence(&library.release(), ITEM), Presence::Refused(why) if why.contains("longer than"))
            );
        }
    }
}
