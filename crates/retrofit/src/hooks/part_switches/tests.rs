use super::*;

// The only test that touches the statics, so no other test sees them half-changed.
#[test]
fn a_changed_part_waits_for_a_restart_until_it_is_set_back() {
    let config = Config {
        outfit: false,
        ..Config::default()
    };
    begin(&config, PathBuf::from("unused.ini"));
    begin(&Config::default(), PathBuf::from("second.ini"));
    assert_eq!(INI.get(), Some(&PathBuf::from("unused.ini")), "begun once");
    assert_eq!(
        [Part::Optimization, Part::Outfit, Part::Maps].map(is_on),
        [true, false, true],
        "each part as the file said, the second begin changing nothing"
    );
    assert_eq!(status(Part::Outfit), Status::Off);
    set(Part::Maps, false);
    assert_eq!(status(Part::Maps), Status::OffAfterRestart);
    set(Part::Maps, true);
    assert_eq!(status(Part::Maps), Status::On);
    set(Part::Outfit, true);
    assert_eq!(status(Part::Outfit), Status::OnAfterRestart);
    // A real change would write the ini, which a test must not do; switching to the current value writes nothing.
    switch(Part::Outfit, true);
    assert_eq!(
        status(Part::Outfit),
        Status::OnAfterRestart,
        "a switch to what it is changes nothing"
    );
}

#[test]
fn each_part_has_a_place_of_its_own() {
    assert_eq!(Part::ALL.map(index), [0, 1, 2]);
}
