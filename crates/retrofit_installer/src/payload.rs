//! The files this build of the setup carries, embedded by build.rs (empty in a build without a payload).
//!
//! A test build made for a particular tester also carries the notice it writes beside the settings: the tester's name
//! and, signed, the Steam account the build runs on (see `retrofit_update::tester`).

use anyhow::{Context as _, Result};
use retrofit_installer::plan::{Bytes, Payload};
use retrofit_update::test_build;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// The notice as `cargo xtask tester` signed it. A test build made for no one in particular has none (its header still
// marks it as a test build), and neither has a release.
const TEST_NOTICE: Option<&[u8]> = embedded::NOTICE;

pub fn payload() -> Result<Payload<'static>> {
    Ok(Payload {
        version: VERSION
            .parse()
            .with_context(|| format!("the crate version {VERSION} is not a release version"))?,
        dll: Bytes::new(embedded::DLL)?,
        core: Bytes::new(embedded::CORE)?,
        ini: Bytes::new(embedded::INI)?,
        licences: Bytes::new(embedded::LICENCES)?,
        proxy: embedded::PROXY.map(Bytes::new).transpose()?,
        test_notice: TEST_NOTICE.map(Bytes::new).transpose()?,
    })
}

/// The tester's name as the setup shows it: `Some(None)` on a test build made for no one in particular, `None` on a
/// release.
pub fn test_recipient() -> Option<Option<String>> {
    test_build::IS_TEST_BUILD.then(|| {
        TEST_NOTICE.and_then(|notice| test_build::recipient(&String::from_utf8_lossy(notice)))
    })
}
