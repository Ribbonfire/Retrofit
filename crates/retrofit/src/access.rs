//! Checks the access list (`retrofit_update::access`): a test build runs only while the signed list in its Workshop
//! item names its tester's account. The list is read at every start from the item's folder, even while Steam is
//! downloading the item, and without an accepted list Retrofit stays off for that run.
//!
//! The `issued` time of the newest list this PC has accepted is recorded in
//! `DLLModules\Retrofit\retrofit-access.seen`. While that record exists, an older list is refused, so restoring a list
//! from before a tester was removed does not bring access back.

use std::fs;
use std::path::Path;

use retrofit_update::access::{self, Access};
use retrofit_update::layout;

/// What the item's list says about the tester.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// On the list issued at `issued`.
    Admitted { issued: u64 },
    /// Not on the list issued at `issued`.
    NotListed { issued: u64 },
    /// No acceptable list, and why.
    Refused(String),
}

/// The verdict of `item`'s list in `item_folder` on `steam_id`, checked against the newest list recorded in the
/// Retrofit folder `folder`. A newer list is recorded. Also returns the log line.
pub fn check(item_folder: &Path, item: u64, steam_id: u64, folder: &Path) -> (Verdict, String) {
    let record = folder.join(layout::ACCESS_SEEN_FILE);
    let seen = read_seen(&record);
    let verdict = judge(access::read(item_folder, item), steam_id, seen);
    let mut line = describe(&verdict, steam_id);
    let issued = match verdict {
        Verdict::Admitted { issued } | Verdict::NotListed { issued } => Some(issued),
        Verdict::Refused(_) => None,
    };
    if let Some(issued) = issued.filter(|&issued| seen.is_none_or(|seen| issued > seen))
        && let Err(error) = fs::write(&record, format!("issued {issued}\r\n"))
    {
        line += &format!("; {} not written ({error})", record.display());
    }
    (verdict, line)
}

// The verdict of `list` on `steam_id`, given that the newest list accepted before was issued at `seen`.
fn judge(list: Result<Access, String>, steam_id: u64, seen: Option<u64>) -> Verdict {
    match list {
        Err(why) => Verdict::Refused(why),
        Ok(list) if seen.is_some_and(|seen| list.issued < seen) => Verdict::Refused(format!(
            "its list was issued at {}, before the newest one this PC took ({}): an older list put back",
            list.issued,
            seen.unwrap_or_default()
        )),
        Ok(list) if list.admits(steam_id) => Verdict::Admitted {
            issued: list.issued,
        },
        Ok(list) => Verdict::NotListed {
            issued: list.issued,
        },
    }
}

fn describe(verdict: &Verdict, steam_id: u64) -> String {
    match verdict {
        Verdict::Admitted { issued } => {
            format!("access: account {steam_id} is on the item's list (issued at {issued})")
        }
        Verdict::NotListed { issued } => {
            format!("access: account {steam_id} is not on the item's list (issued at {issued})")
        }
        Verdict::Refused(why) => format!("access: the item's list is refused ({why})"),
    }
}

// The issue time recorded in `record`; `None` if the record is missing or malformed.
fn read_seen(record: &Path) -> Option<u64> {
    let text = fs::read_to_string(record).ok()?;
    text.strip_prefix("issued ")?
        .strip_suffix("\r\n")?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;

    use super::*;

    const OWNER: u64 = 76_561_198_000_000_001;
    const FRIEND: u64 = 76_561_198_000_000_042;
    const ITEM: u64 = 3_843_980_985;

    fn list(issued: u64, members: Vec<u64>) -> Result<Access, String> {
        Access::new(ITEM, issued, members)
    }

    #[test]
    fn a_member_is_admitted_and_anyone_else_is_not() {
        assert_eq!(
            judge(list(100, vec![OWNER, FRIEND]), FRIEND, None),
            Verdict::Admitted { issued: 100 }
        );
        assert_eq!(
            judge(list(100, vec![OWNER]), FRIEND, Some(100)),
            Verdict::NotListed { issued: 100 }
        );
        assert_eq!(
            judge(Err("unsigned".to_owned()), OWNER, None),
            Verdict::Refused("unsigned".to_owned())
        );
    }

    #[test]
    fn a_list_older_than_the_newest_taken_is_refused_whoever_it_names() {
        let refused = judge(list(99, vec![OWNER]), OWNER, Some(100));
        assert!(
            matches!(&refused, Verdict::Refused(why) if why.contains("an older list put back")),
            "{refused:?}"
        );
        assert_eq!(
            judge(list(101, vec![OWNER]), OWNER, Some(100)),
            Verdict::Admitted { issued: 101 }
        );
    }

    #[test]
    fn the_newest_list_is_recorded_whatever_it_says_and_an_older_one_never_lowers_the_record() {
        let root = TestFolder::new("access");
        let (folder, item_folder) = (root.join("Retrofit"), root.join("item"));
        fs::create_dir_all(&folder).expect("a folder");
        fs::create_dir_all(&item_folder).expect("an item folder");
        let record = folder.join(layout::ACCESS_SEEN_FILE);
        // No list in the item: nothing to record.
        let (missing, _) = check(&item_folder, ITEM, OWNER, &folder);
        let nothing = record.exists();
        fs::write(&record, "issued 200\r\n").expect("a record");
        let recorded = read_seen(&record);
        fs::write(&record, "issued 2x\r\n").expect("a broken record");
        let broken = read_seen(&record);
        assert!(matches!(missing, Verdict::Refused(_)));
        assert!(!nothing);
        assert_eq!(recorded, Some(200));
        assert_eq!(broken, None);
    }

    #[cfg(feature = "test-key")]
    #[test]
    fn a_signed_list_is_judged_and_recorded_and_one_put_back_is_refused() {
        use retrofit_update::verify::{self, Purpose};

        let root = TestFolder::new("access-signed");
        let (folder, item_folder) = (root.join("Retrofit"), root.join("item"));
        fs::create_dir_all(&folder).expect("a folder");
        fs::create_dir_all(&item_folder).expect("an item folder");
        let publish = |access: Access| {
            let text = access.to_text();
            fs::write(item_folder.join(access::FILE), &text).expect("the list");
            fs::write(
                item_folder.join(access::SIGNATURE_FILE),
                verify::test_key::sign(Purpose::Access, text.as_bytes()),
            )
            .expect("its signature");
        };
        publish(list(100, vec![OWNER, FRIEND]).expect("a list"));
        let (first, _) = check(&item_folder, ITEM, FRIEND, &folder);
        publish(list(200, vec![OWNER]).expect("a list"));
        let (removed, _) = check(&item_folder, ITEM, FRIEND, &folder);
        publish(list(100, vec![OWNER, FRIEND]).expect("a list"));
        let (put_back, _) = check(&item_folder, ITEM, FRIEND, &folder);
        let record = read_seen(&folder.join(layout::ACCESS_SEEN_FILE));
        assert_eq!(first, Verdict::Admitted { issued: 100 });
        assert_eq!(removed, Verdict::NotListed { issued: 200 });
        assert!(matches!(put_back, Verdict::Refused(_)), "{put_back:?}");
        assert_eq!(record, Some(200));
    }
}
