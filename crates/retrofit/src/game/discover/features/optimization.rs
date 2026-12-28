//! Finds the places of the optimization part: the solver, the motor hold and every speed-up beside them.

use super::Places;
use crate::game::build::{
    BodyIndexSites, BodyVtable, BuoyancySites, CellSearchSites, FullModeSites, HoldSites,
    IgnoredTouchSites, ImpulseQueueSites, LevelHoldSites, LiftAimSites, LiftPlaceSites,
    LightPlaceSites, MOTOR_UPDATE_SLOT, ManifoldSites, PartCullSites, RowSolveSites,
    SET_MOTOR_VELOCITY_SLOT, SenderSites, SensorKeepSites, TextureMarkSites, ThrusterRaySites,
    TreeInsertSites, TreePairSites, TriggerContactSites, TriggerOnceSites, TriggerPairSites,
    TriggerWalkSites, WeldAimSites,
};
use crate::game::bullet::convex::PROCESS_SLOT;
use crate::game::bullet::row_solver::ITERATIONS_SLOT;
use crate::game::discover::reference::{function, place};
use crate::game::discover::{Missing, SolverPlaces, Why, routes};
use crate::game::image::Image;
use crate::game::rtti::{self, SLOT_SIZE};

/// The slot of `setCollisionShape` in a collision object's vtable.
const SET_SHAPE_SLOT: u32 = 1;

const SENDER_SLOTS_NAME: &str = "RotationalJoint's setMotorVelocity slots";

impl Places<'_> {
    pub(super) fn solver(&self) -> Result<SolverPlaces, Missing> {
        let slot = self.slot(function::SOLVE_MLCP)?;
        Ok(SolverPlaces {
            vtable_rva: slot.vtable,
            slot_rva: slot.rva,
            solve_mlcp_rva: self.rva(place::SOLVE_MLCP)?,
        })
    }

    pub(super) fn full_mode(&self) -> Result<FullModeSites, Missing> {
        Ok(FullModeSites {
            copy_lower_to_upper: self.site(place::COPY_LOWER_TO_UPPER)?,
            formation: self.site(place::FORMATION)?,
            formation_resume: self.site(place::FORMATION_RESUME)?,
            formation_skip_to: self.site(place::FORMATION_SKIP_TO)?,
            formation_info_load: self.site(place::FORMATION_INFO_LOAD)?,
            formation_contact_rows_load: self.site(place::FORMATION_CONTACT_ROWS_LOAD)?,
            formation_skip_setup: [
                self.site(place::FORMATION_SKIP_SETUP_0)?,
                self.site(place::FORMATION_SKIP_SETUP_1)?,
            ],
        })
    }

    pub(super) fn hold(&self) -> Result<HoldSites, Missing> {
        Ok(HoldSites {
            activate: self.site(place::ACTIVATE)?,
            bearing_wake_a: self.call_to(place::BEARING_WAKE_A, function::ACTIVATE)?,
            bearing_wake_b: self.call_to(place::BEARING_WAKE_B, function::ACTIVATE)?,
            piston_wake: self.call_to(place::PISTON_WAKE, function::ACTIVATE)?,
            hinge_angle: self.site(place::HINGE_ANGLE)?,
            tick_counters_rva: self.tick_counters()?,
        })
    }

    pub(super) fn senders(&self) -> Result<SenderSites, Missing> {
        let set_motor_velocity = self.site(place::SET_MOTOR_VELOCITY)?;
        let motor_update_rva = self.rva(place::MOTOR_UPDATE)?;
        let slots = sender_slots(self.image, set_motor_velocity.rva, motor_update_rva);
        // RotationalJoint's own vf39 slot must be among them; if it is not, the scan matched something else.
        let primary = self.accepted(function::BEARING_SET_MOTOR_VELOCITY)?.slot;
        if let Some(primary) = primary.filter(|primary| !slots.contains(&primary.rva)) {
            return Err(Missing {
                what: SENDER_SLOTS_NAME,
                why: Why::Misplaced(primary.rva),
            });
        }
        Ok(SenderSites {
            set_motor_velocity,
            motor_update_rva,
            hold_loop_calls: [
                self.site(place::HOLD_LOOP_CALLS_0)?,
                self.site(place::HOLD_LOOP_CALLS_1)?,
            ],
            slots,
        })
    }

    pub(super) fn manifolds(&self) -> Result<ManifoldSites, Missing> {
        let add_manifolds = self.site(place::ADD_MANIFOLDS)?;
        let island_manager = self.slot(function::BUILD_AND_PROCESS)?;
        Ok(ManifoldSites {
            island_manager_vtable_rva: island_manager.vtable,
            add_manifolds,
            build_and_process_rva: self.rva(place::BUILD_AND_PROCESS)?,
            get_island: self.site(place::GET_ISLAND)?,
            aligned_alloc: self.site(place::ALIGNED_ALLOC)?,
            aligned_free: self.site(place::ALIGNED_FREE)?,
            needs_response: self.site(place::NEEDS_RESPONSE)?,
            num_manifolds: self.site(place::NUM_MANIFOLDS)?,
            manifold_by_index: self.site(place::MANIFOLD_BY_INDEX)?,
            manifold_pointer: self.site(place::MANIFOLD_POINTER)?,
            activate: self.site(place::ACTIVATE)?,
        })
    }

    pub(super) fn tree_pairs(&self) -> Result<TreePairSites, Missing> {
        Ok(TreePairSites {
            traversal: self.site(place::TRAVERSAL)?,
            leaf: self.site(place::LEAF)?,
            call_site: self.site(place::CALL_SITE)?,
            leaf_site: self.site(place::LEAF_SITE)?,
        })
    }

    pub(super) fn trigger_contacts(&self) -> Result<TriggerContactSites, Missing> {
        Ok(TriggerContactSites {
            init: self.site(place::PHYSICS_INIT)?,
            init_call: self.site(place::PHYSICS_INIT_CALL)?,
            store: self.site(place::CONTACT_ADDED_STORE)?,
            callback: self.site(place::CONTACT_ADDED)?,
        })
    }

    pub(super) fn body_index(&self) -> Result<BodyIndexSites, Missing> {
        Ok(BodyIndexSites {
            lookup: self.site(place::BODY_LOOKUP)?,
        })
    }

    pub(super) fn impulse_queue(&self) -> Result<ImpulseQueueSites, Missing> {
        // The turn moves the queues through these two. The lever relies on the fields and the block size they use.
        self.accepted(function::IMPULSE_MOVE)?;
        self.accepted(function::IMPULSE_CLEAR)?;
        Ok(ImpulseQueueSites {
            turn: self.site(place::IMPULSE_TURN)?,
            turn_call: self.call_to(place::IMPULSE_TURN_CALL, function::IMPULSE_TURN)?,
        })
    }

    pub(super) fn trigger_pairs(&self) -> Result<TriggerPairSites, Missing> {
        let table = self.slot(function::CONVEX_MANIFOLDS)?;
        let water = self.slot(function::WATER_TRIGGER_TYPE)?;
        Ok(TriggerPairSites {
            process: self.site(place::CONVEX_PROCESS)?,
            process_slot_rva: table.vtable + PROCESS_SLOT * SLOT_SIZE,
            processed: self.site(place::CONTACT_PROCESSED)?,
            water_trigger_vtable_rva: water.vtable,
        })
    }

    pub(super) fn trigger_walk(&self) -> Result<TriggerWalkSites, Missing> {
        // The lever reads the nodes' links as the tree's insert writes them, and the user pointer that leads to the
        // water's proxy.
        self.accepted(function::TREE_INSERT)?;
        self.accepted(function::CONTACT_PROCESSED)?;
        Ok(TriggerWalkSites {
            walk: self.site(place::COMPOUND_WALK)?,
            walk_call: self.call_to(place::COMPOUND_WALK_CALL, function::COMPOUND_WALK)?,
            leaf: self.site(place::COMPOUND_LEAF)?,
            leaf_call: self.call_to(place::COMPOUND_LEAF_CALL, function::COMPOUND_LEAF)?,
            child_add: self.site(place::COMPOUND_ADD_CHILD)?,
            convex_vtable_rva: self.slot(function::CONVEX_MANIFOLDS)?.vtable,
            water_trigger_vtable_rva: self.slot(function::WATER_TRIGGER_TYPE)?.vtable,
        })
    }

    pub(super) fn trigger_once(&self) -> Result<TriggerOnceSites, Missing> {
        // The lever reads the user pointer that leads to the water's proxy, a shape's type, and the water's shape and
        // bounds.
        self.accepted(function::CONTACT_PROCESSED)?;
        self.accepted(function::CONVEX_PROCESS)?;
        self.accepted(function::WATER_LOOP)?;
        let table = self.slot(function::COMPOUND_MANIFOLDS)?;
        Ok(TriggerOnceSites {
            process: self.site(place::COMPOUND_PROCESS)?,
            process_slot_rva: table.vtable + PROCESS_SLOT * SLOT_SIZE,
            manifolds: self.site(place::COMPOUND_MANIFOLDS)?,
            manifolds_slot_rva: table.rva,
            look: self.site(place::TRIGGER_LOOK)?,
            find_water_rva: self.accepted(function::WATER_FIND)?.root,
            triggers_read: self.pointer_read(place::TRIGGERS_READ, "the triggers")?,
            convex_vtable_rva: self.slot(function::CONVEX_MANIFOLDS)?.vtable,
            water_trigger_vtable_rva: self.slot(function::WATER_TRIGGER_TYPE)?.vtable,
        })
    }

    pub(super) fn part_cull(&self) -> Result<PartCullSites, Missing> {
        // The functions the tasks jump to. The lever repeats what their bodies do.
        self.accepted(function::CULL_WIDE_PARTS)?;
        self.accepted(function::CULL_NARROW_PARTS)?;
        Ok(PartCullSites {
            tasks_call: self.site(place::CULL_TASKS_CALL)?,
            wide_load: self.site(place::CULL_WIDE_LOAD)?,
            wide: self.site(place::CULL_WIDE)?,
            narrow_load: self.site(place::CULL_NARROW_LOAD)?,
            narrow: self.site(place::CULL_NARROW)?,
        })
    }

    pub(super) fn row_solve(&self) -> Result<RowSolveSites, Missing> {
        // The lever repeats a single iteration and reads the rows the setup writes.
        self.accepted(function::ROW_SETUP)?;
        let iteration = self.slot(function::ROW_ITERATION)?;
        Ok(RowSolveSites {
            slot_rva: iteration.vtable + ITERATIONS_SLOT as u32 * SLOT_SIZE,
            iterations: self.site(place::ROW_ITERATIONS)?,
            both_limits: self.site(place::ROW_BOTH_LIMITS)?,
            lower_limit: self.site(place::ROW_LOWER_LIMIT)?,
        })
    }

    pub(super) fn buoyancy(&self) -> Result<BuoyancySites, Missing> {
        let function_at = |function| self.accepted(function).map(|accepted| accepted.root);
        Ok(BuoyancySites {
            water_call: self.call_to(place::WATER_LOOP_CALL, function::WATER_LOOP)?,
            water: self.site(place::WATER_LOOP)?,
            find_water_rva: function_at(function::WATER_FIND)?,
            find_body_rva: function_at(function::BODY_FIND)?,
            find_rigid_call: self.call_to(place::RIGID_FIND_CALL, function::RIGID_FIND)?,
            find_rigid_rva: function_at(function::RIGID_FIND)?,
            find_world_rva: function_at(function::WORLD_FIND)?,
            transform: self.site(place::BODY_TRANSFORM)?,
            place: self.site(place::PART_PLACE)?,
            rotation: self.site(place::MATRIX_ROTATION)?,
            force_rva: function_at(function::WATER_FORCE)?,
            flags_call: self.call_to(place::PART_FLAGS_CALL, function::PART_FLAGS)?,
            flags_rva: function_at(function::PART_FLAGS)?,
            queue_call: self.call_to(place::IMPULSE_PUSH_CALL, function::IMPULSE_PUSH)?,
            queue_rva: function_at(function::IMPULSE_PUSH)?,
            densities_read: self.pointer_read(place::DENSITIES_READ, "the parts' densities")?,
            worlds_read: self.pointer_read(place::WORLDS_READ, "the worlds")?,
            listener_read: self.pointer_read(
                place::FLAGS_LISTENER_READ,
                "the listener of the parts' flags",
            )?,
        })
    }

    pub(super) fn tree_insert(&self) -> Result<TreeInsertSites, Missing> {
        Ok(TreeInsertSites {
            insert_leaf_call: self
                .call_to(place::TREE_INSERT_LEAF_CALL, function::TREE_INSERT_LEAF)?,
            insert_leaf: self.site(place::TREE_INSERT_LEAF)?,
        })
    }

    pub(super) fn sensor_keep(&self) -> Result<SensorKeepSites, Missing> {
        // They number a proxy, count a compound's parts, and write a sensor's hit.
        self.accepted(function::PROXY_CREATE)?;
        self.accepted(function::COMPOUND_ADD_CHILD)?;
        self.accepted(function::SENSOR_HIT)?;
        let set_shape_rva = self.accepted(function::SHAPE_SET)?.root;
        let rigid = self.slot(function::SHAPE_SET)?;
        let object_vtable_lea = self.site(place::OBJECT_VTABLE_LEA)?;
        Ok(SensorKeepSites {
            sweep_call: self.call_to(place::SENSOR_SWEEP_CALL, function::SENSOR_SWEEP)?,
            sweep: self.site(place::SENSOR_SWEEP)?,
            step: self.site(place::SWEEP_STEP)?,
            rigid_made: self.site(place::RIGID_MADE)?,
            bodies: [
                BodyVtable {
                    rva: rigid.vtable,
                    set_shape_slot_rva: rigid.rva,
                },
                self.object_vtable(object_vtable_lea.rva, set_shape_rva)?,
            ],
            object_vtable_lea,
            set_shape_rva,
        })
    }

    pub(super) fn lift_aim(&self) -> Result<LiftAimSites, Missing> {
        // A shape's flags are read through these.
        self.accepted(function::SHAPE_ARGUMENT)?;
        self.accepted(function::SHAPE_BODY)?;
        self.accepted(function::KIND_FLAG)?;
        Ok(LiftAimSites {
            body_argument_call: self.call_to(place::BODY_ARGUMENT_CALL, function::BODY_ARGUMENT)?,
            body_argument: self.site(place::BODY_ARGUMENT)?,
            liftable: self.site(place::LIFTABLE)?,
            shape_flags: self.site(place::SHAPE_FLAGS)?,
        })
    }

    pub(super) fn lift_place(&self) -> Result<LiftPlaceSites, Missing> {
        self.accepted(function::BODIES_FREED)?;
        // A shape's flags are read through these.
        self.accepted(function::SHAPE_BODY)?;
        self.accepted(function::KIND_FLAG)?;
        Ok(LiftPlaceSites {
            held_call: self.call_to(place::LIFT_PLACE_ASKED, function::LIFT_PLACE)?,
            held: self.site(place::LIFT_PLACE)?,
            collect_call: self.call_to(place::CREATION_BODIES_CALL, function::CREATION_BODIES)?,
            collect: self.site(place::CREATION_BODIES)?,
            box_turned: self.site(place::BOX_TURNED)?,
            boxes_meet_call: self.site(place::BOXES_MEET_CALL)?,
            shape_flags: self.site(place::SHAPE_FLAGS)?,
        })
    }

    pub(super) fn ignored_touch(&self) -> Result<IgnoredTouchSites, Missing> {
        Ok(IgnoredTouchSites {
            pair_call: self.call_to(place::CONTACT_PAIR_CALL, function::CONTACT_PAIR)?,
            pair: self.site(place::CONTACT_PAIR)?,
            callback_vtable_rva: self.slot(function::ANY_CONTACT)?.vtable,
        })
    }

    pub(super) fn cell_search(&self) -> Result<CellSearchSites, Missing> {
        Ok(CellSearchSites {
            add_call: self.call_to(place::CELL_ADD_CALL, function::CELL_ADD)?,
            add: self.site(place::CELL_ADD)?,
            hash: self.site(place::CELL_HASH)?,
            find: self.site(place::CELL_FIND)?,
            push: self.site(place::CELL_PUSH)?,
            mark: self.site(place::CELL_MARK)?,
        })
    }

    pub(super) fn thruster_ray(&self) -> Result<ThrusterRaySites, Missing> {
        Ok(ThrusterRaySites {
            step_slot_rva: self.slot(function::THRUSTER_STEP)?.rva,
            step_rva: self.accepted(function::THRUSTER_STEP)?.root,
            ray_call: self.call_to(place::THRUSTER_RAY_CALL, function::PHYSICS_RAY)?,
            ray: self.site(place::PHYSICS_RAY)?,
            plays: self.site(place::EFFECT_PLAYS)?,
        })
    }

    pub(super) fn texture_mark(&self) -> Result<TextureMarkSites, Missing> {
        self.accepted(function::MESH_MARK)?;
        Ok(TextureMarkSites {
            lists_call: self.site(place::LISTS_CALL)?,
            list_call: self.call_to(place::LIST_CALL, function::LIST_PARTS)?,
            list: self.site(place::LIST_PARTS)?,
            first_call: self.call_to(place::RESERVE_MARK_CALL, function::LEVEL_MARK)?,
            last_call: self.call_to(place::SHOWN_MARK_CALL, function::LEVEL_MARK)?,
            mark: self.site(place::LEVEL_MARK)?,
        })
    }

    pub(super) fn light_place(&self) -> Result<LightPlaceSites, Missing> {
        for function in [
            function::PART_BODY,
            function::PART_IN_BODY,
            function::EFFECT_POINT,
            function::EFFECT_TURN,
        ] {
            self.accepted(function)?;
        }
        Ok(LightPlaceSites {
            first_walk_call: self.call_to(place::FIRST_WALK_CALL, function::CONTROLLER_WALK)?,
            last_walk_call: self.call_to(place::LAST_WALK_CALL, function::CONTROLLER_WALK)?,
            walk: self.site(place::CONTROLLER_WALK)?,
            lamp_slot_rva: self.slot(function::LAMP_STEP)?.rva,
            headlight_slot_rva: self.slot(function::HEADLIGHT_STEP)?.rva,
            lamp_rva: self.accepted(function::LAMP_STEP)?.root,
            body_place: self.site(place::BODY_PLACE)?,
            drawn: self.site(place::EFFECT_DRAWN)?,
        })
    }

    pub(super) fn weld_aim(&self) -> Result<WeldAimSites, Missing> {
        // A shape's flags are read through these.
        self.accepted(function::SHAPE_BODY)?;
        self.accepted(function::KIND_FLAG)?;
        Ok(WeldAimSites {
            flags_call: self.call_to(place::WELD_FLAGS_CALL, function::SHAPE_FLAGS)?,
            shape_flags: self.site(place::SHAPE_FLAGS)?,
        })
    }

    // The vtable that a plain collision object's constructor loads at `lea`. The exe has no class name for it; it is
    // recognized by its slot 1, which holds the same `setCollisionShape` as the rigid body's.
    fn object_vtable(&self, lea: u32, set_shape_rva: u32) -> Result<BodyVtable, Missing> {
        let missing = |why| Missing {
            what: "btCollisionObject's vtable",
            why,
        };
        let rva = routes::lea(self.image, lea).map_err(missing)?;
        let slot = rtti::slot_rva(rva, SET_SHAPE_SLOT).ok_or(missing(Why::Misplaced(rva)))?;
        let held: u64 = self
            .image
            .read_at(slot)
            .ok_or(missing(Why::Unreadable(slot)))?;
        match self.image.rva_of(held) {
            Some(function) if function == set_shape_rva => Ok(BodyVtable {
                rva,
                set_shape_slot_rva: slot,
            }),
            Some(_) => Err(missing(Why::Misplaced(rva))),
            None => Err(missing(Why::SlotHolds(held))),
        }
    }

    pub(super) fn level_hold(&self) -> Result<LevelHoldSites, Missing> {
        Ok(LevelHoldSites {
            world_read: self.site(place::WORLD_LEVEL_READ)?,
            world_drop: self.site(place::WORLD_DROP)?,
            world_skip: self.site(place::WORLD_SKIP)?,
            setting_check: self.site(place::SETTING_CHECK)?,
            setting_drop: self.site(place::SETTING_DROP)?,
            setting_skip: self.site(place::SETTING_SKIP)?,
        })
    }
}

/// Every .rdata qword holding vf39 whose neighbour, inside .rdata too, holds vf27 where RotationalJoint's vtable has
/// it: the slots of every class that keeps RotationalJoint's setMotorVelocity.
pub fn sender_slots(image: &Image, vf39_rva: u32, vf27_rva: u32) -> Vec<u32> {
    let Some(rdata) = image.section(".rdata") else {
        return Vec::new();
    };
    let base = image.base() as u64;
    let (vf39, vf27) = (base + u64::from(vf39_rva), base + u64::from(vf27_rva));
    let gap = (SET_MOTOR_VELOCITY_SLOT - MOTOR_UPDATE_SLOT) * SLOT_SIZE;
    let neighbour_holds_vf27 = |slot: u32| {
        slot.checked_sub(gap)
            .filter(|&at| at >= rdata.rva)
            .and_then(|at| image.read_at::<u64>(at))
            == Some(vf27)
    };
    image
        .scan::<u64>(rdata, SLOT_SIZE as usize)
        .filter(|&(slot, value)| value == vf39 && neighbour_holds_vf27(slot))
        .map(|(slot, _)| slot)
        .collect()
}
