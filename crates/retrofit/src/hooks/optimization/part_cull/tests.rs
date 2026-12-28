use std::cell::Cell;
use std::mem::MaybeUninit;
use std::sync::atomic::AtomicU32;

use super::*;
use crate::game::cull::{Bounds, Found, GroupList, Planes, Renderer, Sphere, View, Views};
use crate::hooks::optimization::test_choices::Choices;

thread_local! {
    static GAME_CALLS: Cell<usize> = const { Cell::new(0) };
    /// Makes the model drop the last part of its list.
    static ONE_SHORT: Cell<bool> = const { Cell::new(false) };
}

// The game's test of a part, after its disassembly: one plane at a time for the sphere, then one corner at a time.
fn model_sees(planes: &Planes, sphere: &Sphere, bounds: &Bounds) -> bool {
    for plane in planes {
        let left = sphere[1] * plane[1] + sphere[0] * plane[0];
        let right = sphere[2] * plane[2] + plane[3];
        // `comiss` and `jb`: an unordered comparison (NaN) also rejects.
        if left + right < sphere[3] || (left + right).is_nan() || sphere[3].is_nan() {
            return false;
        }
    }
    'planes: for plane in planes {
        for (y, z) in [(1, 2), (1, 5), (4, 2), (4, 5)] {
            let sum = (bounds[z] * plane[2] + plane[3]) + bounds[y] * plane[1];
            for x in [0, 3] {
                if sum + bounds[x] * plane[0] >= 0.0 {
                    continue 'planes;
                }
            }
        }
        return false;
    }
    true
}

// The game's task function, after its disassembly: every group in sight, part by part, appending each visible part on
// its own.
unsafe extern "C-unwind" fn model<G: Group>(task: *const Task) {
    GAME_CALLS.set(GAME_CALLS.get() + 1);
    // SAFETY: the test's live task.
    unsafe {
        let job = &(*task).job;
        let (held, groups) = G::of(&**job.renderer);
        if held == 0 {
            return;
        }
        let list = &*job.in_sight;
        let mut names = Vec::new();
        for entry in 0..list.len.min(list.room) {
            let group = *list.groups.add(entry as usize);
            let (parts, spheres, bounds) = (*groups.add(group as usize)).parts();
            let view = &*(*job.views).views.add(entry as usize);
            for part in 0..parts {
                let at = part as usize;
                if model_sees(&view.planes, &*spheres.add(at), &*bounds.add(at)) {
                    names.push(G::name(part, group, entry));
                }
            }
        }
        if ONE_SHORT.get() {
            names.pop();
        }
        for name in names {
            G::found(&*job.views).append(&[name]);
        }
    }
}

#[derive(Clone, Default)]
struct Parts {
    spheres: Vec<Sphere>,
    bounds: Vec<Bounds>,
}

/// A renderer's groups of one kind, the groups in sight, and the size of the list to fill.
struct Scene {
    groups: Vec<Parts>,
    in_sight: Vec<u32>,
    planes: Vec<Planes>,
    room: u32,
    held: u32,
    already: u32,
}

/// Builds the game's structs for one kind of group.
trait TestGroup: Group + 'static {
    fn new(parts: &Parts) -> Self;
    fn hang(renderer: &mut Renderer, held: u32, groups: *const Self);
    fn fill(views: &mut Views, found: Found<Self::Part>);
}

fn zeroed<T>() -> T {
    // SAFETY: only used for the game's structs of numbers and raw pointers, for which all-zero bytes are valid.
    unsafe { MaybeUninit::zeroed().assume_init() }
}

impl TestGroup for WideGroup {
    fn new(parts: &Parts) -> Self {
        let mut group: Self = zeroed();
        group.parts = parts.spheres.len() as u32;
        group.spheres = parts.spheres.as_ptr();
        group.bounds = parts.bounds.as_ptr();
        group
    }

    fn hang(renderer: &mut Renderer, held: u32, groups: *const Self) {
        renderer.wide_parts = held;
        renderer.wide = groups;
    }

    fn fill(views: &mut Views, found: Found<u64>) {
        views.wide = found;
    }
}

impl TestGroup for NarrowGroup {
    fn new(parts: &Parts) -> Self {
        let mut group: Self = zeroed();
        group.parts = parts.spheres.len() as u32;
        group.spheres = parts.spheres.as_ptr();
        group.bounds = parts.bounds.as_ptr();
        group
    }

    fn hang(renderer: &mut Renderer, held: u32, groups: *const Self) {
        renderer.narrow_parts = held;
        renderer.narrow = groups;
    }

    fn fill(views: &mut Views, found: Found<u32>) {
        views.narrow = found;
    }
}

impl Scene {
    // Runs one task on the scene, with `already` parts in the list beforehand, and returns the parts it appended.
    fn run<G: TestGroup>(&self, mode: LeverMode, counters: &PartCullCounters) -> Vec<G::Part> {
        let groups: Vec<G> = self.groups.iter().map(G::new).collect();
        let mut renderer: Renderer = zeroed();
        G::hang(&mut renderer, self.held, groups.as_ptr());
        let renderer = &raw const renderer;
        let in_sight = GroupList {
            groups: self.in_sight.as_ptr(),
            len: self.in_sight.len() as u32,
            room: self.in_sight.len() as u32,
        };
        let seen: Vec<View> = self
            .planes
            .iter()
            .map(|planes| {
                let mut view: View = zeroed();
                view.planes = *planes;
                view
            })
            .collect();
        let mut list = vec![G::name(7, 7, 7); self.room as usize];
        let mut views: Views = zeroed();
        views.views = seen.as_ptr();
        G::fill(
            &mut views,
            Found {
                parts: list.as_mut_ptr(),
                len: AtomicU32::new(self.already),
                room: self.room,
            },
        );
        let mut task: Task = zeroed();
        task.job = Job {
            renderer: &raw const renderer,
            in_sight: &raw const in_sight,
            views: &raw const views,
        };
        // SAFETY: the task is laid out as the game's, and everything it points at lives to the end of this function.
        unsafe { run::<G>(&raw const task, model::<G>, mode, counters) };
        // SAFETY: as above, and the run is over.
        unsafe { G::found(&views).since(self.already) }.to_vec()
    }
}

// A value in the range, or with `odd` now and then one that sums or comparisons treat specially.
fn value(choices: &mut Choices, low: f32, high: f32, odd: bool) -> f32 {
    const ODD: [f32; 10] = [
        0.0,
        -0.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN_POSITIVE,
        1e-42,
        1e19,
        -1e25,
    ];
    if odd && choices.below(20) == 0 {
        return ODD[choices.below(ODD.len())];
    }
    low + (high - low) * (choices.below(1 << 20) as f32 / (1 << 20) as f32)
}

fn random_parts(choices: &mut Choices, count: usize, odd: bool) -> Parts {
    let mut parts = Parts::default();
    for _ in 0..count {
        let centre = [0; 3].map(|_| value(choices, -5.0, 5.0, odd));
        let mut reach = || value(choices, -0.2, 1.0, odd);
        parts.bounds.push([
            centre[0] - reach(),
            centre[1] - reach(),
            centre[2] - reach(),
            centre[0] + reach(),
            centre[1] + reach(),
            centre[2] + reach(),
        ]);
        let [x, y, z] = centre;
        parts
            .spheres
            .push([x, y, z, value(choices, -3.0, 1.0, odd)]);
    }
    parts
}

fn random_planes(choices: &mut Choices, odd: bool) -> Planes {
    [0; 6].map(|_| {
        let [a, b, c] = [0; 3].map(|_| value(choices, -1.0, 1.0, odd));
        [a, b, c, value(choices, -1.0, 9.0, odd)]
    })
}

fn random_scene(choices: &mut Choices, odd: bool) -> Scene {
    let groups: Vec<Parts> = (0..1 + choices.below(4))
        .map(|_| {
            let count = choices.below(40);
            random_parts(choices, count, odd)
        })
        .collect();
    let in_sight: Vec<u32> = (0..choices.below(5))
        .map(|_| choices.below(groups.len()) as u32)
        .collect();
    let planes = in_sight
        .iter()
        .map(|_| random_planes(choices, odd))
        .collect();
    Scene {
        groups,
        in_sight,
        planes,
        room: 400,
        held: 1,
        already: choices.below(3) as u32,
    }
}

// One group whose parts are all visible.
fn scene_in_sight(parts: usize) -> Scene {
    Scene {
        groups: vec![Parts {
            spheres: vec![[0.0, 0.0, 0.0, -1.0]; parts],
            bounds: vec![[-0.5, -0.5, -0.5, 0.5, 0.5, 0.5]; parts],
        }],
        in_sight: vec![0],
        planes: vec![[[1.0, 0.0, 0.0, 10.0]; 6]],
        room: parts as u32,
        held: 1,
        already: 0,
    }
}

#[test]
fn the_lists_are_the_game_s_for_random_parts_and_for_numbers_that_are_odd() {
    let counters = PartCullCounters::new();
    let mut found = 0;
    for seed in 0..3000 {
        let mut choices = Choices::new(seed);
        let scene = random_scene(&mut choices, seed % 2 == 1);
        let game = scene.run::<WideGroup>(LeverMode::Off, &counters);
        assert_eq!(
            scene.run::<WideGroup>(LeverMode::On, &counters),
            game,
            "wide, seed {seed}"
        );
        found += game.len();
        let game = scene.run::<NarrowGroup>(LeverMode::Off, &counters);
        assert_eq!(
            scene.run::<NarrowGroup>(LeverMode::On, &counters),
            game,
            "narrow, seed {seed}"
        );
    }
    assert!(found > 3000, "the views saw {found} parts");
    assert_eq!(counters.tasks.get(), 6000);
}

#[test]
fn a_view_with_an_odd_plane_and_a_group_of_any_length_get_the_game_s_answer() {
    for (parts, plane) in [
        (0, 0.0),
        (1, 0.0),
        (3, 0.0),
        (5, 0.0),
        (9, f32::NAN),
        (9, 1e30),
    ] {
        let mut scene = scene_in_sight(parts);
        scene.planes[0][3][1] = plane;
        let counters = PartCullCounters::new();
        let game = scene.run::<NarrowGroup>(LeverMode::Off, &counters);
        assert_eq!(scene.run::<NarrowGroup>(LeverMode::On, &counters), game);
        assert_eq!(game.len(), if plane.is_nan() { 0 } else { parts });
    }
}

#[test]
fn a_part_is_named_by_its_index_its_group_and_for_a_wide_group_the_entry() {
    let mut scene = scene_in_sight(2);
    scene.groups.insert(0, Parts::default());
    scene.in_sight = vec![0, 1];
    scene.planes.push(scene.planes[0]);
    let counters = PartCullCounters::new();
    assert_eq!(
        scene.run::<WideGroup>(LeverMode::On, &counters),
        [1 << 32 | 1 << 18, 1 << 32 | 1 << 18 | 1]
    );
    assert_eq!(
        scene.run::<NarrowGroup>(LeverMode::On, &counters),
        [1 << 18, 1 << 18 | 1]
    );
}

#[test]
fn more_parts_than_a_batch_holds_all_reach_the_list_in_order() {
    let parts = 2 * BATCH + 3;
    let counters = PartCullCounters::new();
    let list = scene_in_sight(parts).run::<NarrowGroup>(LeverMode::On, &counters);
    assert!(list.into_iter().eq(0..parts as u32));
    assert_eq!(counters.tested.get(), parts as u64);
    assert_eq!(counters.seen.get(), parts as u64);
}

#[test]
fn a_list_without_room_takes_what_fits() {
    let mut scene = scene_in_sight(9);
    scene.room = 6;
    let counters = PartCullCounters::new();
    for mode in [LeverMode::Off, LeverMode::On, LeverMode::Check] {
        let list = scene.run::<NarrowGroup>(mode, &counters);
        assert_eq!(list, [0, 1, 2, 3, 4, 5]);
    }
    assert_eq!((counters.equal.get(), counters.differed.get()), (1, 0));
}

#[test]
fn a_renderer_that_holds_no_part_of_the_kind_lists_none() {
    let mut scene = scene_in_sight(9);
    scene.held = 0;
    let counters = PartCullCounters::new();
    for mode in [LeverMode::Off, LeverMode::On, LeverMode::Check] {
        assert_eq!(scene.run::<WideGroup>(mode, &counters), []);
    }
}

#[test]
fn check_mode_keeps_the_game_s_list_and_counts_whether_ours_is_the_same() {
    let counters = PartCullCounters::new();
    let scene = scene_in_sight(9);
    assert_eq!(
        scene.run::<NarrowGroup>(LeverMode::Check, &counters).len(),
        9
    );
    assert_eq!((counters.equal.get(), counters.differed.get()), (1, 0));
    ONE_SHORT.set(true);
    let list = scene.run::<NarrowGroup>(LeverMode::Check, &counters);
    ONE_SHORT.set(false);
    assert_eq!(list.len(), 8);
    assert_eq!((counters.equal.get(), counters.differed.get()), (1, 1));
}

#[test]
fn only_on_mode_leaves_the_game_s_function_out() {
    let counters = PartCullCounters::new();
    let scene = scene_in_sight(9);
    let calls = |mode| {
        GAME_CALLS.set(0);
        scene.run::<WideGroup>(mode, &counters);
        GAME_CALLS.get()
    };
    assert_eq!(calls(LeverMode::Off), 1);
    assert_eq!(counters.tasks.get(), 0);
    assert_eq!(calls(LeverMode::Check), 1);
    assert_eq!(calls(LeverMode::On), 0);
}
