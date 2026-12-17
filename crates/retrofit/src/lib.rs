//! The core of Retrofit, a performance mod for Scrap Mechanic, shipped as
//! `DLLModules\Retrofit\<version>\retrofit_core.dll`. The loader (`DLLModules\retrofit.dll`, which SM-DLL-Injector
//! loads) loads it and calls `retrofit_start` during the same process attach; `startup` decides what to install and
//! logs each decision to `retrofit.log`.

mod access;
mod authenticode;
mod config;
mod crash;
mod features;
mod game;
mod hooks;
mod http;
mod kill_switch;
mod language;
mod late_load;
mod log;
mod module;
mod notice;
mod page;
mod patch;
mod pictures;
mod smrtx;
mod speed_up;
mod startup;
mod stats;
mod steam;
mod subscriptions;
mod tester;
mod trial;
mod update;
mod workshop;

use retrofit_update::abi::{StartArgs, StartFn, Started};
use retrofit_update::build_mark;

/// The build mark of this binary, exported so xtask can read it from the file.
#[unsafe(no_mangle)]
pub static RETROFIT_BUILD: [u8; build_mark::BYTES] = build_mark::THIS;

/// The entry point the loader calls from its DllMain, under the loader lock, so startup does only kernel32 work and
/// never waits on anything.
///
/// # Safety
/// `args` is null or points to the loader's [`StartArgs`], made from buffers alive for the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn retrofit_start(args: *const StartArgs) {
    // SAFETY: the caller guarantees `args` is null or points to valid `StartArgs`.
    let Ok(started) = (unsafe { Started::read(args) }) else {
        // Only a loader from another release passes arguments of another shape. Without them there is no folder to
        // log to, so the core stays off silently.
        return;
    };
    // A panic must not unwind into the loader. Whatever startup installed before it is already complete, because
    // every install step leaves the game in a working state on its own.
    if std::panic::catch_unwind(|| startup::run(&started)).is_err() {
        log::line(&format!(
            "startup stopped at a panic: {}",
            crash::first_panic().unwrap_or("no message recorded")
        ));
    }
}

// Checks that `retrofit_start` has the type the loader calls it through.
const _: StartFn = retrofit_start;
