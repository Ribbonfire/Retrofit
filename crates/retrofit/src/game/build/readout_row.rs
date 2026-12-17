//! The performance readout's row on the Display page: a dropdown row of the game's own class (`OptionsItemDropDown`,
//! the class of the Gameplay page's Physics Quality row), made and filled the way that page's build makes and fills
//! Physics Quality.
//!
//! The row's sizes and offsets are constants inside functions that discovery accepts by digest, so the digests pin
//! them: the factory's allocation and the destructor's sized delete give the row's size, the constructor's copy of its
//! function argument gives the `std::function`'s place, and the Holder's clone gives the Holder's size and value.

use super::{CallbackOffsets, Site};

/// The row's size: the factory's `mov ecx, 0xa8` before its allocation, and the destructor's `mov edx, 0xa8` before
/// its sized delete.
pub const DROPDOWN_ROW_SIZE: usize = 0xa8;
/// The row's `std::function<void(std::string, MyGUI::Any)>`: the constructor's `lea rdi, [rsi + 0x68]`, then
/// `mov [rdi + 0x38], r13` as it copies the function it is given.
pub const DROPDOWN_CALLBACK: CallbackOffsets = CallbackOffsets {
    storage: 0x68,
    pointer: 0x38,
};
/// `MyGUI::Any::Holder<PhysicsQuality>`, the content of the Any each item keeps: its clone's `mov ecx, 0x10` before the
/// allocation, then `mov [rax + 8], ecx`, the value it copies.
pub const HOLDER_SIZE: usize = 0x10;
pub const HOLDER_VALUE_OFFSET: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub struct ReadoutRowSites {
    /// `constructor(row, slot, &label, &key, &function)`: OptionsItemDropDown's.
    pub constructor: Site,
    /// `maker(&shared_ptr, row)`: the dropdown row's shared pointer, its deleter the row's virtual destructor.
    pub maker: Site,
    /// `addItem(row, &caption, value, &additional, &font)`: the Any `value` passes by pointer, and addItem destroys it.
    pub add_item: Site,
    /// `select(row, &caption)`: shows the item of that caption as chosen.
    pub select: Site,
    /// OptionsItemDropDown's vtable: slot 0 the virtual destructor, slot 1 refresh.
    pub dropdown_vtable_rva: u32,
    /// `Holder<PhysicsQuality>`'s vtable, which the content of an item's Any has.
    pub holder_vtable_rva: u32,
}

impl ReadoutRowSites {
    /// Every site, named as a test reports it.
    #[cfg(test)]
    pub fn sites(&self) -> [(&'static str, &Site); 4] {
        [
            ("OptionsItemDropDown constructor", &self.constructor),
            ("OptionsItemDropDown maker", &self.maker),
            ("OptionsItemDropDown add item", &self.add_item),
            ("OptionsItemDropDown caption select", &self.select),
        ]
    }
}
