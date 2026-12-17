use super::*;

#[test]
fn each_world_the_editor_opens_is_said_once_with_what_it_takes() {
    let mut state = State::new();
    let (bounds, lines) = log::capture::lines(|| {
        [
            state.note([0; 4]),
            state.note([-128, 128, -128, 128]),
            state.note([-128, 128, -128, 128]),
            state.note([-16, 16, -16, 16]),
            state.note([-30, 30, -100, 100]),
            state.note([-200, 0, 0, 1]),
            state.note([0; 4]),
        ]
    });
    assert_eq!(
        bounds.map(|bounds| bounds.map(|bounds| (bounds.width(), bounds.height()))),
        [
            None,
            Some((256, 256)),
            Some((256, 256)),
            Some((32, 32)),
            Some((60, 200)),
            None,
            None
        ]
    );
    assert_eq!(
        lines,
        [
            "big maps: a 256 x 256 world in the editor; its ground and objects load round the camera",
            "big maps: a 32 x 32 world in the editor, drawn whole as the game draws it",
            "big maps: a 60 x 200 world in the editor; its ground and objects load round the camera",
            "big maps: the editor's bounds [-200, 0, 0, 1] are no world the engine holds; the game's drawing stays",
        ]
    );
}

#[test]
fn a_panic_of_ours_gives_the_fallback_and_turns_big_maps_off() {
    // BROKEN lasts for the whole process and other tests run in parallel, so the panic runs in a child process of
    // this test binary.
    const NAME: &str =
        "hooks::maps::big_maps::tests::a_panic_of_ours_gives_the_fallback_and_turns_big_maps_off";
    const IN_CHILD: &str = "RETROFIT_BIG_MAPS_PANIC_TEST_CHILD";
    if std::env::var_os(IN_CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().expect("the test binary"))
            .args(["--exact", NAME, "--test-threads=1"])
            .env(IN_CHILD, "1")
            .output()
            .expect("the child started");
        let out = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && out.contains("1 passed"),
            "the child: {}\n{out}",
            child.status
        );
        return;
    }
    let (value, lines) = log::capture::lines(|| {
        let first = guarded(7, || panic!("ours"));
        let second = guarded(8, || panic!("ours again"));
        (first, second, guarded(9, || 10))
    });
    assert_eq!(value, (7, 8, 10));
    assert_eq!(
        lines,
        ["big maps: off for this run, Retrofit's code panicked; the editor draws as the game does"]
    );
    assert!(BROKEN.load(Ordering::Relaxed));
}
