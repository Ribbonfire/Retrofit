//! Loads the fonts for the game's current language from the game folder: which ones the game rasterizes in full
//! (`Data/Gui/Fonts/ManualFontDataInput.xml`), their files and sizes (`Data/Gui/Language/<language>/Fonts.xml`), and
//! the characters each file covers (its `cmap` table). Reloaded when the panel opens under a different language.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::cmap::{self, Coverage};
use super::{Fitted, Font, Glyphs};
use crate::{language, log};

/// The language folder to use when the game's language is unknown; the game falls back to English too.
const DEFAULT_LANGUAGE: &str = "English";
/// The largest `cmap` table read; the game's CJK fonts have tables well under a megabyte.
const MOST_TABLE_BYTES: u32 = 8 << 20;

/// The most recently loaded fonts, with their language.
static READ: Mutex<Option<(String, Glyphs)>> = Mutex::new(None);

/// Loads the fonts for the game's current language unless they are already loaded, and logs how many were read or why
/// none could be.
pub fn refresh() {
    let refreshed = catch_unwind(AssertUnwindSafe(|| {
        let language = language::saved().unwrap_or_else(|| DEFAULT_LANGUAGE.to_owned());
        let Ok(mut read) = READ.lock() else {
            return;
        };
        if read.as_ref().is_some_and(|(of, _)| *of == language) {
            return;
        }
        let glyphs = game_folder().and_then(|game| load(&game, &language));
        match &glyphs {
            Ok(glyphs) => log::line(&format!(
                "mods panel: texts in the {} fonts the game draws whole in {language}",
                glyphs.fonts.len()
            )),
            Err(why) => log::line(&format!(
                "mods panel: texts as they are, a character the font lacks shows as a box, {why}"
            )),
        }
        *read = Some((language, glyphs.unwrap_or_default()));
    }));
    if refreshed.is_err() {
        log::line("mods panel: texts as they are, reading the game's fonts panicked");
    }
}

/// Fits `text` to `wanted` (`Glyphs::fit`). Returns no change while no fonts are loaded.
pub fn fit(text: &str, wanted: &CStr) -> Fitted {
    READ.lock()
        .ok()
        .and_then(|read| read.as_ref().map(|(_, glyphs)| glyphs.fit(text, wanted)))
        .unwrap_or_default()
}

// The exe is `<game>\Release\ScrapMechanic.exe`.
fn game_folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|error| format!("the exe's path: {error}"))?;
    exe.parent()
        .and_then(Path::parent)
        .map(Path::to_owned)
        .ok_or_else(|| format!("{} is in no game folder", exe.display()))
}

/// The fully rasterized fonts for `language` in the game folder `game`.
pub(super) fn load(game: &Path, language: &str) -> Result<Glyphs, String> {
    let gui = game.join("Data").join("Gui");
    let fonts = gui.join("Fonts");
    let data = text_of(&fonts.join("ManualFontDataInput.xml"))?;
    let whole = whole_fonts(&data);
    let listed = text_of(&gui.join("Language").join(language).join("Fonts.xml"))?;
    let resources = resources(&listed);
    let mut glyphs = Glyphs::default();
    let mut files: HashMap<&str, usize> = HashMap::new();
    for resource in resources
        .iter()
        .filter(|resource| whole.contains(&resource.name))
    {
        let coverage = match files.get(resource.source) {
            Some(&coverage) => coverage,
            None => {
                let file = fonts.join(resource.source);
                glyphs.coverages.push(
                    coverage_of(&file)
                        .map_err(|error| format!("{}: {error}", file.display()))?
                        .ok_or_else(|| format!("{} has no Unicode cmap", file.display()))?,
                );
                files.insert(resource.source, glyphs.coverages.len() - 1);
                glyphs.coverages.len() - 1
            }
        };
        glyphs.fonts.push(Font {
            name: CString::new(resource.name).map_err(|_| "a font's name holds a NUL")?,
            size: resource.size,
            coverage,
        });
    }
    if glyphs.fonts.is_empty() {
        return Err(format!(
            "{language}'s Fonts.xml has none of the fonts drawn whole"
        ));
    }
    Ok(glyphs)
}

fn text_of(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// A font resource: its name, its file in `Data/Gui/Fonts` and its size.
struct Resource<'a> {
    name: &'a str,
    source: &'a str,
    size: f32,
}

/// The fonts marked "Allow all" in `ManualFontDataInput.xml`, for which the game rasterizes every glyph in the file.
pub fn whole_fonts(data: &str) -> Vec<&str> {
    data.split("<Font name=\"")
        .skip(1)
        .filter(|entry| {
            entry
                .split("</Font>")
                .next()
                .is_some_and(|inside| inside.contains("\"Allow all\""))
        })
        .filter_map(|entry| entry.split('"').next())
        .collect()
}

/// The TrueType fonts in a language's `Fonts.xml` whose file is a bare name, so it lives in `Data/Gui/Fonts` itself.
fn resources(fonts: &str) -> Vec<Resource<'_>> {
    fonts
        .split("<Resource ")
        .skip(1)
        .filter_map(|entry| {
            let entry = entry.split("</Resource>").next()?;
            let property = |key: &str| {
                entry
                    .split_once(&format!("key=\"{key}\""))?
                    .1
                    .split_once("value=\"")?
                    .1
                    .split('"')
                    .next()
            };
            let source = property("Source")?;
            Some(Resource {
                name: entry.split_once("name=\"")?.1.split('"').next()?,
                source: (!source.contains(['/', ':']) && !source.contains(char::from(92)))
                    .then_some(source)?,
                size: property("Size")?.trim().parse().ok()?,
            })
        })
        .collect()
}

/// The coverage of the font `file` from its `cmap` table; `None` if it has no Unicode subtable.
fn coverage_of(file: &Path) -> std::io::Result<Option<Coverage>> {
    let mut file = File::open(file)?;
    let mut header = [0; 12];
    file.read_exact(&mut header)?;
    let Some(length) = cmap::directory_length(&header) else {
        return Ok(None);
    };
    let mut directory = vec![0; length];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut directory)?;
    let Some((offset, length)) =
        cmap::table(&directory).filter(|&(_, length)| length <= MOST_TABLE_BYTES)
    else {
        return Ok(None);
    };
    let mut table = vec![0; length as usize];
    file.seek(SeekFrom::Start(u64::from(offset)))?;
    file.read_exact(&mut table)?;
    Ok(cmap::coverage(&table))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_drawn_whole_and_their_files_and_sizes_are_read_from_the_games_xml() {
        let whole = whole_fonts(
            r#"<Font name="SM_Digital"><Data type="String" value="0123"/></Font>
            <Font name="SM_TextTiny">
                <!-- item descriptions -->
                <Data type="Override" value="Allow all"/>
            </Font>"#,
        );
        assert_eq!(whole, ["SM_TextTiny"]);
        let found = resources(
            r#"<Resource type="ResourceTrueTypeFont" name="SM_TextTiny">
                <Property key="Source" value="Inter_Medium.otf" />
                <Property key="Size" value="7" />
            </Resource>
            <Resource type="ResourceTrueTypeFont" name="Elsewhere">
                <Property key="Source" value="../Elsewhere.otf" />
                <Property key="Size" value="7" />
            </Resource>
            <Resource type="ResourceTrueTypeFont" name="SM_IntlText">
                <Property key="Size" value="18.000000" />
                <Property key="Source" value="NotoSans-Medium.ttf" />
            </Resource>"#,
        );
        let found: Vec<(&str, &str, f32)> = found
            .iter()
            .map(|resource| (resource.name, resource.source, resource.size))
            .collect();
        assert_eq!(
            found,
            [
                ("SM_TextTiny", "Inter_Medium.otf", 7.0),
                ("SM_IntlText", "NotoSans-Medium.ttf", 18.0)
            ]
        );
    }
}
