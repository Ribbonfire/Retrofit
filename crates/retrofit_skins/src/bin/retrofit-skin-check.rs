//! Checks a skin item's folder before publishing, exactly as Retrofit checks a Workshop item when the game starts.
//!
//!     retrofit-skin-check <item folder> [--item <Workshop id>]
//!
//! Exit code 0: Retrofit loads the skin (remarks may still be printed). 1: the item is refused or is not a skin.
//! 2: bad arguments, or the path is not a folder.

use std::process::ExitCode;

use retrofit_skins::check::{self, USAGE, Verdict};

fn main() -> ExitCode {
    match check::arguments(std::env::args_os().skip(1)) {
        Ok((folder, item)) => {
            let report = check::check(item, &folder);
            print!("{}", report.text);
            match report.verdict {
                Verdict::Skin => ExitCode::SUCCESS,
                Verdict::Refused | Verdict::NoSkin => ExitCode::from(1),
                Verdict::NoFolder => ExitCode::from(2),
            }
        }
        Err(why) => {
            eprintln!("{why}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
