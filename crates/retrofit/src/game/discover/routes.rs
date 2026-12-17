//! Follows each reference function's route in the loaded exe, in table order, and accepts the function only when its
//! body is the reference's. A route that starts from another function waits until that one is accepted, so every hop
//! reads from code already verified.

use super::Why;
use super::body;
use super::model::{Function, Route};
use super::pdata::{Entry, FunctionTable};
use super::reference::FUNCTIONS;
use crate::game::image::Image;
use crate::game::rtti::{self, SLOT_SIZE, VtableError};

pub(super) const CALL: u8 = 0xe8;
pub(super) const JUMP: u8 = 0xe9;
const BRANCH_LEN: u32 = 5;
/// A RIP-relative `lea r64`: REX, 0x8d, ModRM, disp32.
const LEA_LEN: u32 = 7;
const REX_W: u8 = 0x48;
const REX_R: u8 = 0x04;
/// ModRM with mod 00 and r/m 101: `[rip+disp32]`, whatever register its reg field names.
const RIP_RELATIVE: u8 = 0x05;
const MODRM_REG: u8 = 0x38;

/// An accepted function: where it starts, and the vtable slot its route read, for a function reached through one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub root: u32,
    pub slot: Option<Slot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub vtable: u32,
    pub rva: u32,
}

/// Each of `FUNCTIONS` in `image`, or why it was not accepted.
pub fn find_all(image: &Image) -> Vec<Result<Accepted, Why>> {
    let Some(table) = FunctionTable::of(image) else {
        return FUNCTIONS
            .iter()
            .map(|_| Err(Why::NoFunctionTable))
            .collect();
    };
    let mut classes: Vec<&'static str> = Vec::new();
    for function in &FUNCTIONS {
        if let Route::RttiSlot { class, .. } = function.route
            && !classes.contains(&class)
        {
            classes.push(class);
        }
    }
    let vtables = rtti::primary_vtables(image, &classes);
    let mut finder = Finder {
        image,
        table: &table,
        classes: &classes,
        vtables: &vtables,
        found: Vec::with_capacity(FUNCTIONS.len()),
    };
    for function in &FUNCTIONS {
        let accepted = finder.route(function).and_then(|accepted| {
            if body::matches(image, &table, function, accepted.root) {
                Ok(accepted)
            } else {
                Err(Why::Changed(accepted.root))
            }
        });
        finder.found.push(accepted);
    }
    finder.found
}

/// The RVA of the vtable whose slot `held_at` is the one .rdata qword holding the address of `function`; when no
/// qword holds it, `Candidates(0)`.
pub fn held_table(image: &Image, function: u32, held_at: u32) -> Result<u32, Why> {
    let rdata = image
        .section(".rdata")
        .ok_or(Why::Vtable(VtableError::NoReadOnlyData))?;
    let address = image.base() as u64 + u64::from(function);
    let holders: Vec<u32> = image
        .scan::<u64>(rdata, SLOT_SIZE as usize)
        .filter(|&(_, value)| value == address)
        .map(|(rva, _)| rva)
        .collect();
    match holders.as_slice() {
        [slot] => held_at
            .checked_mul(SLOT_SIZE)
            .and_then(|offset| slot.checked_sub(offset))
            .ok_or(Why::Misplaced(*slot)),
        _ => Err(Why::Candidates(holders.len())),
    }
}

struct Finder<'a> {
    image: &'a Image,
    table: &'a FunctionTable,
    classes: &'a [&'static str],
    vtables: &'a [Result<u32, VtableError>],
    found: Vec<Result<Accepted, Why>>,
}

impl Finder<'_> {
    fn route(&self, function: &Function) -> Result<Accepted, Why> {
        let own_len = function.ranges.first().map_or(0, |&(_, len)| len);
        let root = match function.route {
            Route::RttiSlot { class, slot } => {
                let at = self.classes.iter().position(|&known| known == class);
                let vtable = at.map_or(Err(VtableError::NoLocator), |at| self.vtables[at]);
                return self.slot(vtable.map_err(Why::Vtable)?, slot);
            }
            Route::HeldSlot {
                function,
                held_at,
                slot,
            } => {
                let holder = self.accepted(function)?;
                let table = held_table(self.image, holder, held_at).map_err(|why| match why {
                    Why::Candidates(0) => Why::Unheld(function),
                    why => why,
                })?;
                return self.slot(table, slot);
            }
            Route::SingleCallerOf { function, call_at } => {
                let target = self.accepted(function)?;
                self.only(own_len, |entry| {
                    entry
                        .begin
                        .checked_add(call_at)
                        .is_some_and(|site| rel32(self.image, site, CALL) == Ok(target))
                })
            }
            Route::CallIn { function, offset } => {
                rel32(self.image, past(self.accepted(function)?, offset)?, CALL)
            }
            Route::JumpIn { function, offset } => {
                let site = past(self.accepted(function)?, offset)?;
                let target = rel32(self.image, site, JUMP)?;
                Ok(self.table.root_of(self.image, target).unwrap_or(target))
            }
            Route::LeaIn { function, offset } => {
                lea(self.image, past(self.accepted(function)?, offset)?)
            }
            // The shape check in `body::matches` already requires the root to start a .pdata entry that is not a
            // fragment, so scanning the entries is enough.
            Route::ByHash => self.only(own_len, |entry| {
                body::matches(self.image, self.table, function, entry.begin)
            }),
        }?;
        Ok(Accepted { root, slot: None })
    }

    fn accepted(&self, function: usize) -> Result<u32, Why> {
        match self.found.get(function) {
            Some(Ok(accepted)) => Ok(accepted.root),
            _ => Err(Why::Needs(function)),
        }
    }

    // A slot holding an address outside the exe means another module hooked it.
    fn slot(&self, vtable: u32, slot: u32) -> Result<Accepted, Why> {
        let rva = rtti::slot_rva(vtable, slot).ok_or(Why::Misplaced(vtable))?;
        let value: u64 = self.image.read_at(rva).ok_or(Why::Unreadable(rva))?;
        let root = self.image.rva_of(value).ok_or(Why::SlotHolds(value))?;
        Ok(Accepted {
            root,
            slot: Some(Slot { vtable, rva }),
        })
    }

    // The start of the one .pdata entry of `len` bytes that `fits`.
    fn only(&self, len: u32, fits: impl Fn(Entry) -> bool) -> Result<u32, Why> {
        let found: Vec<u32> = self
            .table
            .entries()
            .iter()
            .filter(|entry| entry.len() == len && fits(**entry))
            .map(|entry| entry.begin)
            .collect();
        match found.as_slice() {
            [one] => Ok(*one),
            _ => Err(Why::Candidates(found.len())),
        }
    }
}

fn past(root: u32, offset: u32) -> Result<u32, Why> {
    root.checked_add(offset).ok_or(Why::Unreadable(root))
}

/// The target of the 5-byte rel32 call or jump at `site`; a target outside the exe is another module's detour.
pub(super) fn rel32(image: &Image, site: u32, opcode: u8) -> Result<u32, Why> {
    match image.read_at::<[u8; BRANCH_LEN as usize]>(site) {
        Some([found, a, b, c, d]) if found == opcode => {
            let next = image.base() as u64 + u64::from(site) + u64::from(BRANCH_LEN);
            let target = next.wrapping_add_signed(i64::from(i32::from_le_bytes([a, b, c, d])));
            image.rva_of(target).ok_or(Why::BranchOut { site, target })
        }
        _ => Err(Why::NoBranch(site)),
    }
}

/// The address the RIP-relative `lea r64, [rip+disp32]` at `site` loads (REX.W, the register in its reg field or
/// REX.R); an address outside the exe is another module's.
pub(super) fn lea(image: &Image, site: u32) -> Result<u32, Why> {
    match image.read_at::<[u8; LEA_LEN as usize]>(site) {
        Some([rex, 0x8d, modrm, a, b, c, d])
            if rex & !REX_R == REX_W && modrm & !MODRM_REG == RIP_RELATIVE =>
        {
            let next = image.base() as u64 + u64::from(site) + u64::from(LEA_LEN);
            let target = next.wrapping_add_signed(i64::from(i32::from_le_bytes([a, b, c, d])));
            image.rva_of(target).ok_or(Why::LeaOut { site, target })
        }
        _ => Err(Why::NoLea(site)),
    }
}
