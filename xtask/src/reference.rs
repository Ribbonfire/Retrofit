//! Regenerates discovery's reference table, `crates/retrofit/src/game/discover/reference.rs`, from the reference
//! build's exe, then runs every test that reads the stored exes against it.
//!
//! The table is written by the core's own generator, an ignored test. The exes stay outside the repository: the folder
//! passed in holds `ScrapMechanic-<build>.exe` for each known build.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::release::workspace_root;

const FOLDER_VARIABLE: &str = "RETROFIT_GAME_EXES";
const WRITE_VARIABLE: &str = "RETROFIT_WRITE_REFERENCE";
const GENERATOR: &str = "game::discover::generate::reference_is_what_the_reference_exe_gives";
/// Test filters covering everything that reads the stored exes, including the generator's freshness check:
/// discovery's oracle and mutation tests, the per-place checks, and the hook fixtures compared against the game code.
const STORED_EXE_TESTS: [&str; 6] = [
    "game::",
    "hooks::maps::big_maps::",
    "hooks::optimization::formation::",
    "hooks::optimization::motor_wake::test_activate::",
    "hooks::option_rows::",
    "hooks::physics_level::",
];

pub fn regenerate(exes: &Path) -> Result<()> {
    ensure!(exes.is_dir(), "{} is not a folder", exes.display());
    // The tests run in the crate's folder, where a relative path would resolve differently.
    let exes = std::path::absolute(exes).context("the folder's full path")?;
    let listed = ignored_tests(&exes, false)
        .arg("--list")
        .output()
        .context("cargo did not start")?;
    ensure!(
        listed.status.success(),
        "the tests did not build ({}): {}",
        listed.status,
        String::from_utf8_lossy(&listed.stderr)
    );
    let listed = String::from_utf8_lossy(&listed.stdout);
    for filter in STORED_EXE_TESTS.iter().chain([&GENERATOR]) {
        ensure!(
            listed.contains(filter),
            "no test is named {filter}: it moved"
        );
    }
    run(ignored_tests(&exes, true).args([GENERATOR, "--exact"]))?;
    run(ignored_tests(&exes, false).args(STORED_EXE_TESTS))
}

/// A `cargo test` of the core's ignored tests over `exes`; the caller adds the filters. With `write` the generator
/// writes its table instead of only comparing it.
fn ignored_tests(exes: &Path, write: bool) -> Command {
    // cargo sets CARGO for the programs it runs, so the tests use the same toolchain as this task.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .current_dir(workspace_root())
        .env(FOLDER_VARIABLE, exes)
        .env_remove(WRITE_VARIABLE)
        .args([
            "test",
            "--locked",
            "--package",
            "retrofit",
            "--lib",
            "--",
            "--ignored",
        ]);
    if write {
        command.env(WRITE_VARIABLE, "1");
    }
    command
}

fn run(command: &mut Command) -> Result<()> {
    let status = command.status().context("cargo did not start")?;
    ensure!(status.success(), "the tests failed ({status})");
    Ok(())
}
