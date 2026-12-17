//! Brings one skin from the Workshop to the disk. Steam is asked what the item is before anything is downloaded, then
//! asked for the item, and the item's folder is used once Steam has left it alone for a while. Other players name these
//! items, so what a game may download this way is bounded by the sizes Steam reports; a download that turns out larger
//! stops all Workshop downloads. An item on disk that is not a skin is never requested: it may be a mod of the running
//! world, and Steam would change its files under the game.

use std::path::Path;
use std::time::Duration;

use retrofit_skins::limits;

use retrofit_ugc::item::RESULT_OK;
use retrofit_update::workshop::APP_ID;

use super::Wanted;
use crate::steam;
use crate::steam::ugc::Facts;

/// `k_EResultFileNotFound` and `k_EResultAccessDenied`: the item is gone, or not for this player.
const NOT_SHOWN: [u32; 2] = [9, 15];
/// `k_EWorkshopFileTypeCommunity`: an ordinary item.
const ORDINARY: u32 = 0;

/// The most bytes one game asks Steam for, all items together.
pub const MOST_BYTES: u64 = 512 << 20;
/// The most bytes of one item, no more than a skin the player chose may have (`limits::ITEM_BYTES`).
const ITEM_BYTES: u64 = 128 << 20;
const _: () = assert!(ITEM_BYTES <= limits::ITEM_BYTES);

/// The interval between two polls of an item's state.
pub const LOOK_EVERY: Duration = Duration::from_millis(250);
/// How many polls in a row must find the item whole (2 s): asked about an item already on disk, Steam takes a moment
/// to notice that it has a newer version.
const WHOLE_LOOKS: usize = 8;
/// Polls before the item is given up: two minutes.
const MOST_LOOKS: usize = 480;

/// The most bytes asked for on one player's account, so that at least four players get theirs.
const PLAYER_BYTES: u64 = 128 << 20;
const _: () = assert!(ITEM_BYTES <= PLAYER_BYTES && PLAYER_BYTES <= MOST_BYTES / 4);

const STOPPED: &str = "no Workshop item is downloaded until the game is closed";

/// Why a skin did not come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The item itself is the reason; no later try changes it.
    ForGood(String),
    /// The player it was asked for has used up their share of the downloads; another player who wears it may not have.
    PastShare(String),
    /// Steam or the connection failed; a later try may succeed.
    ForNow(String),
    /// No tick looks for skins any more: the world was left, or the skins are shown plain.
    Stopped,
}

/// Steam's Workshop, as the worker thread uses it.
pub trait Workshop {
    /// Steam's details of `item`.
    fn facts(&mut self, item: u64) -> Result<Facts, String>;
    /// Asks Steam to download `item` or bring it up to date.
    fn request(&mut self, item: u64) -> Result<(), String>;
    /// Steam's `EItemState` bits for `item`.
    fn state(&mut self, item: u64) -> Result<u32, String>;
    /// The size of `item`'s download in progress, 0 for none.
    fn coming(&mut self, item: u64) -> Result<u64, String>;
    /// Stops every Workshop download until the game ends, after which Steam resumes them; Steam cannot stop just one.
    fn stop_downloads(&mut self);
    /// Waits `LOOK_EVERY`.
    fn wait(&mut self);
}

/// The items this game has Steam download.
#[derive(Debug)]
pub struct Spent {
    items: Vec<Asked>,
    /// Whether every download is stopped (`Workshop::stop_downloads`).
    stopped: bool,
}

#[derive(Debug)]
struct Asked {
    /// The item, and the player it was first asked for.
    wanted: Wanted,
    bytes: u64,
}

impl Spent {
    pub const fn new() -> Self {
        Self {
            items: Vec::new(),
            stopped: false,
        }
    }

    // Counts the item in if there is room. An item counts once, however often and for whomever it is tried: against the
    // first player it was wanted for, at its current size.
    fn add(&mut self, wanted: Wanted, bytes: u64) -> Result<(), Failure> {
        let first = self.first(wanted);
        let others = || {
            self.items
                .iter()
                .filter(|asked| asked.wanted.item != wanted.item)
        };
        let his: u64 = others()
            .filter(|asked| asked.wanted.player == first.player)
            .map(|asked| asked.bytes)
            .sum();
        if his + bytes > PLAYER_BYTES {
            return Err(Failure::PastShare(format!(
                "{} MB were asked for that player, and the most is {} MB",
                his >> 20,
                PLAYER_BYTES >> 20
            )));
        }
        let together: u64 = others().map(|asked| asked.bytes).sum();
        if together + bytes > MOST_BYTES {
            return Err(Failure::ForGood(format!(
                "this game has asked for {} MB, and the most is {} MB",
                together >> 20,
                MOST_BYTES >> 20
            )));
        }
        self.count(wanted, bytes);
        Ok(())
    }

    // Counts the item in whether there is room or not.
    fn count(&mut self, wanted: Wanted, bytes: u64) {
        let wanted = self.first(wanted);
        self.items.retain(|asked| asked.wanted.item != wanted.item);
        self.items.push(Asked { wanted, bytes });
    }

    fn first(&self, wanted: Wanted) -> Wanted {
        (self.items.iter())
            .find(|asked| asked.wanted.item == wanted.item)
            .map_or(wanted, |asked| asked.wanted)
    }
}

/// Has Steam download `wanted`'s item whole into `folder`, or its newer version when an older one is there. An item
/// the player is subscribed to is Steam's to update and is taken as it is.
pub fn bring(
    workshop: &mut impl Workshop,
    wanted: Wanted,
    folder: &Path,
    spent: &mut Spent,
) -> Result<(), Failure> {
    let item = wanted.item;
    let state = workshop.state(item).map_err(Failure::ForNow)?;
    if state & steam::INSTALLED != 0 {
        if !folder.join(limits::MANIFEST_NAME).is_file() {
            return Err(Failure::ForGood("it is no skin".to_owned()));
        }
        if state & steam::DOWNLOADING != 0 {
            return Err(Failure::ForNow("Steam is at work on it".to_owned()));
        }
        if state & steam::SUBSCRIBED != 0 {
            return Ok(());
        }
    }
    let on_disk = is_whole(state);
    if spent.stopped {
        // A request now would be waited on for nothing.
        return if on_disk {
            Ok(())
        } else {
            Err(Failure::ForGood(STOPPED.to_owned()))
        };
    }
    let facts = workshop.facts(item).map_err(Failure::ForNow)?;
    let bytes = size(&facts)?;
    // An item already on disk counts as a download only once Steam turns out to have a newer version.
    if !on_disk {
        spent.add(wanted, bytes)?;
    }
    workshop.request(item).map_err(Failure::ForNow)?;
    let mut whole = 0;
    for _ in 0..MOST_LOOKS {
        workshop.wait();
        // An author can put up a larger version after Steam was asked about the item.
        if workshop.coming(item).map_err(Failure::ForNow)? > ITEM_BYTES {
            workshop.stop_downloads();
            spent.stopped = true;
            return Err(Failure::ForGood(format!(
                "Steam was downloading far more than it said; {STOPPED}"
            )));
        }
        let state = workshop.state(item).map_err(Failure::ForNow)?;
        whole = if is_whole(state) { whole + 1 } else { 0 };
        if on_disk && whole == 0 {
            spent.count(wanted, bytes);
        }
        if whole == WHOLE_LOOKS {
            return Ok(());
        }
    }
    Err(Failure::ForNow(format!(
        "Steam did not bring it in {} s",
        (LOOK_EVERY * MOST_LOOKS as u32).as_secs()
    )))
}

// On disk, with no newer version on its way or known of.
fn is_whole(state: u32) -> bool {
    state & (steam::INSTALLED | steam::COMING) == steam::INSTALLED
}

// The item's size, if it is an item that may be downloaded.
fn size(facts: &Facts) -> Result<u64, Failure> {
    if facts.result != RESULT_OK {
        let why = format!("Steam does not show it (result {})", facts.result);
        return Err(if NOT_SHOWN.contains(&facts.result) {
            Failure::ForGood(why)
        } else {
            Failure::ForNow(why)
        });
    }
    if facts.app != APP_ID || facts.kind != ORDINARY {
        return Err(Failure::ForGood(
            "it is no Workshop item of this game".to_owned(),
        ));
    }
    if facts.banned {
        return Err(Failure::ForGood("Steam banned it".to_owned()));
    }
    (u64::try_from(facts.bytes).ok())
        .filter(|bytes| (1..=ITEM_BYTES).contains(bytes))
        .ok_or_else(|| {
            Failure::ForGood(format!(
                "its size, {} bytes, is past the {} MB another player's skin may have",
                facts.bytes,
                ITEM_BYTES >> 20
            ))
        })
}

#[cfg(test)]
pub mod tests {
    use std::path::PathBuf;

    use super::*;

    pub const SKIN: Facts = Facts {
        result: 1,
        app: APP_ID,
        kind: 0,
        banned: false,
        bytes: 5 << 20,
    };

    /// A scripted Steam: it reports `states` one per poll, then repeats the last.
    pub struct Fake {
        pub facts: Result<Facts, String>,
        pub turned_down: bool,
        /// The item's state before the first poll.
        pub before: u32,
        pub states: Vec<u32>,
        pub coming: u64,
        pub stopped: bool,
        pub asked: Vec<u64>,
        pub looks: usize,
    }

    impl Fake {
        pub fn new(states: &[u32]) -> Self {
            Self {
                facts: Ok(SKIN),
                turned_down: false,
                before: 0,
                states: states.to_vec(),
                coming: 0,
                stopped: false,
                asked: Vec::new(),
                looks: 0,
            }
        }
    }

    impl Workshop for Fake {
        fn facts(&mut self, _: u64) -> Result<Facts, String> {
            self.facts.clone()
        }

        fn request(&mut self, item: u64) -> Result<(), String> {
            self.asked.push(item);
            if self.turned_down {
                Err("Steam turned the request down".to_owned())
            } else {
                Ok(())
            }
        }

        fn state(&mut self, _: u64) -> Result<u32, String> {
            let Some(at) = self.looks.checked_sub(1) else {
                return Ok(self.before);
            };
            Ok(self.states[at.min(self.states.len() - 1)])
        }

        fn coming(&mut self, _: u64) -> Result<u64, String> {
            Ok(self.coming)
        }

        fn stop_downloads(&mut self) {
            self.stopped = true;
        }

        fn wait(&mut self) {
            self.looks += 1;
        }
    }

    /// The item most tests bring.
    pub const WANTED: Wanted = worn(7, 42);

    pub const fn worn(player: u64, item: u64) -> Wanted {
        Wanted { player, item }
    }

    /// The Workshop folder of an item that is not on disk.
    fn nowhere() -> &'static Path {
        Path::new("Z:/no-such-item")
    }

    fn skin_folder() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../retrofit_skins/fixtures/skin")
    }

    #[test]
    fn an_item_on_disk_that_is_no_skin_is_never_asked_for() {
        for before in [4, 5, 12, 13] {
            let mut steam = Fake {
                before,
                ..Fake::new(&[4])
            };
            assert_eq!(
                bring(&mut steam, WANTED, nowhere(), &mut Spent::new()),
                Err(Failure::ForGood("it is no skin".to_owned()))
            );
            assert!(steam.asked.is_empty());
        }
    }

    #[test]
    fn a_skin_the_player_is_subscribed_to_is_taken_as_it_is() {
        let brought = |before| {
            let mut steam = Fake {
                before,
                ..Fake::new(&[4])
            };
            let done = bring(&mut steam, WANTED, &skin_folder(), &mut Spent::new());
            (done, steam.asked.len())
        };
        assert_eq!(brought(5), (Ok(()), 0));
        assert_eq!(brought(13), (Ok(()), 0), "Steam has a newer one");
        assert_eq!(brought(4), (Ok(()), 1), "brought for a player before");
        assert_eq!(brought(1), (Ok(()), 1), "not on disk yet");
        for before in [5 | 16, 5 | 32, 4 | 16] {
            let (done, asked) = brought(before);
            assert!(matches!(done, Err(Failure::ForNow(_))), "{before}");
            assert_eq!(asked, 0);
        }
    }

    #[test]
    fn a_download_larger_than_steam_said_is_stopped() {
        let brought = |coming| {
            let mut steam = Fake {
                coming,
                ..Fake::new(&[16, 4])
            };
            let done = bring(&mut steam, WANTED, nowhere(), &mut Spent::new());
            (done, steam.stopped)
        };
        assert_eq!(brought(ITEM_BYTES), (Ok(()), false));
        let (done, stopped) = brought(ITEM_BYTES + 1);
        assert!(matches!(done, Err(Failure::ForGood(_))) && stopped);
    }

    #[test]
    fn with_downloads_stopped_nothing_more_is_asked_for_or_waited_on() {
        let mut spent = Spent::new();
        let mut steam = Fake {
            coming: ITEM_BYTES + 1,
            ..Fake::new(&[16])
        };
        assert!(bring(&mut steam, WANTED, nowhere(), &mut spent).is_err());
        let mut steam = Fake::new(&[4]);
        assert_eq!(
            bring(&mut steam, worn(8, 43), nowhere(), &mut spent),
            Err(Failure::ForGood(STOPPED.to_owned()))
        );
        assert!(steam.asked.is_empty() && steam.looks == 0);
        let mut steam = Fake {
            before: 5,
            ..Fake::new(&[4])
        };
        assert_eq!(
            bring(&mut steam, WANTED, &skin_folder(), &mut spent),
            Ok(()),
            "the player's own needs no download"
        );
        for (before, taken) in [(4, true), (12, false)] {
            let mut steam = Fake {
                before,
                ..Fake::new(&[4])
            };
            let done = bring(&mut steam, WANTED, &skin_folder(), &mut spent);
            assert_eq!(done.is_ok(), taken, "{before}");
            assert!(steam.asked.is_empty() && steam.looks == 0);
        }
    }

    #[test]
    fn a_skin_already_on_disk_counts_only_once_a_newer_version_comes() {
        let counted = |before, states: &[u32]| {
            let mut spent = Spent::new();
            let mut steam = Fake {
                before,
                ..Fake::new(states)
            };
            let done = bring(&mut steam, WANTED, &skin_folder(), &mut spent);
            assert_eq!(done, Ok(()));
            spent.items.iter().map(|asked| asked.bytes).sum::<u64>()
        };
        assert_eq!(counted(4, &[4]), 0);
        assert_eq!(counted(4, &[4, 12, 28, 28, 4]), 5 << 20);
        assert_eq!(counted(12, &[4]), 5 << 20, "known to be old");
        assert_eq!(counted(0, &[4]), 5 << 20);
    }

    #[test]
    fn an_item_is_there_once_steam_has_left_it_whole_for_two_seconds() {
        // Wanted, on its way, whole, then a newer version, whole again.
        let mut steam = Fake::new(&[0, 32, 16, 4, 4, 4, 12, 20, 4]);
        assert_eq!(
            bring(&mut steam, WANTED, nowhere(), &mut Spent::new()),
            Ok(())
        );
        assert_eq!(steam.asked, [42]);
        assert_eq!(steam.looks, 8 + WHOLE_LOOKS);
    }

    #[test]
    fn one_steam_never_brings_or_turns_down_is_left_for_later() {
        let mut steam = Fake::new(&[16]);
        assert_eq!(
            bring(&mut steam, WANTED, nowhere(), &mut Spent::new()),
            Err(Failure::ForNow(
                "Steam did not bring it in 120 s".to_owned()
            ))
        );
        assert_eq!(steam.looks, MOST_LOOKS);
        let mut steam = Fake {
            turned_down: true,
            ..Fake::new(&[4])
        };
        assert!(matches!(
            bring(&mut steam, WANTED, nowhere(), &mut Spent::new()),
            Err(Failure::ForNow(_))
        ));
        let mut steam = Fake {
            facts: Err("no answer".to_owned()),
            ..Fake::new(&[4])
        };
        assert_eq!(
            bring(&mut steam, WANTED, nowhere(), &mut Spent::new()),
            Err(Failure::ForNow("no answer".to_owned()))
        );
        assert!(steam.asked.is_empty());
    }

    #[test]
    fn what_is_no_fit_item_of_the_game_is_never_asked_for() {
        let most = i32::try_from(ITEM_BYTES).expect("fits");
        for facts in [
            Facts { result: 9, ..SKIN },
            Facts { result: 15, ..SKIN },
            Facts { app: 4000, ..SKIN },
            Facts { kind: 2, ..SKIN },
            Facts {
                banned: true,
                ..SKIN
            },
            Facts { bytes: 0, ..SKIN },
            Facts { bytes: -1, ..SKIN },
            Facts {
                bytes: most + 1,
                ..SKIN
            },
        ] {
            let mut steam = Fake {
                facts: Ok(facts),
                ..Fake::new(&[4])
            };
            let brought = bring(&mut steam, WANTED, nowhere(), &mut Spent::new());
            assert!(matches!(brought, Err(Failure::ForGood(_))), "{facts:?}");
            assert!(steam.asked.is_empty(), "{facts:?}");
        }
        assert_eq!(
            size(&Facts {
                bytes: most,
                ..SKIN
            }),
            Ok(ITEM_BYTES)
        );
        // Busy (result 10): a later try may succeed.
        let busy = size(&Facts { result: 10, ..SKIN });
        assert!(matches!(busy, Err(Failure::ForNow(_))));
    }

    #[test]
    fn a_player_has_so_many_bytes_and_a_second_try_counts_once() {
        let mut spent = Spent::new();
        assert_eq!(spent.add(worn(7, 1), PLAYER_BYTES - 1), Ok(()));
        assert_eq!(spent.add(worn(7, 1), PLAYER_BYTES - 1), Ok(()));
        let past = spent.add(worn(7, 2), 2);
        assert!(matches!(past, Err(Failure::PastShare(_))));
        assert_eq!(spent.add(worn(8, 2), 2), Ok(()), "another has his own");
        assert_eq!(spent.add(worn(7, 3), 1), Ok(()));
        assert!(spent.add(worn(7, 3), 2).is_err(), "it has grown");
    }

    #[test]
    fn an_item_tried_for_another_player_stays_on_the_firsts_share() {
        let mut spent = Spent::new();
        assert_eq!(spent.add(worn(7, 1), PLAYER_BYTES), Ok(()));
        assert_eq!(spent.add(worn(8, 1), PLAYER_BYTES), Ok(()));
        assert!(spent.add(worn(7, 2), 1).is_err(), "7 has had his share");
        assert_eq!(spent.add(worn(8, 3), PLAYER_BYTES), Ok(()), "8 has not");
        assert_eq!(
            spent.add(worn(8, 1), PLAYER_BYTES),
            Ok(()),
            "8's own share is full, but this one is 7's"
        );
        assert!(spent.add(worn(8, 1), PLAYER_BYTES + 1).is_err());
        assert!(spent.add(worn(7, 2), 1).is_err(), "a refusal frees nothing");
    }

    #[test]
    fn a_game_asks_for_so_many_bytes_for_all_players_together() {
        let mut spent = Spent::new();
        for player in 0..MOST_BYTES / PLAYER_BYTES {
            assert_eq!(spent.add(worn(player, player), PLAYER_BYTES), Ok(()));
        }
        let past = spent.add(worn(100, 100), 1);
        assert!(matches!(past, Err(Failure::ForGood(_))));
    }
}
