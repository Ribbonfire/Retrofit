use retrofit_ugc::order::Sort;
use std::cell::{Cell, RefCell};

use super::*;
use crate::hooks::mods_menu::fixtures::{NOW, failed, previewed, ready};
use crate::hooks::mods_menu::layout;
use crate::hooks::mods_menu::layout::list::{Filling, WORKSHOP_SLOTS};
use crate::hooks::mods_menu::panel::PanelWidgets;
use crate::hooks::mods_menu::scene::Show;
use crate::hooks::mods_menu::{Panel, body::Takes};
use crate::hooks::part_switches::Status;
use crate::pictures::Preview;

thread_local! {
    static SNAPSHOT: RefCell<Snapshot> = RefCell::new(Snapshot::default());
    static SKINS_SHOWN: Cell<bool> = const { Cell::new(true) };
    /// The preview URLs requested by the last frame.
    static PREVIEWS: RefCell<Vec<Option<String>>> = const { RefCell::new(Vec::new()) };
    static AHEAD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn parts() -> Parts {
    Parts {
        status: |_| Status::On,
        switch: |_, _| {},
        all_on: || {},
        skins: || Some(2),
        skins_shown: || SKINS_SHOWN.get(),
        show_skins: |_| {},
    }
}

fn workshop() -> Workshop {
    Workshop {
        snapshot: || SNAPSHOT.with_borrow(Clone::clone),
        ask: |_| {},
        is_skin: |item| item == 2,
        pictures: fake_pictures,
        clock: || NOW,
    }
}

/// Every picture except item 3's is ready, named after its URL.
fn fake_pictures(previews: &[Option<Preview<'_>>], ahead: &[&str]) -> Vec<Option<String>> {
    AHEAD.set(ahead.iter().map(|&address| address.to_owned()).collect());
    PREVIEWS.set(
        previews
            .iter()
            .map(|preview| preview.map(|(address, place)| format!("{address} {place:?}")))
            .collect(),
    );
    previews
        .iter()
        .map(|preview| {
            let (address, place) = preview.filter(|&(address, _)| address != "preview 3")?;
            Some(format!("{address} {place:?}"))
        })
        .collect()
}

fn pointer(index: usize) -> *mut c_void {
    (0x1000 + 8 * index) as *mut c_void
}

/// An open panel at 1080p built from its first frame's body, with fake pointers for widgets.
struct Open {
    state: MenuState,
    places: PanelPlaces,
    /// The effects requested by the frame that opened it.
    opened: Vec<Effect>,
}

impl Open {
    fn with(snapshot: Snapshot) -> Self {
        SNAPSHOT.set(snapshot);
        SKINS_SHOWN.set(true);
        let places = layout::panel_places(1920, 1080).expect("room for the panel");
        let mut state = MenuState {
            open: true,
            ..MenuState::default()
        };
        let frame = Frame {
            opening: true,
            ..Frame::default()
        };
        let (body, opened) =
            redraw(&mut state, &places, 1080, frame, &parts(), &workshop()).expect("a body");
        let body = body.expect("the first body");
        state.panel = Some(Panel {
            widgets: PanelWidgets {
                dimmer: pointer(5),
                panel: pointer(0),
                header: pointer(1),
                icon: pointer(2),
                title: pointer(3),
                close: pointer(4),
                body: (0..body.specs.len())
                    .map(|index| pointer(10 + index))
                    .collect(),
            },
            places,
            specs: body.specs,
            looks: body.looks,
        });
        Self {
            state,
            places,
            opened,
        }
    }

    fn panel(&self) -> &Panel {
        self.state.panel.as_ref().expect("the panel")
    }

    /// The visible widget that receives clicks for `target`.
    fn widget(&self, target: Target) -> *mut c_void {
        let panel = self.panel();
        let shown: Vec<usize> = (0..panel.specs.len())
            .filter(|&index| {
                panel.specs[index].takes == Takes::Click(target) && panel.looks[index].visible
            })
            .collect();
        assert_eq!(shown.len(), 1, "{target:?}");
        panel.widgets.body[shown[0]]
    }

    fn is_shown(&self, target: Target) -> bool {
        let panel = self.panel();
        (0..panel.specs.len()).any(|index| {
            panel.specs[index].takes == Takes::Click(target) && panel.looks[index].visible
        })
    }

    fn frame(&mut self, frame: Frame) -> Vec<Effect> {
        let places = self.places;
        let (body, effects) = redraw(&mut self.state, &places, 1080, frame, &parts(), &workshop())
            .expect("the same widgets");
        if let Some(body) = body {
            self.state.panel.as_mut().expect("the panel").looks = body.looks;
        }
        effects
    }

    fn click(&mut self, target: Target) -> Vec<Effect> {
        self.click_after(target, 1.0)
    }

    /// Clicks `target` in a frame `seconds` after the previous one.
    fn click_after(&mut self, target: Target, seconds: f32) -> Vec<Effect> {
        let clicked = Some(self.widget(target));
        self.frame(Frame {
            clicked,
            seconds,
            ..Frame::default()
        })
    }

    fn wheel(&mut self, target: Target, turn: i32) -> Vec<Effect> {
        let wheel = Some((self.widget(target), turn));
        self.frame(Frame {
            wheel,
            ..Frame::default()
        })
    }

    /// Drags the scroll bar from `from` to `to`, in view pixels from the top.
    fn drag(&mut self, gesture: u32, from: i32, to: i32) {
        let widget = self.widget(Target::Track);
        self.frame(Frame {
            drag: Some(Drag {
                widget,
                gesture,
                from,
                to,
            }),
            ..Frame::default()
        });
    }

    fn choices(&self) -> &Choices {
        &self.state.choices
    }

    /// The text of each visible panel widget.
    fn texts(&self) -> Vec<&str> {
        let panel = self.panel();
        (panel.looks.iter())
            .filter(|look| look.visible)
            .filter_map(|look| look.text.as_deref())
            .collect()
    }
}

#[test]
fn the_scroll_bar_follows_a_drag_from_where_it_was_grabbed_and_comes_to_a_click() {
    let mut open = Open::with(ready(40));
    let list = open.places.body.list;
    let content = list
        .sections(Some(Part::ALL.len()), Some(Filling::Rows(40)))
        .content;
    let track = open.places.panel[1] + list.list[1] + list.track[1];
    open.drag(1, track + 20, track + 30);
    let first = list.dragged(0, 10, content);
    assert!(first > 0);
    assert_eq!(open.choices().scroll, first);
    open.drag(1, track + 20, track + 100);
    let second = list.dragged(0, 80, content);
    assert_eq!(open.choices().scroll, second, "from the grab, not added up");
    open.drag(2, track + 100, track + 101);
    assert_eq!(
        open.choices().scroll,
        list.dragged(second, 1, content),
        "another drag goes on from there"
    );
    let foot = track + list.track[3];
    open.drag(3, foot - 1, foot - 1);
    assert_eq!(open.choices().scroll, content - list.window(), "a click");
    let widget = open.widget(Target::List);
    open.frame(Frame {
        drag: Some(Drag {
            widget,
            gesture: 4,
            from: track,
            to: track,
        }),
        ..Frame::default()
    });
    assert_eq!(
        open.choices().scroll,
        content - list.window(),
        "a drag of the list itself scrolls nothing"
    );
    open.click(Target::SortMenu);
    open.drag(5, track, track);
    assert_eq!(
        open.choices().scroll,
        content - list.window(),
        "nor one behind the open menu"
    );
}

fn ask(ask: Ask) -> Effect {
    Effect::Ask(ask)
}

#[test]
fn the_panel_opens_on_the_first_part_and_asks_for_the_list_again_then_and_after_the_overlay() {
    let mut open = Open::with(ready(3));
    assert_eq!(open.choices().picked, Some(Pick::Part(Part::ALL[0])));
    assert_eq!(open.opened, [ask(Ask::Reread)]);
    assert_eq!(open.frame(Frame::default()), []);
    let overlay_closed = Frame {
        overlay_closed: true,
        ..Frame::default()
    };
    assert_eq!(open.frame(overlay_closed), [ask(Ask::Reread)]);
    let open = Open::with(failed());
    assert_eq!(open.opened, [ask(Ask::Reread)]);
    assert!(open.is_shown(Target::Retry));
}

#[test]
fn a_click_on_an_item_picks_it_and_asks_for_the_players_vote_once() {
    let mut open = Open::with(ready(3));
    assert_eq!(open.click(Target::WorkshopRow(1)), [ask(Ask::Vote(2))]);
    assert_eq!(open.choices().picked, Some(Pick::Item(2)));
    assert!(open.texts().contains(&"OPEN IN WORKSHOP"));
    assert_eq!(open.frame(Frame::default()), [], "asked once");
    assert_eq!(open.click(Target::Row(0)), []);
    assert_eq!(open.choices().picked, Some(Pick::Part(Part::ALL[0])));
    assert!(!open.is_shown(Target::OpenItem), "the part's card instead");
}

#[test]
fn like_and_dislike_ask_for_a_vote_unless_it_stands_or_one_is_in_flight() {
    let mut open = Open::with(ready(3));
    open.click(Target::WorkshopRow(0));
    assert_eq!(open.click(Target::Like), [ask(Ask::SetVote(1, true))]);
    SNAPSHOT.with_borrow_mut(|snapshot| snapshot.votes.insert(1, Some(true)));
    assert_eq!(open.click(Target::Like), [], "liked already");
    assert_eq!(open.click(Target::Dislike), [ask(Ask::SetVote(1, false))]);
    SNAPSHOT.with_borrow_mut(|snapshot| snapshot.busy.push(1));
    assert_eq!(open.click(Target::Dislike), [], "in flight");
    assert_eq!(open.click(Target::OpenItem), [], "every button waits");
}

#[test]
fn unsubscribe_asks_for_a_second_click_which_another_click_gives_up() {
    let mut open = Open::with(ready(3));
    open.click(Target::WorkshopRow(1));
    assert_eq!(open.click(Target::Unsubscribe), []);
    assert_eq!(open.choices().confirming, Some(2));
    assert!(open.texts().contains(&"CONFIRM UNSUBSCRIBE"));
    let note = open
        .texts()
        .into_iter()
        .find(|text| text.starts_with("Click CONFIRM"));
    assert!(
        note.expect("the foot's note").contains("community skins"),
        "item 2 is a skin's"
    );
    assert_eq!(open.click(Target::Like), [ask(Ask::SetVote(2, true))]);
    assert_eq!(open.choices().confirming, None, "given up");
    open.click(Target::Unsubscribe);
    assert_eq!(
        open.click_after(Target::Unsubscribe, 0.2),
        [],
        "a double click confirms nothing"
    );
    assert_eq!(open.choices().confirming, Some(2));
    assert_eq!(
        open.click_after(Target::Unsubscribe, 0.4),
        [ask(Ask::Unsubscribe(2))]
    );
    assert_eq!(open.choices().confirming, None);
}

#[test]
fn the_menu_takes_only_its_own_clicks_and_a_click_elsewhere_closes_it() {
    let mut open = Open::with(ready(3));
    open.click(Target::SortMenu);
    assert!(open.choices().menu_open);
    assert_eq!(open.click(Target::WorkshopRow(0)), []);
    assert!(!open.choices().menu_open, "closed");
    assert_eq!(
        open.choices().picked,
        Some(Pick::Part(Part::ALL[0])),
        "and nothing picked"
    );
    open.click(Target::SortMenu);
    open.click(Target::ShowRetrofit);
    assert!(
        open.choices().menu_open,
        "a section's choice leaves it open"
    );
    assert_eq!(
        open.choices().show,
        Show {
            retrofit: false,
            workshop: true
        }
    );
    open.click(Target::ShowWorkshop);
    assert!(open.choices().show.workshop, "never neither");
    open.click(Target::SortBy(Sort::Name));
    assert_eq!(open.choices().sort, Sort::Name);
    assert!(!open.choices().menu_open, "an order closes it");
    open.click(Target::SortMenu);
    open.click(Target::SortMenu);
    assert!(!open.choices().menu_open, "the button closes it too");
}

#[test]
fn escape_closes_the_menu() {
    let mut open = Open::with(ready(3));
    open.click(Target::SortMenu);
    open.frame(Frame {
        escape: true,
        ..Frame::default()
    });
    assert!(!open.choices().menu_open);
}

#[test]
fn the_wheel_over_the_list_scrolls_it_a_row_a_notch_and_the_slots_follow() {
    let mut open = Open::with(ready(30));
    let step = open.places.body.list.row_step;
    assert_eq!(open.choices().slots[0], Some(1));
    open.wheel(Target::List, -120);
    assert_eq!(open.choices().scroll, step);
    open.wheel(Target::Row(0), -240);
    assert_eq!(open.choices().scroll, 3 * step);
    open.wheel(Target::Default, -120);
    assert_eq!(open.choices().scroll, 3 * step, "not over the list");
    open.wheel(Target::List, -120 * 100);
    let scroll = open.choices().scroll;
    let slots = open.choices().slots;
    let last = slots.iter().flatten().last().copied();
    assert_eq!(last, Some(30), "the end: {scroll}");
    let first = slots[0].expect("a row in the first slot");
    open.click(Target::WorkshopRow(0));
    assert_eq!(
        open.choices().picked,
        Some(Pick::Item(first)),
        "what the slot showed"
    );
    open.wheel(Target::List, 120 * 100);
    assert_eq!(open.choices().scroll, 0);
}

#[test]
fn a_new_search_starts_at_the_lists_top() {
    let mut open = Open::with(ready(30));
    open.wheel(Target::List, -360);
    assert!(open.choices().scroll > 0);
    open.frame(Frame {
        typed: Some("mod 2".to_owned()),
        ..Frame::default()
    });
    assert_eq!(open.choices().scroll, 0);
    assert_eq!(open.choices().query, "mod 2");
}

#[test]
fn a_row_picked_half_in_sight_is_scrolled_whole_into_it() {
    let mut open = Open::with(ready(30));
    let list = open.places.body.list;
    let last_slot = (open.choices().slots.iter())
        .rposition(Option::is_some)
        .expect("rows in sight");
    let sections = list.sections(Some(Part::ALL.len()), Some(Filling::Rows(30)));
    let [_, top, _, height] = list.row(sections.workshop.expect("WORKSHOP"), last_slot);
    assert!(
        top + height > list.window(),
        "the last row in sight is cut by the list's foot"
    );
    open.click(Target::WorkshopRow(last_slot));
    assert_eq!(open.choices().scroll, top + height - list.window());
    open.click(Target::WorkshopRow(0));
    assert_eq!(
        open.choices().scroll,
        top + height - list.window(),
        "a row whole in sight scrolls nothing"
    );
}

#[test]
fn a_picked_row_clicked_again_half_in_sight_is_scrolled_whole_into_it() {
    let mut open = Open::with(ready(30));
    let list = open.places.body.list;
    let last_slot = (open.choices().slots.iter())
        .rposition(Option::is_some)
        .expect("rows in sight");
    open.click(Target::WorkshopRow(last_slot));
    let revealed = open.choices().scroll;
    open.wheel(Target::List, 120 * 100);
    assert_eq!(open.choices().scroll, 0);
    open.click(Target::WorkshopRow(last_slot));
    assert_eq!(
        open.choices().scroll,
        revealed,
        "picked already, cut by the foot"
    );
    assert!(revealed > 0 && revealed < list.row_step, "{revealed}");
}

#[test]
fn an_unsubscribe_waiting_is_given_up_once_its_item_leaves_the_card() {
    let mut open = Open::with(ready(3));
    open.click(Target::WorkshopRow(1));
    open.click(Target::Unsubscribe);
    assert_eq!(open.choices().confirming, Some(2));
    open.frame(Frame {
        typed: Some("zzz".to_owned()),
        ..Frame::default()
    });
    assert_eq!(open.choices().confirming, None, "nothing shown");
    open.frame(Frame {
        typed: Some(String::new()),
        ..Frame::default()
    });
    open.click(Target::WorkshopRow(1));
    assert!(open.texts().contains(&"UNSUBSCRIBE"));
    assert!(!open.texts().contains(&"CONFIRM UNSUBSCRIBE"));
}

#[test]
fn the_skins_tag_shows_or_hides_the_community_skins_and_the_header_buttons_ask_steam() {
    let mut open = Open::with(ready(3));
    open.click(Target::Row(
        Part::ALL
            .iter()
            .position(|&part| part == Part::Outfit)
            .expect("Outfit"),
    ));
    assert!(open.texts().contains(&"SHOWN"));
    assert_eq!(open.click(Target::Skins), [Effect::Skins(false)]);
    SKINS_SHOWN.set(false);
    open.frame(Frame::default());
    assert!(open.texts().contains(&"HIDDEN"));
    assert_eq!(open.click(Target::OpenWorkshop), [ask(Ask::OpenWorkshop)]);
    open.click(Target::WorkshopRow(2));
    assert_eq!(open.click(Target::OpenItem), [ask(Ask::OpenItem(3))]);
}

#[test]
fn the_cards_picture_is_asked_for_first_then_the_rows_in_sight_and_each_goes_to_its_own_place() {
    let mut open = Open::with(previewed(ready(30)));
    let in_sight = |open: &Open| -> Vec<Option<String>> {
        (open.choices().slots.iter())
            .map(|slot| {
                slot.filter(|&id| id != 2)
                    .map(|id| format!("preview {id} Row"))
            })
            .collect()
    };
    let textures = |open: &Open| -> Vec<String> {
        (open.panel().looks.iter())
            .filter(|look| look.visible)
            .filter_map(|look| look.texture.as_deref())
            .filter(|texture| texture.contains("preview"))
            .map(str::to_owned)
            .collect()
    };
    let asked = PREVIEWS.take();
    assert_eq!(asked[0], None, "a part's card");
    let last = (open.choices().slots.iter().flatten().last()).expect("rows in sight");
    let next: Vec<String> = (last + 1..=last + WORKSHOP_SLOTS as u64)
        .map(|id| format!("preview {id}"))
        .collect();
    assert_eq!(AHEAD.take(), next, "the next screen of rows");
    assert_eq!(asked[1..], in_sight(&open));
    assert_eq!(textures(&open)[0], picture_folder::texture("preview 1 Row"));

    open.click(Target::WorkshopRow(0));
    let asked = PREVIEWS.take();
    assert_eq!(
        asked[0].as_deref(),
        Some("preview 1 Card"),
        "the picked item's"
    );
    assert_eq!(asked[1..], in_sight(&open));
    let shown = textures(&open);
    assert_eq!(
        shown[..2],
        ["preview 1 Row", "preview 4 Row"].map(picture_folder::texture),
        "item 2 has none and item 3's is not ready"
    );
    assert_eq!(
        shown.last(),
        Some(&picture_folder::texture("preview 1 Card")),
        "the card's"
    );

    open.wheel(Target::List, -120 * 100);
    assert_eq!(
        PREVIEWS.take()[1..],
        in_sight(&open),
        "the rows scrolled to"
    );
    assert!(AHEAD.take().is_empty(), "the list's end");
}

#[test]
fn no_picture_is_asked_for_while_the_workshop_section_is_hidden() {
    let mut open = Open::with(previewed(ready(3)));
    open.click(Target::SortMenu);
    open.click(Target::ShowWorkshop);
    PREVIEWS.take();
    open.frame(Frame::default());
    assert_eq!(PREVIEWS.take(), []);
}
