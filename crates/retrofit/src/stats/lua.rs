//! The Lua JIT hook's counters.

use super::counter::{Counter, counters};

counters! {
    /// What happened to each Lua state the game created after the JIT hook went in. Every state bumps exactly one
    /// counter, once its outcome is known, so a snapshot never counts a state whose detour is still running.
    LuaCounters, LuaSnapshot {
        pub jit_on: Counter,
        /// `luaopen_jit` raised a Lua error.
        pub open_failed: Counter,
        /// `jit.status()` could not run after the library was opened.
        pub status_failed: Counter,
        /// LuaJIT itself reported its compiler off.
        pub status_off: Counter,
        pub panicked: Counter,
        /// Created after a panic or the kill switch turned the hook off, or while the player had the speed-ups off.
        /// Such a state is left as the game made it.
        pub skipped_while_off: Counter,
    }
}

pub static LUA_JIT: LuaCounters = LuaCounters::new();

impl LuaSnapshot {
    pub fn line(&self) -> String {
        let without = self.open_failed
            + self.status_failed
            + self.status_off
            + self.panicked
            + self.skipped_while_off;
        format!(
            "lua: {} states created, {} with the JIT on, {without} without it (luaopen_jit failed {}, \
             jit.status failed {}, reported off {}, panicked {}, skipped while off {})",
            self.jit_on + without,
            self.jit_on,
            self.open_failed,
            self.status_failed,
            self.status_off,
            self.panicked,
            self.skipped_while_off
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_every_outcome_and_adds_them_up() {
        let snapshot = LuaSnapshot {
            jit_on: 4,
            open_failed: 1,
            status_failed: 1,
            status_off: 1,
            panicked: 1,
            skipped_while_off: 2,
        };
        assert_eq!(
            snapshot.line(),
            "lua: 10 states created, 4 with the JIT on, 6 without it (luaopen_jit failed 1, jit.status failed 1, \
             reported off 1, panicked 1, skipped while off 2)"
        );
    }
}
