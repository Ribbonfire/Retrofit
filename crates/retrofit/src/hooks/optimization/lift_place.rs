//! Speeds up the check whether the lift still holds a creation.
//!
//! When the bodies of a creation on the lift change, as they do when it is placed there, the game checks for each of
//! them whether any part of the creation is in the space above the lift, and releases the creation if there is none.
//! Each check loops over the parts of all the bodies until it finds one, and the whole round is repeated for every body
//! the server reports as changed. For a machine of 59 bodies and 21 500 parts that is up to 75 million part tests, and
//! the picture freezes for eight seconds.
//!
//! One part in that space settles the answer, so the lever first tests the part that settled the last check. Failing
//! that, it goes through all the parts in integer arithmetic, with prefetching, and calls the game's own functions only
//! for the few that are not plainly outside.
//!
//! The game collects the bodies in a set and then loops over it in order. The lever hooks the collecting call and edits
//! the set so that the loop ends at once. For a yes the first node becomes one whose body has the `STAYS` flag, which
//! the game accepts without testing a box. For a no it becomes the head itself, as in an empty set. The game frees the
//! nodes from the root, which stays as it was.
//!
//! `proof` compares the lever's box rotation and overlap test with the game's on sample boxes before the first use. If
//! they disagree, the game does the work alone and the calls are counted as unproven.
//!
//! In check mode the game loops over the whole set, and answers that differ from the lever's are counted.

use std::cell::{Cell, RefCell};
use std::mem;
use std::ptr;
use std::sync::OnceLock;

use crate::config::LeverMode;
use crate::game::build::LiftPlaceSites;
use crate::game::creation::{Body, Shape, ShapeFlagsFn, Shared};
use crate::game::image::Image;
use crate::game::lift::{self, Bodies, Lift, Node};
use crate::hooks::InstallError;
use crate::hooks::optimization::kinds::{AHEAD, Met, fetch};
use crate::module::Pinned;
use crate::patch::call;
use crate::speed_up;
use crate::stats::{self, LiftPlaceCounters};

mod proof;
#[cfg(test)]
mod tests;

use proof::{MeetFn, OVERLAP, Turned};

/// The space above the lift: 4 by 4 blocks and one high, starting two blocks before the lift's middle.
const BEFORE_MIDDLE: i32 = 2;
const PLACE: [i32; 3] = [4, 4, 1];

/// The bit in the flags of a body or a shape for which the game answers yes without testing a box.
const STAYS: u8 = 1 << 7;

/// Whether the lift holds the body's creation. Releases the pointer it is given.
type HeldFn = unsafe extern "C-unwind" fn(*const Lift, *mut Shared<Body>) -> u8;

/// Collects all bodies of a body's creation into a set.
type CollectFn = unsafe extern "C-unwind" fn(*const Body, *mut Bodies);

/// Rotates a box. Takes its sides, room for the result, and the directions of its third, second and first side.
type TurnFn = unsafe extern "C-unwind" fn(
    *const [i32; 3],
    *mut Turned,
    *const [i32; 3],
    *const [i32; 3],
    *const [i32; 3],
) -> *mut Turned;

/// The game's functions that decide for one shape.
struct Game {
    flags: ShapeFlagsFn,
    turn: TurnFn,
    meet: MeetFn,
}

struct Hook {
    held: HeldFn,
    collect: CollectFn,
    game: Game,
    mode: LeverMode,
}

// Set once, before either call reaches its detour.
static HOOK: OnceLock<Hook> = OnceLock::new();

/// A set node for a body with the `STAYS` flag.
struct Yes(Node);

// SAFETY: neither the node nor its body is ever written.
unsafe impl Sync for Yes {}

struct Staying(Body);

// SAFETY: as above.
unsafe impl Sync for Staying {}

static STAYING: Staying = Staying(Body::empty(STAYS));
static YES: Yes = Yes(Node::alone(&raw const STAYING.0));

/// A body and the index of a shape in its list. The body is read only if it is in the set again.
type Place = (*const Body, usize);

thread_local! {
    // The lift being checked and the mode, handed from `ask_detour` to `collect_detour`.
    static ASKED: Cell<Option<(*const Lift, LeverMode)>> = const { Cell::new(None) };
    // The lever's answer, handed back to `ask_detour`.
    static ANSWER: Cell<Option<bool>> = const { Cell::new(None) };
    // The shape behind the last yes.
    static LAST: Cell<Place> = const { Cell::new((ptr::null(), 0)) };
    static MET: RefCell<Met> = const { RefCell::new(Met::new()) };
}

/// Points the call that checks a body and the one that collects the bodies at the detours, which `_pinned` keeps loaded
/// for good. `mode` is on or check.
///
/// # Safety
/// `image` is the loaded exe in which discovery found `sites`, and no world runs yet, so no thread runs the calls while
/// they are rewritten (`call::retarget`).
pub unsafe fn install(
    _pinned: &Pinned,
    image: &Image,
    sites: &LiftPlaceSites,
    mode: LeverMode,
) -> Result<(), InstallError> {
    let place = |rva| image.place(rva).ok_or(InstallError::OutsideImage);
    let meet = sites.boxes_meet_call.call_target();
    let meet = place(meet.ok_or(InstallError::OutsideImage)?)?;
    let held = place(sites.held.rva)?;
    let collect = place(sites.collect.rva)?;
    let flags = place(sites.shape_flags.rva)?;
    let turn = place(sites.box_turned.rva)?;
    let ask_site = place(sites.held_call.rva)?;
    let collect_site = place(sites.collect_call.rva)?;
    // SAFETY: discovery matched the whole bodies of these functions, which fixes the arguments they take. The exception
    // is `meet`, for which it matched the call that sets up the arguments.
    HOOK.set(unsafe {
        Hook {
            held: mem::transmute::<usize, HeldFn>(held),
            collect: mem::transmute::<usize, CollectFn>(collect),
            game: Game {
                flags: mem::transmute::<usize, ShapeFlagsFn>(flags),
                turn: mem::transmute::<usize, TurnFn>(turn),
                meet: mem::transmute::<usize, MeetFn>(meet),
            },
            mode,
        }
    })
    .map_err(|_| InstallError::AlreadyInstalled)?;
    let collect_detour: CollectFn = collect_detour;
    let ask_detour: HeldFn = ask_detour;
    // This one goes first: until the other is in place, its detour only does what the game's function does.
    // SAFETY: the caller's contract. The detour has the signature of the function it replaces.
    unsafe { call::retarget(collect_site as *mut u8, collect, collect_detour as usize) }
        .map_err(InstallError::at("the lift's bodies"))?;
    // SAFETY: as above.
    unsafe { call::retarget(ask_site as *mut u8, held, ask_detour as usize) }
        .map_err(InstallError::at("the lift's hold"))?;
    Ok(())
}

// # Safety
// Called where the game checks a body on the lift, with the call's arguments.
unsafe extern "C-unwind" fn ask_detour(lift: *const Lift, body: *mut Shared<Body>) -> u8 {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    let mode = speed_up::lever(hook.mode);
    ASKED.set((mode != LeverMode::Off).then_some((lift, mode)));
    ANSWER.set(None);
    // SAFETY: the game's own arguments.
    let answer = unsafe { (hook.held)(lift, body) };
    ASKED.set(None);
    if mode == LeverMode::Check
        && let Some(ours) = ANSWER.get()
    {
        let counters = &stats::LIFT_PLACE;
        if ours == (answer != 0) {
            counters.equal.bump();
        } else {
            counters.differed.bump();
        }
    }
    answer
}

// # Safety
// Called where the game's check collects the bodies, with the call's arguments.
unsafe extern "C-unwind" fn collect_detour(body: *const Body, bodies: *mut Bodies) {
    // Set before the call was retargeted.
    let hook = HOOK.get().unwrap_or_else(|| std::process::abort());
    // SAFETY: the game's own arguments.
    unsafe { (hook.collect)(body, bodies) };
    let Some((lift, mode)) = ASKED.take() else {
        return;
    };
    if !proof::holds(&hook.game) {
        stats::LIFT_PLACE.unproven.bump();
        return;
    }
    let held = MET.with_borrow_mut(|met| {
        LAST.with(|last| {
            // SAFETY: the set is complete, and it is the game's until its function ends. The game holds the lift and
            // the bodies in the set, and changes no shape while it loops over them.
            unsafe { look(&hook.game, &stats::LIFT_PLACE, met, last, &*lift, &*bodies) }
        })
    });
    ANSWER.set(Some(held));
    if mode == LeverMode::On {
        // SAFETY: as above.
        unsafe { give(&*bodies, held) };
    }
}

/// Edits the set so that the game's loop over it ends at the first step, with the answer `held`.
///
/// # Safety
/// The set is live and nothing else reads it during the call. Right afterwards the game reads the head's `left` once,
/// and it frees the nodes from the head's `parent`. Of the first node it reads only the body, and of the body only the
/// flags, which end the loop.
unsafe fn give(bodies: &Bodies, held: bool) {
    let head = bodies.head;
    let first = if held {
        (&raw const YES.0).cast_mut()
    } else {
        head
    };
    // SAFETY: the caller's contract.
    unsafe { (*head).left = first };
}

/// Whether the lift holds the creation made up of these bodies. `last` is the shape behind the last yes.
///
/// # Safety
/// The lift, the set, its bodies and their shapes are live and do not change during the call, and `game` holds the
/// game's functions.
unsafe fn look(
    game: &Game,
    counters: &LiftPlaceCounters,
    met: &mut Met,
    last: &Cell<Place>,
    lift: &Lift,
    bodies: &Bodies,
) -> bool {
    let [x, y, z] = lift.middle;
    let place = [
        x.wrapping_sub(BEFORE_MIDDLE),
        y.wrapping_sub(BEFORE_MIDDLE),
        z,
    ];
    counters.asked.bump();
    let (last_body, last_shape) = last.get();
    // SAFETY: the caller's contract, here and below.
    let again = unsafe { lift::iter(bodies) }
        .find(|&body| ptr::eq(body, last_body))
        .and_then(|body| unsafe { (*body).shapes() }.get(last_shape))
        .is_some_and(|shape| unsafe { is_on_lift(game, place, &*shape.object) });
    if again {
        counters.again.bump();
        return true;
    }
    met.forget();
    let mut gone_through = 0;
    // SAFETY: as above.
    let held = unsafe { lift::iter(bodies) }.any(|body| {
        // SAFETY: as above.
        let (flags, all) = unsafe { ((*body).flags, (*body).shapes()) };
        if flags & STAYS != 0 {
            return true;
        }
        gone_through += all.len();
        all.iter().enumerate().any(|(number, shape)| {
            fetch_ahead(all, number);
            // SAFETY: as above.
            let shape = unsafe { &*shape.object };
            // SAFETY: as above.
            if unsafe { is_on_lift(game, place, shape) } {
                last.set((body, number));
                return true;
            }
            // SAFETY: as above.
            unsafe { stays(game, met, body, shape) }
        })
    });
    counters.shapes.add(gone_through as u64);
    held
}

fn fetch_ahead(all: &[Shared<Shape>], number: usize) {
    if let Some(far) = all.get(number + 2 * AHEAD) {
        // SAFETY: a shape in a body's list is live. Only the addresses of its fields are taken.
        let (corner, part) = unsafe {
            (
                &raw const (*far.object).corner,
                &raw const (*far.object).part,
            )
        };
        fetch(corner);
        fetch(part);
    }
    if let Some(near) = all.get(number + AHEAD) {
        // SAFETY: a live shape owns its part record. Only the addresses of the record's fields are taken.
        let (kind, sides) = unsafe {
            let part = (*near.object).part;
            (&raw const (*part).kind, &raw const (*part).sides)
        };
        fetch(kind);
        fetch(sides);
    }
}

/// Whether a shape in the list of `body` makes the game answer yes by its flags. `body` itself does not have `STAYS`,
/// or the loop would have ended there, so the flags of a shape that names it depend on the kind alone and one test per
/// kind is enough. A shape that names another body gets a test of its own.
///
/// # Safety
/// The shape is live and `game` holds the game's functions.
unsafe fn stays(game: &Game, met: &mut Met, body: *const Body, shape: &Shape) -> bool {
    let mut room = 0;
    // SAFETY: the caller's contract.
    unsafe {
        (!ptr::eq(shape.body.object, body) || met.is_new((*shape.part).kind))
            && *(game.flags)(shape, &mut room) & STAYS != 0
    }
}

/// Whether the game finds the shape's box in the space above the lift.
///
/// # Safety
/// As for `stays`.
unsafe fn is_on_lift(game: &Game, place: [i32; 3], shape: &Shape) -> bool {
    // SAFETY: the caller's contract.
    let sides = unsafe { &(*shape.part).sides };
    let second = second(&shape.third, &shape.first);
    if is_clear(
        place,
        shape.corner,
        turned(sides, &shape.third, &second, &shape.first),
    ) {
        return false;
    }
    let mut own = Turned::plain([0; 3]);
    let lift_s = Turned::plain(PLACE);
    // SAFETY: the caller's contract. The functions read their arguments and write only to `own`.
    unsafe {
        (game.turn)(sides, &mut own, &shape.third, &second, &shape.first);
        (game.meet)(&lift_s, &place, &own, &shape.corner) == OVERLAP
    }
}

/// The direction of a box's second side: the cross product of the third and the first.
fn second(third: &[i32; 3], first: &[i32; 3]) -> [i32; 3] {
    let (a, c) = (third, first);
    let product = |i: usize, j: usize| {
        a[i].wrapping_mul(c[j])
            .wrapping_sub(a[j].wrapping_mul(c[i]))
    };
    [product(1, 2), product(2, 0), product(0, 1)]
}

/// The sides of a shape's box as rotated in the body. A side is negative if the box extends backwards from its corner.
fn turned(sides: &[i32; 3], third: &[i32; 3], second: &[i32; 3], first: &[i32; 3]) -> [i32; 3] {
    std::array::from_fn(|axis| {
        (sides[0].wrapping_mul(first[axis]))
            .wrapping_add(sides[1].wrapping_mul(second[axis]))
            .wrapping_add(sides[2].wrapping_mul(third[axis]))
    })
}

/// Whether a box is outside the space on some axis. Touching counts as outside, as it does in the game's test.
fn is_clear(place: [i32; 3], corner: [i32; 3], sides: [i32; 3]) -> bool {
    (0..3).any(|axis| {
        let low = corner[axis].wrapping_add(sides[axis].min(0));
        let high = corner[axis].wrapping_add(sides[axis].max(0));
        high <= place[axis] || low >= place[axis].wrapping_add(PLACE[axis])
    })
}
