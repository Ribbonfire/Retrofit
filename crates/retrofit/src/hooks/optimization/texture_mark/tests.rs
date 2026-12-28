use super::*;

const FRAME: usize = 70;

fn mark(frame: usize, size: f32) -> Mark {
    Mark {
        frame: AtomicUsize::new(frame),
        size: AtomicU32::new(size.to_bits()),
    }
}

/// A level of two meshes with every kind of mark, one shared buffer, and the null pointers the game skips.
struct Model {
    resources: Vec<Resource>,
    textures: Vec<Texture>,
    named: Vec<*const Texture>,
    meshes: Vec<Mesh>,
    buffers: Vec<LevelBuffer>,
    level: Level,
}

fn model() -> Box<Model> {
    let resource = |frame, size| Resource {
        _before: [0; _],
        mark: mark(frame, size),
    };
    let texture = |frame, size| Texture {
        _before: [0; _],
        mark: mark(frame, size),
    };
    let mut model = Box::new(Model {
        resources: vec![
            resource(1, 0.0),
            resource(FRAME, 9.0),
            resource(2, 4.0),
            resource(FRAME, 0.0),
        ],
        textures: vec![texture(3, 0.0), texture(FRAME, 5.0)],
        named: Vec::new(),
        meshes: Vec::new(),
        buffers: Vec::new(),
        level: Level {
            first_mesh: ptr::null(),
            last_mesh: ptr::null(),
            _between: [0; _],
            first_buffer: ptr::null(),
            last_buffer: ptr::null(),
        },
    });
    let (resources, textures) = (model.resources.as_ptr(), model.textures.as_ptr());
    // SAFETY: within the vectors, which are not resized from here on.
    unsafe {
        model.named = vec![textures, ptr::null(), textures.add(1)];
        let named = model.named.as_ptr_range();
        let mesh = |own, buffers, first_texture, last_texture| Mesh {
            _before: [0; _],
            buffers,
            _between: [0; _],
            own,
            _then: [0; _],
            first_texture,
            last_texture,
            _after: [0; _],
        };
        model.meshes = vec![
            mesh(
                resources,
                [ptr::null(), resources.add(1), ptr::null(), ptr::null()],
                named.start,
                named.end,
            ),
            mesh(
                ptr::null(),
                [resources.add(1), ptr::null(), ptr::null(), resources.add(2)],
                named.end,
                named.end,
            ),
        ];
        model.buffers = vec![LevelBuffer {
            _before: 0,
            buffer: resources.add(3),
            _after: [0; _],
        }];
    }
    let (meshes, buffers) = (model.meshes.as_ptr_range(), model.buffers.as_ptr_range());
    model.level.first_mesh = meshes.start;
    model.level.last_mesh = meshes.end;
    model.level.first_buffer = buffers.start;
    model.level.last_buffer = buffers.end;
    model
}

impl Model {
    fn says(&self) -> Vec<(usize, f32)> {
        let marks = self.resources.iter().map(|resource| &resource.mark);
        marks
            .chain(self.textures.iter().map(|texture| &texture.mark))
            .map(|mark| {
                let size = f32::from_bits(mark.size.load(Ordering::Relaxed));
                (mark.frame.load(Ordering::Relaxed), size)
            })
            .collect()
    }
}

thread_local!(static BY_GAME: Cell<u32> = const { Cell::new(0) });

/// Stands in for the game's function: always writes the frame, and raises the size.
unsafe extern "C-unwind" fn game(level: *const Level, frame: usize, size: f32, _: u8) {
    BY_GAME.set(BY_GAME.get() + 1);
    // SAFETY: a level of the tests.
    unsafe {
        each_mark(level, |mark| {
            mark.frame.swap(frame, Ordering::AcqRel);
            mark.raise(frame, size);
        });
    }
}

/// A faulty game function that misses the level's last buffer.
unsafe extern "C-unwind" fn forgetful(level: *const Level, frame: usize, size: f32, what: u8) {
    // SAFETY: as above; the shorter level outlives the call.
    unsafe {
        let shorter = Level {
            last_buffer: (*level).first_buffer,
            ..ptr::read(level)
        };
        game(&shorter, frame, size, what);
    }
}

fn counts(counters: &TextureMarkCounters) -> [u64; 4] {
    [
        &counters.levels,
        &counters.left_out,
        &counters.equal,
        &counters.differed,
    ]
    .map(|counter| counter.get())
}

/// Marks a model at each size within one list and returns the counters.
fn list(list: &List, mode: LeverMode, by_game: MarkFn, model: &Model, sizes: &[f32]) -> [u64; 4] {
    let counters = TextureMarkCounters::new();
    within(list, mode, &counters, || {
        for &size in sizes {
            // SAFETY: a level of the tests, and functions that take one.
            unsafe { super::mark(by_game, list, &model.level, FRAME, size, ALL) };
        }
    });
    counts(&counters)
}

#[test]
fn a_level_ends_with_the_marks_the_game_makes() {
    for sizes in [
        &[3.0][..],
        &[3.0, 2.0, 7.0, 7.0, 6.0, 20.0],
        &[f32::NAN],
        &[f32::NAN, 3.0, f32::NAN, 1.0],
        &[0.0, -1.0],
    ] {
        let (ours, games) = (model(), model());
        let list_of_ours = List::new();
        list(&list_of_ours, LeverMode::On, game, &ours, sizes);
        for &size in sizes {
            // SAFETY: a level of the tests.
            unsafe { game(&games.level, FRAME, size, ALL) };
        }
        assert_eq!(ours.says(), games.says(), "{sizes:?}");
    }
}

#[test]
fn every_mark_of_a_level_gets_the_frame_and_the_larger_size() {
    let marked = [
        (FRAME, 3.0),
        (FRAME, 9.0),
        (FRAME, 4.0),
        (FRAME, 3.0),
        (FRAME, 3.0),
        (FRAME, 5.0),
    ];
    let model = model();
    list(&List::new(), LeverMode::On, game, &model, &[3.0]);
    assert_eq!(model.says(), marked);
    assert_eq!(BY_GAME.get(), 0);
}

#[test]
fn a_level_marked_at_this_size_or_a_larger_one_is_left_out() {
    let (list_here, model) = (List::new(), model());
    let sizes = [3.0, 2.0, 3.0, 7.0, 6.0];
    assert_eq!(
        list(&list_here, LeverMode::On, game, &model, &sizes),
        [5, 3, 0, 0]
    );
    assert_eq!(BY_GAME.get(), 0);
}

#[test]
fn the_next_list_marks_anew() {
    let (list_here, model) = (List::new(), model());
    list(&list_here, LeverMode::On, game, &model, &[3.0]);
    // The game resets the size between frames.
    model.textures[0].mark.size.store(0, Ordering::Relaxed);
    assert_eq!(
        list(&list_here, LeverMode::On, game, &model, &[3.0]),
        [1, 0, 0, 0]
    );
    assert_eq!(model.says()[4], (FRAME, 3.0));
}

#[test]
fn another_frame_marks_anew() {
    let mut marked = Marked::NONE;
    marked.list = 1;
    let model = model();
    assert!(!marked.holds(&model.level, FRAME, 3.0));
    assert!(marked.holds(&model.level, FRAME, 3.0));
    assert!(!marked.holds(&model.level, FRAME + 1, 3.0));
}

#[test]
fn outside_of_a_list_and_for_a_part_of_the_marks_the_game_marks() {
    let (list_here, model) = (List::new(), model());
    // SAFETY: a level of the tests.
    unsafe { super::mark(game, &list_here, &model.level, FRAME, 3.0, ALL) };
    assert_eq!(BY_GAME.get(), 1);
    let counters = TextureMarkCounters::new();
    within(&list_here, LeverMode::On, &counters, || {
        // SAFETY: as above.
        unsafe { super::mark(game, &list_here, &model.level, FRAME, 3.0, 2) };
    });
    assert_eq!(BY_GAME.get(), 2);
    assert_eq!(counts(&counters), [0; 4]);
    list(&list_here, LeverMode::Off, game, &model, &[3.0]);
    assert_eq!(BY_GAME.get(), 3);
}

#[test]
fn check_mode_has_the_game_mark_and_finds_a_mark_it_did_not_make() {
    let list_here = List::new();
    let sizes = [3.0, 2.0, 7.0];
    assert_eq!(
        list(&list_here, LeverMode::Check, game, &model(), &sizes),
        [3, 1, 3, 0]
    );
    assert_eq!(BY_GAME.get(), 3);
    assert_eq!(
        list(&list_here, LeverMode::Check, forgetful, &model(), &sizes),
        [3, 1, 0, 3]
    );
}

#[test]
fn check_mode_finds_a_size_taken_away_while_a_list_is_made() {
    let (list_here, model) = (List::new(), model());
    let counters = TextureMarkCounters::new();
    within(&list_here, LeverMode::Check, &counters, || {
        // SAFETY: a level of the tests.
        let mark = || unsafe { super::mark(game, &list_here, &model.level, FRAME, 3.0, ALL) };
        mark();
        model.textures[0].mark.size.store(0, Ordering::Relaxed);
        mark();
    });
    assert_eq!(counts(&counters), [2, 1, 1, 1]);
}
