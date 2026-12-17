//! Full mode's places in createMLCPFast.

use super::Site;

/// Full mode's sites: the copy it replaces and the formation it skips, inside createMLCPFast.
#[derive(Debug, PartialEq, Eq)]
pub struct FullModeSites {
    /// `btMatrixX<float>::copyLowerToUpperTriangle`, replaced at its entry.
    pub copy_lower_to_upper: Site,
    /// createMLCPFast right after m_A's resize: `lea rsi,[rdi+0x1a0]; movsxd r8,[rdi+0x194]`.
    pub formation: Site,
    /// Where a formed A resumes: the memset's size test, `test r8,r8; je; shl r8,2`.
    pub formation_resume: Site,
    /// Where a skipped A goes: the diagonal blocks' loop, `mov ebx,r13d; test r14d,r14d; jle`. The game's own `jle`
    /// before the formation loop takes this edge for a formation with no rows. From here to the function's return the
    /// code reads rdi, r13 (0 by then), rbp (&m_A; the formation loop restores it), r14d and rsi (the skip setup), and
    /// frame slots 0x48, 0x58, 0x60, 0x68, 0x78, 0x1c0 and 0x1c8, none of which the skipped code writes; every other
    /// register is written before it is read. createMLCPFast's digest covers its whole body, so this holds on any
    /// build discovery accepts.
    pub formation_skip_to: Site,
    /// The game's own load of the infoGlobal pointer homed in its frame, `mov rdx,[rsp+0x1c8]`: the formation thunk
    /// runs it at the site's rsp to hand the decision infoGlobal in rdx.
    pub formation_info_load: Site,
    /// The game's own load of numContactRows (1, or 3 when contacts and friction interleave) from its frame,
    /// `mov r11d,[rsp+0x1c0]`, run the same way: the rows createMLCPFast gave each contact in this very call.
    pub formation_contact_rows_load: Site,
    /// What the game's own code runs right before `formation_skip_to` on its way out of the skipped loop, run by
    /// the thunk for a skipped A: `mov r14d,[rdi+0x2f4]` (the row count) and `lea rsi,[rdi+0x1a0]` (m_A's storage).
    pub formation_skip_setup: [Site; 2],
}

impl FullModeSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 8] {
        [
            ("copyLowerToUpperTriangle entry", &self.copy_lower_to_upper),
            ("formation site", &self.formation),
            ("formation resume", &self.formation_resume),
            ("formation skip-to", &self.formation_skip_to),
            ("formation infoGlobal load", &self.formation_info_load),
            (
                "formation contact rows load",
                &self.formation_contact_rows_load,
            ),
            ("formation row count load", &self.formation_skip_setup[0]),
            ("formation storage address", &self.formation_skip_setup[1]),
        ]
    }
}

#[cfg(test)]
mod tests {

    use crate::game::build::return_rva;
    use crate::game::stored_exe::stored;
    use crate::patch::code::JUMP_LEN;

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn copied_sites_have_bytes_patched_sites_fit_a_jump_and_both_paths_resume_in_place() {
        for exe in stored() {
            let full = exe.full_mode();
            for (name, site) in full.sites() {
                // The two places the paths resume at are addresses only.
                let address_only = [&full.formation_resume, &full.formation_skip_to]
                    .iter()
                    .any(|resume| std::ptr::eq(*resume, site));
                assert_eq!(
                    site.bytes.is_empty(),
                    address_only,
                    "{} {name}",
                    exe.version
                );
            }
            for site in [&full.copy_lower_to_upper, &full.formation] {
                assert!(site.bytes.len() >= JUMP_LEN, "{} {site:?}", exe.version);
            }
            let formation_end = full.formation.rva + full.formation.bytes.len() as u32;
            assert_eq!(
                formation_end, full.formation_resume.rva,
                "{}: the formed path resumes right after the patched bytes",
                exe.version
            );
            assert_eq!(
                return_rva(&full.formation_skip_setup[1]),
                full.formation_skip_to.rva,
                "{}: the skip-to place follows the game's own last setup instruction",
                exe.version
            );
        }
    }

    // An instruction of the one shape the thunk replays: a REX prefix, a one-byte opcode, then ModRM with its SIB and
    // displacement. `reg` includes REX.R.
    #[derive(Clone, Copy, Debug)]
    struct Replayed {
        wide: bool,
        opcode: u8,
        reg: u8,
        mode: u8,
        rm: u8,
        sib: Option<u8>,
    }

    fn decode(mut bytes: &[u8]) -> Vec<Replayed> {
        let mut instructions = Vec::new();
        while let [rex @ 0x40..=0x4f, opcode, modrm, rest @ ..] = bytes {
            let (mode, reg, rm) = (modrm >> 6, (modrm >> 3) & 7, modrm & 7);
            let sib = (mode != 3 && rm == 4).then(|| rest[0]);
            let displacement = match (mode, rm) {
                (0, 5) | (2, _) => 4,
                (1, _) => 1,
                _ => 0,
            };
            instructions.push(Replayed {
                wide: rex & 8 != 0,
                opcode: *opcode,
                reg: reg | ((rex & 4) << 1),
                mode,
                rm,
                sib,
            });
            bytes = &rest[usize::from(sib.is_some()) + displacement..];
        }
        assert!(bytes.is_empty(), "not of the replayed shape: {bytes:x?}");
        instructions
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_replayed_loads_fill_the_registers_the_thunk_passes_and_nothing_replayed_is_rip_relative()
    {
        const MOV_LOAD: u8 = 0x8b;
        const RDX: u8 = 2;
        const R11: u8 = 11;
        // Scale 1, no index, rsp as the base: a slot of the game function's frame, read at the site's rsp.
        const RSP_BASE: Option<u8> = Some(0x24);
        for exe in stored() {
            let full = exe.full_mode();
            let info = decode(&full.formation_info_load.bytes);
            assert!(
                matches!(
                    info[..],
                    [Replayed {
                        wide: true,
                        opcode: MOV_LOAD,
                        reg: RDX,
                        sib: RSP_BASE,
                        ..
                    }]
                ),
                "{}: infoGlobal, all 64 bits into rdx: {info:x?}",
                exe.version
            );
            let rows = decode(&full.formation_contact_rows_load.bytes);
            assert!(
                matches!(
                    rows[..],
                    [Replayed {
                        wide: false,
                        opcode: MOV_LOAD,
                        reg: R11,
                        sib: RSP_BASE,
                        ..
                    }]
                ),
                "{}: numContactRows, 32 bits into r11d: {rows:x?}",
                exe.version
            );
            let replayed = [
                &full.formation.bytes,
                &full.formation_info_load.bytes,
                &full.formation_contact_rows_load.bytes,
                &full.formation_skip_setup[0].bytes,
                &full.formation_skip_setup[1].bytes,
            ];
            for instruction in replayed.into_iter().flat_map(|bytes| decode(bytes)) {
                assert!(
                    !(instruction.mode == 0 && instruction.rm == 5),
                    "{}: RIP-relative, so wrong once moved to the stub: {instruction:x?}",
                    exe.version
                );
            }
        }
    }
}
