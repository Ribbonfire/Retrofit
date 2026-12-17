//! Binds a DEV build to one tester (see `retrofit_update::tester`): it runs only on the Steam account that its setup's
//! signed notice names.
//!
//! The notice is read at the start, alongside the Workshop item check. The account is asked of Steam once the main
//! menu has run, and another account trips the kill switch with a notice, just like an unsubscribed item. So does a
//! Steam client that is not Valve's (an emulator answers for any account) or whose DLL cannot be queried. If Valve's
//! client reports no account, Retrofit stays on, as it does when Steam is silent about the item.

use std::path::Path;
use std::time::Duration;

use retrofit_update::tester::{self, Tester};
use retrofit_update::{disk, layout, test_build};

use crate::notice::Notice;
use crate::workshop::{INTERFACE_WAIT, POLL, wait_for_menu};

/// The tester named by the signed notice in the Retrofit folder of `modules_dir`, which must be bound to `item`.
pub fn read(modules_dir: &Path, item: u64) -> Result<Tester, String> {
    let path = layout::folder(modules_dir).join(test_build::FILE);
    let bytes = disk::read_at_most(&path, test_build::MOST_BYTES as u64)
        .map_err(|error| format!("{} unreadable ({error})", test_build::FILE))?;
    let tester = tester::check(&bytes)?;
    if tester.item != item {
        return Err(format!(
            "{} binds item {}, not this build's {item}",
            test_build::FILE,
            tester.item
        ));
    }
    Ok(tester)
}

/// Steam's answer about the account.
#[derive(Debug, PartialEq, Eq)]
pub enum Account {
    /// The account the game runs on.
    Is(u64),
    /// Valve's Steam reported no account, and why.
    Silent(String),
    /// The Steam the game talks to is not Valve's, or its DLL could not be queried, and why.
    NotValve(String),
}

/// Waits for the main menu as the item check does, asks `genuine` whether this is Valve's Steam, then polls `account`
/// until Steam answers.
pub fn ask(
    genuine: impl FnOnce() -> Result<(), String>,
    mut account: impl FnMut() -> Result<Option<u64>, String>,
    ready: impl Fn() -> bool,
    mut sleep: impl FnMut(Duration),
) -> Account {
    wait_for_menu(ready, &mut sleep);
    if let Err(why) = genuine() {
        return Account::NotValve(why);
    }
    let mut no_interface = Duration::ZERO;
    loop {
        match account() {
            Err(why) => return Account::NotValve(why),
            Ok(Some(id)) => return Account::Is(id),
            Ok(None) if no_interface < INTERFACE_WAIT => {
                sleep(POLL);
                no_interface += POLL;
            }
            Ok(None) => {
                return Account::Silent(format!(
                    "Steam gave no user interface for {} s",
                    INTERFACE_WAIT.as_secs()
                ));
            }
        }
    }
}

/// Acts on `account` for a build bound to `steam_id`, `after` the core's start: another account or a Steam that is not
/// Valve's calls `trip` and `tell`s the player. Returns the log line and whether Retrofit stays on.
pub fn act(
    steam_id: u64,
    account: Account,
    after: Duration,
    trip: impl FnOnce(),
    tell: impl FnOnce(Notice) -> Result<String, String>,
) -> (String, bool) {
    let after = after.as_secs_f32();
    let (why, notice) = match account {
        Account::Is(id) if id == steam_id => {
            return (
                format!(
                    "tester: the game runs on the account this build was made for, {after:.1} s after the start"
                ),
                true,
            );
        }
        Account::Is(_) => (
            "this test build was made for another Steam account".to_owned(),
            Notice::OtherAccount,
        ),
        Account::NotValve(why) => (
            format!("the game's Steam is not Valve's ({why})"),
            Notice::SteamNotValve,
        ),
        Account::Silent(why) => {
            return (
                format!(
                    "tester: Steam did not say which account the game runs on ({why}), {after:.1} s after the \
                     start; Retrofit stays on"
                ),
                true,
            );
        }
    };
    trip();
    let told = tell(notice).unwrap_or_else(|line| line);
    (
        format!(
            "off: {why}, {after:.1} s after the start; every speed-up gives way to the game's own for the rest of \
             this run. {told}"
        ),
        false,
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use retrofit_testfolder::TestFolder;

    use super::*;

    const OWNER: u64 = 76_561_198_000_000_001;

    fn acted(account: Account) -> (String, bool, bool, Option<Notice>) {
        let (mut tripped, mut told) = (false, None);
        let (line, on) = act(
            OWNER,
            account,
            Duration::from_millis(4_250),
            || tripped = true,
            |notice| {
                told = Some(notice);
                Ok("menu notice: told".to_owned())
            },
        );
        (line, on, tripped, told)
    }

    fn valve() -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn the_account_it_was_made_for_keeps_it_on() {
        let (line, on, tripped, told) = acted(Account::Is(OWNER));
        assert_eq!(
            line,
            "tester: the game runs on the account this build was made for, 4.2 s after the start"
        );
        assert!(on && !tripped && told.is_none());
    }

    #[test]
    fn another_account_trips_the_switch_and_tells_the_player() {
        let (line, on, tripped, told) = acted(Account::Is(OWNER + 1));
        assert!(!on && tripped);
        assert_eq!(told, Some(Notice::OtherAccount));
        assert_eq!(
            line,
            "off: this test build was made for another Steam account, 4.2 s after the start; every speed-up gives \
             way to the game's own for the rest of this run. menu notice: told"
        );
    }

    #[test]
    fn a_steam_that_is_not_valves_trips_the_switch_and_tells_the_player() {
        let (line, on, tripped, told) = acted(Account::NotValve("emulated".to_owned()));
        assert!(!on && tripped);
        assert_eq!(told, Some(Notice::SteamNotValve));
        assert_eq!(
            line,
            "off: the game's Steam is not Valve's (emulated), 4.2 s after the start; every speed-up gives way to \
             the game's own for the rest of this run. menu notice: told"
        );
    }

    #[test]
    fn valves_steam_that_does_not_say_keeps_it_on() {
        let (line, on, tripped, told) = acted(Account::Silent("gone".to_owned()));
        assert!(on && !tripped && told.is_none(), "{line}");
    }

    #[test]
    fn steam_is_asked_after_the_menu_and_waited_for_until_it_answers() {
        let mut answers = vec![Ok(None), Ok(None), Ok(Some(OWNER))].into_iter();
        let mut slept = Vec::new();
        let account = ask(
            valve,
            || answers.next().expect("asked no more than answered"),
            || true,
            |wait| slept.push(wait),
        );
        assert_eq!(account, Account::Is(OWNER));
        assert_eq!(slept, [POLL, POLL]);

        let polls = (INTERFACE_WAIT.as_millis() / POLL.as_millis()) as usize;
        let mut asks = 0;
        let account = ask(
            valve,
            || {
                asks += 1;
                Ok(None)
            },
            || true,
            |_| {},
        );
        assert_eq!(
            account,
            Account::Silent("Steam gave no user interface for 30 s".to_owned())
        );
        assert_eq!(asks, polls + 1);

        let mut waited = 0;
        let account = ask(valve, || Ok(Some(OWNER)), || false, |_| waited += 1);
        assert_eq!(account, Account::Is(OWNER));
        assert_eq!(
            waited,
            (crate::workshop::MENU_WAIT.as_millis() / POLL.as_millis()) as usize
        );
    }

    #[test]
    fn a_steam_that_is_not_valves_or_cannot_be_asked_is_not_believed() {
        let mut asked = false;
        let account = ask(
            || Err("steamclient64.dll is not loaded".to_owned()),
            || {
                asked = true;
                Ok(Some(OWNER))
            },
            || true,
            |_| {},
        );
        assert_eq!(
            account,
            Account::NotValve("steamclient64.dll is not loaded".to_owned())
        );
        assert!(!asked, "an emulator's answer is never asked for");

        let account = ask(
            valve,
            || Err("steam_api64.dll has no SteamAPI_SteamUser_v021".to_owned()),
            || true,
            |_| {},
        );
        assert_eq!(
            account,
            Account::NotValve("steam_api64.dll has no SteamAPI_SteamUser_v021".to_owned())
        );
    }

    struct Modules(TestFolder);

    impl Modules {
        fn with_notice(name: &str, notice: Option<&[u8]>) -> Self {
            let dir = TestFolder::new(name);
            let folder = layout::folder(&dir);
            fs::create_dir_all(&folder).expect("a temp folder");
            if let Some(notice) = notice {
                fs::write(folder.join(test_build::FILE), notice).expect("a notice");
            }
            Self(dir)
        }
    }

    #[test]
    fn a_missing_or_unsigned_notice_binds_no_one() {
        let missing = Modules::with_notice("missing", None);
        let refused = read(&missing.0, 7).expect_err("refused");
        assert!(
            refused.starts_with("README-TEST-BUILD.txt unreadable"),
            "{refused}"
        );

        let unsigned = tester::unsigned("Ann", 7, OWNER).expect("valid");
        let plain = Modules::with_notice("plain", Some(unsigned.as_bytes()));
        assert_eq!(
            read(&plain.0, 7),
            Err("README-TEST-BUILD.txt has no signature line".to_owned())
        );
    }

    #[cfg(all(feature = "test-key", not(feature = "dev-key")))]
    #[test]
    fn a_notice_signed_for_another_item_binds_no_one_here() {
        use retrofit_update::verify::test_key;

        let unsigned = tester::unsigned("Ann", 8, OWNER).expect("valid");
        let signed = tester::signed(
            &unsigned,
            &test_key::sign(
                retrofit_update::verify::Purpose::Notice,
                unsigned.as_bytes(),
            ),
        );
        let modules = Modules::with_notice("other-item", Some(signed.as_bytes()));
        assert_eq!(
            read(&modules.0, 7),
            Err("README-TEST-BUILD.txt binds item 8, not this build's 7".to_owned())
        );
        assert_eq!(read(&modules.0, 8).map(|tester| tester.steam_id), Ok(OWNER));
    }
}
