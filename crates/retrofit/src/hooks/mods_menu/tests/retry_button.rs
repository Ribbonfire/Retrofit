//! The RETRY UPDATE button under MODS, shown while an update is offered for a retry.

use super::*;

const UNDER_MODS: [i32; 4] = [73, 311, 312, 63];
const TWO_LOWER: [i32; 4] = [73, 372, 312, 63];

/// The calls that create both buttons, in order.
fn both_made() -> Vec<Call> {
    let mut made = button_made();
    made.truncate(made.len() - 2);
    let button = || s("Retrofit.RetryButton");
    made.extend([
        Call::Make(s("Button"), s("MenuButton"), s("ButtonPanel"), UNDER_MODS),
        // Extends to the button's right edge, past the game's own caption area.
        Call::Make(s("TextBox"), s("TextBox"), button(), [73, 6, 239, 51]),
        Call::Font(s("TextBox2"), s("SM_ButtonLarge")),
        Call::Align(s("TextBox2"), 2),
        Call::Input(s("TextBox2"), false),
        Call::Input(s("TextBox2"), false),
        Call::Write(s("TextBox2"), s("RETRY UPDATE")),
        Call::TextColour(s("TextBox2"), panel::CAPTION_COLOUR),
        Call::Make(s("ImageBox"), s("ImageBox"), button(), [31, 17, 26, 26]),
        Call::Input(s("ImageBox2"), false),
        Call::Input(s("ImageBox2"), false),
        Call::Texture(s("ImageBox2"), s("gui_controller_loop.png")),
        Call::Colour(s("ImageBox2"), panel::CAPTION_COLOUR),
        Call::Watch(button()),
        Call::Place(s("ButtonPanel"), [0, 489, 385, 435]),
        Call::Place(s("Exit"), TWO_LOWER),
    ]);
    made
}

/// The button removed and EXIT GAME back under MODS.
fn taken_out() -> [Call; 3] {
    [
        Call::Visible(s("Retrofit.RetryButton"), false),
        Call::Place(s("ButtonPanel"), [0, 489, 385, 374]),
        Call::Place(s("Exit"), UNDER_MODS),
    ]
}

/// Asserts that `calls` create the MODS button in a rebuilt menu and nothing else. Its widgets are numbered
/// differently from the first menu's.
fn only_mods_made(calls: &[Call]) {
    assert_eq!(calls.len(), button_made().len(), "{calls:?}");
    assert!(calls.contains(&Call::Watch(s("Retrofit.ModsButton"))));
    assert_eq!(calls.last(), Some(&Call::Place(s("Exit"), UNDER_MODS)));
}

/// A menu with both buttons created, and the hook that created them.
fn with_both() -> (Hook, FakeMenu) {
    fresh();
    OFFERED.set(true);
    let hook = hook();
    let menu = FakeMenu::built();
    menu.step(&hook);
    (hook, menu)
}

#[test]
fn a_version_offered_puts_the_button_under_mods_and_exit_game_two_steps_down() {
    fresh();
    OFFERED.set(true);
    let hook = hook();
    let menu = FakeMenu::built();
    let ((), lines) = log::capture::lines(|| menu.step(&hook));
    assert_eq!(calls(), both_made());
    assert_eq!(
        lines,
        [
            "mods button: made in EXIT GAME's place, EXIT GAME one step lower",
            "retry button: made under MODS, EXIT GAME one more step lower"
        ]
    );
    menu.steps(&hook, 5);
    assert_eq!(calls(), [], "nothing changed");
    assert_eq!(PRESSED.get(), 0);
}

#[test]
fn a_click_starts_the_version_again_once_and_the_button_goes() {
    let (hook, menu) = with_both();
    calls();
    CLICK.set(Some(menu.retry()));
    menu.step(&hook);
    assert_eq!(PRESSED.get(), 1);
    assert_eq!(calls(), [], "the MODS panel stays closed");
    menu.step(&hook);
    assert_eq!(calls(), taken_out());
    CLICK.set(Some(menu.retry()));
    menu.steps(&hook, 3);
    assert_eq!(calls(), [], "gone once");
    assert_eq!(PRESSED.get(), 1, "a hidden button takes no click");
}

#[test]
fn an_offer_that_ends_takes_the_button_out_and_mods_still_opens_its_panel() {
    let (hook, menu) = with_both();
    FOCUSED.set(Some(menu.retry()));
    menu.step(&hook);
    calls();
    OFFERED.set(false);
    CLICK.set(Some(menu.retry()));
    menu.step(&hook);
    assert_eq!(calls(), taken_out(), "and is not unlit on its way");
    assert_eq!(PRESSED.get(), 0, "a click as the offer ended");
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert!(hook.state.lock().expect("the state").open);
    OFFERED.set(false);
    let rebuilt = FakeMenu::built();
    calls();
    rebuilt.step(&hook);
    only_mods_made(&calls());
}

#[test]
fn a_rebuilt_menu_gets_the_button_again_while_the_version_is_offered() {
    let (hook, _) = with_both();
    let rebuilt = FakeMenu::built();
    calls();
    rebuilt.step(&hook);
    assert!(calls().contains(&Call::Watch(s("Retrofit.RetryButton"))));
    assert_eq!(coord(rebuilt.exit), TWO_LOWER);
    CLICK.set(Some(rebuilt.retry()));
    rebuilt.step(&hook);
    assert_eq!(PRESSED.get(), 1);
}

#[test]
fn an_offer_that_ends_as_the_menu_is_rebuilt_leaves_the_old_menus_button_alone() {
    let (hook, _) = with_both();
    let rebuilt = FakeMenu::built();
    calls();
    OFFERED.set(false);
    rebuilt.steps(&hook, 2);
    only_mods_made(&calls());
}

#[test]
fn the_button_goes_by_the_places_of_a_view_resized_since() {
    let (hook, menu) = with_both();
    let half = |widget| coord(widget).map(|side| side / 2);
    let mods = menu.button();
    let places =
        [mods, menu.retry(), menu.exit, menu.button_panel].map(|widget| (widget, half(widget)));
    for (widget, place) in places {
        fakes::place(widget, place);
    }
    calls();
    OFFERED.set(false);
    menu.step(&hook);
    let [_, (_, left), (_, exit), (_, panel)] = places;
    let [x, y, width, height] = panel;
    let up = exit[1] - left[1];
    assert_eq!(
        calls()[1..],
        [
            Call::Place(s("ButtonPanel"), [x, y, width, height - up]),
            Call::Place(s("Exit"), left),
        ]
    );
}

#[test]
fn the_mouse_lights_the_button_it_is_on_alone() {
    let (hook, menu) = with_both();
    calls();
    FOCUSED.set(Some(menu.retry()));
    menu.steps(&hook, 2);
    let lit = |caption: &str, icon: &str, tint| {
        [
            Call::TextColour(s(caption), panel::CAPTION_LIT),
            Call::Colour(s(icon), tint),
        ]
    };
    assert_eq!(calls(), lit("TextBox2", "ImageBox2", panel::CAPTION_LIT));
    FOCUSED.set(Some(menu.button()));
    menu.steps(&hook, 2);
    let mut moved = lit("TextBox1", "ImageBox1", panel::ICON_LIT)
        .into_iter()
        .collect::<Vec<_>>();
    moved.extend([
        Call::TextColour(s("TextBox2"), panel::CAPTION_COLOUR),
        Call::Colour(s("ImageBox2"), panel::CAPTION_COLOUR),
    ]);
    assert_eq!(calls(), moved);
}

#[test]
fn a_retry_button_that_cannot_be_made_costs_only_itself() {
    fresh();
    OFFERED.set(true);
    WATCH_REFUSED.set(Some("Retrofit.RetryButton"));
    let hook = hook();
    let menu = FakeMenu::built();
    let ((), lines) = log::capture::lines(|| menu.step(&hook));
    assert!(calls().contains(&Call::Visible(s("Retrofit.RetryButton"), false)));
    assert_eq!(coord(menu.exit), UNDER_MODS, "room for MODS alone");
    assert!(!OFFERED.get(), "the popup does not send the player to it");
    assert!(
        matches!(&lines[..], [_, line] if line.starts_with("retry button: none, ")),
        "{lines:?}"
    );
    menu.steps(&hook, 3);
    assert_eq!(calls(), [], "not tried again in this menu");
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert!(hook.state.lock().expect("the state").open, "MODS works");
}

#[test]
fn giving_up_takes_both_buttons_out_and_puts_exit_game_back() {
    let (hook, menu) = with_both();
    calls();
    WATCH_REFUSED.set(Some("SecondaryButton1"));
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    let calls = calls();
    assert_eq!(
        calls[calls.len() - 4..],
        [
            Call::Visible(s("Retrofit.ModsButton"), false),
            Call::Visible(s("Retrofit.RetryButton"), false),
            Call::Place(s("ButtonPanel"), BUTTON_PANEL),
            Call::Place(s("Exit"), EXIT),
        ]
    );
    assert!(!OFFERED.get());
}
