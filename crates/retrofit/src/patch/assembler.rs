//! A minimal x86-64 assembler for the stubs in `stub`. It appends bytes in order and fills in forward `jcc rel32`
//! branches once their target is known. A stub is a few hundred bytes, so every displacement fits.

pub const JE_REL32: [u8; 2] = [0x0f, 0x84];
pub const JNE_REL32: [u8; 2] = [0x0f, 0x85];
pub const RET: u8 = 0xc3;
/// Reads the flag `Code::load_rax` points rax at.
pub const CMP_BYTE_AT_RAX_0: [u8; 3] = [0x80, 0x38, 0x00];
/// Sets ZF when the callee of a `Code::call` returned false.
pub const TEST_AL_AL: [u8; 2] = [0x84, 0xc0];
/// Followed by the byte count. This is the only stack allocation the unwind info from `stub::publish` describes.
pub const SUB_RSP_IMM8: [u8; 3] = [0x48, 0x83, 0xec];
/// The home space the Windows x64 convention reserves for every callee. A multiple of 16, so the stack stays aligned
/// in a function body.
pub const HOME_SPACE: u8 = 0x20;
const ADD_RSP_IMM8: [u8; 3] = [0x48, 0x83, 0xc4];
const MOV_RAX_IMM64: [u8; 2] = [0x48, 0xb8];
const CALL_RAX: [u8; 2] = [0xff, 0xd0];
const JMP_RAX: [u8; 2] = [0xff, 0xe0];
/// `jmp qword [rip + 0]`, the target's eight bytes right after it.
const JMP_RIP_QWORD: [u8; 6] = [0xff, 0x25, 0x00, 0x00, 0x00, 0x00];

#[derive(Debug, Default)]
pub struct Code {
    bytes: Vec<u8>,
}

impl Code {
    /// Returns the offset of the next byte.
    pub fn here(&self) -> usize {
        self.bytes.len()
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn load_rax(&mut self, value: usize) {
        self.bytes(&MOV_RAX_IMM64);
        self.bytes(&(value as u64).to_le_bytes());
    }

    /// A call through rax.
    pub fn call(&mut self, target: usize) {
        self.load_rax(target);
        self.bytes(&CALL_RAX);
    }

    /// A jump through rax.
    pub fn jump(&mut self, target: usize) {
        self.load_rax(target);
        self.bytes(&JMP_RAX);
    }

    /// A jump through the qword stored right after it. Leaves rax alone, for targets that read it.
    pub fn jump_keeping_registers(&mut self, target: usize) {
        self.bytes(&JMP_RIP_QWORD);
        self.bytes(&(target as u64).to_le_bytes());
    }

    pub fn lower_stack(&mut self, bytes: u8) {
        self.bytes(&SUB_RSP_IMM8);
        self.bytes(&[bytes]);
    }

    pub fn raise_stack(&mut self, bytes: u8) {
        self.bytes(&ADD_RSP_IMM8);
        self.bytes(&[bytes]);
    }

    /// Emits a forward `jcc rel32` with the two-byte `opcode` and returns the offset of its displacement, for `land`.
    pub fn branch(&mut self, opcode: [u8; 2]) -> usize {
        self.bytes(&opcode);
        let displacement_at = self.bytes.len();
        self.bytes(&[0; 4]);
        displacement_at
    }

    /// Points the forward branch whose displacement is at `displacement_at` to the current offset.
    pub fn land(&mut self, displacement_at: usize) {
        let displacement = (self.bytes.len() - (displacement_at + 4)) as u32;
        self.bytes[displacement_at..displacement_at + 4]
            .copy_from_slice(&displacement.to_le_bytes());
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_lands_on_the_byte_after_the_code_between() {
        let mut code = Code::default();
        code.bytes(&[0x90]);
        let branch = code.branch([0x0f, 0x84]);
        code.bytes(&[0x90, 0x90, 0x90]);
        code.land(branch);
        assert_eq!(code.here(), 10);
        assert_eq!(
            code.finish(),
            [0x90, 0x0f, 0x84, 3, 0, 0, 0, 0x90, 0x90, 0x90]
        );
    }

    #[test]
    fn a_branch_landed_at_once_jumps_nowhere() {
        let mut code = Code::default();
        let branch = code.branch([0x0f, 0x85]);
        code.land(branch);
        assert_eq!(code.finish(), [0x0f, 0x85, 0, 0, 0, 0]);
    }

    #[test]
    fn a_jump_keeping_registers_reads_its_target_from_the_qword_after_it() {
        let mut code = Code::default();
        code.jump_keeping_registers(0x1122_3344_5566_7788);
        assert_eq!(
            code.finish(),
            [
                0xff, 0x25, 0, 0, 0, 0, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11
            ]
        );
    }
}
