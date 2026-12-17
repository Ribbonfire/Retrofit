//! Files in `DLLModules` that turn Retrofit or one of its hooks off, or that Retrofit replaces. Both the setup and
//! `cargo xtask deploy` report them, and neither touches them.

use std::path::Path;

pub const NOTED_FILES: [(&str, &str); 4] = [
    (
        "vsr_hold.dll",
        "the standalone motor hold, now built into Retrofit; remove it, or it runs again with hold=off, -noretrofitspeedup or \
         -noretrofit",
    ),
    (
        "vsr_hold.ini",
        "the standalone hold's settings; remove it with vsr_hold.dll",
    ),
    (
        "FastPhysics.dll",
        "FastPhysics hooks the same solver first, so Retrofit's solver stays off",
    ),
    (
        "SM-EnableJIT.dll",
        "SM-EnableJIT turns the Lua JIT on itself, so Retrofit leaves the JIT to it",
    ),
];

/// One line per noted file present in `modules`, in the form "<file> is there: <what it means>".
pub fn notes(modules: &Path) -> Vec<String> {
    NOTED_FILES
        .iter()
        .filter(|(file, _)| modules.join(file).exists())
        .map(|(file, what)| format!("{file} is there: {what}"))
        .collect()
}
