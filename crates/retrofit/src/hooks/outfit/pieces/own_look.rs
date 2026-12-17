//! The skins the player's own character names. The character file holds them as a block with room for five skin items
//! (`wire`), so a look of more is also written into Retrofit's folder when the character is saved, and a character read
//! from the file is completed by the kept look that packs into exactly its block. The last few looks are kept, newest
//! first: every Steam account on the PC has a character of its own, and a power cut can leave the character file one
//! save behind.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use retrofit_update::{disk, layout};

use super::slots::SLOTS;
use super::table::Tag;
use super::wire::{Look, Named, overflows, same_block};
use crate::log;

const OUTFIT: &str = "outfit";
/// The most looks the file keeps.
const MOST_LOOKS: usize = 16;

static FOLDER: OnceLock<PathBuf> = OnceLock::new();
/// What the player's character named when it last went to a file or a host.
static LOOK: Mutex<Option<Look>> = Mutex::new(None);

/// Sets the folder the looks are kept in, `DLLModules\Retrofit`.
pub fn keep_in(folder: &Path) {
    // Called once, at process attach.
    let _ = FOLDER.set(folder.to_owned());
}

/// Records `look` as sent to a host.
pub fn sent(look: &Look) {
    *current() = Some(*look);
}

/// Records `look` as saved to the character file, and keeps it in Retrofit's folder when the file's block cannot hold
/// it.
pub fn saved(look: &Look) {
    sent(look);
    let Some(folder) = FOLDER.get() else {
        return;
    };
    if let Err(error) = write(folder, look) {
        log::line(&format!(
            "skins: {} could not be written: {error}; after a restart the character wears five skins' pieces at most",
            folder.join(layout::WORN_SKINS_FILE).display()
        ));
    }
}

/// The kept looks of more than five skins, newest first.
pub fn load() -> Vec<Look> {
    let looks = FOLDER.get().map(|folder| read(folder));
    looks.and_then(Result::ok).unwrap_or_default()
}

/// The look the player's character names, once it has been saved or sent.
pub fn get() -> Option<Look> {
    *current()
}

fn current() -> MutexGuard<'static, Option<Look>> {
    LOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

// A missing file means no looks; one that cannot be read is an error, so that it is not written over.
fn read(folder: &Path) -> io::Result<Vec<Look>> {
    match fs::read(folder.join(layout::WORN_SKINS_FILE)) {
        Ok(bytes) => Ok(parse(&String::from_utf8_lossy(&bytes))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

// Only a look too big for a block is written; it replaces the kept look with the same block.
fn write(folder: &Path, look: &Look) -> io::Result<()> {
    if !overflows(look) {
        return Ok(());
    }
    let mut looks = read(folder)?;
    if looks.first() == Some(look) {
        return Ok(());
    }
    looks.retain(|kept| !same_block(kept, look));
    looks.insert(0, *look);
    looks.truncate(MOST_LOOKS);
    let texts: Vec<String> = looks.iter().map(text).collect();
    disk::replace(
        &folder.join(layout::WORN_SKINS_FILE),
        &folder.join(layout::WORN_SKINS_STAGED_FILE),
        texts.join("\n").as_bytes(),
    )
}

// One line per piece: its slot, its Workshop item or `outfit`, and its place in that item.
fn text(look: &Look) -> String {
    let mut text = String::new();
    for (slot, named) in look.iter().enumerate() {
        let Some(Named::Piece(tag)) = named else {
            continue;
        };
        // Writing to a String does not fail.
        let _ = match tag {
            Tag::Outfit(number) => writeln!(text, "{slot} {OUTFIT} {number}"),
            Tag::Skin { item, place } => writeln!(text, "{slot} {item} {place}"),
        };
    }
    text
}

// An empty line separates two looks; a look with a broken line is skipped.
fn parse(text: &str) -> Vec<Look> {
    text.split("\n\n").filter_map(parse_look).collect()
}

fn parse_look(text: &str) -> Option<Look> {
    let mut look = [None; SLOTS];
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (slot, item, place) = (words.next()?, words.next()?, words.next()?);
        let tag = if item == OUTFIT {
            Tag::Outfit(place.parse().ok()?)
        } else {
            Tag::Skin {
                item: item.parse().ok()?,
                place: place.parse().ok()?,
            }
        };
        *look.get_mut(slot.parse::<usize>().ok()?)? = Some(Named::Piece(tag));
    }
    Some(look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::outfit::pieces::skin_files::tests::Folder;
    use crate::hooks::outfit::pieces::wire::codec::tests::{as_sent, wearing_items};

    fn kept(folder: &Folder) -> Vec<Look> {
        read(&folder.0).expect("readable")
    }

    #[test]
    fn looks_of_more_than_five_skins_are_kept_newest_first_one_for_each_block() {
        let folder = Folder::new("own-look");
        fs::create_dir_all(&folder.0).expect("a folder");
        let mut first = wearing_items(&[1, 2, 3, 4, 5, 1 << 40]);
        first[8] = Some(Named::Piece(Tag::Outfit(0)));
        let second = wearing_items(&[1, 2, 3, 4, 5, 6]);
        let instead = wearing_items(&[1, 2, 3, 4, 5, 7]);
        for look in [first, second, instead, instead] {
            write(&folder.0, &look).expect("written");
        }
        assert_eq!(kept(&folder), [instead, first]);
        write(&folder.0, &first).expect("written");
        assert_eq!(kept(&folder), [first, instead]);
        assert!(!folder.0.join(layout::WORN_SKINS_STAGED_FILE).exists());
        let looks = (1..=20).map(|n| wearing_items(&[1, 2, 3, 4, 5, 6].map(|item| n * 10 + item)));
        let mut looks: Vec<Look> = looks.collect();
        for look in &looks {
            write(&folder.0, look).expect("written");
        }
        looks.reverse();
        assert_eq!(kept(&folder), looks[..16]);
    }

    #[test]
    fn a_look_that_fits_or_is_not_known_whole_leaves_the_file_as_it_is() {
        let folder = Folder::new("own-look-small");
        fs::create_dir_all(&folder.0).expect("a folder");
        let eight = wearing_items(&[1, 2, 3, 4, 5, 6, 7, 8]);
        write(&folder.0, &wearing_items(&[1, 2, 3, 4, 5])).expect("nothing to do");
        assert!(!folder.0.join(layout::WORN_SKINS_FILE).exists());
        write(&folder.0, &eight).expect("written");
        write(&folder.0, &as_sent(&eight)).expect("nothing to do");
        write(&folder.0, &wearing_items(&[1])).expect("nothing to do");
        assert_eq!(kept(&folder), [eight]);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let folder = Folder::new("own-look-unread");
        let in_its_place = folder.0.join(layout::WORN_SKINS_FILE);
        fs::create_dir_all(in_its_place).expect("a folder in its place");
        write(&folder.0, &wearing_items(&[1, 2, 3, 4, 5, 6])).expect_err("refused");
        assert!(!folder.0.join(layout::WORN_SKINS_STAGED_FILE).exists());
    }

    #[test]
    fn the_file_is_text_and_a_broken_look_in_it_is_passed_over() {
        let mut look = wearing_items(&[77]);
        look[7] = Some(Named::Piece(Tag::Outfit(0)));
        assert_eq!(text(&look), "1 77 0\n7 outfit 0\n");
        for broken in [
            "9 77 0",
            "1 77",
            "1 77 300",
            "x 77 0",
            "1 other 0",
            "\0\0\0",
        ] {
            let file = format!("{broken}\n\n{}", text(&look));
            assert_eq!(parse(&file), [look], "{broken:?}");
        }
    }
}
