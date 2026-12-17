//! The places the optimization levers need: the island manager's vtable, which has no RTTI and is recognised by the
//! single .rdata qword holding addManifoldsToIslands; the functions the manifold and tree-pair replacements call or
//! stand in for; and the calls they retarget.

use super::Site;

#[derive(Debug, PartialEq, Eq)]
pub struct ManifoldSites {
    /// `btSimulationIslandManagerMt`'s vtable in .rdata.
    pub island_manager_vtable_rva: u32,
    /// addManifoldsToIslands, in the vtable's slot 6: the function the replacement stands in for.
    pub add_manifolds: Site,
    /// buildAndProcessIslands, in slot 9. Together with slot 6 it tells this vtable apart from any other.
    pub build_and_process_rva: u32,
    /// `getIsland(id)`: returns the active island with that id, through the manager's lookup cache.
    pub get_island: Site,
    /// `btAlignedAllocInternal` and `btAlignedFreeInternal`, which grow an island's manifold array.
    pub aligned_alloc: Site,
    pub aligned_free: Site,
    /// ParallelDispatcher's needsResponse, getNumManifolds, getManifoldByIndexInternal and getInternalManifoldPointer.
    /// The dispatcher passed to a call must have these in its slots, or the whole call goes to the game. The
    /// replacement reads the manifolds through getInternalManifoldPointer while the game's loop reads each through
    /// getManifoldByIndexInternal; checking both guarantees the two see the same manifolds.
    pub needs_response: Site,
    pub num_manifolds: Site,
    pub manifold_by_index: Site,
    pub manifold_pointer: Site,
    /// `btCollisionObject::activate`, which the replacement calls to wake an island's bodies as the game's loop does.
    pub activate: Site,
}

impl ManifoldSites {
    /// Every function the replacement calls, stands in for or checks, named as a test reports it.
    #[cfg(test)]
    pub fn functions(&self) -> [(&'static str, &Site); 9] {
        [
            ("addManifoldsToIslands", &self.add_manifolds),
            ("getIsland", &self.get_island),
            ("btAlignedAllocInternal", &self.aligned_alloc),
            ("btAlignedFreeInternal", &self.aligned_free),
            ("needsResponse", &self.needs_response),
            ("getNumManifolds", &self.num_manifolds),
            ("getManifoldByIndexInternal", &self.manifold_by_index),
            ("getInternalManifoldPointer", &self.manifold_pointer),
            ("activate", &self.activate),
        ]
    }
}

/// The narrowphase's tree-pair traversal (the tree-against-tree walk of compound-against-compound collision), its
/// only caller, and its leaf callback with the traversal's single call to it.
#[derive(Debug, PartialEq, Eq)]
pub struct TreePairSites {
    /// The traversal's entry: the function the replacement stands in for, which check mode calls as the reference.
    pub traversal: Site,
    /// The leaf callback's entry: the replacement calls it for each pair of leaves.
    pub leaf: Site,
    /// `call traversal`, the traversal's only caller, retargeted to the replacement.
    pub call_site: Site,
    /// `call leaf` inside the traversal, the leaf callback's only caller: check mode retargets it to a recorder.
    pub leaf_site: Site,
}

impl TreePairSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 4] {
        [
            ("tree-pair traversal", &self.traversal),
            ("tree-pair leaf callback", &self.leaf),
            ("tree-pair traversal call", &self.call_site),
            ("tree-pair leaf call", &self.leaf_site),
        ]
    }
}

/// Bullet's contact-added callback: PhysicsBase's init, which stores the game's material lookup in the global that
/// receives every new contact point, the init's only call, that store, and the lookup itself.
#[derive(Debug, PartialEq, Eq)]
pub struct TriggerContactSites {
    /// The init's entry. The detour calls it, then points the global at the lever.
    pub init: Site,
    /// `call init`, the init's only caller, retargeted to the detour.
    pub init_call: Site,
    /// `mov [rip + disp32], rax` right after `lea rax, [lookup]`: the global's only store, which gives its address.
    pub store: Site,
    /// The game's material lookup: the lever calls it for every point it does not skip.
    pub callback: Site,
}

impl TriggerContactSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 4] {
        [
            ("physics init", &self.init),
            ("physics init call", &self.init_call),
            ("contact-added store", &self.store),
            ("contact-added callback", &self.callback),
        ]
    }
}

/// The narrowphase of a creation's part against water: Bullet's convex-convex processCollision and the one slot
/// holding it, slot 1 of the convex-convex vtable, through which every such pair is called.
#[derive(Debug, PartialEq, Eq)]
pub struct TriggerPairSites {
    /// processCollision's entry: the lever calls it for every pair it does not keep.
    pub process: Site,
    /// The vtable slot holding processCollision, swapped to the lever.
    pub process_slot_rva: u32,
    /// The contact-processed callback. Never patched: its body reads each object's user pointer at +0x120 and the
    /// physics types the lever relies on, and ignores an area trigger's points. A build where it differs turns the
    /// lever off.
    pub processed: Site,
    /// WaterAreaTriggerProxy's vtable. The lever only keeps a point against an object whose proxy has this vtable.
    pub water_trigger_vtable_rva: u32,
}

/// The world's body lookup by id: a linear scan of the world's 24-byte entries for the first with that id, called for
/// every buoyancy impulse the water queues and by the character sweep. Its digest pins the whole body, so the entry
/// span's offsets and entry layout the index reads are exactly the ones the scan uses.
#[derive(Debug, PartialEq, Eq)]
pub struct BodyIndexSites {
    /// The lookup's entry and first 16 bytes: four whole instructions that none of its own jumps land inside. Patched
    /// with a jump to the index.
    pub lookup: Site,
}

#[cfg(test)]
mod tests {
    use crate::game::bullet::islands::ADD_MANIFOLDS_SLOT;
    use crate::game::stored_exe::stored;

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn every_manifold_function_has_one_name_and_its_own_place() {
        for exe in stored() {
            let functions = exe.manifolds().functions();
            let mut names: Vec<_> = functions.iter().map(|(name, _)| *name).collect();
            let mut rvas: Vec<_> = functions.iter().map(|(_, site)| site.rva).collect();
            names.sort_unstable();
            names.dedup();
            rvas.sort_unstable();
            rvas.dedup();
            assert_eq!(names.len(), functions.len(), "{}", exe.version);
            assert_eq!(rvas.len(), functions.len(), "{}", exe.version);
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_island_manager_s_vtable_is_qword_aligned_and_names_two_distinct_functions() {
        for exe in stored() {
            let sites = exe.manifolds();
            assert!(
                sites.island_manager_vtable_rva.is_multiple_of(8),
                "{}",
                exe.version
            );
            assert_ne!(sites.add_manifolds.rva, sites.build_and_process_rva);
            assert!(
                sites.add_manifolds.rva < sites.island_manager_vtable_rva + ADD_MANIFOLDS_SLOT * 8,
                "{}: code lies before .rdata",
                exe.version
            );
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_tree_pair_calls_reach_the_traversal_and_the_leaf_callback_from_inside_the_traversal() {
        for exe in stored() {
            let sites = exe.tree_pairs();
            assert_eq!(
                sites.call_site.call_target(),
                Some(sites.traversal.rva),
                "{}",
                exe.version
            );
            assert_eq!(
                sites.leaf_site.call_target(),
                Some(sites.leaf.rva),
                "{}",
                exe.version
            );
            assert!(
                (sites.traversal.rva..sites.leaf.rva).contains(&sites.leaf_site.rva),
                "{}",
                exe.version
            );
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_init_call_reaches_the_init_whose_store_writes_the_lookup_it_just_loaded() {
        const LEA_RAX: [u8; 3] = [0x48, 0x8d, 0x05];
        for exe in stored() {
            let sites = exe.trigger_contacts();
            assert_eq!(
                sites.init_call.call_target(),
                Some(sites.init.rva),
                "{}",
                exe.version
            );
            let lea_at = sites.store.rva - 7;
            let lea: [u8; 7] = exe.image().read_at(lea_at).expect("the init is mapped");
            assert_eq!(lea[..3], LEA_RAX, "{}: {lea:x?}", exe.version);
            let loaded = (lea_at + 7)
                .wrapping_add_signed(i32::from_le_bytes([lea[3], lea[4], lea[5], lea[6]]));
            assert_eq!(loaded, sites.callback.rva, "{}", exe.version);
            let global = sites
                .store
                .qword_store_target()
                .unwrap_or_else(|| panic!("{}: not a qword store", exe.version));
            assert!(
                global > sites.callback.rva && global.is_multiple_of(8),
                "{}: the global {global:#x} lies in data after the code, aligned",
                exe.version
            );
        }
    }
}
