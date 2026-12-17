//! Pictures of the player's Workshop items for the MODS panel. Each item's preview image is downloaded from Steam's
//! image servers once, fitted to its row and its card (`draw`), and kept on disk for later runs (`store`).
//!
//! The panel's first rows are fetched at the main menu, so they are ready when it opens; after that come the rows in
//! sight and the next ones down the list. Worker threads do all of this because it is slow: 11 previews fetched one at
//! a time took 2.2 s, and letting the server scale them took longer still. The game's thread only reports which
//! pictures are in sight and takes those that are ready. A request carries nothing but the picture's address and
//! Retrofit's version (see `http`).

mod address;
mod draw;
mod make;
mod store;

use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use self::address::Address;
use self::draw::Fit;
use self::make::{download, is_kept, make};
use crate::{kill_switch, log};

/// Picture sizes for the row and the card in a view 2160 pixels high. That is twice the design sizes, so a 1080-high
/// view shows them at exactly half.
pub const THUMB: [i32; 2] = [280, 160];
pub const ART: [i32; 2] = [840, 472];
/// The card's own colour, for the bars beside a preview that is not 16:9.
pub const CARD_COLOUR: [u8; 3] = [41, 50, 56];
/// The time limit for a picture's first try, and for each later one, which a slow connection may need. Steam's server
/// now and then stalls on a request: one took over 30 s, and 0.1 s when asked again.
const FIRST_TIME: Duration = Duration::from_secs(10);
const LATER_TIME: Duration = Duration::from_secs(30);
/// The wait before a failed picture is tried again, doubled after each failure up to `MOST_DOUBLINGS` times.
const RETRY: Duration = Duration::from_secs(5);
const MOST_DOUBLINGS: u32 = 4;

/// Worker threads.
const THREADS: usize = 4;

static PICTURES: Pictures = Pictures::new();

/// The place a picture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Row,
    Card,
}

impl Place {
    fn size(self) -> [i32; 2] {
        match self {
            Self::Row => THUMB,
            Self::Card => ART,
        }
    }

    /// A row's strip is filled; a card shows the whole image.
    fn fit(self) -> Fit {
        match self {
            Self::Row => Fit::Fill,
            Self::Card => Fit::Whole(CARD_COLOUR),
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Row => Self::Card,
            Self::Card => Self::Row,
        }
    }
}

/// A preview image's address and the place its picture is for.
pub type Preview<'a> = (&'a str, Place);
/// The signature of [`in_sight`], as the panel takes it.
pub type InSight = fn(&[Option<Preview<'_>>], &[&str]) -> Vec<Option<String>>;
/// A [`Preview`] kept past the frame that asked for it.
type Wanted = (String, Place);

/// What came of one wanted picture.
struct Found {
    /// Its file name in the folder, or `None` when this try failed.
    file: Option<String>,
    /// Whether the panel has been given it.
    given: bool,
    /// The failed tries in a row, and when a failed picture is tried again.
    failures: u32,
    again: Instant,
}

struct Pictures {
    state: Mutex<State>,
    wake: Condvar,
}

struct State {
    started: bool,
    found: BTreeMap<Wanted, Found>,
    /// Pictures in sight or about to be that have no answer yet, in the order they are fetched.
    wanted: Vec<Wanted>,
    /// The images a thread is working on (named by `image`). No other thread takes one of them up, since both would
    /// write the same files.
    busy: Vec<String>,
    /// Whether the last picture failed.
    failing: bool,
    /// The bytes of the pictures on disk.
    kept: u64,
}

/// Starts the worker threads over `folder` the first time. Each later call, as the panel opens again, retries the
/// pictures that failed.
pub fn start(folder: &Path) {
    if !PICTURES.begin() {
        return;
    }
    let folder = folder.to_owned();
    spawn(move || {
        let (files, bytes) = store::prune(&folder, store::MOST_KEPT);
        PICTURES.state().kept = bytes;
        log::line(&format!(
            "workshop pictures: on, {files} file(s) kept, {} KB",
            bytes >> 10
        ));
        for _ in 1..THREADS {
            let folder = folder.clone();
            spawn(move || PICTURES.work(&folder));
        }
        PICTURES.work(&folder);
    });
}

fn spawn(work: impl FnOnce() + Send + 'static) {
    let spawned = thread::Builder::new()
        .name("retrofit pictures".to_owned())
        .spawn(|| {
            if panic::catch_unwind(AssertUnwindSafe(work)).is_err() {
                log::line("workshop pictures: a thread stopped by a panic");
            }
        });
    if let Err(error) = spawned {
        log::line(&format!("workshop pictures: no thread ({error})"));
    }
}

/// Returns the file of each picture in sight that is ready. The rest are fetched in this order, then the row pictures
/// of the addresses in `ahead`; pictures asked for earlier and in neither list now are dropped. The game loads a file
/// the panel names on its main thread, so each call hands out at most one file it has not given before.
pub fn in_sight(previews: &[Option<Preview<'_>>], ahead: &[&str]) -> Vec<Option<String>> {
    if kill_switch::tripped() {
        return vec![None; previews.len()];
    }
    PICTURES.in_sight(previews, ahead)
}

/// The name of the image at `address`: its hash, the last part of the path.
fn image(address: &str) -> &str {
    let address = address.trim_end_matches('/');
    address.rsplit('/').next().unwrap_or(address)
}

impl State {
    /// Whether `preview` is ready, or failed and is not yet due for another try.
    fn settled(&self, preview: &Wanted, now: Instant) -> bool {
        (self.found.get(preview)).is_some_and(|found| found.file.is_some() || now < found.again)
    }

    fn failures(&self, preview: &Wanted) -> u32 {
        self.found.get(preview).map_or(0, |found| found.failures)
    }

    /// The wanted pictures no thread is working on.
    fn free(&self) -> impl Iterator<Item = &Wanted> {
        self.wanted
            .iter()
            .filter(|(address, _)| !self.busy.iter().any(|busy| busy == image(address)))
    }
}

impl Pictures {
    const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                started: false,
                found: BTreeMap::new(),
                wanted: Vec::new(),
                busy: Vec::new(),
                failing: false,
                kept: 0,
            }),
            wake: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns true the first time, when the threads are to be started. Every call forgets the pictures that failed,
    /// so they are tried again at once.
    fn begin(&self) -> bool {
        let mut state = self.state();
        state.found.retain(|_, found| found.file.is_some());
        !std::mem::replace(&mut state.started, true)
    }

    fn in_sight(&self, previews: &[Option<Preview<'_>>], ahead: &[&str]) -> Vec<Option<String>> {
        let mut state = self.state();
        if !state.started {
            return vec![None; previews.len()];
        }
        let state = &mut *state;
        let previews: Vec<Option<Wanted>> = previews
            .iter()
            .map(|preview| preview.map(|(address, place)| (address.to_owned(), place)))
            .collect();
        let mut gave = false;
        let files = previews
            .iter()
            .map(|preview| {
                let found = state.found.get_mut(preview.as_ref()?)?;
                if found.file.is_some() && !found.given {
                    if gave {
                        return None;
                    }
                    gave = true;
                    found.given = true;
                }
                found.file.clone()
            })
            .collect();
        let now = Instant::now();
        let wanted: Vec<Wanted> = previews
            .into_iter()
            .flatten()
            .chain(
                ahead
                    .iter()
                    .map(|&address| (address.to_owned(), Place::Row)),
            )
            .filter(|preview| !state.settled(preview, now))
            .collect();
        if wanted != state.wanted {
            state.wanted = wanted;
            self.wake.notify_all();
        }
        files
    }

    /// Waits for the next picture to fetch and marks its image busy until `release`. The first picture already on disk
    /// (`is_kept`) goes first, so none of those waits behind a download; otherwise the first in line.
    fn next(&self, is_kept: impl Fn(&Wanted) -> bool) -> Wanted {
        loop {
            let mut free: Vec<Wanted> = self
                .wake
                .wait_while(self.state(), |state| state.free().next().is_none())
                .unwrap_or_else(PoisonError::into_inner)
                .free()
                .cloned()
                .collect();
            // The disk is read without the lock, which the game's thread takes each frame.
            let at = free.iter().position(&is_kept).unwrap_or(0);
            let next = free.swap_remove(at);
            let mut state = self.state();
            // It may have been dropped, or taken by another thread, in the meantime.
            if state.free().any(|free| *free == next) {
                state.busy.push(image(&next.0).to_owned());
                return next;
            }
        }
    }

    /// Records `file` as `preview`'s picture, or a failure when it is `None`. Returns whether this failure is the first
    /// after a success, so that a run of failures is logged once.
    fn answer(&self, preview: Wanted, file: Option<String>) -> bool {
        let mut state = self.state();
        let failed = file.is_none();
        state.wanted.retain(|wanted| *wanted != preview);
        let failures = state.failures(&preview) + u32::from(failed);
        let found = Found {
            file,
            given: false,
            failures,
            again: Instant::now() + pause(failures),
        };
        state.found.insert(preview, found);
        let failing = std::mem::replace(&mut state.failing, failed);
        failed && !failing
    }

    fn release(&self, address: &str) {
        self.state().busy.retain(|busy| busy != image(address));
        self.wake.notify_all();
    }

    fn work(&self, folder: &Path) {
        let mut session = None;
        loop {
            let preview = self.next(|(address, place)| is_kept(folder, address, *place));
            let address = preview.0.clone();
            let time = match self.state().failures(&preview) {
                0 => FIRST_TIME,
                _ => LATER_TIME,
            };
            self.have(folder, preview, |address| {
                download(&mut session, address, time)
            });
            self.release(&address);
        }
    }

    /// Gets `preview`'s picture, downloading it through `fetch` if needed. A download also draws the image's other
    /// picture while the disk has room for it.
    fn have(
        &self,
        folder: &Path,
        preview: Wanted,
        fetch: impl FnOnce(&Address) -> Result<Vec<u8>, String>,
    ) {
        let (address, place) = preview.clone();
        let (file, source, why) = match make(folder, &address, place, fetch) {
            Ok((file, source)) => (Some(file), source, None),
            Err(why) => (None, None, Some(why)),
        };
        if self.answer(preview, file)
            && let Some(why) = why
        {
            // Offline, every picture fails the same way, so only the first failure is logged.
            log::line(&format!("workshop pictures: one is missing, {why}"));
        }
        let Some(source) = source else {
            return;
        };
        self.state().kept += source.drawn(place);
        let other = place.other();
        if self.state().kept < store::MOST_KEPT && source.drawn(other) == 0 {
            // If drawing fails here, the picture is tried again when it comes into sight, and the reason logged then.
            let _ = source.draw(other);
            self.state().kept += source.drawn(other);
        }
        // The server does serve this image, so a failure of the other picture need not wait out its pause.
        let other = (address, other);
        let mut state = self.state();
        if (state.found.get(&other)).is_some_and(|found| found.file.is_none()) {
            state.found.remove(&other);
        }
    }
}

/// The wait after the `failures`th failure in a row.
fn pause(failures: u32) -> Duration {
    RETRY * 2u32.pow(failures.saturating_sub(1).min(MOST_DOUBLINGS))
}

#[cfg(test)]
mod tests;
