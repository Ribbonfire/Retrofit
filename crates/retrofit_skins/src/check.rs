//! The report `retrofit-skin-check` prints for one item folder. It runs the same checks Retrofit runs on a Workshop
//! item when the game starts ([`read_skin`]) and lists each accepted piece with its uuid, plus every remark.
//!
//! Two checks need the game and are only mentioned in the report: that each template is an item of the piece's slot,
//! and that the game files a rend references exist.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::files::{Piece, Skin, read_skin};
use crate::limits::MANIFEST_NAME;
use crate::uuid;

pub const USAGE: &str = "usage: retrofit-skin-check <item folder> [--item <Workshop id>]";
const IN_THE_GAME: &str = "Checked in the game only: each template must be an item of its piece's slot, and the \
game's files a rend names must exist.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Retrofit loads the skin with the pieces listed.
    Skin,
    Refused,
    /// The folder has no manifest.
    NoSkin,
    /// The path is not a folder, usually a mistyped argument.
    NoFolder,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub verdict: Verdict,
    pub text: String,
}

/// Parses the folder and optional Workshop id. Without `--item` the id is 0, as for an unpublished item; that only
/// changes the uuids shown.
pub fn arguments(mut arguments: impl Iterator<Item = OsString>) -> Result<(PathBuf, u64), String> {
    let mut folder = None;
    let mut item = 0;
    while let Some(argument) = arguments.next() {
        if argument == "--item" {
            let id = arguments.next().ok_or("--item needs a Workshop id")?;
            item = (id.to_str())
                .and_then(|id| id.parse().ok())
                .ok_or("the Workshop id is not a whole number")?;
        } else if folder.is_none() {
            folder = Some(PathBuf::from(argument));
        } else {
            return Err("one item folder at a time".to_owned());
        }
    }
    Ok((folder.ok_or("no item folder given")?, item))
}

pub fn check(item: u64, folder: &Path) -> Report {
    let mut text = format!("{}\n", folder.display());
    if !folder.is_dir() {
        text.push_str("no such folder\n");
        return Report {
            verdict: Verdict::NoFolder,
            text,
        };
    }
    let verdict = match read_skin(item, folder) {
        None => {
            let _ = writeln!(text, "no {MANIFEST_NAME}: not a skin");
            Verdict::NoSkin
        }
        Some(Err(why)) => {
            let _ = writeln!(text, "refused: {why}");
            Verdict::Refused
        }
        Some(Ok(skin)) => {
            describe(&skin, &mut text);
            Verdict::Skin
        }
    };
    Report { verdict, text }
}

fn describe(skin: &Skin, text: &mut String) {
    let count = skin.pieces.len();
    let pieces = if count == 1 { "piece" } else { "pieces" };
    let _ = writeln!(text, "a skin: {count} {pieces} can be worn");
    for piece in &skin.pieces {
        describe_piece(piece, text);
    }
    if !skin.notes.is_empty() {
        let _ = writeln!(text, "remarks:");
        for note in &skin.notes {
            let _ = writeln!(text, "  - {note}");
        }
    }
    let _ = writeln!(text, "{IN_THE_GAME}");
}

fn describe_piece(piece: &Piece, text: &mut String) {
    let place = usize::from(piece.place) + 1;
    let _ = writeln!(text, "  piece {place}, {}: \"{}\"", piece.slot, piece.name);
    for (language, name) in &piece.names {
        let _ = writeln!(text, "    in {language}: \"{name}\"");
    }
    let male = piece
        .male
        .as_ref()
        .map_or("none, a male character wears the template", |male| {
            male.as_str()
        });
    let _ = writeln!(
        text,
        "    female rend {}, male rend {male}",
        piece.female.as_str()
    );
    let _ = writeln!(text, "    icon {}", piece.icon.as_str());
    let _ = writeln!(
        text,
        "    copies {}, worn in its place where the piece is unknown",
        piece.template
    );
    let _ = writeln!(text, "    uuid {}", uuid::text(&piece.uuid));
}

#[cfg(test)]
mod tests;
