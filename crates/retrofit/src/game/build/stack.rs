//! The places of the speed-ups beside the solver, one struct per lever: the functions it calls or replaces, and the
//! calls, vtable slots and address loads it takes over. Discovery finds them.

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

/// The turn of a world's impulse queues, once a tick. The digests of the turn, of the deque move it calls and of the
/// clearing below that pin the queues' offsets, their fields and their blocks of 128 bytes per impulse.
#[derive(Debug, PartialEq, Eq)]
pub struct ImpulseQueueSites {
    /// The turn, whose only argument is the world's physics. Never patched: the lever calls it.
    pub turn: Site,
    /// The turn's only call, in the update that runs it for every world. Retargeted to the lever.
    pub turn_call: Site,
}

/// The compound's walk over its children against another body's box, and the leaf function it calls for each child it
/// reaches. The digests of the surrounding compound algorithm, of addChildShape and of the tree's insert pin the layout
/// the lever reads: the pairs, the children and their leaves, and the nodes' links.
#[derive(Debug, PartialEq, Eq)]
pub struct TriggerWalkSites {
    /// The walk's entry. Never patched: the lever calls it for every walk it does not take over.
    pub walk: Site,
    /// The walk's only call, in the compound algorithm. Retargeted to the lever.
    pub walk_call: Site,
    /// The leaf function's entry. Never patched: the lever calls it for each part it does not skip.
    pub leaf: Site,
    /// The walk's only call of the leaf function. Check mode retargets it to a recorder.
    pub leaf_call: Site,
    /// addChildShape, which gives each child its leaf in the tree. Never patched.
    pub child_add: Site,
    /// The convex-convex algorithm's vtable, by which the lever recognizes an algorithm whose point `trigger_pairs`
    /// keeps.
    pub convex_vtable_rva: u32,
    /// WaterAreaTriggerProxy's vtable, as in `TriggerPairSites`.
    pub water_trigger_vtable_rva: u32,
}

/// The compound algorithm's vtable slots used for a creation's pair with the water. The digests of processCollision and
/// of the game's read of each trigger's contents pin what the lever reads: which of the two bodies is the creation, its
/// parts and their algorithms, the water's own list of pairs, and what that read needs from a contact point. Only the
/// slots are written.
#[derive(Debug, PartialEq, Eq)]
pub struct TriggerOnceSites {
    pub process: Site,
    pub process_slot_rva: u32,
    /// getAllContactManifolds. Check mode hooks its slot too.
    pub manifolds: Site,
    pub manifolds_slot_rva: u32,
    /// The function that reads what each trigger holds, the only one that uses a trigger's own list of pairs. Never
    /// patched.
    pub look: Site,
    /// The lookup of a water by its number, and the read of the pointer to the trigger manager the lookup takes.
    pub find_water_rva: u32,
    pub triggers_read: Site,
    /// As in `TriggerWalkSites`: tells the class of a part's algorithm.
    pub convex_vtable_rva: u32,
    /// WaterAreaTriggerProxy's vtable, as in `TriggerPairSites`.
    pub water_trigger_vtable_rva: u32,
}

/// The cull of a creation's parts for a view: the task function for each of the two kinds of group, and the `lea` that
/// loads its address when the task is made. Each task function jumps to the one that does the work, whose digest pins
/// the layout the lever reads and the test it repeats.
#[derive(Debug, PartialEq, Eq)]
pub struct PartCullSites {
    /// The call of the function that makes the tasks, in the cull of a view. Never patched: it identifies that
    /// function, because another class has one with the same code.
    pub tasks_call: Site,
    /// `lea rax, [wide]`. Retargeted to the lever.
    pub wide_load: Site,
    /// The task's function. Never patched: the lever calls it when it is off or in check mode.
    pub wide: Site,
    /// The same two for the narrow groups.
    pub narrow_load: Site,
    pub narrow: Site,
}

/// The game's loop over the parts of the creations in one water, the functions it calls per creation and per part, and
/// the instances it reads. Their digests pin what the lever reads and the order of the arithmetic it repeats. The calls
/// are retargeted to the lever; the functions are never patched.
#[derive(Debug, PartialEq, Eq)]
pub struct BuoyancySites {
    /// The loop, and its call in the tick.
    pub water_call: Site,
    pub water: Site,
    /// The lookup of a water by its number.
    pub find_water_rva: u32,
    /// The lookups of the creation's body and of its rigid body. The loop skips a creation that has no rigid body.
    pub find_body_rva: u32,
    pub find_rigid_call: Site,
    pub find_rigid_rva: u32,
    pub find_world_rva: u32,
    /// Returns the transform of a part's body.
    pub transform: Site,
    /// Returns a part's place in its body.
    pub place: Site,
    /// Converts a part's matrix to a rotation.
    pub rotation: Site,
    /// Computes the push on a part.
    pub force_rva: u32,
    /// Updates a part's flags once it is in water.
    pub flags_call: Site,
    pub flags_rva: u32,
    /// Pushes an impulse into the queue.
    pub queue_call: Site,
    pub queue_rva: u32,
    /// The reads of the pointers to the parts' densities by kind, to the worlds, and to the listener told of flag
    /// changes.
    pub densities_read: Site,
    pub worlds_read: Site,
    pub listener_read: Site,
}

/// insertleaf and its call in btDbvt::insert. The digest of insertleaf pins the walk and the arithmetic that steers it.
/// The call is retargeted to the lever; the function is never patched.
#[derive(Debug, PartialEq, Eq)]
pub struct TreeInsertSites {
    pub insert_leaf_call: Site,
    pub insert_leaf: Site,
}

/// The call by which the script function `getShapes` finds its body argument, the function called, the script function
/// `liftable`, and the read of a shape's flags. Their digests pin that `liftable` depends only on the body and the kind
/// of part. The call is retargeted to the lever; the functions are never patched.
#[derive(Debug, PartialEq, Eq)]
pub struct LiftAimSites {
    pub body_argument_call: Site,
    pub body_argument: Site,
    pub liftable: Site,
    pub shape_flags: Site,
}

/// The test of whether the lift still holds a body's creation, the function that collects the creation's bodies, and
/// the call of each; the function that rotates a box, the call of the box overlap test, and the read of a shape's
/// flags. Their digests, and that of the function that frees the bodies, pin the answer and the layout of the set. The
/// first two calls are retargeted to the lever. The functions are never patched, and the lever tries out the overlap
/// test before its first use.
#[derive(Debug, PartialEq, Eq)]
pub struct LiftPlaceSites {
    pub held_call: Site,
    pub held: Site,
    pub collect_call: Site,
    pub collect: Site,
    pub box_turned: Site,
    pub boxes_meet_call: Site,
    pub shape_flags: Site,
}

/// The call that computes the contacts of one pair for a query whether an object touches anything, and the function it
/// calls. The digests of the callback that takes the contacts and of the caller pin the fields the lever reads.
#[derive(Debug, PartialEq, Eq)]
pub struct IgnoredTouchSites {
    pub pair_call: Site,
    pub pair: Site,
    pub callback_vtable_rva: u32,
}

/// The call that enters a shape into each ground square it overlaps, the function that enters it into one, and that
/// function's callees: the hash of a square, the search for it, the append to its list, and the mark that the square
/// changed. The digests pin the list's fields. The call is retargeted to the lever; the functions are never patched.
#[derive(Debug, PartialEq, Eq)]
pub struct CellSearchSites {
    pub add_call: Site,
    pub add: Site,
    pub hash: Site,
    pub find: Site,
    pub push: Site,
    pub mark: Site,
}

/// A thruster's step with its vtable slot, the step's call of the ray along the flame, the ray function, and the test
/// whether an effect plays. The digests of the step and of that test pin the fields of the two effects.
#[derive(Debug, PartialEq, Eq)]
pub struct ThrusterRaySites {
    pub step_slot_rva: u32,
    pub step_rva: u32,
    pub ray_call: Site,
    pub ray: Site,
    pub plays: Site,
}

/// The function that lists the parts in sight with its call, and the function that marks a level of detail as used with
/// its two calls. Its digest and that of the function that marks a mesh pin the marks. `lists_call` is never patched;
/// discovery only uses it to reach the others.
#[derive(Debug, PartialEq, Eq)]
pub struct TextureMarkSites {
    pub lists_call: Site,
    pub list_call: Site,
    pub list: Site,
    pub first_call: Site,
    pub last_call: Site,
    pub mark: Site,
}

/// The walk over a world's controllers with its two calls, a lamp's step with its slots in the two vtables that hold
/// it, and the read of a body's place. The digests pin the fields read, and that the drawing code uses an effect's
/// place counter only as a version number. `drawn`, where the drawing code reads that place, is never patched.
#[derive(Debug, PartialEq, Eq)]
pub struct LightPlaceSites {
    pub first_walk_call: Site,
    pub last_walk_call: Site,
    pub walk: Site,
    pub lamp_slot_rva: u32,
    pub headlight_slot_rva: u32,
    pub lamp_rva: u32,
    pub body_place: Site,
    pub drawn: Site,
}

/// The weld tool's call that reads the flags of each part of the creation it points at, and the function it calls.
#[derive(Debug, PartialEq, Eq)]
pub struct WeldAimSites {
    pub flags_call: Site,
    pub shape_flags: Site,
}

/// A body's vtable and its slot for `setCollisionShape`.
#[derive(Debug, PartialEq, Eq)]
pub struct BodyVtable {
    pub rva: u32,
    pub set_shape_slot_rva: u32,
}

/// A sensor's call of the world's sweep, the sweep, and the sweep's step for one object. Their digests, and those of
/// the functions that number a proxy and take a sensor's hit, pin what the lever compares and keeps. The call and the
/// vtable slots that assign a body its shape are taken over by the lever; the functions are never patched.
#[derive(Debug, PartialEq, Eq)]
pub struct SensorKeepSites {
    pub sweep_call: Site,
    pub sweep: Site,
    pub step: Site,
    /// The constructor of a rigid body, and the `lea` that loads the vtable in the constructor it calls, that of a
    /// plain collision object.
    pub rigid_made: Site,
    pub object_vtable_lea: Site,
    /// The two classes of body in a world: `btRigidBody`, and plain `btCollisionObject` for what never moves.
    pub bodies: [BodyVtable; 2],
    /// `setCollisionShape`, the same function in both classes.
    pub set_shape_rva: u32,
}

/// The solver that goes through an island's joints and contacts row by row: the vtable slot of its iterations function,
/// that function, and the two functions that solve a row. The digests of the setup and of the single iteration pin what
/// the lever reads. Only the slot is written.
#[derive(Debug, PartialEq, Eq)]
pub struct RowSolveSites {
    pub slot_rva: u32,
    pub iterations: Site,
    /// The function for a row with two limits, and the one for a row with only the lower limit.
    pub both_limits: Site,
    pub lower_limit: Site,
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
