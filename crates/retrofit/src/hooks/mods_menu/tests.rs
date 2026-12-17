mod expected;
mod fakes;
mod giving_up;
mod retry_button;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use self::expected::*;
use self::fakes::*;
use super::body::Body;
use super::fixtures::{NOW, previewed, ready, titled};
use super::game_menu::coord_of;
use super::redraw::Effect;
use super::*;
use crate::game::build::{
    MENU_ROOT_OFFSET, TEXTBOX_SET_FONT_SLOT, TEXTBOX_SET_TEXT_ALIGN_SLOT, WIDGET_COORD_OFFSET,
    WIDGET_INPUT_OFFSET,
};
use crate::hooks::msvc::MsvcString;
use crate::pictures::Preview;

#[test]
fn the_button_takes_exit_games_place_with_its_caption_and_icon_and_exit_game_moves_one_step_down() {
    fresh();
    let hook = hook();
    let menu = FakeMenu::built();
    let ((), lines) = log::capture::lines(|| menu.step(&hook));
    assert_eq!(calls(), button_made());
    assert_eq!(
        lines,
        ["mods button: made in EXIT GAME's place, EXIT GAME one step lower"]
    );
    assert_eq!(coord(menu.exit), [73, 311, 312, 63]);
    let ((), lines) = log::capture::lines(|| menu.steps(&hook, 5));
    assert_eq!(calls(), [], "nothing changed");
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn a_click_on_the_button_makes_the_panel_once_and_close_or_escape_hide_it() {
    let (hook, menu) = with_button();
    CLICK.set(Some(menu.button()));
    let ((), lines) = log::capture::lines(|| menu.step(&hook));
    let made = calls();
    let header = panel_made(&panel_1080p());
    assert_eq!(made[..header.len()], header[..]);
    let (body, pose) = made.split_at(made.len() - 2);
    assert_body_made(&body[header.len()..], &opened_body());
    assert_eq!(pose, way_in_begins(), "made where the way in begins");
    assert_eq!(lines, ["mods panel: made"]);
    assert_eq!(reads(), Vec::<String>::new(), "closed as the frame began");
    menu.step(&hook);
    assert_eq!(calls(), landed());
    reads();
    menu.steps(&hook, 3);
    assert_eq!(calls(), [], "open, nothing changed");
    assert_eq!(
        reads(),
        ["EditBoxEmpty1"; 3],
        "the search read once a frame"
    );

    CLICK.set(Some(menu.close()));
    menu.step(&hook);
    assert_eq!(calls(), out_of_sight(), "out in one long frame");
    reads();
    CLICK.set(Some(menu.close()));
    menu.step(&hook);
    assert_eq!(calls(), [], "CLOSE does nothing to a hidden panel");
    assert_eq!(reads(), Vec::<String>::new(), "nothing read while closed");

    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(calls(), shown_again(), "shown again, not made again");
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(
        calls(),
        landed(),
        "the button does nothing to an open panel"
    );

    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(calls(), out_of_sight());
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(calls(), shown_again());
    menu.steps(&hook, 3);
    assert_eq!(calls(), landed(), "Escape held down closes once");
    ESCAPE.set(false);
    menu.step(&hook);
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(calls(), out_of_sight());
    ESCAPE.set(false);
    menu.step(&hook);
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(calls(), [], "Escape does nothing to a hidden panel");
}

#[test]
fn an_escape_that_closes_the_steam_overlay_leaves_the_panel_open_and_the_next_one_closes_it() {
    let (hook, menu) = opened();
    OVERLAY.set(true);
    menu.steps(&hook, 2);
    ESCAPE.set(true);
    menu.step(&hook);
    OVERLAY.set(false);
    menu.steps(&hook, 3);
    assert_eq!(calls(), [], "pressed in the overlay, held past its closing");
    ESCAPE.set(false);
    menu.step(&hook);
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(calls(), out_of_sight());
}

#[test]
fn an_escape_the_overlay_hides_a_few_frames_past_its_closing_leaves_the_panel_open() {
    let (hook, menu) = opened();
    OVERLAY.set(true);
    menu.step_for(&hook, 0.02);
    OVERLAY.set(false);
    menu.step_for(&hook, 0.02);
    ESCAPE.set(true);
    menu.step_for(&hook, 0.02);
    menu.steps(&hook, 2);
    assert_eq!(calls(), [], "held on");
    ESCAPE.set(false);
    menu.step_for(&hook, 0.02);
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(calls(), out_of_sight(), "a press of the panel's own");
}

#[test]
fn an_escape_the_overlay_hides_until_it_closes_leaves_the_panel_open() {
    let (hook, menu) = opened();
    OVERLAY.set(true);
    menu.step(&hook);
    OVERLAY.set(false);
    ESCAPE.set(true);
    menu.steps(&hook, 2);
    assert_eq!(calls(), []);
}

#[test]
fn the_first_rows_pictures_are_asked_for_at_the_menu_once_the_list_is_there() {
    let (hook, menu) = with_button();
    menu.step(&hook);
    assert_eq!(PICTURES_OPENED.get(), 0, "no list yet");
    SNAPSHOT.set(previewed(ready(30)));
    menu.step(&hook);
    let first = [1, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(|id| format!("preview {id}"));
    assert_eq!(AHEAD.take(), first, "the first 11 rows, item 2 without one");
    menu.steps(&hook, 2);
    assert_eq!((PICTURES_OPENED.get(), AHEAD.take().len()), (1, 0), "once");
}

#[test]
fn the_pictures_are_opened_with_the_panel_and_put_in_once_they_are_ready() {
    let (hook, menu) = with_button();
    SNAPSHOT.set(previewed(ready(3)));
    menu.step(&hook);
    PICTURES_OPENED.set(0);
    CLICK.set(Some(menu.button()));
    menu.steps(&hook, 3);
    assert_eq!(PICTURES_OPENED.get(), 1);
    calls();
    PICTURES_READY.set(true);
    menu.step(&hook);
    let textures: Vec<String> = calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Texture(_, texture) => Some(texture),
            _ => None,
        })
        .collect();
    assert_eq!(
        textures,
        ["preview 1 Row", "preview 3 Row"].map(picture_folder::texture)
    );
    menu.steps(&hook, 2);
    assert_eq!(calls(), [], "put in once");
    CLICK.set(Some(menu.close()));
    menu.step(&hook);
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(PICTURES_OPENED.get(), 2, "each opening");
}

#[test]
fn the_mouse_on_the_button_lights_its_caption_and_icon_as_the_games_own_and_leaving_it_unlights_them()
 {
    let (hook, menu) = with_button();
    FOCUSED.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(
        calls(),
        [
            Call::TextColour(s("TextBox1"), panel::CAPTION_LIT),
            Call::Colour(s("ImageBox1"), panel::ICON_LIT),
        ]
    );
    menu.steps(&hook, 2);
    assert_eq!(calls(), [], "lit once");
    FOCUSED.set(Some(menu.exit));
    menu.step(&hook);
    assert_eq!(
        calls(),
        [
            Call::TextColour(s("TextBox1"), panel::CAPTION_COLOUR),
            Call::Colour(s("ImageBox1"), panel::ICON_UNLIT),
        ],
        "the mouse on another widget unlights it"
    );
    FOCUSED.set(None);
    menu.step(&hook);
    assert_eq!(calls(), []);
}

#[test]
fn a_rebuilt_menus_new_button_starts_unlit_and_lights_from_the_next_frame() {
    let (hook, menu) = with_button();
    FOCUSED.set(Some(menu.button()));
    menu.step(&hook);
    calls();
    let rebuilt = FakeMenu::built();
    rebuilt.step(&hook);
    let lit = |calls: &[Call]| {
        calls
            .iter()
            .filter(|call| matches!(call, Call::TextColour(_, colour) | Call::Colour(_, colour) if *colour == panel::CAPTION_LIT || *colour == panel::ICON_LIT))
            .count()
    };
    let made = calls();
    assert!(
        made.contains(&Call::Watch(s("Retrofit.ModsButton"))),
        "a new button"
    );
    assert_eq!(
        lit(&made),
        0,
        "made unlit, nothing lit in the frame it is made"
    );
    FOCUSED.set(Some(rebuilt.button()));
    rebuilt.step(&hook);
    assert_eq!(lit(&calls()), 2, "its caption and icon lit");
}

#[test]
fn escape_is_the_panels_while_it_is_open_and_the_games_once_it_closes_or_the_button_gives_up() {
    let (hook, menu) = with_button();
    assert_eq!(
        GUARDS.get(),
        1,
        "the guard is put in once, at the first frame"
    );
    assert_eq!(TAKEN.get(), Some(false));
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(TAKEN.get(), Some(true), "taken as the panel opens");
    menu.steps(&hook, 2);
    assert_eq!(TAKEN.get(), Some(true), "said again each frame");
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(TAKEN.get(), Some(true), "closed, with the key still down");
    menu.steps(&hook, 2);
    assert_eq!(TAKEN.get(), Some(true), "its repeats are not the game's");
    ESCAPE.set(false);
    menu.step(&hook);
    assert_eq!(TAKEN.get(), Some(false), "the game's once the key is up");
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(TAKEN.get(), Some(false), "the next press is the game's");
    ESCAPE.set(false);
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(TAKEN.get(), Some(true));
    hook.give_up("a test");
    assert_eq!(
        TAKEN.get(),
        Some(false),
        "the game's once the button gives up"
    );
    menu.steps(&hook, 2);
    assert_eq!(
        TAKEN.get(),
        Some(false),
        "a button given up says nothing more"
    );
    assert_eq!(GUARDS.get(), 1);
}

#[test]
fn escape_with_the_sort_menu_open_closes_the_menu_and_leaves_the_panel() {
    let (hook, menu) = with_button();
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    CLICK.set(Some(button_for(&hook, Target::SortMenu, true)));
    menu.step(&hook);
    calls();
    ESCAPE.set(true);
    menu.step(&hook);
    assert!(
        !calls().contains(&Call::Visible(s("Retrofit.ModsPanel"), false)),
        "the panel stays"
    );
    assert!(!hook.state.lock().expect("the state").choices.menu_open);
    button_for(&hook, Target::Menu, false);
    ESCAPE.set(false);
    menu.step(&hook);
    ESCAPE.set(true);
    menu.step(&hook);
    assert_eq!(calls(), out_of_sight(), "a second Escape closes the panel");
}

#[test]
fn a_click_on_a_widget_of_the_games_does_nothing() {
    let (hook, menu) = with_button();
    CLICK.set(Some(menu.exit));
    menu.steps(&hook, 2);
    assert_eq!(calls(), []);
}

#[test]
fn a_resize_on_a_frame_of_no_time_leaves_the_panel_where_its_way_in_has_it() {
    let (hook, menu) = with_button();
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    menu.step_for(&hook, 0.1);
    calls();
    place(menu.root, [0, 0, 1024, 768]);
    menu.step_for(&hook, 0.0);
    let small = layout::panel_places(1024, 768)
        .expect("a plausible view")
        .panel;
    let placed: Vec<[i32; 4]> = calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Place(label, coord) if label == "Retrofit.ModsPanel" => Some(coord),
            _ => None,
        })
        .collect();
    let [at_its_place, on_its_way] = placed[..] else {
        panic!("placed, then put on its way: {placed:?}");
    };
    assert_eq!(at_its_place, small);
    assert!(
        on_its_way[0] > small[0] && on_its_way[0] < small[0] + small[2],
        "{on_its_way:?}"
    );
    assert_eq!(on_its_way[1..], small[1..]);
}

#[test]
fn the_open_panel_follows_the_view_as_it_resizes_and_a_hidden_one_moves_when_shown() {
    let (hook, menu) = with_button();
    CLICK.set(Some(menu.button()));
    menu.steps(&hook, 2);
    calls();
    place(menu.root, [0, 0, 1024, 768]);
    menu.step(&hook);
    let small = layout::panel_places(1024, 768).expect("a plausible view");
    let moved = calls();
    assert_eq!(
        moved[..6],
        [
            Call::Place(s("Retrofit.ModsDimmer"), small.dimmer),
            Call::Place(s("Retrofit.ModsPanel"), small.panel),
            Call::Place(s("WhiteSkin1"), small.header),
            Call::Place(s("ImageBox2"), small.icon),
            Call::Place(s("TextBox2"), small.title),
            Call::Place(s("SecondaryButton1"), small.close),
        ]
    );
    assert!(moved.len() > 6, "the body moves too");
    assert!(
        moved[6..]
            .iter()
            .all(|call| matches!(call, Call::Place(..))),
        "only moved: {:?}",
        &moved[6..]
    );
    menu.step(&hook);
    assert_eq!(calls(), []);

    ESCAPE.set(true);
    menu.step(&hook);
    calls();
    place(menu.root, [0, 0, 1920, 1080]);
    menu.steps(&hook, 2);
    assert_eq!(calls(), [], "a hidden panel stays where it is");
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    let shown = calls();
    assert_eq!(
        shown[..8],
        [
            Call::Place(s("Retrofit.ModsDimmer"), panel_1080p().dimmer),
            Call::Place(s("Retrofit.ModsPanel"), panel_1080p().panel),
            Call::Place(s("WhiteSkin1"), panel_1080p().header),
            Call::Place(s("ImageBox2"), panel_1080p().icon),
            Call::Place(s("TextBox2"), panel_1080p().title),
            Call::Place(s("SecondaryButton1"), panel_1080p().close),
            Call::Visible(s("Retrofit.ModsDimmer"), true),
            Call::Visible(s("Retrofit.ModsPanel"), true),
        ]
    );
    let (moved, pose) = shown.split_at(shown.len() - 2);
    assert!(
        moved[8..]
            .iter()
            .all(|call| matches!(call, Call::Place(..)))
    );
    assert_eq!(
        pose,
        way_in_begins(),
        "the body moved, then the way in begins"
    );
}

#[test]
fn a_click_on_a_row_shows_its_parts_card_and_a_second_click_changes_nothing() {
    let (hook, menu) = opened();
    CLICK.set(Some(button_for(&hook, Target::Row(2), true)));
    menu.step(&hook);
    let made = calls();
    assert!(
        written(&made).contains(&s("Worlds past 64 cells a side")),
        "{made:?}"
    );
    assert_eq!(switched(), []);
    CLICK.set(Some(button_for(&hook, Target::Row(2), true)));
    menu.step(&hook);
    assert_eq!(calls(), [], "picked already");
}

#[test]
fn off_and_on_switch_the_part_picked_and_the_foot_says_while_a_restart_is_due() {
    let (hook, menu) = opened();
    CLICK.set(Some(button_for(&hook, Target::Off, true)));
    menu.step(&hook);
    assert_eq!(switched(), [Effect::Switch(Part::Optimization, false)]);
    assert_eq!(calls(), [], "the card shows the switch from the next frame");
    menu.step(&hook);
    let made = written(&calls());
    for text in [
        "Optimization turns off after a restart.",
        "OFF AFTER RESTART",
        "Off after restart",
    ] {
        assert!(made.contains(&s(text)), "{text}: {made:?}");
    }
    CLICK.set(Some(button_for(&hook, Target::Off, true)));
    menu.step(&hook);
    assert_eq!(switched(), [], "OFF again changes nothing");
    calls();
    CLICK.set(Some(button_for(&hook, Target::On, true)));
    menu.steps(&hook, 2);
    assert_eq!(switched(), [Effect::Switch(Part::Optimization, true)]);
    assert!(written(&calls()).contains(&s("On")));
    CLICK.set(Some(button_for(&hook, Target::Default, true)));
    menu.step(&hook);
    assert_eq!(switched(), [], "DEFAULT with every part on");
}

#[test]
fn default_turns_every_part_back_on() {
    fresh();
    set_status(Part::Maps, Status::Off);
    let hook = hook();
    let menu = FakeMenu::built();
    menu.step(&hook);
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    calls();
    CLICK.set(Some(button_for(&hook, Target::Default, true)));
    menu.step(&hook);
    assert_eq!(switched(), [Effect::AllOn]);
}

#[test]
fn what_is_typed_in_the_search_picks_the_rows_shown_and_a_text_too_long_to_read_is_left() {
    let (hook, menu) = opened();
    let rows: Vec<String> = (0..3)
        .map(|index| label(button_for(&hook, Target::Row(index), true)))
        .collect();
    TYPED.set("editor".encode_utf16().collect());
    menu.step(&hook);
    let made = calls();
    assert!(written(&made).contains(&s("1 FOUND")), "{made:?}");
    for row in &rows[1..] {
        assert!(made.contains(&Call::Visible(row.clone(), false)), "{row}");
    }
    menu.step(&hook);
    assert_eq!(calls(), [], "nothing changed");
    TYPED.set(vec![u16::from(b'x'); 4096]);
    menu.step(&hook);
    assert_eq!(calls(), [], "the last text read stands");
    TYPED.set(Vec::new());
    menu.step(&hook);
    let made = calls();
    assert!(written(&made).contains(&s("BUILT IN")));
    assert!(
        !written(&made)
            .iter()
            .any(|text| text.starts_with("Retrofit's physics solver")),
        "the card stays on the part the search moved it to"
    );
    for row in &rows[1..] {
        assert!(made.contains(&Call::Visible(row.clone(), true)), "{row}");
    }
}

#[test]
fn a_rebuilt_menu_gets_a_new_button_and_a_new_panel_at_the_next_click() {
    let (hook, mut menu) = with_button();
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    CLICK.set(Some(button_for(&hook, Target::Row(2), true)));
    menu.step(&hook);
    TYPED.set("editor".encode_utf16().collect());
    menu.step(&hook);
    calls();
    menu.build();
    TYPED.set(Vec::new());
    reads();
    // A zero-length frame: the old panel's slide progress must not carry over to the new one.
    menu.step_for(&hook, 0.0);
    assert_eq!(
        reads(),
        Vec::<String>::new(),
        "the old menu's search may be gone with it"
    );
    let made = calls();
    assert_eq!(
        made[0],
        Call::Make(s("Button"), s("MenuButton"), s("ButtonPanel"), EXIT)
    );
    assert_eq!(made.len(), button_made().len());
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    let made = calls();
    assert_eq!(
        made[0],
        Call::Make(s("Widget"), s("WhiteSkin"), s("root"), panel_1080p().dimmer)
    );
    assert!(made.contains(&Call::Make(
        s("Widget"),
        s("WhiteSkin"),
        s("root"),
        panel_1080p().panel
    )));
    assert_eq!(
        made[made.len() - 2..],
        way_in_begins()[..],
        "the new panel slides in from the start, not from where the old one stood"
    );
    let texts = written(&made);
    assert!(texts.contains(&s("BUILT IN")), "no search kept: {texts:?}");
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Retrofit's physics solver")),
        "the first part's card"
    );
}

#[test]
fn a_menu_rebuilding_only_its_buttons_keeps_the_panel_closed_and_shows_it_again() {
    let (hook, mut menu) = opened();
    CLICK.set(Some(button_for(&hook, Target::Row(2), true)));
    menu.step(&hook);
    calls();
    menu.build_buttons();
    let ((), lines) = log::capture::lines(|| menu.step(&hook));
    let made = calls();
    let button = button_made();
    assert_eq!(made[0], button[0], "a new button");
    assert_eq!(
        made[button.len()..],
        out_of_sight(),
        "closed as Escape closes it"
    );
    assert!(
        !lines.iter().any(|line| line.contains("off for this run")),
        "{lines:?}"
    );
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(calls(), shown_again(), "the same panel, its card kept");
}

#[test]
fn the_plan_switches_nothing_itself_and_hands_the_click_to_carry_out() {
    let (hook, menu) = opened();
    let off = button_for(&hook, Target::Off, true);
    // SAFETY: the fake menu's live object and widgets, on this thread.
    let found = unsafe { hook.menu(menu.object.as_ptr().cast_mut().cast()) }.expect("the menu");
    let never = Parts {
        status: status_of,
        switch: |_, _| panic!("switched inside the plan"),
        all_on: || panic!("switched inside the plan"),
        skins: || Some(2),
        skins_shown: || true,
        show_skins: |_| panic!("switched inside the plan"),
    };
    let never_asked = Workshop {
        ask: |_| panic!("asked inside the plan"),
        ..hook.workshop
    };
    let mut state = hook.state.lock().expect("the state");
    let input = Input {
        clicked: Some(off),
        wheel: None,
        drag: None,
        escape: false,
        overlay_closed: false,
        focused: None,
        offered: false,
        typed: None,
        seconds: 0.0,
    };
    let change = plan(&mut state, &found, input, &never, &never_asked)
        .expect("a plan")
        .expect("a change");
    assert_eq!(change.effects, [Effect::Switch(Part::Optimization, false)]);
    assert_eq!(
        change.body, None,
        "the card shows the switch from the next frame"
    );
}

fn asked() -> Vec<Ask> {
    ASKED.with_borrow_mut(std::mem::take)
}

#[test]
fn the_wheel_over_the_list_moves_its_rows_and_what_a_row_asks_reaches_steam_after_the_plan() {
    fresh();
    SNAPSHOT.set(ready(30));
    let hook = hook();
    let menu = FakeMenu::built();
    menu.step(&hook);
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    calls();
    let first_row = label(button_for(&hook, Target::Row(0), true));
    let before = coord(button_for(&hook, Target::Row(0), true));
    WHEEL.set(Some((button_for(&hook, Target::List, true), -120)));
    menu.step(&hook);
    let step = panel_1080p().body.list.row_step;
    let [left, top, width, height] = before;
    let moved = [left, top - step, width, height];
    assert!(
        calls().contains(&Call::Place(first_row, moved)),
        "a row's step up"
    );
    let track = button_for(&hook, Target::Track, true);
    DRAG.set(Some(Drag {
        widget: track,
        gesture: 1,
        from: 0,
        to: 0,
    }));
    menu.step(&hook);
    assert_eq!(
        coord(button_for(&hook, Target::Row(0), true)),
        before,
        "a click above the thumb brings the list back to its top"
    );
    assert_eq!(asked(), [Ask::Reread], "as the panel opened");
    CLICK.set(Some(button_for(&hook, Target::WorkshopRow(0), true)));
    menu.step(&hook);
    assert_eq!(asked(), [Ask::Vote(1)]);
    assert!(
        written(&calls()).contains(&s("By: Kestrel")),
        "the item's card"
    );
    CLICK.set(Some(button_for(&hook, Target::OpenItem, true)));
    menu.step(&hook);
    assert_eq!(asked(), [Ask::OpenItem(1)]);
}

#[test]
fn a_workshop_title_goes_to_the_font_that_draws_it_and_back_and_its_hash_is_written_doubled() {
    fresh();
    SNAPSHOT.set(titled(ready(1), "ᴋ #1 зима"));
    let hook = hook();
    let menu = FakeMenu::built();
    menu.step(&hook);
    CLICK.set(Some(menu.button()));
    menu.step(&hook);
    assert_eq!(REFRESHED.get(), 1, "the fonts are read as the panel opens");
    let made = calls();
    let titles: Vec<String> = made
        .iter()
        .filter_map(|call| match call {
            Call::Write(label, text) if text == "K ##1 зима" => Some(label.clone()),
            _ => None,
        })
        .collect();
    assert!(!titles.is_empty(), "{:?}", written(&made));
    for title in &titles {
        assert!(made.contains(&Call::Font(title.clone(), s("Fallback"))));
    }
    SNAPSHOT.set(titled(ready(1), "Plain"));
    menu.step(&hook);
    let back = calls();
    for title in &titles {
        let font = back.iter().position(
            |call| matches!(call, Call::Font(label, font) if label == title && font != "Fallback"),
        );
        let write = back
            .iter()
            .position(|call| *call == Call::Write(title.clone(), s("Plain")));
        assert!(font.is_some() && font < write, "{back:?}");
    }
    SNAPSHOT.set(titled(ready(1), "Plain 2"));
    menu.step(&hook);
    let plain = calls();
    for title in &titles {
        assert!(plain.contains(&Call::Write(title.clone(), s("Plain 2"))));
        assert!(
            !plain
                .iter()
                .any(|call| matches!(call, Call::Font(label, _) if label == title)),
            "already in its own font"
        );
    }
}

#[test]
fn the_outfit_cards_tag_shows_and_hides_the_community_skins() {
    let (hook, menu) = opened();
    let outfit = Part::ALL.iter().position(|&part| part == Part::Outfit);
    CLICK.set(Some(button_for(
        &hook,
        Target::Row(outfit.expect("Outfit")),
        true,
    )));
    menu.step(&hook);
    assert!(written(&calls()).contains(&s("SHOWN")));
    CLICK.set(Some(button_for(&hook, Target::Skins, true)));
    menu.step(&hook);
    assert!(!SKINS_SHOWN.get(), "hidden");
    menu.step(&hook);
    assert!(written(&calls()).contains(&s("HIDDEN")));
}

#[test]
#[ignore = "needs the game: RETROFIT_GAME_DIR=<the folder holding Data>"]
fn every_font_the_panel_writes_in_is_one_the_game_rasterises_whole() {
    let game =
        std::path::PathBuf::from(std::env::var("RETROFIT_GAME_DIR").expect("RETROFIT_GAME_DIR"));
    let data = std::fs::read_to_string(game.join("Data/Gui/Fonts/ManualFontDataInput.xml"))
        .expect("the game's font data");
    let whole = glyphs::whole_fonts(&data);
    let mut fonts: Vec<String> = [panel::CAPTION_FONT, panel::CLOSE_FONT]
        .iter()
        .map(|font| font.to_string_lossy().into_owned())
        .collect();
    fonts.extend(
        opened_body()
            .specs
            .iter()
            .filter_map(|spec| spec.text)
            .map(|(font, _)| font.to_string_lossy().into_owned()),
    );
    fonts.sort_unstable();
    fonts.dedup();
    assert!(fonts.len() >= 5, "{fonts:?}");
    for font in &fonts {
        assert!(
            whole.contains(&font.as_str()),
            "{font} holds only the game's own letters"
        );
    }
}
