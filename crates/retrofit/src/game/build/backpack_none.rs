//! The character menu's item lists. `getItemsForCategory`, which fills each category's grid, puts a hardcoded "Empty"
//! entry with the nil uuid first for two categories, Hats (7) and Facial Hair (2), tested in `ebx`:
//! `cmp ebx,7; je add; cmp ebx,2; jne skip`. The menu draws a nil uuid as the "None" tile and saves it as zeros, and
//! every later check accepts that. With the `je` made a `jae`, every category from 7 up
//! gets the entry: Hats and Backpack (8), the last one.

use super::Site;

/// `cmp ebx,7; je rel8; cmp ebx,2; jne rel32`: where the entry is added for Hats, and Facial Hair after it.
#[derive(Debug, PartialEq, Eq)]
pub struct BackpackNoneSites {
    pub category_test: Site,
}

const CMP_EBX_7: [u8; 3] = [0x83, 0xfb, 0x07];
const CMP_EBX_2: [u8; 3] = [0x83, 0xfb, 0x02];
const JNE_REL32: [u8; 2] = [0x0f, 0x85];
/// The `je` right after `cmp ebx,7`.
const JE_AT: usize = CMP_EBX_7.len();
pub const JE_REL8: u8 = 0x74;
/// `jae` takes the same rel8: the jump is as long, and goes where `je` went.
pub const JAE_REL8: u8 = 0x73;

impl BackpackNoneSites {
    /// The RVA of the `je` to rewrite, if the test still has the shape above.
    pub fn je_rva(&self) -> Option<u32> {
        let bytes = &self.category_test.bytes[..];
        let after = JE_AT + 2;
        let shaped = bytes.len() == after + CMP_EBX_2.len() + JNE_REL32.len() + 4
            && bytes[..JE_AT] == CMP_EBX_7
            && bytes[JE_AT] == JE_REL8
            // The `je` lands right past the `jne`, on the entry's code: what makes `jae` add it for id 8.
            && usize::from(bytes[JE_AT + 1]) == bytes.len() - after
            && bytes[after..after + CMP_EBX_2.len()] == CMP_EBX_2
            && bytes[after + CMP_EBX_2.len()..][..JNE_REL32.len()] == JNE_REL32;
        shaped.then(|| self.category_test.rva + JE_AT as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stored_exe::stored;

    const TEST_LEN: usize = 14;

    // Put together from the pieces, never written out whole: up to the jne's distance it is the game's own code, which
    // stays out of the repository. The distance is made up; the je's follows from the layout.
    fn test_bytes() -> [u8; TEST_LEN] {
        let je = [JE_REL8, (TEST_LEN - JE_AT - 2) as u8];
        let jne_distance = 0x0122_u32.to_le_bytes();
        [&CMP_EBX_7[..], &je, &CMP_EBX_2, &JNE_REL32, &jne_distance]
            .concat()
            .try_into()
            .expect("the pieces add up to the test's length")
    }

    fn sites(bytes: &[u8]) -> BackpackNoneSites {
        BackpackNoneSites {
            category_test: Site {
                rva: 0x1000,
                bytes: bytes.to_vec(),
            },
        }
    }

    #[test]
    fn the_je_follows_the_compare_with_hats() {
        assert_eq!(sites(&test_bytes()).je_rva(), Some(0x1003));
    }

    #[test]
    fn any_other_shape_has_no_je() {
        let test = test_bytes();
        // Every byte but the jne's distance.
        for at in 0..TEST_LEN - 4 {
            let mut bytes = test;
            bytes[at] ^= 0x01;
            assert_eq!(sites(&bytes).je_rva(), None, "byte {at} changed");
        }
        assert_eq!(
            sites(&test[..TEST_LEN - 1]).je_rva(),
            None,
            "one byte short"
        );
        let mut longer = test.to_vec();
        longer.push(0x90);
        assert_eq!(sites(&longer).je_rva(), None, "one byte long");
        // The je's distance moved with the length, so only the length check sees the jne's distance cut short.
        let mut short = test[..TEST_LEN - 1].to_vec();
        short[JE_AT + 1] -= 1;
        assert_eq!(sites(&short).je_rva(), None, "short, the je moved along");
    }

    #[test]
    #[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
    fn each_build_has_the_test_with_its_je() {
        for exe in stored() {
            let sites = exe.backpack_none();
            assert_eq!(
                sites.je_rva(),
                Some(sites.category_test.rva + 3),
                "{}",
                exe.version
            );
        }
    }
}
