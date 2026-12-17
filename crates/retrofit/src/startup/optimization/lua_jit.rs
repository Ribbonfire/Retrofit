//! LuaJIT's compiler for every new Lua state, through the game's luaL_newstate import.

use super::module_file_name;
use crate::hooks::optimization::lua_jit::{self, InstallError};
use crate::log;
use crate::module::Pinned;

const SM_ENABLE_JIT: &str = "SM-EnableJIT.dll";

pub fn install(pinned: &Pinned) {
    match lua_jit::install(pinned) {
        Ok(installed) => log::line(&format!(
            "lua JIT: on; every new Lua state gets LuaJIT's compiler (luaL_newstate import slot at RVA {:#x})",
            installed.slot_rva
        )),
        Err(InstallError::Redirected(found)) => {
            let owner = module_file_name(found);
            log::line(&redirected_line(owner.as_deref(), found));
        }
        Err(error) => log::line(&format!("lua JIT: off, {error}")),
    }
}

// The log line for an import slot another module already redirected to `found`; `owner` is that module, if known.
fn redirected_line(owner: Option<&str>, found: usize) -> String {
    match owner {
        Some(owner) if owner.eq_ignore_ascii_case(SM_ENABLE_JIT) => format!(
            "lua JIT: left to {owner}, which already hooked luaL_newstate (at {found:#x}) and turns the JIT on itself"
        ),
        Some(owner) => format!(
            "lua JIT: off, {owner} already hooked luaL_newstate (at {found:#x}); Retrofit does not hook over it"
        ),
        None => format!(
            "lua JIT: off, the luaL_newstate import already points at {found:#x}, outside any loaded module"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirected_slot_names_its_owner_and_address() {
        assert_eq!(
            redirected_line(Some("sm-enablejit.dll"), 0x7ff8_1234),
            "lua JIT: left to sm-enablejit.dll, which already hooked luaL_newstate (at 0x7ff81234) and turns the \
             JIT on itself"
        );
        assert_eq!(
            redirected_line(Some("OtherMod.dll"), 0x10),
            "lua JIT: off, OtherMod.dll already hooked luaL_newstate (at 0x10); Retrofit does not hook over it"
        );
        assert_eq!(
            redirected_line(None, 0x20),
            "lua JIT: off, the luaL_newstate import already points at 0x20, outside any loaded module"
        );
    }
}
