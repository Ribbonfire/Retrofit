//! The skins' quarantine. A skin the game was loading when it last ended (the crash guard's marker, `pieces::guard`)
//! goes on the list in `DLLModules\Retrofit`, and a listed skin stays out until its files change or the player removes
//! its line from the list.
//!
//! If either file exists but cannot be read, or the list cannot be written, every skin stays out for that start and
//! both files are left as they are: the marker is the only record of the crash, and the guard overwrites it when the
//! next skin loads.

use std::fs;
use std::io;
use std::path::Path;

use retrofit_skins::files::Skin;
use retrofit_skins::quarantine::{self, Entry, Sorted};
use retrofit_update::{disk, layout};

use crate::log;

/// Returns the skins that may go in, updating the list from the marker. `folder` is Retrofit's own
/// (`DLLModules\Retrofit`).
pub fn sort(folder: &Path, skins: Vec<Skin>) -> Vec<Skin> {
    sorted(folder, skins).unwrap_or_else(|why| {
        log::line(&format!(
            "skins: none this start, {why}; a skin the game ended while loading could be among them"
        ));
        Vec::new()
    })
}

fn sorted(folder: &Path, skins: Vec<Skin>) -> Result<Vec<Skin>, String> {
    let loading_file = folder.join(layout::SKINS_LOADING_FILE);
    let list_file = folder.join(layout::SKINS_QUARANTINE_FILE);
    let loading = read(&loading_file)?;
    let listed = read(&list_file)?.unwrap_or_default();
    let found_loading = loading.as_deref().unwrap_or_default();
    let sorted = quarantine::sort(skins, quarantine::merge(listed.clone(), found_loading));
    if sorted.list != listed {
        write_list(&list_file, &sorted.list)
            .map_err(|error| format!("{} could not be written: {error}", list_file.display()))?;
    }
    for line in lines(found_loading, &sorted, &list_file) {
        log::line(&line);
    }
    if loading.is_some()
        && let Err(error) = fs::remove_file(&loading_file)
    {
        log::line(&format!(
            "skins: {} could not be removed: {error}",
            loading_file.display()
        ));
    }
    Ok(sorted.skins)
}

/// Whether the skin of `item`, stored in `files`, may be brought in while the game runs. Only the list counts, since
/// by now the marker belongs to this run. A listed skin stays out even if its files changed: the player did not choose
/// it, and its author can change the files at will.
pub fn allows(folder: &Path, item: u64, files: &Path) -> Result<(), String> {
    let list = read(&folder.join(layout::SKINS_QUARANTINE_FILE))?.unwrap_or_default();
    let listed = |entry: &Entry| entry.item == item || entry.folder == files;
    if list.iter().any(listed) {
        return Err("the game ended while loading it, and it is on the quarantine list".to_owned());
    }
    Ok(())
}

// The entries of a list or marker file; None when the file does not exist.
fn read(file: &Path) -> Result<Option<Vec<Entry>>, String> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(quarantine::parse(&String::from_utf8_lossy(&bytes)))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{} could not be read: {error}", file.display())),
    }
}

// Writes the list, or removes the file when the list is empty. The write is all or nothing: a half-written list would
// let a skin that crashed the game back in.
fn write_list(file: &Path, list: &[Entry]) -> io::Result<()> {
    if !list.is_empty() {
        let staged = file.with_file_name(layout::SKINS_QUARANTINE_STAGED_FILE);
        return disk::replace(file, &staged, quarantine::list_text(list).as_bytes());
    }
    match fs::remove_file(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

fn lines(loading: &[Entry], sorted: &Sorted, list_file: &Path) -> Vec<String> {
    let went_on = loading.iter().map(|entry| {
        format!(
            "skins: item {} goes on the quarantine list: the game ended while loading it",
            entry.item
        )
    });
    let left_out = sorted.left_out.iter().map(|item| {
        format!(
            "skins: item {item} left out: the game ended while loading it; an update of the item, or its line taken \
             out of {}, lets it in again",
            list_file.display()
        )
    });
    let back = (sorted.back.iter()).map(|item| {
        format!(
            "skins: item {item} back in: its files changed since the game ended while loading it"
        )
    });
    went_on.chain(left_out).chain(back).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use retrofit_testfolder::TestFolder;

    use super::*;

    fn skin(item: u64, stamp: u64) -> Skin {
        Skin {
            item,
            folder: PathBuf::from(format!(r"D:\workshop\{item}")),
            local_id: "0a1b2c3d-4e5f-6789-abcd-ef0123456789".to_owned(),
            pieces: Vec::new(),
            notes: Vec::new(),
            stamp,
        }
    }

    /// Retrofit's folder for a test, removed with it.
    struct Folder(TestFolder);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = TestFolder::new(name);
            Self(folder)
        }

        fn list(&self) -> Option<String> {
            fs::read_to_string(self.0.join(layout::SKINS_QUARANTINE_FILE)).ok()
        }
    }

    #[test]
    fn a_skin_found_loading_goes_on_the_list_and_stays_out() {
        let folder = Folder::new("loading");
        let crashed = skin(1, 10);
        let other = skin(2, 20);
        let marker = folder.0.join(layout::SKINS_LOADING_FILE);
        fs::write(&marker, format!("{}\n", Entry::of(&crashed).line())).expect("a marker");
        let kept = sort(&folder.0, vec![crashed.clone(), other.clone()]);
        assert_eq!(kept, std::slice::from_ref(&other));
        assert!(!marker.exists(), "the marker is folded into the list");
        let list = quarantine::list_text(&[Entry::of(&crashed)]);
        assert_eq!(folder.list().as_deref(), Some(list.as_str()));

        let staged = folder.0.join(layout::SKINS_QUARANTINE_STAGED_FILE);
        assert!(!staged.exists(), "renamed into place");

        let kept = sort(&folder.0, vec![crashed.clone(), other.clone()]);
        assert_eq!(kept, [other], "the next start too");
        assert_eq!(folder.list().as_deref(), Some(list.as_str()));
    }

    #[test]
    fn a_changed_skin_comes_back_and_the_emptied_list_goes() {
        let folder = Folder::new("back");
        let file = folder.0.join(layout::SKINS_QUARANTINE_FILE);
        fs::write(&file, quarantine::list_text(&[Entry::of(&skin(1, 10))])).expect("a list");
        let updated = skin(1, 11);
        assert_eq!(sort(&folder.0, vec![updated.clone()]), [updated]);
        assert_eq!(folder.list(), None);
    }

    #[test]
    fn a_skin_brought_in_later_is_held_to_the_list_and_the_marker_is_left_alone() {
        let folder = Folder::new("later");
        let files = |item| skin(item, 0).folder;
        assert_eq!(allows(&folder.0, 1, &files(1)), Ok(()));
        let marker = folder.0.join(layout::SKINS_LOADING_FILE);
        fs::write(&marker, format!("{}\n", Entry::of(&skin(2, 20)).line())).expect("a marker");
        let file = folder.0.join(layout::SKINS_QUARANTINE_FILE);
        fs::write(&file, quarantine::list_text(&[Entry::of(&skin(1, 10))])).expect("a list");
        assert!(allows(&folder.0, 1, &files(1)).is_err());
        let elsewhere = Path::new(r"E:\workshop\1");
        assert!(allows(&folder.0, 1, elsewhere).is_err());
        assert!(allows(&folder.0, 3, &files(1)).is_err(), "its folder");
        assert_eq!(allows(&folder.0, 2, &files(2)), Ok(()));
        assert!(marker.exists());
        fs::remove_file(&file).expect("removed");
        fs::create_dir(&file).expect("a folder in its place");
        assert!(allows(&folder.0, 3, &files(3)).is_err(), "unreadable");
    }

    #[test]
    fn with_no_files_every_skin_goes_in_and_nothing_is_written() {
        let folder = Folder::new("none");
        let skins = vec![skin(1, 10), skin(2, 20)];
        assert_eq!(sort(&folder.0, skins.clone()), skins);
        assert_eq!(fs::read_dir(&folder.0).expect("the folder").count(), 0);
    }

    #[test]
    fn a_list_a_player_wrote_by_hand_is_left_as_it_is_while_nothing_changes() {
        let folder = Folder::new("by-hand");
        let by_hand = format!("{}\r\n# mine\r\n", Entry::of(&skin(1, 10)).line());
        let file = folder.0.join(layout::SKINS_QUARANTINE_FILE);
        fs::write(&file, &by_hand).expect("a list");
        assert!(sort(&folder.0, vec![skin(1, 10)]).is_empty());
        assert_eq!(folder.list(), Some(by_hand));
    }

    #[test]
    fn a_file_that_cannot_be_read_keeps_every_skin_out_and_both_files_as_they_are() {
        for (name, unreadable) in [
            ("list", layout::SKINS_QUARANTINE_FILE),
            ("marker", layout::SKINS_LOADING_FILE),
        ] {
            let folder = Folder::new(&format!("unreadable-{name}"));
            // A folder in the file's place: reading it fails, and not with NotFound.
            fs::create_dir(folder.0.join(unreadable)).expect("a folder in its place");
            let other = [layout::SKINS_QUARANTINE_FILE, layout::SKINS_LOADING_FILE]
                .into_iter()
                .find(|file| *file != unreadable)
                .expect("the other file");
            let text = format!("{}\n", Entry::of(&skin(1, 10)).line());
            fs::write(folder.0.join(other), &text).expect("the other file");
            let (kept, lines) =
                log::capture::lines(|| sort(&folder.0, vec![skin(1, 10), skin(2, 20)]));
            assert!(kept.is_empty(), "{name}");
            assert_eq!(
                fs::read_to_string(folder.0.join(other)).ok(),
                Some(text),
                "{name}"
            );
            assert!(folder.0.join(unreadable).is_dir(), "{name}");
            assert!(
                matches!(&lines[..], [line] if line.starts_with("skins: none this start, ")
                    && line.contains(unreadable) && line.contains("could not be read")),
                "{name}: {lines:?}"
            );
        }
    }

    #[test]
    fn a_list_that_cannot_be_written_keeps_every_skin_out_and_the_marker_with_it() {
        let folder = Folder::new("read-only");
        let file = folder.0.join(layout::SKINS_QUARANTINE_FILE);
        let listed = quarantine::list_text(&[Entry::of(&skin(1, 10))]);
        fs::write(&file, &listed).expect("a list");
        let marker = folder.0.join(layout::SKINS_LOADING_FILE);
        let found = format!("{}\n", Entry::of(&skin(2, 20)).line());
        fs::write(&marker, &found).expect("a marker");
        let mut permissions = fs::metadata(&file).expect("the list").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions.clone()).expect("read-only");
        let (kept, lines) =
            log::capture::lines(|| sort(&folder.0, vec![skin(1, 10), skin(2, 20), skin(3, 30)]));
        #[allow(
            clippy::permissions_set_readonly_false,
            reason = "Windows: a test file made writable again so its folder can go"
        )]
        permissions.set_readonly(false);
        fs::set_permissions(&file, permissions).expect("writable again");
        assert!(kept.is_empty());
        assert_eq!(
            fs::read_to_string(&marker).ok(),
            Some(found),
            "the crash's only record"
        );
        assert_eq!(folder.list(), Some(listed));
        let staged = folder.0.join(layout::SKINS_QUARANTINE_STAGED_FILE);
        assert!(!staged.exists(), "nothing left beside it");
        assert!(
            matches!(&lines[..], [line] if line.starts_with("skins: none this start, ")
                && line.contains("could not be written")),
            "{lines:?}"
        );
    }

    #[test]
    fn what_happened_to_each_skin_is_said() {
        let sorted = Sorted {
            left_out: vec![1],
            back: vec![2],
            ..Sorted::default()
        };
        let list = Path::new(r"D:\Retrofit\skins-quarantine.txt");
        assert_eq!(
            lines(&[Entry::of(&skin(1, 10))], &sorted, list),
            [
                "skins: item 1 goes on the quarantine list: the game ended while loading it",
                r"skins: item 1 left out: the game ended while loading it; an update of the item, or its line taken out of D:\Retrofit\skins-quarantine.txt, lets it in again",
                "skins: item 2 back in: its files changed since the game ended while loading it",
            ]
        );
        assert!(lines(&[], &Sorted::default(), list).is_empty());
    }
}
