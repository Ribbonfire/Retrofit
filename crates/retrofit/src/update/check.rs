//! The checks an offered release must pass before anything is written. In order: a size cap on each file, the
//! signature over the manifest's raw bytes, the manifest itself (product, version, file, asset), a version above
//! every one accepted here, this loader's ABI, and the core's size and SHA-256 matching the signed ones.

use retrofit_update::manifest::{self, Manifest};
use retrofit_update::slots::Slots;
use retrofit_update::version::Version;
use retrofit_update::{sha256, verify};

use crate::http::FetchError;

/// Where the update files come from.
pub trait Feed {
    /// The file `name`, refused past `most` bytes.
    fn get(&mut self, name: &str, most: u64) -> Result<Vec<u8>, FetchError>;
}

/// Why a check ended with nothing to install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The feed could not be reached; a later look tries again.
    Unreachable(String),
    /// The feed answered with something this build does not accept.
    Refused(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// The offered version is the one running here.
    Newest(Version),
    /// The offered version is not above the highest ever accepted here.
    NotAbove { offered: Version, highest: Version },
    /// A newer version built for another loader ABI; only the setup can install it.
    NeedsSetup { version: Version, loader_abi: u32 },
    /// A newer core that passed every check.
    Offer { manifest: Manifest, core: Vec<u8> },
}

/// Asks `feed` for its newest release and checks it against `slots`; `abi` is the loader's.
pub fn check(feed: &mut impl Feed, slots: &Slots, abi: u32) -> Result<Answer, Failure> {
    let manifest_bytes = get(feed, manifest::FILE, manifest::MOST_BYTES as u64)?;
    let signature = get(feed, verify::FILE, verify::MOST_BYTES as u64)?;
    verify::check(&manifest_bytes, &signature)
        .map_err(|error| Failure::Refused(format!("{}: {error}", manifest::FILE)))?;
    let manifest =
        Manifest::parse(&manifest_bytes).map_err(|error| Failure::Refused(error.to_string()))?;
    if manifest.version == slots.current.version {
        return Ok(Answer::Newest(manifest.version));
    }
    if manifest.version <= slots.highest {
        return Ok(Answer::NotAbove {
            offered: manifest.version,
            highest: slots.highest,
        });
    }
    if manifest.loader_abi != abi {
        return Ok(Answer::NeedsSetup {
            version: manifest.version,
            loader_abi: manifest.loader_abi,
        });
    }
    let core = get(feed, &manifest.asset, manifest.size)?;
    if core.len() as u64 != manifest.size {
        return Err(Failure::Refused(format!(
            "{} is {} bytes, the manifest says {}",
            manifest.asset,
            core.len(),
            manifest.size
        )));
    }
    let digest = sha256::hex_digest(&core)
        .map_err(|error| Failure::Refused(format!("{} not hashed: {error}", manifest.asset)))?;
    if digest != manifest.sha256 {
        return Err(Failure::Refused(format!(
            "{}'s SHA-256 is not the manifest's",
            manifest.asset
        )));
    }
    Ok(Answer::Offer { manifest, core })
}

fn get(feed: &mut impl Feed, name: &str, most: u64) -> Result<Vec<u8>, Failure> {
    feed.get(name, most).map_err(|error| match error {
        FetchError::Unreachable(why) => Failure::Unreachable(why),
        FetchError::TooLarge => Failure::Refused(format!("{name} is larger than {most} bytes")),
    })
}

/// A feed held in memory, for the tests of the check and of the update thread.
#[cfg(test)]
pub mod fake {
    use std::collections::HashMap;

    use super::{Feed, FetchError};

    #[derive(Default)]
    pub struct FakeFeed {
        pub files: HashMap<String, Vec<u8>>,
        /// The names asked for, in order.
        pub asked: Vec<String>,
    }

    impl Feed for FakeFeed {
        fn get(&mut self, name: &str, most: u64) -> Result<Vec<u8>, FetchError> {
            self.asked.push(name.to_owned());
            let bytes = self
                .files
                .get(name)
                .ok_or_else(|| FetchError::Unreachable(format!("{name}: HTTP 404")))?;
            if bytes.len() as u64 > most {
                return Err(FetchError::TooLarge);
            }
            Ok(bytes.clone())
        }
    }
}

#[cfg(all(test, not(any(feature = "test-key", feature = "dev-key"))))]
mod release_tests {
    use retrofit_update::slots::Slot;

    use super::fake::FakeFeed;
    use super::*;

    #[test]
    fn a_release_build_refuses_a_manifest_no_key_signed_and_never_asks_for_a_core() {
        let mut feed = FakeFeed::default();
        feed.files
            .insert(manifest::FILE.to_owned(), b"product retrofit\r\n".to_vec());
        feed.files
            .insert(verify::FILE.to_owned(), "0".repeat(128).into_bytes());
        let slots = Slots::installed(Slot {
            version: "0.4.0".parse().expect("a version"),
            sha256: "0".repeat(64),
        });
        let why = if verify::CARRIES_KEY {
            "retrofit-update.txt.ed25519 does not sign this under the release key"
        } else {
            "this build carries no signature key"
        };
        assert_eq!(
            check(&mut feed, &slots, 1),
            Err(Failure::Refused(format!("{}: {why}", manifest::FILE)))
        );
        assert_eq!(feed.asked, [manifest::FILE, verify::FILE]);
    }
}

#[cfg(all(test, feature = "test-key"))]
pub mod tests {
    use retrofit_update::slots::Slot;
    use retrofit_update::verify::test_key;

    use super::fake::FakeFeed;
    use super::*;

    pub const CORE: &[u8] = b"MZ a stand-in for retrofit_core.dll 0.4.1";

    pub fn manifest_text(version: &str, abi: u32, core: &[u8]) -> String {
        let digest = sha256::hex_digest(core).expect("hashed");
        format!(
            "product retrofit\r\nversion {version}\r\nloader_abi {abi}\r\nfile retrofit_core.dll {} {digest}\r\n\
             asset retrofit_core-{version}.dll\r\n",
            core.len()
        )
    }

    /// A feed offering `version` with `core`, signed under the test key.
    pub fn feed_offering(version: &str, abi: u32, core: &[u8]) -> FakeFeed {
        let text = manifest_text(version, abi, core);
        let mut feed = FakeFeed::default();
        feed.files.insert(
            verify::FILE.to_owned(),
            test_key::sign(retrofit_update::verify::Purpose::Manifest, text.as_bytes())
                .into_bytes(),
        );
        feed.files
            .insert(manifest::FILE.to_owned(), text.into_bytes());
        feed.files
            .insert(format!("retrofit_core-{version}.dll"), core.to_vec());
        feed
    }

    pub fn slots_at(version: &str) -> Slots {
        Slots::installed(Slot {
            version: version.parse().expect("a version"),
            sha256: "0".repeat(64),
        })
    }

    fn refused(result: Result<Answer, Failure>) -> String {
        match result {
            Err(Failure::Refused(why)) => why,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn a_newer_signed_core_is_offered_after_every_check() {
        let mut feed = feed_offering("0.4.1", 1, CORE);
        let Ok(Answer::Offer { manifest, core }) = check(&mut feed, &slots_at("0.4.0"), 1) else {
            panic!("no offer");
        };
        assert_eq!(manifest.version.to_string(), "0.4.1");
        assert_eq!(core, CORE);
        assert_eq!(
            feed.asked,
            [manifest::FILE, verify::FILE, "retrofit_core-0.4.1.dll"]
        );
    }

    #[test]
    fn the_running_version_is_the_newest_and_nothing_is_downloaded() {
        let mut feed = feed_offering("0.4.1", 1, CORE);
        assert_eq!(
            check(&mut feed, &slots_at("0.4.1"), 1),
            Ok(Answer::Newest("0.4.1".parse().expect("a version")))
        );
        assert_eq!(feed.asked.len(), 2);
    }

    #[test]
    fn an_older_offer_or_one_that_gave_way_here_is_not_above_the_highest() {
        let mut slots = slots_at("0.4.1");
        let mut older = feed_offering("0.4.0", 1, CORE);
        assert_eq!(
            check(&mut older, &slots, 1),
            Ok(Answer::NotAbove {
                offered: "0.4.0".parse().expect("a version"),
                highest: slots.highest,
            })
        );
        // 0.4.2 was dropped in favour of 0.4.1: a feed still offering it gets the same answer.
        slots.highest = "0.4.2".parse().expect("a version");
        let mut gave_way = feed_offering("0.4.2", 1, CORE);
        assert!(matches!(
            check(&mut gave_way, &slots, 1),
            Ok(Answer::NotAbove { .. })
        ));
        assert_eq!(gave_way.asked.len(), 2);
    }

    #[test]
    fn a_tampered_manifest_or_a_missing_signature_is_refused_before_it_is_read() {
        let mut feed = feed_offering("0.4.1", 1, CORE);
        let text = feed.files.get_mut(manifest::FILE).expect("the manifest");
        let at = text.len() - 8;
        text[at] = b'9';
        assert!(refused(check(&mut feed, &slots_at("0.4.0"), 1)).contains("does not sign"));
        assert_eq!(feed.asked.len(), 2);

        let mut unsigned = feed_offering("0.4.1", 1, CORE);
        unsigned.files.remove(verify::FILE);
        assert_eq!(
            check(&mut unsigned, &slots_at("0.4.0"), 1),
            Err(Failure::Unreachable(format!("{}: HTTP 404", verify::FILE)))
        );
    }

    #[test]
    fn a_signed_manifest_that_does_not_parse_is_refused() {
        let text = "product retrofit\r\nversion 0.4.1\r\n";
        let mut feed = FakeFeed::default();
        feed.files.insert(
            verify::FILE.to_owned(),
            test_key::sign(retrofit_update::verify::Purpose::Manifest, text.as_bytes())
                .into_bytes(),
        );
        feed.files
            .insert(manifest::FILE.to_owned(), text.as_bytes().to_vec());
        assert!(refused(check(&mut feed, &slots_at("0.4.0"), 1)).ends_with("no 'loader_abi' line"));
    }

    #[test]
    fn a_core_for_another_loader_needs_the_setup_and_is_not_downloaded() {
        let mut feed = feed_offering("0.5.0", 2, CORE);
        assert_eq!(
            check(&mut feed, &slots_at("0.4.0"), 1),
            Ok(Answer::NeedsSetup {
                version: "0.5.0".parse().expect("a version"),
                loader_abi: 2
            })
        );
        assert_eq!(feed.asked.len(), 2);
    }

    #[test]
    fn a_core_that_is_not_the_signed_one_is_refused() {
        let mut swapped = feed_offering("0.4.1", 1, CORE);
        let mut other = CORE.to_vec();
        other[0] = b'X';
        swapped
            .files
            .insert("retrofit_core-0.4.1.dll".to_owned(), other);
        assert_eq!(
            refused(check(&mut swapped, &slots_at("0.4.0"), 1)),
            "retrofit_core-0.4.1.dll's SHA-256 is not the manifest's"
        );

        let mut short = feed_offering("0.4.1", 1, CORE);
        short
            .files
            .insert("retrofit_core-0.4.1.dll".to_owned(), CORE[1..].to_vec());
        assert!(refused(check(&mut short, &slots_at("0.4.0"), 1)).contains("the manifest says"));

        let mut long = feed_offering("0.4.1", 1, CORE);
        long.files
            .insert("retrofit_core-0.4.1.dll".to_owned(), [CORE, b"!"].concat());
        assert_eq!(
            refused(check(&mut long, &slots_at("0.4.0"), 1)),
            format!(
                "retrofit_core-0.4.1.dll is larger than {} bytes",
                CORE.len()
            )
        );
    }

    #[test]
    fn an_oversized_manifest_is_refused() {
        let mut feed = feed_offering("0.4.1", 1, CORE);
        feed.files.insert(
            manifest::FILE.to_owned(),
            vec![b'#'; manifest::MOST_BYTES + 1],
        );
        assert_eq!(
            refused(check(&mut feed, &slots_at("0.4.0"), 1)),
            format!(
                "{} is larger than {} bytes",
                manifest::FILE,
                manifest::MOST_BYTES
            )
        );
    }
}
