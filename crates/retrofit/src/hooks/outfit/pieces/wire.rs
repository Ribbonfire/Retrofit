//! The outfit in the character file and on the network. Both pass a character through one serializer and one
//! deserializer: a uuid per slot and a colour word per slot, of which the game reads only the Face's (the skin colour)
//! and the Hair's.
//!
//! A game without Retrofit resets a slot holding one of our uuids to the category's default, and draws no part there
//! at all until Steam answers. So every character this process writes is vanilla: a slot with a piece of ours goes out
//! as the vanilla item worn under the piece (`under`), or as the piece's template when there is none, with a tag in the
//! slot's mark half (`slots::mark`). A game without Retrofit keeps and passes on the vanilla picks; one with it puts
//! our piece back over the item that came with the tag. A tag is honoured on any character, since the deserializer is
//! not told whose character it reads.
//!
//! Two older forms are still read. Retrofit 0.5.8 wrote a whole colour word instead of a half (`legacy`), the Hair's in
//! the Facial Hair's word; characters it saved hold such words and 0.5.8 clients still send them. The Santa outfit
//! (`outfit`) keeps the tags it had when it shipped inside Retrofit, so 0.5.9 clients and characters saved by 0.5.9
//! know its pieces.
//!
//! A character wearing any other skin's piece goes out with everything it names in one block (`block`), which has room
//! for five skin items. The items past the fifth are kept in Retrofit's own file for the player's own character
//! (`own_look`), and other players' Retrofits ask for them (`share`).
//!
//! With community skins shown plain (`community_skins=0`), a character is read wearing the vanilla items under its
//! skins' pieces and the skins' names are held aside (`held`), so a save or a send still carries them to a game that
//! shows them.

mod block;
pub(super) mod codec;
mod held;
mod legacy;
mod look;

use std::ffi::c_void;
use std::mem;
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;

pub(super) use self::codec::{full_look, is_tag, named_items, names_a_held_skin, reread};
pub(super) use self::look::{Look, Named, completed, has_more, overflows, same_block};
use super::slots::Character;
use super::{own_look, switch, table};
use crate::game::build::{PieceWireSites, Site, character};
use crate::game::image::Image;
use crate::hooks::InstallError;
use crate::kill_switch;
use crate::module::Pinned;
use crate::patch::call;

type SerializeFn = unsafe extern "C-unwind" fn(character: *const u8, stream: *mut c_void) -> usize;
type DeserializeFn = unsafe extern "C-unwind" fn(out: *mut u8, stream: *mut c_void) -> usize;

static WIRE: OnceLock<Wire> = OnceLock::new();

struct Wire {
    serialize: SerializeFn,
    deserialize: DeserializeFn,
}

/// Retargets the deserializer's calls, then the serializer's, to the detours; `_pinned` keeps them loaded for good.
/// Reads go first because decoding is correct either way: if the serializer's calls cannot be retargeted, the file
/// just keeps our uuids. `folder` is Retrofit's own folder.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no other thread runs those calls yet
/// (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &PieceWireSites,
    folder: &Path,
) -> Result<(), InstallError> {
    let address = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let (serialize, deserialize) = (
        address(sites.serialize.rva)?,
        address(sites.deserialize.rva)?,
    );
    let calls = |sites: &[&Site]| {
        sites
            .iter()
            .map(|site| address(site.rva).map(|at| at as *mut u8))
            .collect::<Result<Vec<_>, _>>()
    };
    let [save, join, change, player] = &sites.serialize_calls;
    let [load, host_change, player_in, host_join] = &sites.deserialize_calls;
    let reads: [(_, DeserializeFn); 2] = [
        (calls(&[load])?, load_detour),
        (
            calls(&[host_change, player_in, host_join])?,
            deserialize_detour,
        ),
    ];
    let writes: [(_, SerializeFn, _); 3] = [
        (calls(&[save])?, save_detour, "the save's"),
        (
            calls(&[join, change])?,
            send_own_detour,
            "the player's own packets'",
        ),
        (calls(&[player])?, serialize_detour, "the host's packets'"),
    ];
    // SAFETY: each address is the game function discovery matched by its body, and has the type named.
    let wire = unsafe {
        Wire {
            serialize: mem::transmute::<usize, SerializeFn>(serialize),
            deserialize: mem::transmute::<usize, DeserializeFn>(deserialize),
        }
    };
    WIRE.set(wire).map_err(|_| InstallError::AlreadyInstalled)?;
    own_look::keep_in(folder);
    for (calls, detour) in reads {
        // SAFETY: verified calls in the exe's code, which stays loaded; no thread runs them yet (the caller's
        // contract), and each detour takes its function's arguments and passes them on.
        unsafe { call::retarget_all(&calls, deserialize, detour as usize) }
            .map_err(InstallError::at("the deserializer's calls"))?;
    }
    for (calls, detour, whose) in writes {
        // SAFETY: as above.
        unsafe { call::retarget_all(&calls, serialize, detour as usize) }.map_err(|error| {
            InstallError::Place(format!(
                "{whose} serializer calls: {error}; what they and the calls after them write keeps our uuids"
            ))
        })?;
    }
    Ok(())
}

fn wire() -> &'static Wire {
    // The detours are reached only through the calls retargeted after WIRE was set.
    WIRE.get().unwrap_or_else(|| std::process::abort())
}

// The character holds u32 words; the copy is aligned at least as strictly as the game's.
#[repr(C, align(16))]
struct AlignedCharacter(Character);

// # Safety
// Called from the serializer's call in a Player's network serialize, with its arguments: a live character.
unsafe extern "C-unwind" fn serialize_detour(character: *const u8, stream: *mut c_void) -> usize {
    // SAFETY: the caller's contract.
    unsafe { serialize(character, stream, |_| {}) }
}

// # Safety
// As above, from the calls that send the player's own character to the host.
unsafe extern "C-unwind" fn send_own_detour(character: *const u8, stream: *mut c_void) -> usize {
    // SAFETY: the caller's contract.
    unsafe { serialize(character, stream, own_look::sent) }
}

// # Safety
// As above, from the call that saves the character file.
unsafe extern "C-unwind" fn save_detour(character: *const u8, stream: *mut c_void) -> usize {
    // SAFETY: the caller's contract.
    unsafe { serialize(character, stream, own_look::saved) }
}

// `named` receives the look the character carries before it goes out.
//
// Encoding continues after the kill switch trips: it only turns our uuids into vanilla ones, and a character decoded
// before the trip would otherwise leave with our uuids, which a game without Retrofit resets.
//
// # Safety
// The serializer's arguments: a live character and its stream.
unsafe fn serialize(character: *const u8, stream: *mut c_void, named: impl FnOnce(&Look)) -> usize {
    let wire = wire();
    let Some(pieces) = table::get() else {
        // SAFETY: the game's own call, passed through with its own arguments.
        return unsafe { (wire.serialize)(character, stream) };
    };
    let mut copy = AlignedCharacter([0; character::SIZE]);
    // SAFETY: the serializer reads the whole character; ours is a copy of the same size, written for the call.
    unsafe { ptr::copy_nonoverlapping(character, copy.0.as_mut_ptr(), character::SIZE) };
    let table::Pieces {
        table,
        templates,
        lists,
    } = pieces;
    named(&codec::encode(table, &mut copy.0, templates, lists));
    // SAFETY: the game's own call, on a copy of its character that lives through it.
    unsafe { (wire.serialize)(copy.0.as_ptr(), stream) }
}

// # Safety
// Called from one of the deserializer's calls that read the network, with its arguments: a character to fill.
unsafe extern "C-unwind" fn deserialize_detour(out: *mut u8, stream: *mut c_void) -> usize {
    // SAFETY: the caller's contract.
    unsafe { deserialize(out, stream, Vec::new) }
}

// # Safety
// As above, from the call that loads the character file.
unsafe extern "C-unwind" fn load_detour(out: *mut u8, stream: *mut c_void) -> usize {
    // SAFETY: the caller's contract.
    let answer = unsafe { deserialize(out, stream, own_look::load) };
    if answer & 0xff != 0 {
        // SAFETY: the character the deserializer just filled, the caller's for the call.
        held::pin(unsafe { &*out.cast::<Character>() });
    }
    answer
}

// `known` supplies looks that may fill in what the character's block had no room for.
//
// # Safety
// The deserializer's arguments: a character to fill and its stream.
unsafe fn deserialize(
    out: *mut u8,
    stream: *mut c_void,
    known: impl FnOnce() -> Vec<Look>,
) -> usize {
    let wire = wire();
    // SAFETY: the game's own call, passed through with its own arguments.
    let answer = unsafe { (wire.deserialize)(out, stream) };
    // The low byte is the deserializer's success flag.
    if answer & 0xff == 0 || kill_switch::tripped() {
        return answer;
    }
    if let Some(table::Pieces {
        table,
        templates,
        lists,
    }) = table::get()
    {
        // SAFETY: the character the deserializer just filled, the caller's for the call; nothing else touches it.
        let filled = unsafe { &mut *out.cast::<Character>() };
        codec::decode(table, filled, templates, lists, switch::skins(), &known());
    }
    answer
}
