//! Offline gates: Retrofit's solver math checked against solver problems captured from the running game.
//!
//! Usage:
//!   retrofit_gate rebuild <jform.bin>...         A rebuilt from the J-form must equal the game's A bit for bit.
//!   retrofit_gate jsolve <hash> <jform.bin>...   The J solve's answers must hash to the reference (16 hex digits).
//!   retrofit_gate dense <baseline> <input>...    The dense answers must equal the baseline file byte for byte;
//!                                           an input is a capture run folder or a jform.bin.
//!   retrofit_gate tolerance <run folder>...      The dense answers must agree with the game's own answers.
//!   retrofit_gate timing <jform.bin>...          Times the J solve under fixed, repeatable conditions.
//!   retrofit_gate parts <jform.bin>...           Each problem solved part by part must equal the whole, bit for bit.
//!
//! Exit code 0: the gate passed; 1: it failed; 2: bad usage or unreadable input.

mod capture;
mod dense;
mod jform;
mod jpath;
mod jsolve;
mod parts;
mod rebuild;
mod record_input;
mod timing;
mod tolerance;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: retrofit_gate rebuild <jform.bin>...
       retrofit_gate jsolve <hash> <jform.bin>...
       retrofit_gate dense <baseline> <run folder | jform.bin>...
       retrofit_gate tolerance <run folder>...
       retrofit_gate timing <jform.bin>...
       retrofit_gate parts <jform.bin>...";

// The gate's outcome, or None when the arguments are not a valid command.
fn dispatch(command: &str, args: &[OsString]) -> Option<anyhow::Result<bool>> {
    let paths = |from: usize| -> Vec<PathBuf> { args[from..].iter().map(PathBuf::from).collect() };
    let outcome = match (command, args.len()) {
        ("rebuild", 1..) => rebuild::run(&paths(0)),
        ("jsolve", 2..) => {
            let text = args[0].to_string_lossy();
            let parsed = (text.len() == 16 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .then(|| u64::from_str_radix(&text, 16));
            match parsed {
                Some(Ok(hash)) => jsolve::run(hash, &paths(1)),
                _ => Err(anyhow::anyhow!(
                    "the hash must be 16 hex digits, not {text:?}"
                )),
            }
        }
        ("dense", 2..) => dense::run(&PathBuf::from(&args[0]), &paths(1)),
        ("tolerance", 1..) => tolerance::run(&paths(0)),
        ("timing", 1..) => timing::run(&paths(0)),
        ("parts", 1..) => parts::run(&paths(0)),
        _ => return None,
    };
    Some(outcome)
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let rest: Vec<OsString> = args.collect();
    let Some(outcome) = command
        .as_ref()
        .and_then(|c| c.to_str())
        .and_then(|c| dispatch(c, &rest))
    else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(2)
        }
    }
}
