//! The calls the button and the panel are expected to make.

use super::*;

/// The calls that create the button, in order.
pub fn button_made() -> Vec<Call> {
    vec![
        Call::Make(s("Button"), s("MenuButton"), s("ButtonPanel"), EXIT),
        Call::Make(
            s("TextBox"),
            s("TextBox"),
            s("Retrofit.ModsButton"),
            EXIT_CAPTION,
        ),
        Call::Font(s("TextBox1"), s("SM_ButtonLarge")),
        Call::Align(s("TextBox1"), 2),
        Call::Input(s("TextBox1"), false),
        Call::Input(s("TextBox1"), false),
        Call::Write(s("TextBox1"), s("MODS")),
        Call::TextColour(s("TextBox1"), panel::CAPTION_COLOUR),
        Call::Make(
            s("ImageBox"),
            s("ImageBox"),
            s("Retrofit.ModsButton"),
            EXIT_ICON,
        ),
        Call::Input(s("ImageBox1"), false),
        Call::Input(s("ImageBox1"), false),
        Call::Texture(s("ImageBox1"), s("IconMods.png")),
        Call::Colour(s("ImageBox1"), panel::ICON_UNLIT),
        Call::Watch(s("Retrofit.ModsButton")),
        Call::Place(s("ButtonPanel"), [0, 489, 385, 374]),
        Call::Place(s("Exit"), [73, 311, 312, 63]),
    ]
}

/// The body the panel opens with at 1080p, with every part on and the Workshop list still loading.
pub fn opened_body() -> Body {
    let choices = Choices::default();
    let shown = scene::scene(&choices, NOW, status_of, &Snapshot::default(), |_| false);
    body::body(
        &panel_1080p().body,
        1080,
        &body::Shown {
            parts: &shown.parts,
            workshop: shown.workshop.as_ref(),
            choices: &choices,
            workshop_count: 0,
            skins: Some(body::Skins {
                loaded: 2,
                shown: true,
            }),
            note: None,
            pictures: &body::ItemPictures::default(),
        },
    )
}

/// Checks that `made` creates `body`'s widgets in order, each at the place its look gives, and watches its buttons.
pub fn assert_body_made(made: &[Call], body: &Body) {
    let makes: Vec<(String, String, [i32; 4])> = made
        .iter()
        .filter_map(|call| match call {
            Call::Make(kind, skin, _, coord) => Some((kind.clone(), skin.clone(), *coord)),
            _ => None,
        })
        .collect();
    let expected: Vec<(String, String, [i32; 4])> = body
        .specs
        .iter()
        .zip(&body.looks)
        .map(|(spec, look)| {
            (
                spec.kind.name().to_string_lossy().into_owned(),
                spec.skin.to_string_lossy().into_owned(),
                look.coord,
            )
        })
        .collect();
    assert_eq!(makes, expected);
    let watched = made
        .iter()
        .filter(|call| matches!(call, Call::Watch(_)))
        .count();
    let buttons = body
        .specs
        .iter()
        .filter(|spec| matches!(spec.takes, Takes::Click(_)))
        .count();
    assert_eq!(watched, buttons);
    let unfocused: Vec<String> = made
        .iter()
        .filter_map(|call| match call {
            Call::Input(label, false) => Some(label.clone()),
            _ => None,
        })
        .collect();
    let inert = body
        .specs
        .iter()
        .filter(|spec| spec.takes == Takes::Nothing)
        .count();
    assert_eq!(unfocused.len(), 2 * inert, "neither keys nor the mouse");
    assert!(
        !made.iter().any(|call| matches!(call, Call::Place(..))),
        "made where they belong"
    );
    let count = |pick: fn(&Call) -> bool| made.iter().filter(|call| pick(call)).count();
    let overlapping = body.specs.iter().filter(|spec| spec.overlaps).count();
    assert_eq!(overlapping, 1, "the sort menu");
    assert_eq!(
        count(|call| matches!(call, Call::Overlapped(_))),
        overlapping,
        "over the list's texts"
    );
    let hidden = body.looks.iter().filter(|look| !look.visible).count();
    assert_eq!(
        count(|call| matches!(call, Call::Visible(_, false))),
        hidden
    );
    assert_eq!(
        count(|call| matches!(call, Call::Visible(_, true))),
        0,
        "made shown"
    );
    let texts = body.looks.iter().filter(|look| look.text.is_some()).count();
    assert_eq!(count(|call| matches!(call, Call::Write(..))), texts);
    let textures = body
        .looks
        .iter()
        .filter(|look| look.texture.is_some())
        .count();
    assert_eq!(count(|call| matches!(call, Call::Texture(..))), textures);
    let inked = body
        .specs
        .iter()
        .zip(&body.looks)
        .filter(|(spec, look)| spec.kind == body::Kind::TextBox && look.colour.is_some())
        .count();
    assert_eq!(
        count(|call| matches!(call, Call::TextColour(label, _) if label.starts_with("TextBox"))),
        inked
    );
    assert_eq!(
        count(|call| matches!(call, Call::Colour(label, _) if label.starts_with("TextBox"))),
        0
    );
    assert_eq!(
        count(
            |call| matches!(call, Call::Font(label, font) if label.starts_with("EditBoxEmpty") && font == "EditBox SM_TextTiny")
        ),
        1,
        "the EditBox's font through its own setter"
    );
}

/// The calls that create the panel header at `places`, in order; the body's calls follow.
pub fn panel_made(places: &PanelPlaces) -> Vec<Call> {
    vec![
        Call::Make(s("Widget"), s("WhiteSkin"), s("root"), places.dimmer),
        Call::Overlapped(s("Retrofit.ModsDimmer")),
        Call::Input(s("Retrofit.ModsDimmer"), false),
        Call::Input(s("Retrofit.ModsDimmer"), false),
        Call::Colour(s("Retrofit.ModsDimmer"), motion::DIM_COLOUR),
        Call::Alpha(s("Retrofit.ModsDimmer"), 0.0),
        Call::Make(s("Widget"), s("WhiteSkin"), s("root"), places.panel),
        Call::Overlapped(s("Retrofit.ModsPanel")),
        Call::Colour(s("Retrofit.ModsPanel"), BODY),
        Call::Make(
            s("Widget"),
            s("WhiteSkin"),
            s("Retrofit.ModsPanel"),
            places.header,
        ),
        Call::Input(s("WhiteSkin1"), false),
        Call::Input(s("WhiteSkin1"), false),
        Call::Colour(s("WhiteSkin1"), HEADER),
        Call::Make(
            s("ImageBox"),
            s("ImageBox"),
            s("Retrofit.ModsPanel"),
            places.icon,
        ),
        Call::Input(s("ImageBox2"), false),
        Call::Input(s("ImageBox2"), false),
        Call::Texture(s("ImageBox2"), s("IconMods.png")),
        Call::Make(
            s("TextBox"),
            s("TextBox"),
            s("Retrofit.ModsPanel"),
            places.title,
        ),
        Call::Font(s("TextBox2"), s("SM_ButtonLarge")),
        Call::Align(s("TextBox2"), 2),
        Call::Input(s("TextBox2"), false),
        Call::Input(s("TextBox2"), false),
        Call::Write(s("TextBox2"), s("MODS")),
        Call::Make(
            s("Button"),
            s("SecondaryButton"),
            s("Retrofit.ModsPanel"),
            places.close,
        ),
        Call::Font(s("SecondaryButton1"), s("SM_ButtonSmall")),
        Call::Align(s("SecondaryButton1"), 0),
        Call::Write(s("SecondaryButton1"), s("CLOSE")),
        Call::Watch(s("SecondaryButton1")),
    ]
}

/// Start of the slide in: the panel just off-screen to the right, the dimmer transparent.
pub fn way_in_begins() -> Vec<Call> {
    vec![
        Call::Place(s("Retrofit.ModsPanel"), [1920, 0, 1050, 1080]),
        Call::Alpha(s("Retrofit.ModsDimmer"), 0.0),
    ]
}

/// End of the slide in: the panel in place, the dimmer at its target alpha.
pub fn landed() -> Vec<Call> {
    vec![
        Call::Place(s("Retrofit.ModsPanel"), panel_1080p().panel),
        Call::Alpha(s("Retrofit.ModsDimmer"), motion::DIM_ALPHA),
    ]
}

/// End of the slide out: both hidden.
pub fn out_of_sight() -> Vec<Call> {
    let mut calls = way_in_begins();
    calls.extend([
        Call::Visible(s("Retrofit.ModsPanel"), false),
        Call::Visible(s("Retrofit.ModsDimmer"), false),
    ]);
    calls
}

/// A hidden panel shown again, at the start of the slide in.
pub fn shown_again() -> Vec<Call> {
    let mut calls = vec![
        Call::Visible(s("Retrofit.ModsDimmer"), true),
        Call::Visible(s("Retrofit.ModsPanel"), true),
    ];
    calls.extend(way_in_begins());
    calls
}
