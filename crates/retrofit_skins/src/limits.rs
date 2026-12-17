//! Size and count limits for skin items.

use std::ops::RangeInclusive;

/// The file in an item's root folder that marks it as a skin.
pub const MANIFEST_NAME: &str = "retrofit_skin.json";
pub const MANIFEST_BYTES: u64 = 64 << 10;

/// Maximum pieces per item. A piece's index is stored in its uuid and in character data, so the list is short and an
/// index never changes meaning.
pub const PIECES: usize = 16;
// The index is one byte, both in the uuid and on the wire.
const _: () = assert!(PIECES <= 1 << 8);
/// Maximum characters in a piece's name, in any language.
pub const NAME_CHARS: usize = 40;
/// Maximum translations of a piece's name, besides English.
pub const LANGUAGES: usize = 32;
/// Maximum characters in a language name. These are the game's language folder names: "German", "Brazilian".
pub const LANGUAGE_CHARS: usize = 32;
/// Maximum characters in a template rend's name.
pub const TEMPLATE_CHARS: usize = 64;

pub const REND_BYTES: u64 = 256 << 10;
pub const MESH_BYTES: u64 = 32 << 20;
pub const TEXTURE_BYTES: u64 = 32 << 20;
/// Maximum texture width and height, in pixels.
pub const TEXTURE_SIDE: u32 = 4096;
pub const ICON_BYTES: u64 = 1 << 20;
/// Allowed icon side, in pixels. Icons are square.
pub const ICON_SIDE: RangeInclusive<u32> = 64..=512;

/// Distinct files referenced by one item's pieces (rends and icons included), and their total size. A piece that would
/// push the item past either limit is left out.
pub const ITEM_FILES: usize = 256;
pub const ITEM_BYTES: u64 = 256 << 20;
/// Total texture pixels per item: four maximum-size textures. A piece past this budget is left out as well.
pub const ITEM_PIXELS: u64 = 4 * (TEXTURE_SIDE as u64).pow(2);
/// Maximum skin items read from one Workshop folder.
pub const ITEMS: usize = 256;
