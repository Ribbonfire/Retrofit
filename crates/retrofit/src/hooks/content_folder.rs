//! Registers one of Retrofit's folders with the game so it can read files from there. MyGUI finds a texture only
//! through the game's folder variables; an absolute path or one climbing out of `$GAME_DATA` is "not found"
//! (MyGUI_TextureUtility). So the folder gets its own variable in the game's DirectoryManager, named the way mod
//! content is: `$CONTENT_` and a uuid.
//!
//! A folder must have exactly one variable. MyGUI maps a file's folder back to a variable by path and reports "not
//! found" unless that gives the variable the file was named with; with two variables on one folder, the game returns
//! the first registered.

use std::ffi::{CStr, c_void};
use std::mem;
use std::path::Path;

use crate::game::build::IconFolderSites;
use crate::hooks::msvc::MsvcString;

/// The key `DLLModules\Retrofit` is registered under, by whichever part of Retrofit gets there first.
pub const RETROFIT_KEY: &str = "5be7e26d-036f-4476-94f7-fce2fd86a3fa";
pub const RETROFIT_VARIABLE: &CStr = c"$CONTENT_5be7e26d-036f-4476-94f7-fce2fd86a3fa";

/// `bool DirectoryManager::register(manager, const std::string* name, const std::string* folder)`.
pub type RegisterFn = unsafe extern "C-unwind" fn(
    manager: *mut c_void,
    name: *const MsvcString,
    folder: *const MsvcString,
) -> usize;

/// The game's folder registration, bound to the running exe.
pub struct ContentFolders {
    register: RegisterFn,
    /// The exe's own pointer to the DirectoryManager.
    directories: usize,
}

impl ContentFolders {
    /// Binds to the register function and the manager pointer at their addresses in the loaded exe. Returns `None` if
    /// either lies outside it.
    ///
    /// # Safety
    /// `address` must map RVAs into the loaded exe that discovery found `sites` in.
    pub unsafe fn at(
        sites: &IconFolderSites,
        address: impl Fn(u32) -> Option<usize>,
    ) -> Option<Self> {
        Some(Self {
            // SAFETY: discovery matched this function against the reference body, which has this signature.
            register: unsafe { mem::transmute::<usize, RegisterFn>(address(sites.register.rva)?) },
            directories: address(sites.directories_rva)?,
        })
    }

    /// Registers `folder` (in `game_path` form) as `variable`. Returns whether the game accepted it (false for a
    /// variable it already has), or `None` while the game has no DirectoryManager yet.
    ///
    /// # Safety
    /// Call on the main thread, while the game's DirectoryManager is alive.
    pub unsafe fn register(&self, variable: &CStr, folder: &CStr) -> Option<bool> {
        // SAFETY: the exe's global pointer to its DirectoryManager, set during startup.
        let manager = unsafe { *(self.directories as *const *mut c_void) };
        if manager.is_null() {
            return None;
        }
        // SAFETY: the same manager the game registers mod folders with, called on the main thread.
        Some(unsafe { register(self.register, manager, variable, folder) })
    }
}

/// Registers `folder` as `variable` with the DirectoryManager `manager` and returns whether the game accepted it.
///
/// # Safety
/// `register` must be the game's function and `manager` its live DirectoryManager; the registration locks the manager
/// itself.
pub unsafe fn register(
    register: RegisterFn,
    manager: *mut c_void,
    variable: &CStr,
    folder: &CStr,
) -> bool {
    let (name, path) = (MsvcString::over(variable), MsvcString::over(folder));
    // SAFETY: the caller's contract. The game copies both strings, and their text outlives the call. Only al holds the
    // bool; the rest of rax is junk.
    unsafe { register(manager, &name, &path) & 0xff != 0 }
}

/// `folder` as the game reads it, with forward slashes.
pub fn game_path(folder: &Path) -> Result<String, String> {
    folder
        .to_str()
        .map(|text| text.replace('\\', "/"))
        .ok_or_else(|| format!("{} is no Unicode path", folder.display()))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    const VARIABLE: &CStr = c"$CONTENT_0b0c0d0e-0000-4000-8000-000000000001";

    /// The manager, variable and folder each fake call received.
    static REGISTERED_WITH: Mutex<Vec<(usize, String, String)>> = Mutex::new(Vec::new());
    /// The fake's return values in rax: true in al, then false in al, each with junk in the upper bytes.
    static ANSWERS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    unsafe extern "C-unwind" fn fake_register(
        manager: *mut c_void,
        name: *const MsvcString,
        folder: *const MsvcString,
    ) -> usize {
        let text = |string: *const MsvcString| {
            // SAFETY: strings built with `over` by the code under test, alive for the call.
            String::from_utf8_lossy(unsafe { (*string).bytes() }).into_owned()
        };
        REGISTERED_WITH.lock().expect("unpoisoned").push((
            manager as usize,
            text(name),
            text(folder),
        ));
        ANSWERS.lock().expect("unpoisoned").remove(0)
    }

    unsafe extern "C-unwind" fn never_register(
        _manager: *mut c_void,
        _name: *const MsvcString,
        _folder: *const MsvcString,
    ) -> usize {
        unreachable!("no manager to register with")
    }

    #[test]
    fn the_folder_is_registered_under_its_variable_and_al_is_the_answer() {
        *ANSWERS.lock().expect("unpoisoned") = vec![0x1234_5601, 0xffff_ff00];
        let manager = Box::new(0x4d61_6e00_usize);
        let folders = ContentFolders {
            register: fake_register,
            directories: &raw const *manager as usize,
        };
        let folder = c"C:/game/Release/DLLModules/Retrofit";
        // SAFETY: a fake register and a stand-in for the exe's pointer.
        let (first, second) = unsafe {
            (
                folders.register(VARIABLE, folder),
                folders.register(VARIABLE, folder),
            )
        };
        assert_eq!((first, second), (Some(true), Some(false)));
        let expected = (
            0x4d61_6e00,
            VARIABLE.to_str().expect("ASCII").to_owned(),
            "C:/game/Release/DLLModules/Retrofit".to_owned(),
        );
        assert_eq!(
            *REGISTERED_WITH.lock().expect("unpoisoned"),
            [expected.clone(), expected]
        );
    }

    #[test]
    fn retrofits_variable_is_made_of_its_key() {
        assert_eq!(
            RETROFIT_VARIABLE.to_str(),
            Ok(format!("$CONTENT_{RETROFIT_KEY}").as_str())
        );
    }

    #[test]
    fn no_manager_yet_registers_nothing() {
        let manager = Box::new(0_usize);
        let folders = ContentFolders {
            register: never_register,
            directories: &raw const *manager as usize,
        };
        // SAFETY: a stand-in for the exe's pointer, still null, so the register is never called.
        assert_eq!(unsafe { folders.register(VARIABLE, c"C:/game") }, None);
    }

    #[test]
    fn the_games_path_has_forward_slashes() {
        assert_eq!(
            game_path(Path::new(r"C:\game\Release")),
            Ok("C:/game/Release".to_owned())
        );
    }
}
