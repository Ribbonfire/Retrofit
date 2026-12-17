//! Prints the Ed25519 signature of a manifest under the open test key, for a local update feed: builds with the
//! `test-key` feature check their manifests with that key. Built only with that feature and never shipped.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(manifest), None) = (args.next(), args.next()) else {
        eprintln!("usage: retrofit_test_sign <retrofit-update.txt>");
        return ExitCode::from(2);
    };
    match std::fs::read(&manifest) {
        Ok(bytes) => {
            print!(
                "{}",
                retrofit_update::verify::test_key::sign(
                    retrofit_update::verify::Purpose::Manifest,
                    &bytes
                )
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "retrofit_test_sign: {}: {error}",
                manifest.to_string_lossy()
            );
            ExitCode::FAILURE
        }
    }
}
