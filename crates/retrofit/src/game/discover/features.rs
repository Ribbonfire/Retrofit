//! Turns the accepted functions into each feature's places.
//!
//! A place is its function's start plus the reference's offset. The bytes the hooks take from it are read here once,
//! before anything is patched. The vtables are the ones the routes read. The tick counters and the managers' instances
//! lie outside any function and are found where reads in accepted functions point.

mod interface;
mod maps;
mod optimization;
mod options;
mod outfit;

#[cfg(test)]
pub use optimization::sender_slots;

use super::model::Place;
use super::reference::{FUNCTIONS, TICK_COUNTERS};
use super::routes::{Accepted, CALL, Slot, rel32};
use super::{Discovery, Missing, Why};
use crate::game::build::Site;
use crate::game::image::Image;

const TICK_COUNTERS_NAME: &str = "the tick counters";
/// The three u32 counters the tick is made of, at +0, +8 and +0x14.
const TICK_COUNTERS_LEN: usize = 0x18;
const POINTER_LEN: usize = 8;
const DWORD_LEN: usize = 4;

pub fn assemble(image: &Image, found: &[Result<Accepted, Why>]) -> Discovery {
    let places = Places { image, found };
    Discovery {
        solver: places.solver(),
        full_mode: places.full_mode(),
        hold: places.hold(),
        senders: places.senders(),
        manifolds: places.manifolds(),
        tree_pairs: places.tree_pairs(),
        trigger_contacts: places.trigger_contacts(),
        trigger_pairs: places.trigger_pairs(),
        body_index: places.body_index(),
        impulse_queue: places.impulse_queue(),
        trigger_walk: places.trigger_walk(),
        trigger_once: places.trigger_once(),
        part_cull: places.part_cull(),
        buoyancy: places.buoyancy(),
        tree_insert: places.tree_insert(),
        sensor_keep: places.sensor_keep(),
        lift_aim: places.lift_aim(),
        lift_place: places.lift_place(),
        ignored_touch: places.ignored_touch(),
        cell_search: places.cell_search(),
        thruster_ray: places.thruster_ray(),
        texture_mark: places.texture_mark(),
        light_place: places.light_place(),
        weld_aim: places.weld_aim(),
        row_solve: places.row_solve(),
        level_hold: places.level_hold(),
        page_rows: places.page_rows(),
        display_page: places.display_page(),
        client_page: places.client_page(),
        on_off_row: places.on_off_row(),
        popup: places.popup(),
        alert: places.alert(),
        readout: places.readout(),
        readout_row: places.readout_row(),
        menu_line: places.menu_line(),
        mods_menu: places.mods_menu(),
        backpack_none: places.backpack_none(),
        gender_toggle: places.gender_toggle(),
        pieces: places.pieces(),
        piece_icons: places.piece_icons(),
        piece_wire: places.piece_wire(),
        piece_layers: places.piece_layers(),
        piece_names: places.piece_names(),
        piece_parts: places.piece_parts(),
        piece_redress: places.piece_redress(),
        big_maps: places.big_maps(),
        streamed_terrain: places.streamed(),
        editor_play: places.editor_play(),
        tile_editor: places.tile_editor(),
        accepted: found.iter().filter(|accepted| accepted.is_ok()).count(),
        functions: found.len(),
    }
}

struct Places<'a> {
    image: &'a Image,
    found: &'a [Result<Accepted, Why>],
}

impl Places<'_> {
    // Where an accepted function reads a manager's one instance from: one pointer, aligned inside .data.
    fn instance(&self, read: &Site, what: &'static str) -> Result<u32, Missing> {
        let rva = read.qword_read_target().ok_or(Missing {
            what,
            why: Why::Changed(read.rva),
        })?;
        self.inside(".data", rva, POINTER_LEN, POINTER_LEN, what)?;
        Ok(rva)
    }

    // The read of a manager's instance pointer, after checking that the pointer lies in .data.
    fn pointer_read(&self, place: Place, what: &'static str) -> Result<Site, Missing> {
        let read = self.site(place)?;
        self.instance(&read, what)?;
        Ok(read)
    }

    // Checks that `len` bytes at `rva` lie in `section` and that `rva` is aligned to `align`.
    fn inside(
        &self,
        section: &str,
        rva: u32,
        len: usize,
        align: usize,
        what: &'static str,
    ) -> Result<(), Missing> {
        let holds = self
            .image
            .section(section)
            .is_some_and(|section| section.contains(rva, len));
        if holds && rva.is_multiple_of(align as u32) {
            Ok(())
        } else {
            Err(Missing {
                what,
                why: Why::Misplaced(rva),
            })
        }
    }

    fn accepted(&self, function: usize) -> Result<Accepted, Missing> {
        self.found[function].map_err(|why| match why {
            Why::Needs(earlier) if earlier < function => match self.accepted(earlier) {
                Err(first) => first,
                Ok(_) => Missing {
                    what: FUNCTIONS[function].name,
                    why,
                },
            },
            _ => Missing {
                what: FUNCTIONS[function].name,
                why,
            },
        })
    }

    // The vtable slot the function's route went through.
    fn slot(&self, function: usize) -> Result<Slot, Missing> {
        Ok(self
            .accepted(function)?
            .slot
            .expect("`spec` reaches it through a vtable slot, which the accepted function records"))
    }

    fn rva(&self, place: Place) -> Result<u32, Missing> {
        let root = self.accepted(place.function)?.root;
        root.checked_add(place.offset).ok_or(Missing {
            what: FUNCTIONS[place.function].name,
            why: Why::Unreadable(root),
        })
    }

    fn site(&self, place: Place) -> Result<Site, Missing> {
        let rva = self.rva(place)?;
        let bytes = self
            .image
            .read_array(rva, place.len as usize)
            .ok_or(Missing {
                what: FUNCTIONS[place.function].name,
                why: Why::Unreadable(rva),
            })?;
        Ok(Site { rva, bytes })
    }

    // A call site whose rel32 must reach `callee`. The digest zeroes rel32 fields, so the target is checked here: a
    // call to another function of the exe means the code changed, a call outside it is another module's detour.
    fn call_to(&self, place: Place, callee: usize) -> Result<Site, Missing> {
        let site = self.site(place)?;
        let target = self.accepted(callee)?.root;
        let missing = |why| Missing {
            what: FUNCTIONS[place.function].name,
            why,
        };
        match rel32(self.image, site.rva, CALL) {
            Ok(reached) if reached == target => Ok(site),
            Ok(_) => Err(missing(Why::Changed(site.rva))),
            Err(why) => Err(missing(why)),
        }
    }

    // Where the tick's reads point: one u32 triple, 4-aligned inside .data.
    fn tick_counters(&self) -> Result<u32, Missing> {
        let missing = |why| Missing {
            what: TICK_COUNTERS_NAME,
            why,
        };
        let root = self.accepted(TICK_COUNTERS.function)?.root;
        let mut counters: Option<u32> = None;
        for &(at, displacement_at, len) in TICK_COUNTERS.reads {
            let read = root.checked_add(at).ok_or(missing(Why::Unreadable(root)))?;
            let displacement: i32 = read
                .checked_add(u32::from(displacement_at))
                .and_then(|field| self.image.read_at(field))
                .ok_or(missing(Why::Unreadable(read)))?;
            // The displacement counts from the end of the instruction and wraps as the CPU does; the .data bounds
            // check below rejects a bad result.
            let rva = read
                .wrapping_add(u32::from(len))
                .wrapping_add_signed(displacement);
            if counters.is_some_and(|counters| counters != rva) {
                return Err(missing(Why::Candidates(2)));
            }
            counters = Some(rva);
        }
        let rva = counters.ok_or(missing(Why::Candidates(0)))?;
        self.inside(
            ".data",
            rva,
            TICK_COUNTERS_LEN,
            DWORD_LEN,
            TICK_COUNTERS_NAME,
        )?;
        Ok(rva)
    }
}
