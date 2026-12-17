//! A mod's `localId`: the uuid in its `description.json` that the game knows its folder by, `$CONTENT_<localId>`.

use std::path::Path;

use crate::json::{self, Value};
use crate::{read, uuid};

/// The prefix of a mod's folder alias in game paths; the `localId` follows it.
pub const CONTENT_PREFIX: &str = "$CONTENT_";
/// The game's metadata file for a mod or Workshop item. It holds the `localId`.
pub const DESCRIPTION_NAME: &str = "description.json";
const DESCRIPTION_BYTES: u64 = 64 << 10;

/// Returns the `localId` from `folder`'s description file, exactly as written there.
pub fn local_id(folder: &Path) -> Result<String, String> {
    described(folder).map_err(|why| format!("{DESCRIPTION_NAME}: {why}"))
}

fn described(folder: &Path) -> Result<String, String> {
    let bytes = read::inside(folder, DESCRIPTION_NAME, DESCRIPTION_BYTES)?;
    let Value::Object(fields) = json::parse(&bytes).map_err(|refused| refused.to_string())? else {
        return Err("its value is not an object".to_owned());
    };
    (fields.into_iter())
        .find_map(|(name, value)| match (name.as_str(), value) {
            ("localId", Value::Text(text)) => Some(text),
            _ => None,
        })
        .filter(|text| uuid::from_text(text.as_bytes()).is_some())
        .ok_or_else(|| "it has no \"localId\" uuid".to_owned())
}
