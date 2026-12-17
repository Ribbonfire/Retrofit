//! A subscribed Workshop item as the panel shows it, read from Steam's `SteamUGCDetails_t`, its preview URL and its
//! statistics. Steam's strings are fixed-size C arrays of UTF-8 ending at the first NUL; invalid UTF-8 is shown with
//! replacement characters rather than rejected.

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub description: String,
    /// The author's Steam ID.
    pub owner: u64,
    /// Unix seconds.
    pub updated: u32,
    /// When the player subscribed.
    pub subscribed: u32,
    pub file_size: u64,
    pub votes_up: u32,
    pub votes_down: u32,
    /// Steam's score, 0 to 1.
    pub score: f32,
    pub preview_url: Option<String>,
    pub subscriptions: Option<u64>,
}

/// One query result as Steam returns it, strings still as C arrays. The DLL fills it from `SteamUGCDetails_t`.
#[derive(Clone, Copy, Debug)]
pub struct Details<'a> {
    pub id: u64,
    /// `EResult`; only OK (1) is an item.
    pub result: u32,
    pub title: &'a [u8],
    pub description: &'a [u8],
    pub owner: u64,
    pub updated: u32,
    pub subscribed: u32,
    pub file_size: i32,
    pub votes_up: u32,
    pub votes_down: u32,
    pub score: f32,
}

/// `k_EResultOK`.
pub const RESULT_OK: u32 = 1;

impl Item {
    /// The item `details` describe, with its preview URL and statistics; `None` when Steam's result for it is not
    /// OK.
    pub fn read(
        details: &Details<'_>,
        preview_url: &[u8],
        subscriptions: Option<u64>,
    ) -> Option<Self> {
        if details.result != RESULT_OK {
            return None;
        }
        let preview_url = c_text(preview_url);
        Some(Self {
            id: details.id,
            title: c_text(details.title),
            description: c_text(details.description),
            owner: details.owner,
            updated: details.updated,
            subscribed: details.subscribed,
            file_size: u64::try_from(details.file_size).unwrap_or(0),
            votes_up: details.votes_up,
            votes_down: details.votes_down,
            score: details.score,
            preview_url: (!preview_url.is_empty()).then_some(preview_url),
            subscriptions,
        })
    }
}

/// The string in a C array: up to the first NUL, or the whole array if it has none.
pub fn c_text(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[cfg(test)]
mod tests;
