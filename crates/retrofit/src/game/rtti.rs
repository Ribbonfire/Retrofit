//! MSVC's run-time type information: a class's vtable found by the class's decorated name, so a vtable slot
//! is found without trusting a hard-coded vtable address.
//!
//! The x64 layout (MSVC's `rttidata.h`): a complete object locator in `.rdata` is six u32s (signature 1, the
//! vtable's offset in the complete object, the constructor displacement, then the RVAs of the type descriptor,
//! of the class hierarchy and of the locator itself), and the vtable's slot -1 holds the locator's address. The
//! type descriptor, in `.data`, carries the decorated name at +0x10.

use std::fmt;

use super::image::{Image, Section};

const RDATA: &str = ".rdata";
const LOCATOR_SIGNATURE_X64: u32 = 1;
const LOCATOR_ALIGN: usize = 4;
const VTABLE_ALIGN: usize = 8;
const TYPE_NAME: u32 = 0x10;
// The locator's fourth u32.
const TYPE_DESCRIPTOR: u32 = 0xc;
pub const SLOT_SIZE: u32 = 8;

// One complete object locator: signature, offset, constructor displacement, type descriptor RVA, hierarchy
// RVA, own RVA.
type Locator = [u32; 6];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VtableError {
    NoReadOnlyData,
    /// No locator of a primary vtable names the class.
    NoLocator,
    /// Several do: the class cannot be told apart.
    ManyLocators(usize),
    /// `.rdata` holds no pointer to the locator, or more than one.
    VtableCount(usize),
}

impl fmt::Display for VtableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoReadOnlyData => write!(f, "the exe has no readable {RDATA} section"),
            Self::NoLocator => write!(f, "no type information names the class"),
            Self::ManyLocators(count) => write!(f, "{count} type descriptors name the class"),
            Self::VtableCount(count) => {
                write!(
                    f,
                    "{count} vtables point at the class's type information, not one"
                )
            }
        }
    }
}

/// The RVA of the primary vtable of the class whose decorated name is `decorated` (`.?AVname@@`).
#[cfg(test)]
pub fn primary_vtable(image: &Image, decorated: &str) -> Result<u32, VtableError> {
    primary_vtables(image, &[decorated]).swap_remove(0)
}

/// The RVA of the primary vtable of each class in `decorated`, in its order: one pass over `.rdata` for the locators
/// and one for the pointers to them, whatever the number of classes.
pub fn primary_vtables(image: &Image, decorated: &[&str]) -> Vec<Result<u32, VtableError>> {
    let (Some(rdata), Some(sections)) = (
        image.section(RDATA).filter(Section::is_readable),
        image.sections(),
    ) else {
        return decorated
            .iter()
            .map(|_| Err(VtableError::NoReadOnlyData))
            .collect();
    };
    let mut locators: Vec<Vec<u32>> = vec![Vec::new(); decorated.len()];
    for (rva, [signature, offset, _, type_descriptor, _, own]) in
        image.scan::<Locator>(rdata, LOCATOR_ALIGN)
    {
        let Some(name) = type_descriptor.checked_add(TYPE_NAME) else {
            continue;
        };
        if signature != LOCATOR_SIGNATURE_X64 || own != rva || offset != 0 {
            continue;
        }
        let Some(section) = sections.iter().find(|section| section.contains(name, 1)) else {
            continue;
        };
        if let Some(class) = decorated
            .iter()
            .position(|class| image.has_name_in(*section, name, class))
        {
            locators[class].push(rva);
        }
    }
    let base = image.base() as u64;
    let wanted: Vec<Option<u64>> = locators
        .iter()
        .map(|found| match found.as_slice() {
            [locator] => Some(base + u64::from(*locator)),
            _ => None,
        })
        .collect();
    let mut pointers: Vec<Vec<u32>> = vec![Vec::new(); decorated.len()];
    for (rva, value) in image.scan::<u64>(rdata, VTABLE_ALIGN) {
        if let Some(class) = wanted.iter().position(|&address| address == Some(value)) {
            pointers[class].push(rva);
        }
    }
    locators
        .iter()
        .zip(&pointers)
        .map(
            |(found, pointers)| match (found.as_slice(), pointers.as_slice()) {
                ([], _) => Err(VtableError::NoLocator),
                ([_], [meta]) => Ok(meta + SLOT_SIZE),
                ([_], _) => Err(VtableError::VtableCount(pointers.len())),
                (many, _) => Err(VtableError::ManyLocators(many.len())),
            },
        )
        .collect()
}

/// The RVA of slot `index` of the vtable at `vtable`.
pub fn slot_rva(vtable: u32, index: u32) -> Option<u32> {
    vtable.checked_add(index.checked_mul(SLOT_SIZE)?)
}

/// The address the vtable's slot -1 holds, its complete object locator, and the RVA of the type descriptor that
/// locator names: the `type_info` `typeid` gives for an object with this vtable.
pub fn locator_and_type(image: &Image, vtable: u32) -> Option<(u64, u32)> {
    let locator: u64 = image.read_at(vtable.checked_sub(SLOT_SIZE)?)?;
    let descriptor = image.read_at(image.rva_of(locator)?.checked_add(TYPE_DESCRIPTOR)?)?;
    Some((locator, descriptor))
}

#[cfg(test)]
mod tests;
