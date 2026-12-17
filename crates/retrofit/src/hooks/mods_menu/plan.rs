//! Decides what a frame does to the buttons and the panel, from the player's input and the menu found that frame.
//! Nothing here calls MyGUI, so it runs inside `catch_unwind`.

use std::ffi::c_void;

use super::body::Body;
use super::game_menu::{Menu, NoMenu};
use super::layout::{self, Action, PanelPlaces, Room};
use super::motion::{Motion, Pose};
use super::redraw::{self, Effect, Frame};
use super::{MadeButton, MenuState, Parts, Workshop};
use crate::hooks::mygui::clicks::Drag;

/// The changes for this frame.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub make: Option<Make>,
    /// Whether to remove the RETRY UPDATE button from the menu.
    pub drop_retry: bool,
    pub panel: PanelChange,
    /// The body's new look, if it differs from the current one.
    pub body: Option<Body>,
    /// Switches and requests to run once the rest is applied.
    pub effects: Vec<Effect>,
    /// The new panel and dimmer pose during a slide.
    pub pose: Option<Pose>,
    /// New highlight states for MODS and RETRY UPDATE, when the mouse entered or left them.
    pub light: Option<bool>,
    pub light_retry: Option<bool>,
}

/// The MODS button to create, plus RETRY UPDATE when `retry` is set.
#[derive(Debug, PartialEq, Eq)]
pub struct Make {
    pub room: Room,
    pub retry: bool,
}

/// What this frame does with the panel.
#[derive(Debug, PartialEq, Eq)]
pub enum PanelChange {
    Keep,
    /// Show it at these places, creating it the first time.
    Open(PanelPlaces),
    Close,
    /// Move it to these places after the view was resized while it is open.
    Move(PanelPlaces),
}

/// The player's input since the last frame (the widget clicked, the wheel turn and the widget under it, the drag,
/// whether Escape was pressed, whether the Steam overlay closed, the watched widget under the mouse, and the search
/// text if the open panel's could be read), along with whether an update is offered for a retry and the frame time in
/// seconds.
pub struct Input {
    pub clicked: Option<*mut c_void>,
    pub wheel: Option<(*mut c_void, i32)>,
    pub drag: Option<Drag>,
    pub escape: bool,
    pub overlay_closed: bool,
    pub focused: Option<*mut c_void>,
    pub typed: Option<String>,
    pub offered: bool,
    pub seconds: f32,
}

/// Plans this frame from the menu `found` and the player's `input`: create the buttons in a menu that has none, remove
/// RETRY UPDATE once nothing is offered, open or close the panel, and move it after a resize. In the open panel, it
/// redraws what changed and collects the switches and requests a click causes, for `carry_out` to apply. Escape closes
/// the show/sort menu if it is open, and the panel otherwise.
pub fn plan(
    state: &mut MenuState,
    found: &Menu,
    input: Input,
    parts: &Parts,
    workshop: &Workshop,
) -> Result<Option<Change>, NoMenu> {
    let Input {
        clicked,
        wheel,
        drag,
        escape,
        overlay_closed,
        focused,
        typed,
        offered,
        seconds,
    } = input;
    let kept = state.button.map(|button| button.widget);
    let make = match (found.button, kept) {
        (None, _) => {
            // The menu was rebuilt, taking the button with it. The panel went too, unless it is still in this menu, in
            // which case it is closed below as if by Escape.
            state.button = None;
            state.retry = None;
            if state.panel.as_ref().map(|panel| panel.widgets.panel) != found.panel {
                state.panel = None;
                state.open = false;
                state.motion = Motion::default();
                state.choices = state.choices.for_new_panel();
            }
            let (panel, options, exit) =
                (found.places.button_panel, found.options, found.places.exit);
            let room = layout::room(panel, options, exit).ok_or_else(|| {
                NoMenu::Wait(format!(
                    "the menu's buttons are at {panel:?}, {options:?} and {exit:?}, with no room for one more"
                ))
            })?;
            Some(Make {
                room,
                retry: offered,
            })
        }
        (Some(found), Some(kept)) if found == kept => None,
        (Some(_), _) => {
            return Err(NoMenu::Foreign(
                "the menu has a MODS button this run did not make".to_owned(),
            ));
        }
    };
    if state.panel.as_ref().map(|panel| panel.widgets.panel) != found.panel {
        return Err(NoMenu::Foreign(
            "the menu has a MODS panel this run did not make".to_owned(),
        ));
    }
    let close = state.panel.as_ref().map(|panel| panel.widgets.close);
    let is = |widget: Option<*mut c_void>| clicked.is_some() && clicked == widget;
    let [width, height] = found.view;
    let places = layout::panel_places(width, height);
    let view_fits = places.is_some();
    let menu_escape = escape && state.open && state.choices.menu_open;
    let closing = (escape && !menu_escape) || make.is_some();
    let panel = match layout::action(state.open, is(kept), is(close), closing) {
        Action::Open => PanelChange::Open(places.ok_or_else(|| {
            NoMenu::Wait(format!(
                "the view is {width} x {height}, with no room for the panel"
            ))
        })?),
        Action::Close => PanelChange::Close,
        Action::Nothing => {
            let kept = state.panel.as_ref().map(|panel| panel.places);
            match places {
                Some(places) if state.open && kept != Some(places) => PanelChange::Move(places),
                _ => PanelChange::Keep,
            }
        }
    };
    let places = match &panel {
        PanelChange::Open(places) | PanelChange::Move(places) => Some(*places),
        // A view too small for the panel is redrawn only once it fits again, never with places meant for another
        // height.
        PanelChange::Keep if state.open && view_fits => {
            state.panel.as_ref().map(|panel| panel.places)
        }
        PanelChange::Keep | PanelChange::Close => None,
    };
    if panel == PanelChange::Close {
        state.choices.menu_open = false;
        state.choices.confirming = None;
    }
    let (open, starts) = match panel {
        PanelChange::Open(_) => (true, true),
        PanelChange::Close => (false, false),
        PanelChange::Keep | PanelChange::Move(_) => (state.open, false),
    };
    let pose = state.motion.step(seconds, open, starts).or_else(|| {
        // A resize snaps the panel to its resting place, so a sliding panel needs its pose reapplied.
        matches!(panel, PanelChange::Move(_))
            .then(|| state.motion.on_its_way(open))
            .flatten()
    });
    // A button created this frame starts unlit; hovering lights it from the next frame.
    let light = |button: Option<MadeButton>| {
        let button = button?;
        let on = focused == Some(button.widget);
        (on != button.lit).then_some(on)
    };
    let drop_retry = state.retry.is_some() && !offered;
    let pressed = !drop_retry && is(state.retry.map(|button| button.widget));
    let light_retry = light(state.retry);
    let light = light(state.button);
    let frame = Frame {
        clicked,
        wheel,
        drag,
        typed,
        escape: menu_escape,
        opening: matches!(panel, PanelChange::Open(_)),
        overlay_closed,
        seconds,
    };
    let (body, mut effects) = match places {
        Some(places) => redraw::redraw(state, &places, height, frame, parts, workshop)?,
        None => (None, Vec::new()),
    };
    if pressed {
        effects.push(Effect::Retry);
    }
    let changed = make.is_some()
        || drop_retry
        || panel != PanelChange::Keep
        || body.is_some()
        || !effects.is_empty()
        || pose.is_some()
        || light.is_some()
        || light_retry.is_some();
    Ok(changed.then_some(Change {
        make,
        drop_retry,
        panel,
        body,
        effects,
        pose,
        light,
        light_retry,
    }))
}
