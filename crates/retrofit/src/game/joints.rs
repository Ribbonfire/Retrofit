//! The joint motors' command fields and the piston's stored length, read at the offsets the game build's layout
//! gives: the fields each joint's vf27 reads before it wakes its bodies.

use std::ptr;

use super::build::{BearingLayout, PistonLayout};

/// A RotationalJoint's motor command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BearingMotor {
    pub speed: f32,
    /// The impulse's bits, compared exactly.
    pub impulse: [u8; 4],
    /// 0 in velocity mode.
    pub angle_mode: u8,
    pub target: f64,
}

/// A PistonJoint's motor command, the length it stored on the previous tick, and its id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PistonMotor {
    /// The force's bits, compared exactly.
    pub force: [u8; 4],
    pub target: f32,
    pub speed: f32,
    pub length: f32,
    pub id: u32,
}

/// # Safety
/// `joint` is a live RotationalJoint of the build `layout` belongs to, whose vf27 is running.
pub unsafe fn bearing_motor(joint: usize, layout: &BearingLayout) -> BearingMotor {
    // SAFETY: the caller's contract: fields of a live joint, the ones its own vf27 reads.
    unsafe {
        BearingMotor {
            speed: read(joint, layout.speed),
            impulse: read(joint, layout.impulse),
            angle_mode: read(joint, layout.angle_mode),
            target: read(joint, layout.target),
        }
    }
}

/// # Safety
/// `joint` is a live PistonJoint of the build `layout` belongs to, whose vf27 is running.
pub unsafe fn piston_motor(joint: usize, layout: &PistonLayout) -> PistonMotor {
    // SAFETY: the caller's contract: fields of a live joint; the length is the one it wrote on the previous tick.
    unsafe {
        PistonMotor {
            force: read(joint, layout.force),
            target: read(joint, layout.target),
            speed: read(joint, layout.speed),
            length: read(joint, layout.length),
            id: read(joint, layout.id),
        }
    }
}

// # Safety
// `size_of::<T>()` readable bytes at `object + offset`.
unsafe fn read<T: Copy>(object: usize, offset: usize) -> T {
    // SAFETY: the caller's contract; the game does not align every field, so the read is unaligned.
    unsafe { ptr::read_unaligned((object + offset) as *const T) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEARING: BearingLayout = BearingLayout {
        speed: 0xf8,
        impulse: 0xfc,
        angle_mode: 0x100,
        target: 0x108,
    };
    const PISTON: PistonLayout = PistonLayout {
        length: 0x10c,
        force: 0x110,
        target: 0x114,
        speed: 0x118,
        id: 0x20,
    };

    fn put(object: &mut [u8], offset: usize, bytes: &[u8]) {
        object[offset..offset + bytes.len()].copy_from_slice(bytes);
    }

    #[test]
    fn a_bearing_reads_its_four_fields_where_the_layout_says() {
        let mut joint = vec![0u8; 0x120];
        put(&mut joint, 0xf8, &0.125f32.to_le_bytes());
        put(&mut joint, 0xfc, &[1, 2, 3, 4]);
        put(&mut joint, 0x100, &[7]);
        put(&mut joint, 0x108, &(-1.5f64).to_le_bytes());
        // SAFETY: a buffer as long as the layout's last field reaches.
        let motor = unsafe { bearing_motor(joint.as_ptr() as usize, &BEARING) };
        assert_eq!(
            motor,
            BearingMotor {
                speed: 0.125,
                impulse: [1, 2, 3, 4],
                angle_mode: 7,
                target: -1.5
            }
        );
    }

    #[test]
    fn a_piston_reads_its_command_its_stored_length_and_its_id() {
        let mut joint = vec![0u8; 0x120];
        put(&mut joint, 0x10c, &2.5f32.to_le_bytes());
        put(&mut joint, 0x110, &[9, 8, 7, 6]);
        put(&mut joint, 0x114, &3.0f32.to_le_bytes());
        put(&mut joint, 0x118, &0.75f32.to_le_bytes());
        put(&mut joint, 0x20, &0x0102_0304u32.to_le_bytes());
        // SAFETY: as above.
        let motor = unsafe { piston_motor(joint.as_ptr() as usize, &PISTON) };
        assert_eq!(
            motor,
            PistonMotor {
                force: [9, 8, 7, 6],
                target: 3.0,
                speed: 0.75,
                length: 2.5,
                id: 0x0102_0304
            }
        );
    }
}
