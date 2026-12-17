//! Validation of the files a piece's rend references.
//!
//! A rend is the game's JSON description of one wearable mesh; its mesh and texture paths are strings that start with
//! a folder variable. A skin's own files are written `$CONTENT_<localId>/<path>`, with the localId exactly as
//! `description.json` spells it, because the game matches folder keys by exact text. Game files may be referenced
//! under the variables vanilla rends use (`GAME_VARIABLES`).
//!
//! Every path must stay inside its folder, and the skin's own files must be in a format whose game loader has been
//! tested ([`KINDS`]). Files of other mods, any other variable, and paths without a variable are refused.

use std::collections::BTreeSet;

use retrofit_modfiles::inside::ModPath;
use retrofit_modfiles::json::{self, Value};
use retrofit_modfiles::mod_id::CONTENT_PREFIX;

use crate::limits::REND_BYTES;

/// File extensions a rend may reference in the skin's folder, and what each one is.
pub const KINDS: [(&str, Kind); 4] = [
    (".dae", Kind::Mesh),
    (".tga", Kind::Texture),
    (".dds", Kind::Texture),
    (".png", Kind::Texture),
];

/// The folder variables vanilla character rends use, found by reading every character rend the game ships.
pub const GAME_VARIABLES: [&str; 4] =
    ["$GAME_DATA/", "$SURVIVAL_DATA/", PACKED, "$CHALLENGE_DATA/"];

/// The only folder the game ships packed, with none of its files on disk. A skin's rend may use its textures, but a
/// mesh from it is drawn as nothing, silently (tested with two meshes).
const PACKED: &str = "$CUSTOMIZATION_DATA/";

const OUTSIDE: &str =
    "it names a file outside this skin's folder; write $CONTENT_<this item's localId>/...";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mesh,
    Texture,
}

/// The skin's own files that `rend` references, deduplicated, in order of first mention. `own` is the item's localId
/// as its `description.json` writes it.
pub fn own_files(rend: &[u8], own: &str) -> Result<Vec<(ModPath, Kind)>, String> {
    let value = json::parse(rend).map_err(|refused| refused.to_string())?;
    // The limit applies to what `rekeyed` will write, where a number may take more bytes than in the author's text.
    if value.write().len() as u64 > REND_BYTES {
        return Err(format!(
            "written out it is larger than {} KB",
            REND_BYTES >> 10
        ));
    }
    let mut texts = Vec::new();
    collect_texts(&value, &mut texts);
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for text in texts {
        if let Some((path, kind)) = own_file(text, own)?
            && seen.insert(path.clone())
        {
            files.push((path, kind));
        }
    }
    Ok(files)
}

/// Rewrites `rend` so the skin's own files are under `$CONTENT_<key>` instead of `$CONTENT_<own>`. The output is
/// serialized from the validated value, so the game's parser cannot see anything in the author's text that ours missed
/// (escapes, comments).
pub fn rekeyed(rend: &[u8], own: &str, key: &str) -> Result<Vec<u8>, String> {
    own_files(rend, own)?;
    let mut value = json::parse(rend).map_err(|refused| refused.to_string())?;
    rekey(
        &mut value,
        &format!("{CONTENT_PREFIX}{own}/"),
        &format!("{CONTENT_PREFIX}{key}/"),
    );
    Ok(value.write().into_bytes())
}

// Replaces the prefix `from` with `to` in every string.
fn rekey(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::Text(text) => {
            if let Some(inside) = text.strip_prefix(from) {
                *text = format!("{to}{inside}");
            }
        }
        Value::List(items) => items.iter_mut().for_each(|item| rekey(item, from, to)),
        Value::Object(fields) => fields
            .iter_mut()
            .for_each(|(_, item)| rekey(item, from, to)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

// The skin file a string references, or `None` for a game file or a string that is not a path.
fn own_file(text: &str, own: &str) -> Result<Option<(ModPath, Kind)>, String> {
    // The game may read a string only up to a NUL.
    if text.contains(char::is_control) {
        return Err("a text in it holds a control character".to_owned());
    }
    let content = text
        .get(..CONTENT_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(CONTENT_PREFIX));
    if content {
        let rest = &text[CONTENT_PREFIX.len()..];
        let (key, inside) = rest.split_once('/').unwrap_or((rest, ""));
        if !text.starts_with(CONTENT_PREFIX) || key != own {
            return Err(OUTSIDE.to_owned());
        }
        let path = inside_path(inside)?;
        let kind = kind_of(&path).ok_or_else(|| {
            format!(
                "it names {path}, which is none of {}",
                KINDS.map(|(kind, _)| kind).join(", ")
            )
        })?;
        return Ok(Some((path, kind)));
    }
    if let Some((variable, inside)) = GAME_VARIABLES
        .iter()
        .find_map(|&variable| Some((variable, text.strip_prefix(variable)?)))
    {
        // A vanilla file. The game loads those all the time, so only the path is checked.
        let path = inside_path(inside)?;
        if variable == PACKED && kind_of(&path) != Some(Kind::Texture) {
            return Err(format!(
                "it names {path} under {PACKED}, where a skin may use only textures: the game draws no mesh from there"
            ));
        }
        return Ok(None);
    }
    if text.starts_with('$') {
        return Err(format!(
            "it names a file under a folder variable a skin may not use; use $CONTENT_<this item's localId> or one of {}",
            GAME_VARIABLES.join(", ")
        ));
    }
    if names_a_file(text) || text.contains(['/', '\\']) {
        return Err("it names a file without a folder variable".to_owned());
    }
    Ok(None)
}

fn inside_path(inside: &str) -> Result<ModPath, String> {
    if inside.starts_with('$') {
        return Err("a file it names: a folder variable inside a path".to_owned());
    }
    ModPath::parse(inside).map_err(|why| format!("a file it names: {why}"))
}

fn collect_texts<'a>(value: &'a Value, texts: &mut Vec<&'a str>) {
    match value {
        Value::Text(text) => texts.push(text),
        Value::List(items) => items.iter().for_each(|item| collect_texts(item, texts)),
        Value::Object(fields) => fields
            .iter()
            .for_each(|(_, item)| collect_texts(item, texts)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn kind_of(path: &ModPath) -> Option<Kind> {
    KINDS
        .iter()
        .find(|(kind, _)| path.is_kind(kind))
        .map(|&(_, kind)| kind)
}

// Whether a string ends in the extension of a file the game loads.
fn names_a_file(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    KINDS.iter().any(|(kind, _)| lower.ends_with(kind))
        || [".rend", ".fbx", ".mesh"]
            .iter()
            .any(|kind| lower.ends_with(kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0a1b2c3d-4e5f-6789-abcd-ef0123456789";

    fn files(rend: &str) -> Result<Vec<(String, Kind)>, String> {
        own_files(rend.as_bytes(), ID).map(|files| {
            files
                .into_iter()
                .map(|(path, kind)| (path.to_string(), kind))
                .collect()
        })
    }

    #[test]
    fn the_skins_own_files_are_named_once_each() {
        let rend = format!(
            r#"{{"lodList": [{{"mesh": "$CONTENT_{ID}/helmet.dae", "subMeshList": [{{
                "textureList": ["$CONTENT_{ID}/tex/helmet_dif.tga", "$CONTENT_{ID}/tex/helmet_nor.DDS",
                    "$SURVIVAL_DATA/Character/Textures/skin_asg.tga", "$CONTENT_{ID}/tex/helmet_dif.tga"],
                "material": "DifAsgNor", "custom": {{"color": "0xff0000"}}}}]}}]}}"#
        );
        assert_eq!(
            files(&rend),
            Ok(vec![
                ("helmet.dae".to_owned(), Kind::Mesh),
                ("tex/helmet_dif.tga".to_owned(), Kind::Texture),
                ("tex/helmet_nor.DDS".to_owned(), Kind::Texture),
            ])
        );
    }

    #[test]
    fn a_rend_under_another_key_names_the_same_files_there() {
        let key = "52465346-0000-8000-8000-000000000007";
        let rend = format!(
            r#"{{"mesh":"$CONTENT_{ID}/a.dae","maps":["$GAME_DATA/b.tga","$CONTENT_{ID}/c.tga"],"n":1}}"#
        );
        let moved = |rend: &str| {
            let moved = rekeyed(rend.as_bytes(), ID, key).expect("a fit rend");
            String::from_utf8(moved).expect("text")
        };
        assert_eq!(moved(&rend), rend.replace(ID, key));
        // A `$` written as a JSON escape is the same path to the game but different raw text.
        let escaped = format!(r#"{{"mesh": "@u0024CONTENT_{ID}/a.dae"}}"#).replace('@', "\\");
        let plain = format!(r#"{{"mesh":"$CONTENT_{key}/a.dae"}}"#);
        assert_eq!(moved(&escaped), plain);
        let hidden =
            format!(r#"{{"mesh": "$CONTENT_{ID}/a.dae" /* "mesh": "//x/a.dae" */}} // "a.dae""#);
        assert_eq!(moved(&hidden), plain, "no comment goes to the game");
        let other = r#"{"mesh": "$CONTENT_00000000-0000-0000-0000-000000000001/a.dae"}"#;
        assert!(rekeyed(other.as_bytes(), ID, key).is_err());
    }

    #[test]
    fn a_rend_full_of_extreme_numbers_does_not_grow() {
        let rend = format!("[{}0]", "5e-324,1e308,".repeat(1000));
        let moved = rekeyed(rend.as_bytes(), ID, ID).expect("a fit rend");
        assert_eq!(moved.len(), rend.len());
    }

    #[test]
    fn a_rend_that_would_grow_past_the_limit_is_refused() {
        let rend = format!("[{}0]", "1e16,".repeat(REND_BYTES as usize / 8));
        assert!((rend.len() as u64) < REND_BYTES);
        assert_eq!(
            own_files(rend.as_bytes(), ID),
            Err("written out it is larger than 256 KB".to_owned())
        );
    }

    #[test]
    fn the_games_own_files_pass_under_its_variables() {
        for text in [
            "$GAME_DATA/Character/Char_Classic/backpack_geo.dae",
            "$SURVIVAL_DATA/Character/Char_Male/Outfit/hat.fbx",
            "$CUSTOMIZATION_DATA/Textures/hat_dif.tga",
            "$CUSTOMIZATION_DATA/Textures/hat_nor.DDS",
            "$CHALLENGE_DATA/Character/x.mesh",
        ] {
            assert_eq!(
                files(&format!(r#"{{"mesh": "{text}"}}"#)),
                Ok(Vec::new()),
                "{text}"
            );
        }
    }

    #[test]
    fn another_folder_or_a_bare_file_is_refused() {
        let other = "00000000-0000-0000-0000-000000000001";
        for (text, why) in [
            (
                format!("$CONTENT_{other}/a.dae"),
                "outside this skin's folder",
            ),
            (
                "$CONTENT_DATA/a.dae".to_owned(),
                "outside this skin's folder",
            ),
            (
                format!("$CONTENT_{}/a.dae", ID.to_uppercase()),
                "outside this skin's folder",
            ),
            (
                format!("$content_{other}/a.dae"),
                "outside this skin's folder",
            ),
            (format!("$content_{ID}/a.dae"), "outside this skin's folder"),
            (format!("$CONTENT_{ID}"), "a file it names"),
            (format!("$CONTENT_{ID}/../a.dae"), "a file it names"),
            (
                format!("$CONTENT_{ID}/$CONTENT_DATA/a.dae"),
                "a folder variable inside a path",
            ),
            (
                format!("$CONTENT_{ID}/a.exe"),
                "which is none of .dae, .tga, .dds, .png",
            ),
            (format!("$CONTENT_{ID}/a.fbx"), "which is none of"),
            (
                "$SURVIVAL_DATA/../../workshop/x.dae".to_owned(),
                "a file it names",
            ),
            ("$SURVIVAL_DATA/C:/x.dae".to_owned(), "a file it names"),
            (
                "$SURVIVAL_DATA/$CONTENT_DATA/x.dae".to_owned(),
                "a folder variable inside a path",
            ),
            (
                "$SURVIVAL_DATA\\x.dae".to_owned(),
                "a folder variable a skin may not use",
            ),
            (
                "$survival_data/x.dae".to_owned(),
                "a folder variable a skin may not use",
            ),
            (
                "$CUSTOMIZATION_DATA/Character/hat.dae".to_owned(),
                "the game draws no mesh from there",
            ),
            (
                "$CUSTOMIZATION_DATA/Character/hat.fbx".to_owned(),
                "the game draws no mesh from there",
            ),
            (
                "$FOO/x.dae".to_owned(),
                "a folder variable a skin may not use",
            ),
            ("$DATA".to_owned(), "a folder variable a skin may not use"),
            ("C:/Users/x/a.dae".to_owned(), "without a folder variable"),
            (
                "C:/Users/x/evil.bin".to_owned(),
                "without a folder variable",
            ),
            ("..\\a".to_owned(), "without a folder variable"),
            ("a.rend".to_owned(), "without a folder variable"),
            ("a.mesh".to_owned(), "without a folder variable"),
        ] {
            let rend = format!(r#"{{"mesh": "{}"}}"#, text.replace('\\', "\\\\"));
            let refused = files(&rend).expect_err(&text);
            assert!(refused.contains(why), "{text}: {refused}");
        }
    }

    #[test]
    fn texts_that_name_no_file_pass() {
        assert_eq!(
            files(
                r#"{"material": "DifAsgNor", "includes": ["UV0", "BLEND_WEIGHTS"], "flags": [true, 1, null]}"#
            ),
            Ok(Vec::new())
        );
    }

    #[test]
    fn what_a_carriage_return_hides_in_a_comment_is_read() {
        let hidden = "{ //\r \"mesh\": \"//share/x.dae\", //\n \"x\": 1 }";
        assert!(files(hidden).is_err());
    }

    #[test]
    fn a_control_character_in_a_text_is_refused() {
        let cut = r#"{"mesh": "x.dae@u0000y"}"#.replace('@', "\\");
        assert_eq!(
            files(&cut),
            Err("a text in it holds a control character".to_owned())
        );
    }

    #[test]
    fn a_broken_rend_says_where() {
        assert!(
            files("{\"mesh\": }")
                .expect_err("broken JSON")
                .starts_with("line 1, column")
        );
    }
}
