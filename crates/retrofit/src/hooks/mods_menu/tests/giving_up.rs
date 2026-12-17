//! Menus the button waits for, and menus where it gives up.

use super::*;

#[test]
fn no_menu_yet_touches_nothing_and_buttons_not_there_yet_wait_said_once() {
    fresh();
    let hook = hook();
    let mut menu = FakeMenu::built();
    let built = menu.object[MENU_ROOT_OFFSET / 8];
    menu.object[MENU_ROOT_OFFSET / 8] = 0;
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert!(lines.is_empty(), "{lines:?}");

    let empty_root = widget(WIDGET_VTABLE, [0, 0, 1920, 1080], "empty root");
    menu.object[MENU_ROOT_OFFSET / 8] = empty_root as usize;
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert_eq!(lines, ["mods button: waits, the menu has no ButtonPanel"]);
    let empty_panel = widget(WIDGET_VTABLE, BUTTON_PANEL, "empty panel");
    add(empty_root, "ButtonPanel", empty_panel);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert!(lines.is_empty(), "said once a run: {lines:?}");

    menu.object[MENU_ROOT_OFFSET / 8] = built;
    menu.step(&hook);
    assert_eq!(calls(), button_made());
}

#[test]
fn buttons_with_no_room_between_them_wait() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    place(menu.exit, OPTIONS);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 2));
    assert_eq!(calls(), []);
    assert_eq!(
        lines,
        [format!(
            "mods button: waits, the menu's buttons are at {BUTTON_PANEL:?}, {OPTIONS:?} and {OPTIONS:?}, with no room \
             for one more"
        )]
    );
}

#[test]
fn a_game_widget_of_another_class_turns_the_button_off_for_the_run_and_says_why() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    // SAFETY: the fake EXIT GAME's storage, its vtable first.
    unsafe { menu.exit.cast::<usize>().write(TEXTBOX_VTABLE) };
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(calls(), []);
    assert_eq!(
        lines,
        [format!(
            "mods button: off for this run, the widget named Exit has the vtable {TEXTBOX_VTABLE:#x}, not Button's"
        )]
    );
}

#[test]
fn a_made_widget_of_another_class_turns_the_button_off_and_moves_nothing() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    MADE_VTABLE.set(Some(TEXTBOX_VTABLE));
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    assert_eq!(
        calls(),
        [
            Call::Make(s("Button"), s("MenuButton"), s("ButtonPanel"), EXIT),
            Call::Visible(s("Retrofit.ModsButton"), false),
        ]
    );
    assert_eq!(
        lines,
        [format!(
            "mods button: off for this run, MyGUI made a widget with the vtable {TEXTBOX_VTABLE:#x}, not Button's"
        )]
    );
    assert_eq!(coord(menu.exit), EXIT);
}

#[test]
fn a_click_that_cannot_be_watched_hides_the_button_and_moves_nothing() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    WATCH_REFUSES.set(true);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 3));
    let mut expected = button_made();
    expected.truncate(expected.len() - 2);
    expected.push(Call::Visible(s("Retrofit.ModsButton"), false));
    assert_eq!(calls(), expected);
    assert_eq!(
        lines,
        [
            "mods button: off for this run, the button's click slot holds 0x1, which starts [cc], not WidgetInput's \
          empty one"
        ]
    );
    assert_eq!(coord(menu.exit), EXIT);
}

/// The calls that remove the button from the menu, after the panel is hidden.
fn button_taken_back() -> Vec<Call> {
    vec![
        Call::Visible(s("Retrofit.ModsButton"), false),
        Call::Place(s("ButtonPanel"), BUTTON_PANEL),
        Call::Place(s("Exit"), EXIT),
    ]
}

#[test]
fn a_panel_part_that_fails_hides_the_panel_and_the_button_and_puts_exit_game_back() {
    let (hook, menu) = with_button();
    WATCH_REFUSES.set(true);
    CLICK.set(Some(menu.button()));
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 2));
    let mut expected = panel_made(&panel_1080p());
    expected.extend([
        Call::Visible(s("Retrofit.ModsDimmer"), false),
        Call::Visible(s("Retrofit.ModsPanel"), false),
    ]);
    expected.extend(button_taken_back());
    assert_eq!(calls(), expected);
    assert_eq!(coord(menu.exit), EXIT);
    assert_eq!(coord(menu.button_panel), BUTTON_PANEL);
    assert!(
        matches!(&lines[..], [line] if line.starts_with("mods button: off for this run, the button's click slot")),
        "{lines:?}"
    );
}

#[test]
fn a_dimmer_of_another_class_is_hidden_with_the_button_and_no_panel_is_made() {
    let (hook, menu) = with_button();
    MADE_VTABLE.set(Some(TEXTBOX_VTABLE));
    CLICK.set(Some(menu.button()));
    menu.steps(&hook, 2);
    let mut expected = vec![
        Call::Make(s("Widget"), s("WhiteSkin"), s("root"), panel_1080p().dimmer),
        Call::Overlapped(s("Retrofit.ModsDimmer")),
        Call::Visible(s("Retrofit.ModsDimmer"), false),
    ];
    expected.extend(button_taken_back());
    assert_eq!(calls(), expected);
}

/// Hides the panel and its dimmer.
fn panel_hidden() -> [Call; 2] {
    [
        Call::Visible(s("Retrofit.ModsPanel"), false),
        Call::Visible(s("Retrofit.ModsDimmer"), false),
    ]
}

#[test]
fn rebuilt_buttons_that_cannot_have_ours_take_the_panel_on_screen_out_of_sight() {
    let (hook, mut menu) = opened();
    menu.build_buttons();
    WATCH_REFUSES.set(true);
    menu.steps(&hook, 2);
    let calls = calls();
    assert_eq!(calls[calls.len() - 2..], panel_hidden(), "{calls:?}");
    assert_eq!(TAKEN.get(), Some(false), "Escape is the game's again");
}

#[test]
fn a_strangers_button_takes_our_panel_on_its_way_out_out_of_sight() {
    let (hook, mut menu) = opened();
    ESCAPE.set(true);
    menu.step_for(&hook, 0.05);
    calls();
    menu.build_buttons();
    add(
        menu.button_panel,
        "Retrofit.ModsButton",
        widget(BUTTON_VTABLE, EXIT, "stranger"),
    );
    menu.steps(&hook, 2);
    assert_eq!(calls(), panel_hidden(), "our button of before left alone");
}

#[test]
fn a_mods_button_or_panel_this_run_did_not_make_turns_the_button_off() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    add(
        menu.button_panel,
        "Retrofit.ModsButton",
        widget(BUTTON_VTABLE, EXIT, "stranger"),
    );
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 2));
    assert_eq!(calls(), []);
    assert_eq!(
        lines,
        ["mods button: off for this run, the menu has a MODS button this run did not make"]
    );

    let (hook, mut menu) = with_button();
    menu.build();
    add(
        menu.button_panel,
        "Retrofit.ModsButton",
        widget(BUTTON_VTABLE, EXIT, "stranger"),
    );
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 2));
    assert_eq!(
        calls(),
        [],
        "the button of the menu before may be gone with it: untouched"
    );
    assert_eq!(
        lines,
        ["mods button: off for this run, the menu has a MODS button this run did not make"]
    );

    let (hook, menu) = with_button();
    add(
        menu.root,
        "Retrofit.ModsPanel",
        widget(WIDGET_VTABLE, [0; 4], "stranger panel"),
    );
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 2));
    assert_eq!(
        calls(),
        button_taken_back(),
        "our button taken back, the stranger panel left alone"
    );
    assert_eq!(
        lines,
        ["mods button: off for this run, the menu has a MODS panel this run did not make"]
    );
}
