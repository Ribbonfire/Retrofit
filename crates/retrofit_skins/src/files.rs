//! Reading one Workshop item from disk: whether it is a skin, and whether every file its pieces need exists inside
//! its folder and within the limits. A piece whose files fail, or that would push the item past its file count, byte
//! or pixel budget, is left out with a remark. An item with no wearable piece is refused.
//!
//! Files are checked as they are when the item is read. Replacing one with a link afterwards, or planting a hard link
//! to a file outside the folder, takes local write access to the Workshop folder; Steam never creates either.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use retrofit_modfiles::inside::ModPath;
use retrofit_modfiles::mod_id::{self, DESCRIPTION_NAME};
use retrofit_modfiles::read;

use crate::limits::{
    ICON_BYTES, ICON_SIDE, ITEM_BYTES, ITEM_FILES, ITEM_PIXELS, MANIFEST_BYTES, MANIFEST_NAME,
    MESH_BYTES, REND_BYTES, TEXTURE_BYTES,
};
use crate::manifest::{self, Manifest, PieceFile};
use crate::png;
use crate::rend::{self, Kind};
use crate::slot::Slot;
use crate::stamp::stamp;
use crate::texture;
use crate::uuid::piece_uuid;

/// A piece that can be worn, with its uuid.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub uuid: [u8; 16],
    pub place: u8,
    pub slot: Slot,
    pub name: String,
    pub names: Vec<(String, String)>,
    pub female: ModPath,
    pub male: Option<ModPath>,
    pub icon: ModPath,
    pub template: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// Workshop id.
    pub item: u64,
    pub folder: PathBuf,
    /// Exactly as the item's `description.json` writes it. The game refers to the folder as `$CONTENT_<local_id>`.
    pub local_id: String,
    pub pieces: Vec<Piece>,
    /// Remarks for the author.
    pub notes: Vec<String>,
    /// [`stamp`] of the files as read: the manifest, the description and every file the pieces reference.
    pub stamp: u64,
}

impl Skin {
    /// Reads `rend` with `$CONTENT_<key>` in place of `$CONTENT_<localId>`. The localId is chosen by the author and
    /// another item can copy it; `key` comes from the caller, so the paths always resolve to this skin's files.
    pub fn rend_under(&self, rend: &ModPath, key: &str) -> Result<Vec<u8>, String> {
        read::inside(&self.folder, rend.as_str(), REND_BYTES)
            .and_then(|bytes| rend::rekeyed(&bytes, &self.local_id, key))
            .map_err(|why| format!("{rend}: {why}"))
    }

    /// Reads the PNG of a piece's `icon`.
    pub fn icon(&self, icon: &ModPath) -> Result<Vec<u8>, String> {
        read::inside(&self.folder, icon.as_str(), ICON_BYTES)
            .map_err(|why| format!("{icon}: {why}"))
    }
}

/// Reads the skin in `folder`, or the reason it is refused. `None` when the item has no manifest.
pub fn read_skin(item: u64, folder: &Path) -> Option<Result<Skin, String>> {
    let there = folder.join(MANIFEST_NAME).symlink_metadata();
    if there.is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        return None;
    }
    Some(read(item, folder))
}

fn read(item: u64, folder: &Path) -> Result<Skin, String> {
    let local_id = mod_id::local_id(folder)?;
    let bytes = read::inside(folder, MANIFEST_NAME, MANIFEST_BYTES)
        .map_err(|why| format!("{MANIFEST_NAME}: {why}"))?;
    let Manifest {
        pieces: listed,
        mut notes,
    } = manifest::parse(&bytes).map_err(|why| format!("{MANIFEST_NAME}: {why}"))?;
    let mut held = Files::default();
    let mut pieces = Vec::new();
    for piece in listed {
        let mut files = held.clone();
        match piece_files(folder, &local_id, &piece, &mut files) {
            Ok(()) => {
                held = files;
                pieces.push(worn(item, piece));
            }
            Err(why) => notes.leave_out(piece.place, &why),
        }
    }
    if pieces.is_empty() {
        let why = notes.first_left_out().unwrap_or("it lists none");
        return Err(format!("no piece of it can be worn: {why}"));
    }
    let files = [MANIFEST_NAME, DESCRIPTION_NAME]
        .into_iter()
        .chain(held.sizes.keys().map(ModPath::as_str));
    Ok(Skin {
        item,
        folder: folder.to_path_buf(),
        stamp: stamp(folder, files),
        local_id,
        pieces,
        notes: notes.finish(),
    })
}

fn worn(item: u64, piece: PieceFile) -> Piece {
    Piece {
        uuid: piece_uuid(item, piece.place),
        place: piece.place,
        slot: piece.slot,
        name: piece.name,
        names: piece.names,
        female: piece.female,
        male: piece.male,
        icon: piece.icon,
        template: piece.template,
    }
}

/// The distinct files the item's pieces reference so far, with their sizes. A file is checked once, however many
/// pieces reference it.
#[derive(Clone, Default)]
struct Files {
    sizes: BTreeMap<ModPath, u64>,
    bytes: u64,
    /// Total texture pixels.
    pixels: u64,
}

impl Files {
    fn has(&self, path: &ModPath) -> bool {
        self.sizes.contains_key(path)
    }

    fn add(&mut self, path: &ModPath, size: u64) -> Result<(), String> {
        if self.sizes.insert(path.clone(), size).is_some() {
            return Ok(());
        }
        self.bytes += size;
        if self.sizes.len() > ITEM_FILES {
            return Err(format!("with it the skin names over {ITEM_FILES} files"));
        }
        if self.bytes > ITEM_BYTES {
            return Err(format!(
                "with it the skin's files are over {} together",
                read::size(ITEM_BYTES)
            ));
        }
        Ok(())
    }

    fn add_pixels(&mut self, (width, height): (u32, u32)) -> Result<(), String> {
        self.pixels += u64::from(width) * u64::from(height);
        if self.pixels > ITEM_PIXELS {
            return Err(format!(
                "with it the skin's textures are over {} million pixels together",
                ITEM_PIXELS / 1_000_000
            ));
        }
        Ok(())
    }
}

// Checks every file the piece needs and adds it to `files`.
fn piece_files(
    folder: &Path,
    local_id: &str,
    piece: &PieceFile,
    files: &mut Files,
) -> Result<(), String> {
    for rend_path in std::iter::once(&piece.female).chain(&piece.male) {
        let bytes = read::inside(folder, rend_path.as_str(), REND_BYTES)
            .map_err(|why| format!("{rend_path}: {why}"))?;
        files.add(rend_path, bytes.len() as u64)?;
        let named =
            rend::own_files(&bytes, local_id).map_err(|why| format!("{rend_path}: {why}"))?;
        for (path, kind) in named {
            if files.has(&path) {
                continue;
            }
            let limit = match kind {
                Kind::Mesh => MESH_BYTES,
                Kind::Texture => TEXTURE_BYTES,
            };
            let failed = |why| format!("{path}, which {rend_path} names: {why}");
            let size = sized(folder, &path, limit).map_err(failed)?;
            files.add(&path, size)?;
            if kind == Kind::Texture {
                let sides = head(folder, &path, texture::HEADER_BYTES)
                    .and_then(|header| texture::size(path.as_str(), &header))
                    .map_err(failed)?;
                files.add_pixels(sides)?;
            }
        }
    }
    // Check the icon even if another piece already referenced the file as a texture: only icons have to be square.
    let icon = &piece.icon;
    let size = sized(folder, icon, ICON_BYTES).map_err(|why| format!("{icon}: {why}"))?;
    let header = head(folder, icon, png::HEADER_BYTES).map_err(|why| format!("{icon}: {why}"))?;
    let (width, height) = png::size(&header).map_err(|why| format!("{icon}: {why}"))?;
    if width != height || !ICON_SIDE.contains(&width) {
        return Err(format!(
            "{icon}: it is {width}x{height}; an icon is square, {} to {} pixels",
            ICON_SIDE.start(),
            ICON_SIDE.end()
        ));
    }
    files.add(icon, size)
}

fn sized(folder: &Path, path: &ModPath, limit: u64) -> Result<u64, String> {
    let size = path.size(folder)?;
    if size > limit {
        return Err(read::over(limit));
    }
    Ok(size)
}

// The first `bytes` bytes of a file, or all of a shorter one.
fn head(folder: &Path, path: &ModPath, bytes: usize) -> Result<Vec<u8>, String> {
    let mut head = Vec::new();
    path.open(folder)?
        .take(bytes as u64)
        .read_to_end(&mut head)
        .map_err(|error| error.to_string())?;
    Ok(head)
}

#[cfg(test)]
pub(crate) mod tests;
