//! Render culling on the way back to the editor.
//!
//! Every frame a culling job walks the node list of the tile builder's most recently created NodeEntityType; the
//! type's destructor clears the list. A game that ends into the menu has the menu's world create its own. A game that
//! ends straight into the World Builder leaves the game's list in the job, and about five seconds later the game
//! empties it and frees its nodes while the editor's frames are still culling through it: a use after free that
//! crashed about one return in six. So the way back clears the list as the destructor would. The editor creates no
//! NodeEntityType of its own, and the next game sets its list.

use std::sync::OnceLock;

use crate::game::build::CullingSites;
use crate::game::build::editor_play::culling::{JOB, NODES};
use crate::hooks::InstallError;
use crate::log;

/// `Component* Component(Registry*, u32 id)`.
pub type LookupFn = unsafe extern "C-unwind" fn(registry: *mut u8, id: u32) -> *mut u8;

/// The addresses of the game's registry and culling component id, and the registry's lookup.
pub struct Culling {
    pub registry: *const *mut u8,
    pub id: *const u32,
    pub lookup: LookupFn,
}

// SAFETY: two addresses in the exe's .data and a function of the exe, read only on the loop's thread.
unsafe impl Send for Culling {}
// SAFETY: as above.
unsafe impl Sync for Culling {}

static CULLING: OnceLock<Culling> = OnceLock::new();

/// # Safety
/// The sites are the ones discovery found in the loaded exe, and the lookup there has this signature.
pub unsafe fn set(
    sites: &CullingSites,
    address: impl Fn(u32) -> Result<usize, InstallError>,
) -> Result<(), InstallError> {
    let culling = Culling {
        registry: address(sites.registry_rva)? as *const *mut u8,
        id: address(sites.id_rva)? as *const u32,
        // SAFETY: the caller's contract.
        lookup: unsafe { std::mem::transmute::<usize, LookupFn>(address(sites.lookup.rva)?) },
    };
    CULLING
        .set(culling)
        .map_err(|_| InstallError::AlreadyInstalled)
}

/// The game is ending into the editor: the culling job drops the game's nodes.
///
/// # Safety
/// On the loop's thread, as PlayState hands over to the editor.
pub unsafe fn let_go() {
    let Some(culling) = CULLING.get() else {
        return;
    };
    // SAFETY: the caller's contract.
    if unsafe { culling.let_go() } {
        log::line("editor play: the render culling lets go of the game's nodes");
    }
}

impl Culling {
    /// Clears the culling job's node list and returns whether it held one.
    ///
    /// # Safety
    /// `registry` and `id` are readable, and `lookup` is the registry's, called as the game calls it.
    pub unsafe fn let_go(&self) -> bool {
        // SAFETY: the caller's contract.
        let registry = unsafe { self.registry.read() };
        if registry.is_null() {
            return false;
        }
        // SAFETY: the caller's contract; the job and list offsets are the ones the destructor uses.
        unsafe {
            let culling = (self.lookup)(registry, self.id.read());
            if culling.is_null() {
                return false;
            }
            let job = culling.add(JOB).cast::<*mut u8>().read();
            if job.is_null() {
                return false;
            }
            let nodes = job.add(NODES).cast::<usize>();
            let held = nodes.read() != 0;
            nodes.write(0);
            held
        }
    }
}

#[cfg(test)]
mod tests;
