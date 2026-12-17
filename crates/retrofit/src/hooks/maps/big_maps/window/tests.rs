use super::*;

fn bounds(width: i32, height: i32) -> Bounds {
    Bounds::of([
        -width / 2,
        width - width / 2,
        -height / 2,
        height - height / 2,
    ])
    .expect("a world the engine holds")
}

#[test]
fn bounds_are_a_world_the_engine_holds() {
    assert_eq!(
        Bounds::of([-128, 128, -100, 100]),
        Some(Bounds {
            x: [-128, 128],
            y: [-100, 100]
        })
    );
    assert!(Bounds::of([-136, 136, -136, 136]).is_some());
    assert!(Bounds::of([0, 1, 5, 6]).is_some(), "one cell");
    for raw in [
        [-137, 0, 0, 1],
        [0, 137, 0, 1],
        [0, 1, -137, 0],
        [0, 1, 0, 137],
        [5, 5, 0, 1],
        [0, 1, 6, 5],
        [i32::MIN, i32::MAX, 0, 1],
        [0, 0, 0, 0],
    ] {
        assert_eq!(Bounds::of(raw), None, "{raw:?}");
    }
}

#[test]
fn only_a_world_past_64_cells_a_side_takes_the_window() {
    assert!(!bounds(32, 32).needs_window());
    assert!(!bounds(64, 64).needs_window());
    assert!(bounds(65, 64).needs_window());
    assert!(bounds(64, 65).needs_window());
    assert!(bounds(60, 200).needs_window());
    assert!(bounds(256, 256).needs_window());
    assert_eq!(bounds(60, 200).width(), 60);
    assert_eq!(bounds(60, 200).height(), 200);
}

#[test]
fn the_centre_is_the_target_kept_inside_the_world() {
    let world = Bounds::of([-128, 128, -30, 30]).expect("a world");
    assert_eq!(world.centre([5000.7, -1200.2]), (5000, -1200));
    assert_eq!(world.centre([9000.0, 0.0]), (8192, 0));
    assert_eq!(world.centre([-9000.0, -5000.0]), (-8192, -1920));
    assert_eq!(world.centre([0.0, 1920.0]), (0, 1920));
    assert_eq!(world.centre([f32::NAN, f32::INFINITY]), (0, 1920));
    assert_eq!(world.centre([f32::NEG_INFINITY, f32::NAN]), (-8192, 0));
    let east = Bounds::of([10, 20, 10, 20]).expect("a world");
    assert_eq!(east.centre([0.0, 0.0]), (640, 640), "the origin outside it");
}

/// A surface with both parts, each mode at its offset.
struct Surface {
    surface: Vec<u64>,
    ground: Vec<u32>,
    assets: Vec<u32>,
}

impl Surface {
    fn new(ground: i32, assets: i32) -> Self {
        let mut made = Self {
            surface: vec![0; 0x10],
            ground: vec![0; ground::MODE / 4 + 1],
            assets: vec![0; assets::MODE / 4 + 1],
        };
        made.ground[ground::MODE / 4] = ground as u32;
        made.assets[assets::MODE / 4] = assets as u32;
        made.surface[surface::GROUND / 8] = made.ground.as_mut_ptr() as u64;
        made.surface[surface::ASSETS / 8] = made.assets.as_mut_ptr() as u64;
        made
    }

    fn pointer(&mut self) -> *mut u8 {
        self.surface.as_mut_ptr().cast()
    }

    fn modes(&self) -> [i32; 2] {
        [
            self.ground[ground::MODE / 4] as i32,
            self.assets[assets::MODE / 4] as i32,
        ]
    }
}

#[test]
fn the_window_opens_the_parts_at_the_whole_map_and_closes_only_those() {
    let mut surface = Surface::new(WHOLE, WHOLE);
    let mut switched = Switched::default();
    // SAFETY: a surface as `open` reads one, on this thread alone.
    let opened = unsafe { switched.open(surface.pointer()) };
    assert_eq!(opened, [Opened::Switched, Opened::Switched]);
    assert_eq!(surface.modes(), [WINDOW, WINDOW]);
    assert!(switched.is_open());
    // SAFETY: as above.
    let again = unsafe { switched.open(surface.pointer()) };
    assert_eq!(
        again,
        [Opened::Unchanged, Opened::Unchanged],
        "the next frame finds them open"
    );
    // SAFETY: as above.
    unsafe { switched.close(surface.pointer()) };
    assert_eq!(surface.modes(), [WHOLE, WHOLE]);
    assert!(!switched.is_open());
}

#[test]
fn a_part_at_another_mode_or_at_the_window_is_left_as_it_is() {
    let mut surface = Surface::new(WINDOW, 2);
    let mut switched = Switched::default();
    // SAFETY: a surface as `open` reads one, on this thread alone.
    let opened = unsafe { switched.open(surface.pointer()) };
    assert_eq!(opened, [Opened::Unchanged, Opened::Other(2)]);
    assert_eq!(surface.modes(), [WINDOW, 2]);
    assert!(!switched.is_open());
    // SAFETY: as above.
    unsafe { switched.close(surface.pointer()) };
    assert_eq!(surface.modes(), [WINDOW, 2], "nothing of ours to close");
}

#[test]
fn a_surface_without_a_part_switches_the_other() {
    let mut surface = Surface::new(WHOLE, WHOLE);
    surface.surface[surface::GROUND / 8] = 0;
    let mut switched = Switched::default();
    // SAFETY: a surface as `open` reads one, on this thread alone.
    let opened = unsafe { switched.open(surface.pointer()) };
    assert_eq!(opened, [Opened::Unchanged, Opened::Switched]);
    assert_eq!(surface.modes(), [WHOLE, WINDOW]);
}

#[test]
fn closing_leaves_a_part_another_surface_holds_and_one_set_back_meanwhile() {
    let mut first = Surface::new(WHOLE, WHOLE);
    let mut switched = Switched::default();
    // SAFETY: a surface as `open` reads one, on this thread alone.
    unsafe { switched.open(first.pointer()) };
    first.assets[assets::MODE / 4] = 2;
    let mut second = Surface::new(WINDOW, WINDOW);
    // SAFETY: as above.
    unsafe { switched.close(second.pointer()) };
    assert_eq!(second.modes(), [WINDOW, WINDOW], "not ours");
    assert_eq!(
        first.modes(),
        [WINDOW, 2],
        "not closed through another surface"
    );
}
