//! Makes one picture: downloads its preview image, checks it and draws it into the folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::address::Address;
use super::{Place, draw, store};
use crate::http::{FetchError, Get, Session};

/// The size limit for a preview image; Steam accepts none anywhere near it.
const MOST_BYTES: u64 = 16 << 20;
/// The time each step of a request gets, so a stalled request ends soon.
const STEP_TIME: Duration = Duration::from_secs(5);

/// Downloads the preview image at `address` over `session`, opening a session if there is none. A failure closes the
/// session, since its connection may be what failed.
pub fn download(
    session: &mut Option<Session>,
    address: &Address,
    time: Duration,
) -> Result<Vec<u8>, String> {
    let open = match session.take() {
        Some(open) => open,
        None => Session::open(STEP_TIME)?,
    };
    let get = Get {
        folder: &address.folder,
        name: &address.name,
        most: MOST_BYTES,
        redirects: false,
        deadline: Instant::now() + time,
    };
    let bytes = open.get(&get).map_err(|error| match error {
        FetchError::Unreachable(why) => why,
        FetchError::TooLarge => format!("{} is larger than {MOST_BYTES} bytes", address.name),
    })?;
    *session = Some(open);
    Ok(bytes)
}

pub fn is_kept(folder: &Path, preview: &str, place: Place) -> bool {
    Address::parse(preview)
        .is_ok_and(|address| store::kept(folder, &store::file(&address.hash, place.size())))
}

/// A downloaded preview image in a temporary file, deleted on drop. A file left behind is deleted when the next run
/// starts (`store::prune`).
pub struct Source<'a> {
    folder: &'a Path,
    hash: String,
    path: PathBuf,
}

impl<'a> Source<'a> {
    fn new(folder: &'a Path, hash: &str, bytes: &[u8]) -> Result<Self, String> {
        let source = Self {
            folder,
            hash: hash.to_owned(),
            path: folder.join(store::part(hash)),
        };
        fs::write(&source.path, bytes)
            .map_err(|error| format!("{} could not be written: {error}", source.path.display()))?;
        Ok(source)
    }

    /// The path of the picture for `place`.
    fn file(&self, place: Place) -> PathBuf {
        self.folder.join(store::file(&self.hash, place.size()))
    }

    pub fn draw(&self, place: Place) -> Result<(), String> {
        draw::draw(&self.path, &self.file(place), place.size(), place.fit())
    }

    /// The size in bytes of the picture for `place`, or 0 when it was not drawn.
    pub fn drawn(&self, place: Place) -> u64 {
        fs::metadata(self.file(place)).map_or(0, |metadata| metadata.len())
    }
}

impl Drop for Source<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Returns the file name of the picture for `place` of the item whose preview image is at `preview`: the one kept in
/// `folder`, or one drawn from what `fetch` returns, in which case the downloaded source comes with it.
pub fn make<'a>(
    folder: &'a Path,
    preview: &str,
    place: Place,
    fetch: impl FnOnce(&Address) -> Result<Vec<u8>, String>,
) -> Result<(String, Option<Source<'a>>), String> {
    let address = Address::parse(preview)?;
    let file = store::file(&address.hash, place.size());
    if store::kept(folder, &file) {
        store::used(folder, &file);
        return Ok((file, None));
    }
    let bytes = fetch(&address)?;
    if !draw::is_image(&bytes) {
        return Err(format!("{} is no JPEG, PNG or GIF", address.name));
    }
    let source = Source::new(folder, &address.hash, &bytes)?;
    source.draw(place)?;
    Ok((file, Some(source)))
}
