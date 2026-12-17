//! The setup's record of what it put into the game's `Release` folder, kept in Retrofit's folder as
//! `DLLModules\Retrofit\retrofit-install.txt`. Uninstall trusts nothing else, and trusts the record only for the names
//! in [`Name`], so an edited record cannot point the setup at any other file.
//!
//! ```text
//! # Written by the Retrofit installer: ...
//! format 3
//! version 0.4.2
//! state complete
//! made DLLModules
//! moved vcruntime140_1.dll vcruntime140_1_.dll
//! wrote <sha256> vcruntime140_1.dll
//! wrote <sha256> DLLModules\Retrofit\0.4.2\retrofit_core.dll
//! wrote <sha256> DLLModules\retrofit.dll
//! wrote <sha256> DLLModules\Retrofit\retrofit.ini
//! ```
//!
//! `state installing` is written before the first change and `complete` after the last, so a run interrupted by a
//! crash or power loss is detected at the next start. While the state is `installing`, `was <sha256> <name>` lines keep
//! what the previous record named, since the run may have stopped before it replaced that file.
//!
//! slots.txt is not recorded: the loader and the updater rewrite it, so no digest of it would hold. It belongs to
//! Retrofit's folder, which goes with retrofit.dll, and the versions it names are checked against its own digests.
//! The licence text is not recorded either. It is Retrofit's by name, and a setup older than 0.6.2 would treat a
//! record naming it as damaged.

use std::borrow::Cow;
use std::fmt::Write as _;

use retrofit_update::layout;
use retrofit_update::sha256::is_hex_digest;
use retrofit_update::version::Version;

use crate::tree;

/// The record's path in `Release`; [`FILE_NAME`] is its name in Retrofit's folder.
pub const FILE: &str = r"DLLModules\Retrofit\retrofit-install.txt";
pub const FILE_NAME: &str = "retrofit-install.txt";
const HEADER: &str = "# Written by the Retrofit installer: what it put here. Uninstall removes these files, with the ones \
                      Retrofit writes in its folder. Do not edit.";
const FORMAT: &str = "3";

/// Every file or folder the installer may write, relative to `Release`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    /// `vcruntime140_1.dll`: the slot SM-DLL-Injector takes.
    Slot,
    /// `vcruntime140_1_.dll`: the game's runtime, moved aside by the injector.
    Original,
    Modules,
    /// The loader, `DLLModules\retrofit.dll`.
    Dll,
    /// The settings, `DLLModules\Retrofit\retrofit.ini`.
    Ini,
    /// A test build's notice, `DLLModules\Retrofit\README-TEST-BUILD.txt` (`retrofit_update::test_build`).
    TestNotice,
    /// The licence text, `DLLModules\Retrofit\THIRD_PARTY_NOTICES.txt`; never recorded.
    Licences,
    /// A version's core, `DLLModules\Retrofit\<version>\retrofit_core.dll`.
    Core(Version),
}

impl Name {
    const FIXED: [Self; 6] = [
        Self::Slot,
        Self::Original,
        Self::Modules,
        Self::Dll,
        Self::Ini,
        Self::TestNotice,
    ];

    pub fn relative(self) -> Cow<'static, str> {
        match self {
            Self::Slot => "vcruntime140_1.dll".into(),
            Self::Original => "vcruntime140_1_.dll".into(),
            Self::Modules => "DLLModules".into(),
            Self::Dll => r"DLLModules\retrofit.dll".into(),
            Self::Ini => tree::INI.into(),
            Self::TestNotice => tree::TEST_NOTICE.into(),
            Self::Licences => tree::LICENCES.into(),
            Self::Core(version) => tree::in_version(version, layout::CORE_FILE).into(),
        }
    }

    // A version has one spelling, so a core's name reads back only as it was written.
    fn parse(text: &str) -> Option<Self> {
        if let Some(name) = Self::FIXED.into_iter().find(|name| name.relative() == text) {
            return Some(name);
        }
        let version = text
            .strip_prefix(tree::FOLDER)?
            .strip_prefix('\\')?
            .strip_suffix(layout::CORE_FILE)?
            .strip_suffix('\\')?;
        let name = Self::Core(version.parse().ok()?);
        (name.relative() == text).then_some(name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// `DLLModules` did not exist and the installer made it.
    MadeModules,
    /// The game's runtime was moved from the slot to `vcruntime140_1_.dll`.
    MovedOriginal,
    /// A file the installer wrote, with the SHA-256 of what it wrote.
    Wrote { name: Name, sha256: String },
    /// While installing: a file the previous record named, which this run may not have replaced yet.
    Before { name: Name, sha256: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub version: Version,
    pub complete: bool,
    pub entries: Vec<Entry>,
}

impl Record {
    /// The SHA-256 the installer recorded for `name`, if it wrote that file.
    pub fn wrote(&self, name: Name) -> Option<&str> {
        self.entries.iter().find_map(|entry| match entry {
            Entry::Wrote {
                name: written,
                sha256,
            } if *written == name => Some(sha256.as_str()),
            _ => None,
        })
    }

    /// Whether `name` with bytes of this SHA-256 belongs to the setup: it wrote them, or, while installing, the previous
    /// record named them.
    pub fn owns(&self, name: Name, sha256: &str) -> bool {
        self.owned()
            .iter()
            .any(|&(owned, digest)| owned == name && digest == sha256)
    }

    /// Every file and SHA-256 the installer owns by [`Record::owns`], each once.
    pub fn owned(&self) -> Vec<(Name, &str)> {
        let mut owned: Vec<(Name, &str)> = Vec::new();
        for entry in &self.entries {
            if let Entry::Wrote { name, sha256 } | Entry::Before { name, sha256 } = entry
                && !owned.contains(&(*name, sha256.as_str()))
            {
                owned.push((*name, sha256));
            }
        }
        owned
    }

    pub fn made_modules(&self) -> bool {
        self.entries.contains(&Entry::MadeModules)
    }

    pub fn moved_original(&self) -> bool {
        self.entries.contains(&Entry::MovedOriginal)
    }

    pub fn to_text(&self) -> String {
        let state = if self.complete {
            "complete"
        } else {
            "installing"
        };
        let mut text = format!(
            "{HEADER}\nformat {FORMAT}\nversion {}\nstate {state}\n",
            self.version
        );
        for entry in &self.entries {
            let _ = match entry {
                Entry::MadeModules => writeln!(text, "made {}", Name::Modules.relative()),
                Entry::MovedOriginal => writeln!(
                    text,
                    "moved {} {}",
                    Name::Slot.relative(),
                    Name::Original.relative()
                ),
                Entry::Wrote { name, sha256 } => {
                    writeln!(text, "wrote {sha256} {}", name.relative())
                }
                Entry::Before { name, sha256 } => {
                    writeln!(text, "was {sha256} {}", name.relative())
                }
            };
        }
        text
    }

    /// Reads a record, refusing anything but the lines [`Record::to_text`] writes.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text
            .lines()
            .map(str::trim)
            .enumerate()
            .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'));
        let mut field = |key: &str| -> Result<String, String> {
            let (number, line) = lines.next().ok_or(format!("no {key} line"))?;
            line.strip_prefix(key)
                .and_then(|rest| rest.strip_prefix(' '))
                .map(str::to_owned)
                .ok_or(format!("line {}: expected {key}", number + 1))
        };
        let format = field("format")?;
        if format != FORMAT {
            return Err(format!("format {format} is not {FORMAT}"));
        }
        let version = field("version")?;
        let version = version
            .parse()
            .map_err(|_| format!("version {:?} is not a version", shortened(&version)))?;
        let complete = match field("state")?.as_str() {
            "complete" => true,
            "installing" => false,
            other => return Err(format!("state {other:?} is not complete or installing")),
        };
        let mut entries = Vec::new();
        for (number, line) in lines {
            let entry = parse_entry(line).ok_or(format!(
                "line {}: {:?} is not a record line",
                number + 1,
                shortened(line)
            ))?;
            if complete && matches!(entry, Entry::Before { .. }) {
                return Err(format!(
                    "line {}: a was line in a complete record",
                    number + 1
                ));
            }
            let repeated = entries.iter().any(|known: &Entry| match (known, &entry) {
                (Entry::Wrote { name: a, .. }, Entry::Wrote { name: b, .. }) => a == b,
                _ => *known == entry,
            });
            if repeated {
                return Err(format!(
                    "line {}: {:?} repeats an earlier line",
                    number + 1,
                    shortened(line)
                ));
            }
            entries.push(entry);
        }
        Ok(Self {
            version,
            complete,
            entries,
        })
    }
}

fn parse_entry(line: &str) -> Option<Entry> {
    let words: Vec<&str> = line.split(' ').collect();
    let name = Name::parse;
    match words.as_slice() {
        ["made", made] if name(made) == Some(Name::Modules) => Some(Entry::MadeModules),
        ["moved", from, to]
            if name(from) == Some(Name::Slot) && name(to) == Some(Name::Original) =>
        {
            Some(Entry::MovedOriginal)
        }
        [kind @ ("wrote" | "was"), sha256, written] if is_hex_digest(sha256) => {
            let name = match name(written)? {
                name @ (Name::Slot | Name::Dll | Name::Ini | Name::TestNotice | Name::Core(_)) => {
                    name
                }
                Name::Original | Name::Modules | Name::Licences => return None,
            };
            let sha256 = (*sha256).to_owned();
            Some(if *kind == "wrote" {
                Entry::Wrote { name, sha256 }
            } else {
                Entry::Before { name, sha256 }
            })
        }
        _ => None,
    }
}

// A line as quoted in an error, cut to the length of the longest real line so a damaged record cannot flood the window.
fn shortened(line: &str) -> String {
    const SHOWN: usize = 100;
    match line.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}...", &line[..end]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const HEAD: &str = "format 3\nversion 0.4.0\nstate complete\n";

    fn v040() -> Version {
        "0.4.0".parse().expect("a version")
    }

    fn full() -> Record {
        Record {
            version: v040(),
            complete: true,
            entries: vec![
                Entry::MadeModules,
                Entry::MovedOriginal,
                Entry::Wrote {
                    name: Name::Slot,
                    sha256: A.to_owned(),
                },
                Entry::Wrote {
                    name: Name::Core(v040()),
                    sha256: B.to_owned(),
                },
                Entry::Wrote {
                    name: Name::Dll,
                    sha256: B.to_owned(),
                },
                Entry::Wrote {
                    name: Name::Ini,
                    sha256: A.to_owned(),
                },
            ],
        }
    }

    #[test]
    fn a_record_reads_back_as_written() {
        let record = full();
        let text = record.to_text();
        assert!(text.starts_with(HEADER), "{text}");
        assert!(text.contains("wrote 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef DLLModules\\retrofit.dll\n"));
        assert!(text.contains(&format!(
            "wrote {B} DLLModules\\Retrofit\\0.4.0\\retrofit_core.dll\n"
        )));
        assert_eq!(Record::parse(&text), Ok(record.clone()));
        let installing = Record {
            complete: false,
            ..record
        };
        assert_eq!(Record::parse(&installing.to_text()), Ok(installing));
    }

    #[test]
    fn crlf_line_ends_and_blank_lines_are_read_too() {
        let text = full().to_text().replace('\n', "\r\n\r\n");
        assert_eq!(Record::parse(&text), Ok(full()));
    }

    #[test]
    fn the_queries_answer_from_the_entries() {
        let record = full();
        assert_eq!(record.wrote(Name::Dll), Some(B));
        assert_eq!(record.wrote(Name::Core(v040())), Some(B));
        assert_eq!(
            record.wrote(Name::Core("0.4.1".parse().expect("a version"))),
            None
        );
        assert_eq!(record.wrote(Name::Original), None);
        assert!(record.made_modules() && record.moved_original());
        let bare = Record {
            entries: Vec::new(),
            ..record
        };
        assert!(!bare.made_modules() && !bare.moved_original());
        assert_eq!(bare.wrote(Name::Slot), None);
    }

    #[test]
    fn a_name_outside_the_closed_set_is_refused() {
        for line in [
            format!("wrote {A} ..\\..\\Windows\\System32\\kernel32.dll"),
            format!("wrote {A} C:\\retrofit.dll"),
            format!("wrote {A} DLLModules\\other.dll"),
            format!("wrote {A} vcruntime140_1_.dll"),
            format!("wrote {A} DLLModules"),
            format!("wrote {A} dllmodules\\retrofit.dll"),
            format!("wrote {A} DLLModules\\Retrofit\\slots.txt"),
            format!("wrote {A} DLLModules\\Retrofit\\THIRD_PARTY_NOTICES.txt"),
            format!("wrote {A} DLLModules\\Retrofit\\0.4.0\\confirmed"),
            format!("wrote {A} DLLModules\\Retrofit\\0.4\\retrofit_core.dll"),
            format!("wrote {A} DLLModules\\Retrofit\\0.04.0\\retrofit_core.dll"),
            format!("wrote {A} DLLModules\\Retrofit\\..\\retrofit_core.dll"),
            format!("wrote {A} DLLModules\\Retrofit\\0.4.0\\..\\..\\retrofit_core.dll"),
            format!("wrote {A} DLLModules\\Retrofit\\0.4.0\\\\retrofit_core.dll"),
            format!("wrote {A} DLLModules\\Retrofit\\retrofit_core.dll"),
            format!("wrote {A} DLLModules\\retrofit.ini"),
            format!("wrote {A} DLLModules\\Retrofit\\retrofit-install.txt"),
            "made Release".to_owned(),
            "made DLLModules\\Retrofit".to_owned(),
            "moved vcruntime140_1_.dll vcruntime140_1.dll".to_owned(),
            "delete DLLModules\\retrofit.dll".to_owned(),
            format!("wrote {}  DLLModules\\retrofit.dll", &A[..63]),
            format!("wrote {} DLLModules\\retrofit.dll", A.to_uppercase()),
        ] {
            let text = format!("{HEAD}{line}\n");
            assert!(Record::parse(&text).is_err(), "{line}");
        }
    }

    #[test]
    fn a_damaged_head_is_refused() {
        for text in [
            "",
            "format 1\nversion 0.4.0\nstate complete\n",
            "format 4\nversion 0.4.0\nstate complete\n",
            // The format VSRCore's setups before 0.4.2 wrote; no Retrofit setup ever wrote it.
            "format 2\nversion 0.4.0\nstate complete\n",
            "version 0.4.0\nformat 3\nstate complete\n",
            "format 3\nversion 0.4 0\nstate complete\n",
            "format 3\nversion ../x\nstate complete\n",
            "format 3\nversion 0.4.0-dev\nstate complete\n",
            "format 3\nversion 0.4.0\nstate done\n",
            "format 3\nversion 0.4.0\n",
        ] {
            assert!(Record::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn an_update_in_progress_owns_what_the_record_before_it_named() {
        let mut record = full();
        record.complete = false;
        for name in [Name::Dll, Name::Slot] {
            record.entries.push(Entry::Before {
                name,
                sha256: A.to_owned(),
            });
        }
        let text = record.to_text();
        assert!(text.contains(&format!("was {A} DLLModules\\retrofit.dll\n")));
        assert_eq!(Record::parse(&text), Ok(record.clone()));
        assert!(record.owns(Name::Dll, A) && record.owns(Name::Dll, B));
        assert!(!record.owns(Name::Slot, B));
        assert_eq!(record.wrote(Name::Dll), Some(B));
        // The slot's A is both written and was there before: listed once.
        assert_eq!(
            record.owned(),
            [
                (Name::Slot, A),
                (Name::Core(v040()), B),
                (Name::Dll, B),
                (Name::Ini, A),
                (Name::Dll, A)
            ]
        );
        let complete = text.replace("state installing", "state complete");
        let refused = Record::parse(&complete).expect_err("a was line in a complete record");
        assert!(
            refused.contains("a was line in a complete record"),
            "{refused}"
        );
    }

    #[test]
    fn an_error_quotes_a_long_line_cut_short() {
        let line = "x".repeat(5000);
        let refused = Record::parse(&format!("{HEAD}{line}\n")).expect_err("not a record line");
        assert!(refused.len() < 200, "{refused}");
        assert!(refused.contains("..."), "{refused}");
        let refused = Record::parse(&format!("format 3\nversion {line}\nstate complete\n"))
            .expect_err("not a version");
        assert!(refused.len() < 200, "{refused}");
    }

    #[test]
    fn a_repeated_line_is_refused() {
        for repeated in [
            "made DLLModules\nmade DLLModules\n".to_owned(),
            format!("wrote {A} DLLModules\\retrofit.dll\nwrote {B} DLLModules\\retrofit.dll\n"),
            format!(
                "wrote {A} DLLModules\\Retrofit\\0.4.0\\retrofit_core.dll\n\
                 wrote {B} DLLModules\\Retrofit\\0.4.0\\retrofit_core.dll\n"
            ),
        ] {
            assert!(
                Record::parse(&format!("{HEAD}{repeated}")).is_err(),
                "{repeated}"
            );
        }
    }
}
