//! Quarantine for skins that crashed the game while loading.
//!
//! Retrofit writes a skin's line to a marker file before the game loads one of its pieces and removes it once the
//! load returns. A line still there at the next start means the game died inside that load, most likely because of
//! the skin's files. That skin is added to the quarantine list and skipped at every later start until its files change
//! (a new [`stamp`](crate::stamp)) or a player deletes its line. Both files hold one skin per line:
//! `<item>\t<stamp, 16 hex digits>\t<folder>`.

use std::path::PathBuf;

use crate::files::Skin;

/// The list's first line, explaining the file to a player who opens it.
pub const HEADER: &str = "# Skins the game closed while loading. Retrofit leaves each out until the item is updated; \
                          delete a skin's line to try it again.";

/// One skin's line in either file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub item: u64,
    pub stamp: u64,
    pub folder: PathBuf,
}

impl Entry {
    pub fn of(skin: &Skin) -> Self {
        Self {
            item: skin.item,
            stamp: skin.stamp,
            folder: skin.folder.clone(),
        }
    }

    pub fn line(&self) -> String {
        format!(
            "{}\t{:016x}\t{}",
            self.item,
            self.stamp,
            self.folder.display()
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(3, '\t');
        let item = fields.next()?.parse().ok()?;
        let stamp = u64::from_str_radix(fields.next()?, 16).ok()?;
        let folder = fields.next().filter(|folder| !folder.is_empty())?;
        Some(Self {
            item,
            stamp,
            folder: PathBuf::from(folder),
        })
    }
}

/// Parses a file's entries, skipping lines that are not entries: the header, blanks, lines a player mangled.
pub fn parse(text: &str) -> Vec<Entry> {
    text.lines().filter_map(Entry::parse).collect()
}

/// The list file's text: the header, then one entry per line.
pub fn list_text(list: &[Entry]) -> String {
    std::iter::once(HEADER.to_owned())
        .chain(list.iter().map(Entry::line))
        .map(|line| line + "\n")
        .collect()
}

/// Adds the skins caught mid-load to `list`, each replacing any older entry for the same folder.
pub fn merge(mut list: Vec<Entry>, loading: &[Entry]) -> Vec<Entry> {
    for entry in loading {
        list.retain(|kept| kept.folder != entry.folder);
        list.push(entry.clone());
    }
    list
}

/// The result of checking skins against the list.
#[derive(Debug, Default, PartialEq)]
pub struct Sorted {
    /// Skins that may be loaded.
    pub skins: Vec<Skin>,
    /// Items skipped because the list has their current stamp.
    pub left_out: Vec<u64>,
    /// Items whose files changed since they were listed. They are loaded again and removed from the list.
    pub back: Vec<u64>,
    /// The list to save. Entries for folders with no skin this time are kept, since the item may come back.
    pub list: Vec<Entry>,
}

/// Checks `skins` against `list`. Entries match skins by folder.
pub fn sort(skins: Vec<Skin>, mut list: Vec<Entry>) -> Sorted {
    let mut sorted = Sorted::default();
    for skin in skins {
        let listed = |entry: &Entry| entry.folder == skin.folder;
        if list
            .iter()
            .any(|entry| listed(entry) && entry.stamp == skin.stamp)
        {
            sorted.left_out.push(skin.item);
            continue;
        }
        if list.iter().any(listed) {
            list.retain(|entry| !listed(entry));
            sorted.back.push(skin.item);
        }
        sorted.skins.push(skin);
    }
    sorted.list = list;
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(item: u64, stamp: u64) -> Skin {
        Skin {
            item,
            folder: PathBuf::from(format!(r"D:\workshop\content\387990\{item}")),
            local_id: "0a1b2c3d-4e5f-6789-abcd-ef0123456789".to_owned(),
            pieces: Vec::new(),
            notes: Vec::new(),
            stamp,
        }
    }

    #[test]
    fn an_entry_is_written_and_read_back_whole() {
        let entry = Entry::of(&skin(3_848_801_747, 0x00ab_cdef_0123_4567));
        assert_eq!(
            entry.line(),
            "3848801747\t00abcdef01234567\tD:\\workshop\\content\\387990\\3848801747"
        );
        assert_eq!(parse(&entry.line()), std::slice::from_ref(&entry));
        assert_eq!(
            parse(&list_text(&[entry.clone(), entry.clone()])),
            [entry.clone(), entry]
        );
    }

    #[test]
    fn a_folder_keeps_its_tabs_and_spaces() {
        let entry = Entry {
            item: 7,
            stamp: u64::MAX,
            folder: PathBuf::from("D:\\Steam Library\\a\tb"),
        };
        assert_eq!(parse(&entry.line()), [entry]);
    }

    #[test]
    fn the_list_starts_with_its_header_and_lines_that_are_no_entry_are_passed_over() {
        let text = list_text(&[]);
        assert_eq!(text, format!("{HEADER}\n"));
        let broken = "7\t00000000000000ff\r\n\nx\t1\tD:\\a\n7\tzz\tD:\\a\n7\t1\t\n\t1\tD:\\a\n8\t1\tD:\\b\r\n";
        assert_eq!(
            parse(&format!("{text}{broken}")),
            [Entry {
                item: 8,
                stamp: 1,
                folder: PathBuf::from("D:\\b"),
            }]
        );
    }

    #[test]
    fn a_skin_found_loading_replaces_its_folders_older_entry() {
        let old = Entry::of(&skin(1, 10));
        let other = Entry::of(&skin(2, 20));
        let loading = Entry::of(&skin(1, 11));
        assert_eq!(
            merge(vec![old, other.clone()], std::slice::from_ref(&loading)),
            [other, loading]
        );
        assert!(merge(Vec::new(), &[]).is_empty());
    }

    #[test]
    fn a_listed_skin_stays_out_until_its_files_change() {
        let listed = skin(1, 10);
        let changed = skin(2, 21);
        let free = skin(3, 30);
        let gone = Entry::of(&skin(4, 40));
        let list = vec![
            Entry::of(&listed),
            Entry::of(&skin(2, 20)),
            Entry::of(&skin(2, 22)),
            gone.clone(),
        ];
        let sorted = sort(vec![listed.clone(), changed.clone(), free.clone()], list);
        assert_eq!(
            sorted,
            Sorted {
                skins: vec![changed, free],
                left_out: vec![1],
                back: vec![2],
                list: vec![Entry::of(&listed), gone],
            }
        );
    }

    #[test]
    fn a_skin_listed_twice_with_its_own_stamp_among_them_stays_out() {
        let listed = skin(1, 10);
        let list = vec![Entry::of(&skin(1, 9)), Entry::of(&listed)];
        let sorted = sort(vec![listed], list.clone());
        assert_eq!(
            (sorted.skins, sorted.left_out, sorted.list),
            (Vec::new(), vec![1], list)
        );
    }
}
