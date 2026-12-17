//! One frame of the open panel: interprets the player's input against what the panel was showing, updates the
//! choices, collects requests for the parts and the Workshop, and builds the body to draw. Apart from reads through
//! `Parts` and `Workshop` it is pure, so it runs inside `catch_unwind`; the requests are carried out afterwards
//! (`Effect`).
//!
//! While the show/sort menu is open, a click anywhere outside it only closes it. A click on any button other than
//! UNSUBSCRIBE cancels a pending unsubscribe, as does a frame whose card shows a different item. Plain areas (the
//! header, the card background, the footer) take no clicks. The wheel scrolls the list one row per notch while the
//! mouse is over it; the scroll bar thumb follows a drag and jumps to a click on the track; and a clicked row is
//! scrolled fully into view.

use std::ffi::c_void;

use super::body::{self, Body, ItemPictures, Shown, Skins};
use super::game_menu::NoMenu;
use super::layout::PanelPlaces;
use super::layout::list::{ListPlaces, Sections, WORKSHOP_SLOTS};
use super::picture_folder;
use super::scene::{self, Choices, Grab, Pick, Scene};
use super::view::{self, Event, Target};
use super::workshop::WorkshopView;
use super::{MenuState, Parts, Workshop};
use crate::features::Part;
use crate::hooks::mygui::clicks::Drag;
use crate::pictures::Place;
use crate::subscriptions::{Ask, Listing, Snapshot};

/// The footer note while an unsubscribe awaits confirmation, for an ordinary item and for a community skin item.
const CONFIRM: &str =
    "Click CONFIRM UNSUBSCRIBE to unsubscribe. Steam removes the item's files once the game quits.";
const CONFIRM_SKIN: &str =
    "Click CONFIRM UNSUBSCRIBE to unsubscribe. Its community skins stay until the game restarts.";

/// Seconds after the first UNSUBSCRIBE click before a second click counts, so a double click does not confirm.
const CONFIRM_AFTER: f32 = 0.5;

/// The player's input since the last frame that matters to the open panel.
#[derive(Debug, Default)]
pub struct Frame {
    pub clicked: Option<*mut c_void>,
    /// The widget under the last wheel turn, and the turn (MyGUI uses 120 per notch, positive is up).
    pub wheel: Option<(*mut c_void, i32)>,
    pub drag: Option<Drag>,
    pub typed: Option<String>,
    /// Escape was pressed while the show/sort menu is open; it closes the menu and leaves the panel open.
    pub escape: bool,
    pub opening: bool,
    /// The Steam overlay closed; the player may have subscribed to something there.
    pub overlay_closed: bool,
    pub seconds: f32,
}

/// A request the frame has carried out after the body, outside `catch_unwind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Switch(Part, bool),
    AllOn,
    /// Show or hide the community skins.
    Skins(bool),
    Ask(Ask),
    /// Restart the update on offer.
    Retry,
}

/// Returns the open panel's body at `places` in a view `height` pixels high after `frame` (`None` if unchanged), and
/// the effects to carry out. Fails with `Foreign` if the body's widgets would differ from the panel's, since the looks
/// would then be applied to the wrong widgets.
pub fn redraw(
    state: &mut MenuState,
    places: &PanelPlaces,
    height: i32,
    frame: Frame,
    parts: &Parts,
    workshop: &Workshop,
) -> Result<(Option<Body>, Vec<Effect>), NoMenu> {
    let panel = state.panel.as_ref();
    let clicked = frame.clicked.and_then(|widget| panel?.target_of(widget));
    let wheeled = frame.wheel.and_then(|(widget, turn)| {
        let target = panel?.target_of(widget)?;
        is_list(target).then_some(turn)
    });
    let dragged = frame
        .drag
        .filter(|drag| panel.and_then(|panel| panel.target_of(drag.widget)) == Some(Target::Track))
        .filter(|_| !state.choices.menu_open);
    let choices = &mut state.choices;
    let before = choices.picked;
    if let Some(typed) = frame.typed.filter(|typed| *typed != choices.query) {
        choices.query = typed;
        choices.scroll = 0;
    }
    if frame.escape {
        choices.menu_open = false;
    }
    let snapshot = (workshop.snapshot)();
    let now = (workshop.clock)();
    let skins_shown = (parts.skins_shown)();
    let scene_of =
        |choices: &Choices| scene::scene(choices, now, parts.status, &snapshot, workshop.is_skin);
    let mut effects = Vec::new();
    choices.confirm_in = (choices.confirm_in - frame.seconds).max(0.0);
    if frame.opening || frame.overlay_closed {
        effects.push(Effect::Ask(Ask::Reread));
    }
    let mut shown = scene_of(choices);
    let mut picked_by_click = false;
    if let Some(target) = clicked {
        let picked = choices.picked;
        let menu_was_open = choices.menu_open;
        apply(choices, target, &shown, skins_shown, &mut effects);
        let on_row = matches!(target, Target::Row(_) | Target::WorkshopRow(_));
        picked_by_click = choices.picked != picked || (on_row && !menu_was_open);
        shown = scene_of(choices);
    }
    choices.picked = shown.picked;
    if choices
        .confirming
        .is_some_and(|item| shown.picked != Some(Pick::Item(item)))
    {
        choices.confirming = None;
    }
    if let Some(Pick::Item(item)) = shown.picked
        && (before != shown.picked || frame.opening)
    {
        effects.push(Effect::Ask(Ask::Vote(item)));
    }
    let list = &places.body.list;
    let sections = body::list::sections(
        list,
        choices.show.retrofit,
        shown.parts.rows.len(),
        shown.workshop.as_ref(),
    );
    if let Some(turn) = wheeled {
        choices.scroll = list.scrolled(choices.scroll, turn, sections.content);
    }
    if let Some(drag) = dragged {
        let list_top = places.panel[1] + list.list[1];
        let scroll = match choices.grab {
            Some(grab) if grab.gesture == drag.gesture => grab.scroll,
            _ => list.grabbed(choices.scroll, drag.from - list_top, sections.content),
        };
        choices.grab = Some(Grab {
            gesture: drag.gesture,
            scroll,
        });
        choices.scroll = list.dragged(scroll, drag.to - drag.from, sections.content);
    }
    choices.scroll = list.clamped(choices.scroll, sections.content);
    if picked_by_click && let Some(place) = picked_place(list, &sections, &shown) {
        choices.scroll = list.reveal(choices.scroll, place, sections.content);
    }
    choices.slots = slots(list, &sections, shown.workshop.as_ref(), choices.scroll);
    let pictures = pictures(shown.workshop.as_ref(), &choices.slots, workshop);
    let note = foot_note(&shown, &snapshot);
    let body = body::body(
        &places.body,
        height,
        &Shown {
            parts: &shown.parts,
            workshop: shown.workshop.as_ref(),
            choices,
            workshop_count: match &snapshot.listing {
                Listing::Ready(found) => found.items.len(),
                Listing::Reading | Listing::Failed(_) => 0,
            },
            skins: (parts.skins)().map(|loaded| Skins {
                loaded,
                shown: skins_shown,
            }),
            note: note.as_deref(),
            pictures: &pictures,
        },
    );
    let Some(panel) = &state.panel else {
        return Ok((Some(body), effects));
    };
    if panel.specs != body.specs {
        return Err(NoMenu::Foreign(
            "the panel's body would be other widgets than it was made with".to_owned(),
        ));
    }
    Ok(((panel.looks != body.looks).then_some(body), effects))
}

/// Applies a click on `target` to `choices` and collects its effects, given the scene that was clicked.
fn apply(
    choices: &mut Choices,
    target: Target,
    shown: &Scene,
    skins_shown: bool,
    effects: &mut Vec<Effect>,
) {
    if target != Target::Unsubscribe {
        choices.confirming = None;
    }
    let on_menu = matches!(
        target,
        Target::Menu | Target::ShowRetrofit | Target::ShowWorkshop | Target::SortBy(_)
    );
    if choices.menu_open && !on_menu {
        choices.menu_open = false;
        return;
    }
    let card = shown
        .workshop
        .as_ref()
        .and_then(|workshop| workshop.card.as_ref())
        .filter(|card| !card.busy);
    match target {
        Target::Row(_) | Target::On | Target::Off | Target::Default => {
            match view::event(target, &shown.parts) {
                Some(Event::Pick(part)) => choices.picked = Some(Pick::Part(part)),
                Some(Event::Switch(part, on)) => effects.push(Effect::Switch(part, on)),
                Some(Event::AllOn) => effects.push(Effect::AllOn),
                None => {}
            }
        }
        Target::WorkshopRow(slot) => {
            if let Some(item) = choices.slots.get(slot).copied().flatten() {
                choices.picked = Some(Pick::Item(item));
            }
        }
        Target::SortMenu => choices.menu_open = true,
        Target::ShowRetrofit => choices.show = choices.show.toggled(true),
        Target::ShowWorkshop => choices.show = choices.show.toggled(false),
        Target::SortBy(sort) => {
            choices.sort = sort;
            choices.menu_open = false;
        }
        Target::Retry => effects.push(Effect::Ask(Ask::Reread)),
        Target::OpenWorkshop => effects.push(Effect::Ask(Ask::OpenWorkshop)),
        Target::Like | Target::Dislike => {
            let up = target == Target::Like;
            if let Some(card) = card.filter(|card| card.vote != Some(Some(up))) {
                effects.push(Effect::Ask(Ask::SetVote(card.card.id, up)));
            }
        }
        Target::Unsubscribe => {
            if let Some(card) = card {
                let item = card.card.id;
                if choices.confirming != Some(item) {
                    choices.confirming = Some(item);
                    choices.confirm_in = CONFIRM_AFTER;
                } else if choices.confirm_in == 0.0 {
                    choices.confirming = None;
                    effects.push(Effect::Ask(Ask::Unsubscribe(item)));
                }
            }
        }
        Target::OpenItem => {
            if let Some(card) = card {
                effects.push(Effect::Ask(Ask::OpenItem(card.card.id)));
            }
        }
        Target::Skins => effects.push(Effect::Skins(!skins_shown)),
        Target::List | Target::Track | Target::Menu => {}
    }
}

/// Whether the wheel over `target` scrolls the list: true for the list itself and anything inside it.
fn is_list(target: Target) -> bool {
    matches!(
        target,
        Target::List | Target::Track | Target::Row(_) | Target::WorkshopRow(_) | Target::Retry
    )
}

/// The selected row's place in the list content.
fn picked_place(list: &ListPlaces, sections: &Sections, shown: &Scene) -> Option<[i32; 4]> {
    match shown.picked? {
        Pick::Part(part) => {
            let index = shown.parts.rows.iter().position(|row| row.part == part)?;
            Some(list.row(sections.retrofit?, index))
        }
        Pick::Item(item) => {
            let rows = &shown.workshop.as_ref()?.rows;
            let index = rows.iter().position(|row| row.id == item)?;
            Some(list.row(sections.workshop?, index))
        }
    }
}

/// The item in each WORKSHOP slot at `scroll`, matching what the body draws.
fn slots(
    list: &ListPlaces,
    sections: &Sections,
    workshop: Option<&WorkshopView>,
    scroll: i32,
) -> [Option<u64>; WORKSHOP_SLOTS] {
    let mut slots = [None; WORKSHOP_SLOTS];
    let (first, count) = body::list::rows_in_sight(list, sections, workshop, scroll);
    if let Some(workshop) = workshop {
        let rows = workshop.rows.iter().skip(first).take(count);
        for (slot, row) in slots.iter_mut().zip(rows) {
            *slot = Some(row.id);
        }
    }
    slots
}

/// The ready pictures for the card's item and the items in `slots`. Missing ones are requested, the card's first, then
/// those of the next rows further down the list.
fn pictures(
    section: Option<&WorkshopView>,
    slots: &[Option<u64>; WORKSHOP_SLOTS],
    workshop: &Workshop,
) -> ItemPictures {
    let Some(section) = section else {
        return ItemPictures::default();
    };
    let card = section.card.as_ref();
    let mut previews = vec![card.and_then(|card| {
        let preview = card.card.preview_url.as_deref()?;
        Some((preview, Place::Card))
    })];
    previews.extend(slots.iter().map(|slot| {
        let row = section.rows.iter().find(|row| Some(row.id) == *slot)?;
        Some((row.preview_url.as_deref()?, Place::Row))
    }));
    let last = slots.iter().flatten().last();
    let seen = (section.rows.iter())
        .position(|row| Some(&row.id) == last)
        .map_or(0, |at| at + 1);
    let ahead: Vec<&str> = (section.rows[seen..].iter().take(WORKSHOP_SLOTS))
        .filter_map(|row| row.preview_url.as_deref())
        .collect();
    let mut ready = (workshop.pictures)(&previews, &ahead)
        .into_iter()
        .map(|file| file.map(|file| picture_folder::texture(&file)));
    ItemPictures {
        art: ready.next().flatten(),
        thumbs: std::array::from_fn(|_| ready.next().flatten()),
    }
}

/// The footer note: a pending unsubscribe confirmation, else why the last request failed, else a part waiting for a
/// restart.
fn foot_note(shown: &Scene, snapshot: &Snapshot) -> Option<String> {
    let confirming = shown
        .workshop
        .as_ref()
        .and_then(|workshop| workshop.card.as_ref())
        .filter(|card| card.confirming);
    match confirming {
        Some(card) if card.card.skin => Some(CONFIRM_SKIN.to_owned()),
        Some(_) => Some(CONFIRM.to_owned()),
        None => snapshot.note.clone().or_else(|| shown.parts.note.clone()),
    }
}

#[cfg(test)]
mod tests;
