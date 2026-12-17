//! The game functions Retrofit builds its own On/Off option rows with.

use super::Site;
use super::page::{CallbackOffsets, member_offset};

/// The functions of the game's On/Off row (`OptionsItemOnOff`, the class of Display's "Bright Color Profile" and
/// "Vertical Sync"), used beside the page's own functions (`PageRowSites`).
#[derive(Debug, PartialEq, Eq)]
pub struct OnOffRowSites {
    /// `mov ecx, size` before an On/Off factory's allocation: the row's size.
    pub row_size: Site,
    /// `constructor(row, slot, &label, &key)`: OptionsItemOnOff's.
    pub constructor: Site,
    /// In the constructor, `lea rax, [rsi + storage]`, then `mov [rax + impl], r12`: the row's
    /// `std::function<void(std::string, bool)>`, whose impl pointer the click handler calls when it is set.
    pub callback_storage: Site,
    pub callback_pointer: Site,
    /// `maker(&shared_ptr, row)`: the On/Off row's shared pointer, its deleter the row's virtual destructor.
    pub maker: Site,
    /// OptionsItemOnOff's vf1 (refresh), which reads the store by key, and its tail, the look setter
    /// `set_look(row, on)`.
    pub refresh: Site,
    pub set_look: Site,
    /// OptionsItemOnOff's vtable: slot 0 the virtual destructor, slot 1 refresh.
    pub on_off_vtable_rva: u32,
}

// The instruction shapes the offsets are read from.
const MOV_ECX_IMM32: u8 = 0xb9;
const LEA_RAX_RSI_DISP8: [u8; 3] = [0x48, 0x8d, 0x46];
const MOV_RAX_DISP8_R12: [u8; 3] = [0x4c, 0x89, 0x60];

impl OnOffRowSites {
    pub fn row_size(&self) -> Option<usize> {
        let [MOV_ECX_IMM32, s0, s1, s2, s3] = self.row_size.bytes[..] else {
            return None;
        };
        Some(u32::from_le_bytes([s0, s1, s2, s3]) as usize)
    }

    /// The callback's storage in the row, and its impl pointer's offset in that storage: MSVC keeps a small callable
    /// in the storage itself, the impl pointer then pointing at the storage's start.
    pub fn callback_offsets(&self) -> Option<CallbackOffsets> {
        let [a, b, c, storage] = self.callback_storage.bytes[..] else {
            return None;
        };
        let [d, e, f, pointer] = self.callback_pointer.bytes[..] else {
            return None;
        };
        if [a, b, c] != LEA_RAX_RSI_DISP8 || [d, e, f] != MOV_RAX_DISP8_R12 {
            return None;
        }
        Some(CallbackOffsets {
            storage: member_offset(i32::from(storage as i8))?,
            pointer: member_offset(i32::from(pointer as i8))?,
        })
    }

    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 7] {
        [
            ("On/Off row size", &self.row_size),
            ("On/Off constructor", &self.constructor),
            ("On/Off callback storage", &self.callback_storage),
            ("On/Off callback pointer", &self.callback_pointer),
            ("On/Off maker", &self.maker),
            ("On/Off refresh", &self.refresh),
            ("On/Off set look", &self.set_look),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    // Row sites with the given callback instructions and nothing else.
    fn row_sites(storage: &[u8], pointer: &[u8]) -> OnOffRowSites {
        let site = |bytes: &[u8]| Site {
            rva: 0,
            bytes: bytes.to_vec(),
        };
        OnOffRowSites {
            row_size: site(&[]),
            constructor: site(&[]),
            callback_storage: site(storage),
            callback_pointer: site(pointer),
            maker: site(&[]),
            refresh: site(&[]),
            set_look: site(&[]),
            on_off_vtable_rva: 0,
        }
    }

    #[test]
    fn an_offset_is_read_sign_extended_and_one_before_the_object_is_refused() {
        let forward = row_sites(&[0x48, 0x8d, 0x46, 0x58], &[0x4c, 0x89, 0x60, 0x38]);
        assert_eq!(
            forward.callback_offsets(),
            Some(CallbackOffsets {
                storage: 0x58,
                pointer: 0x38
            })
        );
        let backward = row_sites(&[0x48, 0x8d, 0x46, 0xd8], &[0x4c, 0x89, 0x60, 0x38]);
        assert_eq!(backward.callback_offsets(), None, "-0x28");
        let pointer_back = row_sites(&[0x48, 0x8d, 0x46, 0x58], &[0x4c, 0x89, 0x60, 0xf8]);
        assert_eq!(pointer_back.callback_offsets(), None, "-8");
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn the_row_offsets_are_read_from_the_factory_and_the_constructor() {
        for exe in stored() {
            let row = exe.on_off_row();
            assert_eq!(row.row_size(), Some(0x98), "{}", exe.version);
            assert_eq!(
                row.callback_offsets(),
                Some(CallbackOffsets {
                    storage: 0x58,
                    pointer: 0x38
                }),
                "{}",
                exe.version
            );
        }
    }
}
