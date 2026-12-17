//! The optimization features' places: the solver, the hold, the islands' manifolds, the tree pairs and the triggers.

use super::Places;
use crate::game::build::{
    BodyIndexSites, FullModeSites, HoldSites, LevelHoldSites, MOTOR_UPDATE_SLOT, ManifoldSites,
    SET_MOTOR_VELOCITY_SLOT, SenderSites, TreePairSites, TriggerContactSites, TriggerPairSites,
};
use crate::game::bullet::convex::PROCESS_SLOT;
use crate::game::discover::reference::{function, place};
use crate::game::discover::{Missing, SolverPlaces, Why};
use crate::game::image::Image;
use crate::game::rtti::SLOT_SIZE;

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
