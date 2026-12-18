//! Binding to the Steam Workshop item. A build that carries an item id runs only while that item is on disk (checked
//! at every start, before anything is installed) and while Steam reports the player as subscribed to it (asked by
//! `confirm` once the game has started Steam). A release requires nothing more. A test build also runs only on its
//! tester's account, and only while the item's signed access list names that account (`crate::access`). A build
//! without an item id is not bound at all.
//!
//! The folder check alone lets two kinds of copy through: an empty folder where Steam puts downloads, and the item's
//! files copied to where Steam keeps the item. Steam's own state catches both, but it cannot be read at the start: the
//! core starts under the loader lock, before the game has started Steam. So the start trusts the folder, and Steam's
//! "not subscribed" trips the kill switch in the running game. It takes three such answers (`NO_ANSWERS`), so the
//! switch trips a few seconds after the main menu, or about a minute after it while Steam lists no subscriptions.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use retrofit_update::test_build::IS_TEST_BUILD;
use retrofit_update::tester::Tester;
use retrofit_update::workshop::{self, Presence};

use crate::access::{self, Verdict};
use crate::hooks::main_menu;
use crate::module::Pinned;
use crate::notice::{self, Notice};
use crate::{kill_switch, log, steam, tester};

/// How long the check waits for the main menu's first update before asking Steam anyway: on a game build Retrofit
/// does not know, the menu hook may not be installed.
pub const MENU_WAIT: Duration = Duration::from_secs(60);
/// How long Steam may keep returning no Workshop interface after the first ask.
pub const INTERFACE_WAIT: Duration = Duration::from_secs(30);
pub const POLL: Duration = Duration::from_millis(250);
/// The switch trips only after this many "not subscribed" answers in a row: turning off a subscribed player is the
/// worst outcome.
const NO_ANSWERS: usize = 3;
/// The wait between them once Steam lists any subscription of the account, so its list is loaded.
const ASK_AGAIN: Duration = Duration::from_secs(2);
/// The wait while Steam lists none: a client the game started cold gets a minute to load them.
const ASK_AGAIN_COLD: Duration = Duration::from_secs(30);

/// What the start-up check found.
#[derive(Debug, PartialEq, Eq)]
pub enum Binding {
    /// A build without an item: nothing to look for.
    Unbound,
    /// A release whose item is on disk or being downloaded by Steam.
    Subscribed,
    /// A test build whose item is present, whose signed notice (`crate::tester`) binds it to the account `steam_id`
    /// of the tester `name`, and whose item's access list names that account.
    Tester { steam_id: u64, name: String },
    /// The item's access list does not name the tester's account. Nothing is installed, but the updater runs so that a
    /// later list naming the account can arrive.
    NotListed,
    /// The item has no acceptable access list (missing, unsigned, damaged, or older than the newest this PC has
    /// accepted). Nothing is installed, but the updater runs so that a valid list can arrive.
    ListRefused,
    /// No item on disk: none of Retrofit's speed-ups are installed.
    Unsubscribed,
    /// Steam's copy is on disk but fails the check: nothing is installed.
    Refused,
    /// The build's tester notice is missing, unsigned or for another item, so the build belongs to no one: nothing
    /// is installed.
    NoTester,
}

impl Binding {
    /// The main menu notice when the binding keeps Retrofit off; `None` while it runs.
    pub fn notice(&self) -> Option<Notice> {
        match self {
            Self::Unbound | Self::Subscribed | Self::Tester { .. } => None,
            Self::Unsubscribed => Some(Notice::NotSubscribed),
            Self::Refused | Self::ListRefused => Some(Notice::Refused),
            Self::NoTester => Some(Notice::NoTester),
            Self::NotListed => Some(Notice::NotListed),
        }
    }

    pub fn runs(&self) -> bool {
        self.notice().is_none()
    }

    /// Whether the updater runs: whenever Retrofit does, and also when only the access list keeps it off, since a
    /// later list may name the tester.
    pub fn updates(&self) -> bool {
        self.runs() || matches!(self, Self::NotListed | Self::ListRefused)
    }

    /// The tester named in the build's signed notice. `None` for every binding but `Tester`, so the main menu never
    /// shows a name the DEV key did not sign.
    pub fn tester(&self) -> Option<&str> {
        match self {
            Self::Tester { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// The binding for the game whose `DLLModules` folder is `modules_dir`, with its log line.
pub fn check(modules_dir: &Path) -> (Binding, String) {
    decide(
        workshop::ITEM,
        IS_TEST_BUILD,
        |item| match modules_dir.parent() {
            Some(release) => workshop::presence(release, item),
            None => Presence::Absent(format!("{} has no parent", modules_dir.display())),
        },
        |item| tester::read(modules_dir, item),
        |item, steam_id| match modules_dir
            .parent()
            .and_then(|release| workshop::item_folder(release, item))
        {
            Some(item_folder) => access::check(
                &item_folder,
                item,
                steam_id,
                &retrofit_update::layout::folder(modules_dir),
            ),
            None => (
                Verdict::Refused("the game is not in a Steam library".to_owned()),
                "access: the item's folder is not known".to_owned(),
            ),
        },
    )
}

// The access list is read from the item's content folder even while Steam is downloading the item: a tester can make
// the item look as if it were downloading, so nothing waits for a list to arrive.
fn decide(
    item: Option<u64>,
    test_build: bool,
    presence: impl FnOnce(u64) -> Presence,
    tester: impl FnOnce(u64) -> Result<Tester, String>,
    access: impl FnOnce(u64, u64) -> (Verdict, String),
) -> (Binding, String) {
    let Some(item) = item else {
        return (
            Binding::Unbound,
            "workshop: no item in this build, none looked for".to_owned(),
        );
    };
    let found = match presence(item) {
        Presence::Present { manifest, .. } => format!(
            "workshop: item {item} is on disk, version {}",
            manifest.version
        ),
        Presence::Downloading => format!(
            "workshop: Steam is downloading item {item}, taken as subscribed until Steam answers"
        ),
        Presence::Absent(why) => {
            return (
                Binding::Unsubscribed,
                format!("off: the Steam Workshop item {item} is not subscribed ({why})"),
            );
        }
        Presence::Refused(why) => {
            return (
                Binding::Refused,
                format!("off: the Steam Workshop item {item} was refused ({why})"),
            );
        }
    };
    if !test_build {
        return (Binding::Subscribed, found);
    }
    let (name, steam_id) = match tester(item) {
        Ok(Tester { name, steam_id, .. }) => (name, steam_id),
        Err(why) => {
            return (
                Binding::NoTester,
                format!("off: {found}, but this test build names no one it runs for ({why})"),
            );
        }
    };
    let found = format!("{found}; this test build is {name}'s, for one Steam account");
    let (verdict, checked) = access(item, steam_id);
    let binding = match verdict {
        Verdict::Admitted { .. } => Binding::Tester { steam_id, name },
        Verdict::NotListed { .. } => Binding::NotListed,
        Verdict::Refused(_) => Binding::ListRefused,
    };
    let line = if binding.runs() {
        format!("{found}; {checked}")
    } else {
        format!("off: {found}; {checked}")
    };
    (binding, line)
}

/// Steam's answer about the item.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    /// The item's `EItemState` bits, with Subscribed set.
    Subscribed(u32),
    /// The bits without Subscribed, `NO_ANSWERS` times in a row.
    NotSubscribed(u32),
    /// No answer, and why.
    Silent(String),
}

/// For a build bound to an item, starts a thread that asks Steam whether the player is subscribed to it, once the main
/// menu has run (or `MENU_WAIT` after the start if the menu hook is missing). A test build first checks that Steam is
/// Valve's genuine client and which account the game runs on. "Not subscribed", or on a test build another account or
/// a Steam that is not Valve's, trips the kill switch and tells the player at the main menu.
///
/// `started` is the core's start time, for the log; the thread's code stays mapped because this DLL is pinned.
/// Returns whether the thread runs. Safe to call from DllMain: the thread starts once the loader lock is released.
pub fn confirm(started: Instant, _pinned: &Pinned, binding: &Binding) -> bool {
    let Some(item) = workshop::ITEM else {
        return false;
    };
    let account = match binding {
        Binding::Subscribed => None,
        Binding::Tester { steam_id, .. } => Some(*steam_id),
        _ => return false,
    };
    let spawned = thread::Builder::new()
        .name("retrofit workshop".into())
        .spawn(move || {
            if let Some(steam_id) = account
                && !is_the_testers(steam_id, started)
            {
                return;
            }
            let answer = ask_steam(
                || steam::item_state(item),
                steam::lists_subscriptions,
                main_menu::has_run,
                thread::sleep,
            );
            let line = act(item, answer, started.elapsed(), kill_switch::trip, || {
                notice::post(Notice::NotSubscribed, None)
            });
            log::line(&line);
        });
    if let Err(error) = &spawned {
        log::line(&format!(
            "workshop: Steam not asked about item {item}, no thread ({error}); Retrofit stays on"
        ));
    }
    spawned.is_ok()
}

// Whether the game runs on the test build's account `steam_id`, as reported by a genuine Steam client. If not, trips
// the kill switch and tells the player.
fn is_the_testers(steam_id: u64, started: Instant) -> bool {
    let account = tester::ask(
        steam::genuine,
        steam::local_steam_id,
        main_menu::has_run,
        thread::sleep,
    );
    let (line, on) = tester::act(
        steam_id,
        account,
        started.elapsed(),
        kill_switch::trip,
        |notice| notice::post(notice, None),
    );
    log::line(&line);
    on
}

/// Waits up to `MENU_WAIT` for `ready` (the main menu's first update), sleeping with `sleep`.
pub fn wait_for_menu(ready: impl Fn() -> bool, sleep: &mut impl FnMut(Duration)) {
    let mut waited = Duration::ZERO;
    while !ready() && waited < MENU_WAIT {
        sleep(POLL);
        waited += POLL;
    }
}

// Waits for `ready`, at most `MENU_WAIT`, then asks `state` until Steam answers; a "not subscribed" is asked again
// until `NO_ANSWERS` of them, soon when Steam `lists` subscriptions and after `ASK_AGAIN_COLD` when not. `sleep` waits.
fn ask_steam(
    mut state: impl FnMut() -> Result<Option<u32>, String>,
    lists: impl Fn() -> bool,
    ready: impl Fn() -> bool,
    mut sleep: impl FnMut(Duration),
) -> Answer {
    wait_for_menu(ready, &mut sleep);
    let mut no_interface = Duration::ZERO;
    let mut said_no = 0;
    loop {
        match state() {
            Err(why) => return Answer::Silent(why),
            Ok(None) if no_interface < INTERFACE_WAIT => {
                sleep(POLL);
                no_interface += POLL;
            }
            Ok(None) => {
                return Answer::Silent(format!(
                    "Steam gave no Workshop interface for {} s",
                    INTERFACE_WAIT.as_secs()
                ));
            }
            Ok(Some(bits)) if bits & steam::SUBSCRIBED != 0 => return Answer::Subscribed(bits),
            Ok(Some(bits)) => {
                said_no += 1;
                if said_no == NO_ANSWERS {
                    return Answer::NotSubscribed(bits);
                }
                sleep(if lists() { ASK_AGAIN } else { ASK_AGAIN_COLD });
            }
        }
    }
}

// Acts on `answer`, received `after` the core's start: a "not subscribed" calls `trip` and `tell`. Returns the log
// line.
fn act(
    item: u64,
    answer: Answer,
    after: Duration,
    trip: impl FnOnce(),
    tell: impl FnOnce() -> Result<String, String>,
) -> String {
    let after = after.as_secs_f32();
    match answer {
        Answer::Subscribed(bits) => format!(
            "workshop: Steam says item {item} is subscribed (state {bits:#x}), {after:.1} s after the start"
        ),
        Answer::NotSubscribed(bits) => {
            trip();
            let told = tell().unwrap_or_else(|line| line);
            format!(
                "off: Steam says the Workshop item {item} is not subscribed (state {bits:#x}), {after:.1} s after the \
                 start; every speed-up gives way to the game's own for the rest of this run. {told}"
            )
        }
        Answer::Silent(why) => format!(
            "workshop: Steam did not answer about item {item} ({why}), {after:.1} s after the start; Retrofit stays on"
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;

    use retrofit_update::manifest::Manifest;

    use super::*;

    #[test]
    fn an_unbound_build_looks_for_no_item() {
        let (binding, line) = decide(
            None,
            true,
            |_| panic!("no item to look for"),
            |_| panic!("no tester to look for"),
            |_, _| panic!("no list to read"),
        );
        assert_eq!(binding, Binding::Unbound);
        assert!(binding.runs());
        assert_eq!(binding.notice(), None);
        assert_eq!(line, "workshop: no item in this build, none looked for");
    }

    #[test]
    fn a_present_or_downloading_item_runs_and_any_other_stays_off_with_its_notice() {
        let manifest = Manifest::parse(
            b"product retrofit\nversion 0.4.1\nloader_abi 1\n\
              file retrofit_core.dll 1 0000000000000000000000000000000000000000000000000000000000000000\n\
              asset retrofit_core-0.4.1.dll\n",
        )
        .expect("parsed");
        let cases = [
            (
                Presence::Present {
                    folder: PathBuf::from("item"),
                    manifest,
                },
                Binding::Tester {
                    steam_id: ACCOUNT,
                    name: "Ann".to_owned(),
                },
                None,
                "workshop: item 7 is on disk, version 0.4.1; this test build is Ann's, for one Steam account; on the \
                 list",
            ),
            (
                Presence::Downloading,
                Binding::Tester {
                    steam_id: ACCOUNT,
                    name: "Ann".to_owned(),
                },
                None,
                "workshop: Steam is downloading item 7, taken as subscribed until Steam answers; this test build is \
                 Ann's, for one Steam account; on the list",
            ),
            (
                Presence::Absent("gone".to_owned()),
                Binding::Unsubscribed,
                Some(Notice::NotSubscribed),
                "off: the Steam Workshop item 7 is not subscribed (gone)",
            ),
            (
                Presence::Refused("unsigned".to_owned()),
                Binding::Refused,
                Some(Notice::Refused),
                "off: the Steam Workshop item 7 was refused (unsigned)",
            ),
        ];
        for (presence, binding, notice, line) in cases {
            let mut asked = None;
            let decided = decide(
                Some(7),
                true,
                |item| {
                    asked = Some(item);
                    presence
                },
                |item| {
                    assert_eq!(item, 7);
                    Ok(Tester {
                        name: "Ann".to_owned(),
                        item,
                        steam_id: ACCOUNT,
                    })
                },
                |item, steam_id| {
                    assert_eq!((item, steam_id), (7, ACCOUNT));
                    (Verdict::Admitted { issued: 1 }, "on the list".to_owned())
                },
            );
            assert_eq!(asked, Some(7));
            assert_eq!(decided.1, line);
            assert_eq!(decided.0, binding);
            assert_eq!(decided.0.notice(), notice);
            assert_eq!(decided.0.runs(), notice.is_none());
            assert_eq!(
                decided.0.tester(),
                notice.is_none().then_some("Ann"),
                "only a verified binding names its tester"
            );
        }
    }

    #[test]
    fn a_release_runs_for_whoever_has_the_item_and_names_no_tester() {
        let released = |presence: Presence| {
            decide(
                Some(7),
                false,
                |_| presence,
                |_| panic!("a release has no tester"),
                |_, _| panic!("a release has no list"),
            )
        };
        let (binding, line) = released(Presence::Downloading);
        assert_eq!(binding, Binding::Subscribed);
        assert!(binding.runs() && binding.updates());
        assert_eq!((binding.notice(), binding.tester()), (None, None));
        assert_eq!(
            line,
            "workshop: Steam is downloading item 7, taken as subscribed until Steam answers"
        );
        for (presence, off, notice) in [
            (
                Presence::Absent("gone".to_owned()),
                Binding::Unsubscribed,
                Notice::NotSubscribed,
            ),
            (
                Presence::Refused("unsigned".to_owned()),
                Binding::Refused,
                Notice::Refused,
            ),
        ] {
            let (binding, line) = released(presence);
            assert_eq!(binding, off);
            assert_eq!(binding.notice(), Some(notice));
            assert!(line.starts_with("off: "), "{line}");
        }
    }

    #[test]
    fn an_item_on_disk_with_no_tester_named_stays_off_with_its_notice() {
        let (binding, line) = decide(
            Some(7),
            true,
            |_| Presence::Downloading,
            |_| Err("README-TEST-BUILD.txt has no signature line".to_owned()),
            |_, _| panic!("no tester, no list"),
        );
        assert_eq!(binding, Binding::NoTester);
        assert_eq!(binding.tester(), None);
        assert_eq!(binding.notice(), Some(Notice::NoTester));
        assert!(!binding.runs());
        assert_eq!(
            line,
            "off: workshop: Steam is downloading item 7, taken as subscribed until Steam answers, but this test \
             build names no one it runs for (README-TEST-BUILD.txt has no signature line)"
        );
    }

    #[test]
    fn a_missing_item_is_said_before_the_tester_is_read() {
        let (binding, _) = decide(
            Some(7),
            true,
            |_| Presence::Absent("gone".to_owned()),
            |_| panic!("the item comes first"),
            |_, _| panic!("the item comes first"),
        );
        assert_eq!(binding, Binding::Unsubscribed);
    }

    #[test]
    fn a_tester_off_the_list_or_with_no_list_taken_stays_off_but_updates() {
        let manifest = || {
            Manifest::parse(
                b"product retrofit\nversion 0.4.1\nloader_abi 1\n\
                  file retrofit_core.dll 1 0000000000000000000000000000000000000000000000000000000000000000\n\
                  asset retrofit_core-0.4.1.dll\n",
            )
            .expect("parsed")
        };
        let decided = |verdict: Verdict| {
            decide(
                Some(7),
                true,
                |_| Presence::Present {
                    folder: PathBuf::from("item"),
                    manifest: manifest(),
                },
                |item| {
                    Ok(Tester {
                        name: "Ann".to_owned(),
                        item,
                        steam_id: ACCOUNT,
                    })
                },
                |_, _| (verdict, "the list says so".to_owned()),
            )
        };
        let (off_list, line) = decided(Verdict::NotListed { issued: 1 });
        assert_eq!(off_list, Binding::NotListed);
        assert_eq!(off_list.notice(), Some(Notice::NotListed));
        assert!(!off_list.runs() && off_list.updates());
        assert_eq!(off_list.tester(), None);
        assert_eq!(
            line,
            "off: workshop: item 7 is on disk, version 0.4.1; this test build is Ann's, for one Steam account; the \
             list says so"
        );
        let (refused, _) = decided(Verdict::Refused("unsigned".to_owned()));
        assert_eq!(refused, Binding::ListRefused);
        assert_eq!(refused.notice(), Some(Notice::Refused));
        assert!(!refused.runs() && refused.updates());
        assert_eq!(refused.tester(), None);
        for off in [Binding::Unsubscribed, Binding::Refused, Binding::NoTester] {
            assert!(!off.updates(), "{off:?}");
        }
        let (on, _) = decided(Verdict::Admitted { issued: 1 });
        assert!(on.runs() && on.updates());
    }

    const ACCOUNT: u64 = 76_561_197_960_287_930;

    // Runs `ask_steam` over Steam's `answers` with the main menu already up; returns the answer, the sleeps and the
    // number of asks.
    fn asked(answers: Vec<Result<Option<u32>, String>>) -> (Answer, Vec<Duration>, usize) {
        asked_of(true, answers)
    }

    // As `asked`, of a Steam that `lists` subscriptions or not.
    fn asked_of(
        lists: bool,
        answers: Vec<Result<Option<u32>, String>>,
    ) -> (Answer, Vec<Duration>, usize) {
        let mut answers = answers.into_iter();
        let mut asks = 0;
        let mut slept = Vec::new();
        let answer = ask_steam(
            || {
                asks += 1;
                answers
                    .next()
                    .expect("asked no more than the answers given")
            },
            || lists,
            || true,
            |wait| slept.push(wait),
        );
        (answer, slept, asks)
    }

    // What `act` does with `answer`: the line, whether it tripped, and whether it told the player.
    fn acted(answer: Answer) -> (String, bool, bool) {
        let mut tripped = false;
        let mut told = false;
        let line = act(
            7,
            answer,
            Duration::from_millis(4_250),
            || tripped = true,
            || {
                told = true;
                Ok("menu notice: told".to_owned())
            },
        );
        (line, tripped, told)
    }

    #[test]
    fn a_subscribed_item_keeps_retrofit_on() {
        // Subscribed | Installed, as Steam keeps a subscribed item.
        let (answer, slept, asks) = asked(vec![Ok(Some(5))]);
        assert_eq!(answer, Answer::Subscribed(5));
        assert_eq!((slept, asks), (vec![], 1));
        let (line, tripped, told) = acted(answer);
        assert_eq!(
            line,
            "workshop: Steam says item 7 is subscribed (state 0x5), 4.2 s after the start"
        );
        assert!(!tripped && !told);
    }

    #[test]
    fn an_item_steam_does_not_list_as_subscribed_trips_the_switch_and_tells_the_player() {
        // A copied item folder, or an empty one where Steam downloads: the start accepted it, but Steam has no
        // subscription. Installed without Subscribed is what Steam reports for an item unsubscribed during the
        // session, until the game quits.
        for state in [0, 4] {
            let (answer, slept, asks) = asked(vec![Ok(Some(state)); NO_ANSWERS]);
            assert_eq!(answer, Answer::NotSubscribed(state));
            assert_eq!((slept, asks), (vec![ASK_AGAIN; NO_ANSWERS - 1], NO_ANSWERS));
            let (line, tripped, told) = acted(answer);
            assert!(tripped && told);
            assert_eq!(
                line,
                format!(
                    "off: Steam says the Workshop item 7 is not subscribed (state {state:#x}), 4.2 s after the start; \
                     every speed-up gives way to the game's own for the rest of this run. menu notice: told"
                )
            );
        }
    }

    #[test]
    fn steam_that_lists_no_subscription_yet_gets_a_minute() {
        let (answer, slept, _) = asked_of(false, vec![Ok(Some(0)); NO_ANSWERS]);
        assert_eq!(answer, Answer::NotSubscribed(0));
        assert_eq!(slept, [ASK_AGAIN_COLD; NO_ANSWERS - 1]);
    }

    #[test]
    fn not_subscribed_answers_followed_by_a_subscribed_one_trip_nothing() {
        // A Steam client the game started cold, still loading its subscriptions.
        let (answer, _, asks) = asked(vec![Ok(Some(0)), Ok(Some(0)), Ok(Some(1))]);
        assert_eq!((answer, asks), (Answer::Subscribed(1), 3));
    }

    #[test]
    fn a_not_subscribed_answer_then_none_is_no_answer_and_trips_nothing() {
        let (answer, _, _) = asked(vec![Ok(Some(0)), Err("gone".to_owned())]);
        assert_eq!(answer, Answer::Silent("gone".to_owned()));
        let (line, tripped, told) = acted(answer);
        assert!(!tripped && !told, "{line}");
    }

    #[test]
    fn steam_without_its_interface_yet_is_waited_for() {
        let (answer, slept, asks) = asked(vec![Ok(None), Ok(None), Ok(Some(5))]);
        assert_eq!(answer, Answer::Subscribed(5));
        assert_eq!((slept, asks), (vec![POLL, POLL], 3));
    }

    #[test]
    fn steam_that_never_answers_keeps_retrofit_on_and_says_so() {
        let polls = (INTERFACE_WAIT.as_millis() / POLL.as_millis()) as usize;
        let (answer, slept, asks) = asked(vec![Ok(None); polls + 1]);
        assert_eq!(
            answer,
            Answer::Silent("Steam gave no Workshop interface for 30 s".to_owned())
        );
        assert_eq!((slept.len(), asks), (polls, polls + 1));
        let (answer, _, asks) = asked(vec![Err("steam_api64.dll is not loaded".to_owned())]);
        assert_eq!(asks, 1);
        let (line, tripped, told) = acted(answer);
        assert_eq!(
            line,
            "workshop: Steam did not answer about item 7 (steam_api64.dll is not loaded), 4.2 s after the start; \
             Retrofit stays on"
        );
        assert!(!tripped && !told);
    }

    #[test]
    fn steam_is_asked_once_the_main_menu_has_run_or_after_a_minute_without_it() {
        for menu_after in [Some(3), None] {
            let polls = Cell::new(0);
            let mut asked_after = None;
            let answer = ask_steam(
                || {
                    asked_after = Some(polls.get());
                    Ok(Some(1))
                },
                || true,
                || menu_after.is_some_and(|after| polls.get() >= after),
                |wait| {
                    assert_eq!(wait, POLL);
                    polls.set(polls.get() + 1);
                },
            );
            assert_eq!(answer, Answer::Subscribed(1));
            let minute = (MENU_WAIT.as_millis() / POLL.as_millis()) as usize;
            assert_eq!(asked_after, Some(menu_after.unwrap_or(minute)));
        }
    }
}
