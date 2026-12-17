//! Writes the signed notice that binds a DEV build to one tester's Steam account (see `retrofit_update::tester`).
//!
//! `cargo xtask tester` writes one into a setup's payload; `cargo xtask deploy --dev` writes one for
//! `MAINTAINER_STEAM_ID` into the deployed Retrofit folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use retrofit_update::verify::Purpose;
use retrofit_update::{test_build, tester};

use crate::keys::OwnerKey;

/// The name on the maintainer's own DEV builds.
pub const MAINTAINER_NAME: &str = "maintainer";
/// The Steam account `deploy --dev` signs its notice for. This is a placeholder, not a real account: a maintainer
/// replaces it with their own SteamID64.
pub const MAINTAINER_STEAM_ID: u64 = 76_561_198_000_000_001;

/// Builds the notice for `name` on account `steam_id`, bound to `item`, and signs it with `key`.
pub fn notice(key: &OwnerKey, item: u64, name: &str, steam_id: u64) -> Result<String> {
    let unsigned = tester::unsigned(name, item, steam_id).map_err(|why| anyhow!(why))?;
    let text = tester::signed(&unsigned, &key.sign(Purpose::Notice, unsigned.as_bytes()));
    ensure!(
        text.len() <= test_build::MOST_BYTES,
        "the notice is {} bytes, over the {} the core reads",
        text.len(),
        test_build::MOST_BYTES
    );
    Ok(text)
}

/// Writes `text` as the notice in `folder` and returns its path.
pub fn write(folder: &Path, text: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).with_context(|| format!("{} not made", folder.display()))?;
    let path = folder.join(test_build::FILE);
    std::fs::write(&path, text).with_context(|| format!("{} not written", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use retrofit_testfolder::TestFolder;
    use retrofit_update::verify;

    use super::*;
    use crate::keys::{self, Owners};

    #[test]
    fn a_notice_is_signed_by_the_dev_key_over_everything_before_its_last_line() {
        let dir = TestFolder::new("tester");
        let (root, private) = (dir.join("root"), dir.join("private"));
        keys::keygen(&root, &private, Owners::Dev).expect("a key");
        let key = OwnerKey::load(&root, &private, Owners::Dev).expect("loaded");
        let text = notice(&key, 3_843_980_985, "Ann", MAINTAINER_STEAM_ID).expect("a notice");
        let public = std::fs::read_to_string(root.join(Owners::Dev.public_file()));
        let public = verify::key(&public.expect("read"));

        let (message, signature) = text.rsplit_once("signature ").expect("a signature line");
        assert_eq!(
            verify::signed_by(
                &public,
                "DEV",
                Purpose::Notice,
                "x",
                message.as_bytes(),
                signature.trim_end().as_bytes()
            ),
            Ok(())
        );
        assert!(text.starts_with("Retrofit test build for Ann\r\n"));
        assert!(message.ends_with(
            "\r\nproduct retrofit\r\nitem 3843980985\r\nsteam_id 76561198000000001\r\n"
        ));
        assert!(notice(&key, 1, "A#nn", MAINTAINER_STEAM_ID).is_err());
    }

    #[test]
    fn the_maintainer_is_a_person_on_steam_with_a_name_the_menu_shows() {
        assert!(tester::is_individual(MAINTAINER_STEAM_ID));
        assert_eq!(test_build::shown_name(MAINTAINER_NAME), MAINTAINER_NAME);
    }
}
