//! Parsing of `retrofit_skin.json`, the list of pieces in a skin item (format: docs/skins).
//!
//! A malformed file yields no skin and an error with its location. A bad piece is left out with a remark while the
//! others keep their indices. Unknown fields are reported and ignored, so a file written for a newer Retrofit still
//! loads.

use retrofit_modfiles::inside::ModPath;
use retrofit_modfiles::json::{self, Value};

use crate::limits::{
    LANGUAGE_CHARS, LANGUAGES, MANIFEST_BYTES, NAME_CHARS, PIECES, TEMPLATE_CHARS,
};
use crate::notes::Notes;
use crate::slot::Slot;

pub const VERSION: f64 = 1.0;
const REND_KIND: &str = ".rend";
const ICON_KIND: &str = ".png";
/// Prefixes of the rend a vanilla item uses on a female character, which the game looks up a piece's template by.
/// Items worn the same on both bodies (most backpacks) have a single shared rend, and facial hair and a few hair styles
/// give a female character the male rend.
const TEMPLATE_STARTS: [&str; 3] = ["char_female_", "char_shared_", "char_male_"];

/// One piece as written in the file.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceFile {
    /// The piece's index in the file's list, counting pieces that were left out.
    pub place: u8,
    pub slot: Slot,
    /// The English name.
    pub name: String,
    /// Translations, keyed by the game's language folder name.
    pub names: Vec<(String, String)>,
    pub female: ModPath,
    /// When absent, a male character wears the template.
    pub male: Option<ModPath>,
    pub icon: ModPath,
    /// File name of the female rend of the vanilla item the piece stands in for. The piece takes over that item's
    /// rules, and where the piece is unknown (a player without Retrofit) the template is worn instead.
    pub template: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Manifest {
    pub pieces: Vec<PieceFile>,
    /// Remarks for the author so far. Checking the pieces' files adds more.
    pub notes: Notes,
}

pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
    if bytes.len() as u64 > MANIFEST_BYTES {
        return Err(format!("it is over {} KB", MANIFEST_BYTES >> 10));
    }
    let Value::Object(fields) = json::parse(bytes).map_err(|refused| refused.to_string())? else {
        return Err("its value is not an object".to_owned());
    };
    let mut notes = Notes::default();
    let mut version = None;
    let mut listed = None;
    for (name, value) in fields {
        match (name.as_str(), value) {
            ("version", Value::Number(number)) => version = Some(number),
            ("pieces", Value::List(items)) => listed = Some(items),
            ("version" | "pieces", value) => {
                return Err(format!("\"{name}\" is {}", value.kind()));
            }
            _ => notes.add(format!("{}: unknown, passed over", shown(&name))),
        }
    }
    match version {
        Some(VERSION) => {}
        Some(other) => return Err(format!("it is of version {other}; this Retrofit reads 1")),
        None => return Err("it has no \"version\": 1".to_owned()),
    }
    let listed = listed.ok_or("it has no \"pieces\"")?;
    if listed.is_empty() {
        return Err("its \"pieces\" list is empty".to_owned());
    }
    if listed.len() > PIECES {
        return Err(format!("it lists over {PIECES} pieces"));
    }
    let mut pieces = Vec::new();
    for (place, value) in (0_u8..).zip(listed) {
        match piece(place, value, &mut notes) {
            Ok(piece) => pieces.push(piece),
            Err(why) => notes.leave_out(place, &why),
        }
    }
    Ok(Manifest { pieces, notes })
}

fn piece(place: u8, value: Value, notes: &mut Notes) -> Result<PieceFile, String> {
    let Value::Object(fields) = value else {
        return Err(format!("it is {}", value.kind()));
    };
    let mut slot = None;
    let mut name = None;
    let mut names = Vec::new();
    let mut female = None;
    let mut male = None;
    let mut icon = None;
    let mut template = None;
    for (field, value) in fields {
        let read = match field.as_str() {
            "slot" => text(&value).and_then(|text| {
                Slot::parse(text)
                    .map(|read| slot = Some(read))
                    .ok_or_else(|| {
                        format!(
                            "is none of {}",
                            Slot::names().collect::<Vec<_>>().join(", ")
                        )
                    })
            }),
            "name" => piece_name(&value).map(|read| name = Some(read)),
            "names" => languages(value).map(|read| names = read),
            "female" => file(&value, REND_KIND).map(|read| female = Some(read)),
            "male" => file(&value, REND_KIND).map(|read| male = Some(read)),
            "icon" => file(&value, ICON_KIND).map(|read| icon = Some(read)),
            "template" => template_name(&value).map(|read| template = Some(read)),
            _ => {
                notes.add(format!(
                    "piece {}: {}: unknown, passed over",
                    usize::from(place) + 1,
                    shown(&field)
                ));
                Ok(())
            }
        };
        read.map_err(|why| format!("\"{field}\" {why}"))?;
    }
    Ok(PieceFile {
        place,
        slot: slot.ok_or("it has no \"slot\"")?,
        name: name.ok_or("it has no \"name\"")?,
        names,
        female: female.ok_or("it has no \"female\" rend")?,
        male,
        icon: icon.ok_or("it has no \"icon\"")?,
        template: template.ok_or("it has no \"template\"")?,
    })
}

fn text(value: &Value) -> Result<&str, String> {
    match value {
        Value::Text(text) => Ok(text),
        other => Err(format!("is {}", other.kind())),
    }
}

// The name the game shows under the item's tile: one line of at most `NAME_CHARS` characters, safe to log.
fn piece_name(value: &Value) -> Result<String, String> {
    let name = text(value)?;
    let chars = name.chars().count();
    if chars == 0 || chars > NAME_CHARS {
        return Err(format!("is not 1 to {NAME_CHARS} characters"));
    }
    if name.chars().any(retrofit_modfiles::inside::bends_a_line) || name.trim() != name {
        return Err("has a control character or spaces at an end".to_owned());
    }
    Ok(name.to_owned())
}

fn languages(value: Value) -> Result<Vec<(String, String)>, String> {
    let Value::Object(fields) = value else {
        return Err(format!("is {}", value.kind()));
    };
    if fields.len() > LANGUAGES {
        return Err(format!("gives over {LANGUAGES} languages"));
    }
    fields
        .into_iter()
        .map(|(language, value)| {
            let is_language = (1..=LANGUAGE_CHARS).contains(&language.len())
                && language.bytes().all(|byte| byte.is_ascii_alphabetic());
            if !is_language {
                return Err("has a language that is not a game language folder's name".to_owned());
            }
            let name = piece_name(&value).map_err(|why| format!("in {language} {why}"))?;
            Ok((language, name))
        })
        .collect()
}

fn file(value: &Value, kind: &str) -> Result<ModPath, String> {
    let text = text(value)?;
    let path = ModPath::parse(text).map_err(str::to_owned)?;
    // `ModPath::parse` strips `$CONTENT_DATA/`; any other folder variable is still here and is refused.
    if path.as_str().starts_with('$') {
        return Err(
            "is written with a folder variable; write a path inside this skin's folder".to_owned(),
        );
    }
    if !path.is_kind(kind) {
        return Err(format!("is no {kind} file"));
    }
    Ok(path)
}

fn template_name(value: &Value) -> Result<String, String> {
    let name = text(value)?;
    let fits = name.len() <= TEMPLATE_CHARS
        && TEMPLATE_STARTS.iter().any(|start| name.starts_with(start))
        && name.ends_with(REND_KIND)
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_.".contains(&byte)
        });
    if fits {
        Ok(name.to_owned())
    } else {
        Err(format!(
            "is not the file name of a vanilla item's female rend, as char_female_outfit_golf_hat.rend or \
             char_shared_outfit_default_backpack.rend (at most {TEMPLATE_CHARS} characters)"
        ))
    }
}

// A field name as quoted in a remark. Anything other than a short plain identifier is not echoed to the log.
fn shown(name: &str) -> String {
    let plain = (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    if plain {
        format!("\"{name}\"")
    } else {
        "a field".to_owned()
    }
}

#[cfg(test)]
mod tests;
