//! The motor hold's places: `btCollisionObject::activate`, the joint motors' calls to it, what the hold's rule reads,
//! and what the sender recorder needs. The slot numbers and field offsets below are the reference build's. They hold
//! on any build discovery accepts, because the digests it checks cover the instructions that encode them.

use super::Site;

/// RotationalJoint's vtable slots for vf39 (setMotorVelocity) and vf27 (its motor update). A qword holding vf39 is a
/// RotationalJoint slot only if the qword `SET_MOTOR_VELOCITY_SLOT - MOTOR_UPDATE_SLOT` slots before it holds vf27.
pub const SET_MOTOR_VELOCITY_SLOT: u32 = 39;
pub const MOTOR_UPDATE_SLOT: u32 = 27;
const _: () = assert!(MOTOR_UPDATE_SLOT < SET_MOTOR_VELOCITY_SLOT);

/// Where a RotationalJoint keeps the motor command its vf27 reads.
pub const BEARING: BearingLayout = BearingLayout {
    speed: 0xf8,
    impulse: 0xfc,
    angle_mode: 0x100,
    target: 0x108,
};

/// Where a PistonJoint keeps the motor command its vf27 reads, the length it stored on the previous tick, and the id
/// its vf27 looks up its physics proxy by.
pub const PISTON: PistonLayout = PistonLayout {
    length: 0x10c,
    force: 0x110,
    target: 0x114,
    speed: 0x118,
    id: 0x20,
};

#[derive(Debug, PartialEq, Eq)]
pub struct HoldSites {
    /// `btCollisionObject::activate(this, forceActivation)`, a leaf function with no unwind data. Its entry jumps to
    /// the hold's stub, which runs a copy of these bytes for every call it does not drop. The copy is safe to run
    /// elsewhere because the bytes only touch rcx's fields and only jump within themselves.
    pub activate: Site,
    /// RotationalJoint::vf27's `call activate` that wakes rbA, with rdi = the joint and rbx = its btHingeConstraint.
    pub bearing_wake_a: Site,
    /// The same function's call that wakes rbB right after, with the same registers. It follows rbA's decision.
    pub bearing_wake_b: Site,
    /// PistonJoint::vf27's `call activate` that wakes rbB, with rbx = the joint.
    pub piston_wake: Site,
    /// `btHingeConstraint::getHingeAngle(this) -> f32`, a bearing's angle.
    pub hinge_angle: Site,
    /// The game's tick counters in .data. The tick is [+0] - [+8] + [+0x14] + 1, as u32s.
    pub tick_counters_rva: u32,
}

/// What the sender recorder needs. Without it, bearings are judged by rule v1's test.
#[derive(Debug, PartialEq, Eq)]
pub struct SenderSites {
    /// The prologue of RotationalJoint::vf39 (setMotorVelocity), the function in the vtable slots the recorder takes
    /// over.
    pub set_motor_velocity: Site,
    /// RotationalJoint::vf27, found `SET_MOTOR_VELOCITY_SLOT - MOTOR_UPDATE_SLOT` slots before a vf39 slot.
    pub motor_update_rva: u32,
    /// The vf39 calls in the game's two native hold loops, SequenceController::vf39 (Controller parts) and the seats'
    /// steering under ScriptController::vf39. Both send speed = (setpoint - angle) * 40 every tick.
    pub hold_loop_calls: [Site; 2],
    /// Every .rdata qword holding vf39 whose neighbour `SET_MOTOR_VELOCITY_SLOT - MOTOR_UPDATE_SLOT` slots before
    /// holds vf27: RotationalJoint's own slot and those of the classes that inherit its vf39. The recorder takes over
    /// each one.
    pub slots: Vec<u32>,
}

/// Where a RotationalJoint keeps the motor command its vf27 reads.
#[derive(Debug, PartialEq, Eq)]
pub struct BearingLayout {
    /// f32.
    pub speed: usize,
    /// f32, compared bit for bit.
    pub impulse: usize,
    /// u8: 0 for velocity mode.
    pub angle_mode: usize,
    /// f64.
    pub target: usize,
}

/// Where a PistonJoint keeps what the hold reads of it.
#[derive(Debug, PartialEq, Eq)]
pub struct PistonLayout {
    /// f32.
    pub length: usize,
    /// f32, compared bit for bit.
    pub force: usize,
    /// f32.
    pub target: usize,
    /// f32.
    pub speed: usize,
    /// u32: the net object's id, assigned by its constructor from the game's UniqueIdProvider, a monotonic counter.
    pub id: usize,
}

impl HoldSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 5] {
        [
            ("activate entry", &self.activate),
            ("bearing wake rbA", &self.bearing_wake_a),
            ("bearing wake rbB", &self.bearing_wake_b),
            ("piston wake", &self.piston_wake),
            ("getHingeAngle", &self.hinge_angle),
        ]
    }
}

impl SenderSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 3] {
        [
            ("setMotorVelocity prologue", &self.set_motor_velocity),
            ("Controller hold loop call", &self.hold_loop_calls[0]),
            ("seat steering hold loop call", &self.hold_loop_calls[1]),
        ]
    }
}

/// Where a call at `site` returns to: right after its bytes.
pub fn return_rva(site: &Site) -> u32 {
    site.rva + site.bytes.len() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;
    use crate::patch::code::JUMP_LEN;

    const RET: u8 = 0xc3;

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_three_wakes_call_activate_and_return_to_distinct_places() {
        for exe in stored() {
            let hold = exe.hold();
            let wakes = [
                &hold.bearing_wake_a,
                &hold.bearing_wake_b,
                &hold.piston_wake,
            ];
            for wake in wakes {
                assert_eq!(
                    wake.call_target(),
                    Some(hold.activate.rva),
                    "{} {wake:x?}",
                    exe.version
                );
            }
            let mut returns = wakes.map(return_rva);
            returns.sort_unstable();
            assert!(
                returns.windows(2).all(|pair| pair[0] != pair[1]),
                "{}",
                exe.version
            );
        }
    }

    // One instruction of activate, decoded just far enough to see what it touches.
    #[derive(Debug)]
    enum Reach {
        Nothing,
        Rcx,
        Jump(i8),
        Return,
    }

    // activate's instructions as (length, what it touches). Only rcx-relative memory, short jumps and `ret` occur.
    fn decode_activate(bytes: &[u8]) -> Vec<(usize, Reach)> {
        let mut decoded = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let modrm = bytes.get(at + 1).copied().unwrap_or_default();
            // mod 10 rm 001: [rcx + disp32].
            let rcx_disp32 = modrm & 0xc7 == 0x81;
            let (len, reach) = match bytes[at] {
                0x84 if modrm >> 6 == 3 => (2, Reach::Nothing),
                0x75 | 0x76 => (2, Reach::Jump(bytes[at + 1] as i8)),
                0xf6 if rcx_disp32 => (7, Reach::Rcx),
                0x8b if rcx_disp32 => (6, Reach::Rcx),
                0x83 if modrm >> 6 == 3 => (3, Reach::Nothing),
                0xc7 if rcx_disp32 => (10, Reach::Rcx),
                RET => (1, Reach::Return),
                other => panic!("byte {at}: {other:#x} is not a shape activate is made of"),
            };
            decoded.push((len, reach));
            at += len;
        }
        assert_eq!(at, bytes.len(), "the last instruction runs past the bytes");
        decoded
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn activate_fits_the_jump_reaches_only_rcx_and_jumps_only_inside_itself() {
        for exe in stored() {
            let bytes = &exe.hold().activate.bytes;
            assert!(bytes.len() >= JUMP_LEN, "{}", exe.version);
            let decoded = decode_activate(bytes);
            let mut at = 0;
            for (len, reach) in &decoded {
                if let Reach::Jump(displacement) = reach {
                    let target = (at + len).checked_add_signed(isize::from(*displacement));
                    assert!(
                        target.is_some_and(|target| target < bytes.len()),
                        "{}: the jump at {at} leaves the copy",
                        exe.version
                    );
                }
                at += len;
            }
            assert!(
                matches!(decoded.last(), Some((_, Reach::Return))),
                "{}: ends with ret",
                exe.version
            );
        }
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_hold_loops_call_the_set_motor_velocity_slot() {
        for exe in stored() {
            for call in &exe.senders().hold_loop_calls {
                // call qword ptr [reg + disp32]: FF, ModRM mod 10 reg 010.
                let [0xff, modrm, a, b, c, d] = call.bytes[..] else {
                    panic!("{}: not an indirect call: {call:x?}", exe.version);
                };
                assert_eq!(modrm & 0xf8, 0x90, "{} {call:x?}", exe.version);
                assert_eq!(
                    u32::from_le_bytes([a, b, c, d]),
                    SET_MOTOR_VELOCITY_SLOT * 8,
                    "{}: the slot the loop calls",
                    exe.version
                );
            }
        }
    }

    #[test]
    fn every_hold_and_sender_site_has_its_own_name() {
        let site = |rva| Site {
            rva,
            bytes: Vec::new(),
        };
        let hold = HoldSites {
            activate: site(1),
            bearing_wake_a: site(2),
            bearing_wake_b: site(3),
            piston_wake: site(4),
            hinge_angle: site(5),
            tick_counters_rva: 6,
        };
        let senders = SenderSites {
            set_motor_velocity: site(7),
            motor_update_rva: 8,
            hold_loop_calls: [site(9), site(10)],
            slots: Vec::new(),
        };
        let mut names: Vec<_> = hold
            .sites()
            .into_iter()
            .chain(senders.sites())
            .map(|(name, _)| name)
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
