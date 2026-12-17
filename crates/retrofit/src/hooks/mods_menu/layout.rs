//! Layout of Retrofit's menu buttons and the panel, computed from the current positions of the game's menu widgets.
//! Pure, so it runs inside `catch_unwind`. The panel's proportions scale with the view height: it is 1050 px wide at
//! 1080 and 746 px at 768.

pub mod body;
pub mod item;
pub mod list;
pub mod menu;

use self::body::BodyPlaces;

/// The largest plausible width or height, in pixels; anything beyond it was not read from a real widget.
const MAX_SIDE: i32 = 16_384;

/// The panel width, header height, and header element positions, each as a fraction of the view height. The header
/// spans the list, to the left of the card (`body`), and CLOSE sits at the list's right edge.
const PANEL_WIDTH: f64 = 0.972;
const HEADER_HEIGHT: f64 = 0.091;
const ICON_LEFT: f64 = 0.034;
const ICON_SIDE: f64 = 0.028;
const TITLE_LEFT: f64 = 0.078;
const TITLE_WIDTH: f64 = 0.3;
const CLOSE_RIGHT: f64 = 0.031;
const CLOSE_TOP: f64 = 0.026;
const CLOSE_WIDTH: f64 = 0.13;
const CLOSE_HEIGHT: f64 = 0.039;

/// The most buttons Retrofit adds to the game's button panel: MODS and RETRY UPDATE.
const MOST_BUTTONS: i32 = 2;

/// The game's button panel, where EXIT GAME moves down one step for each of Retrofit's buttons above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    panel: [i32; 4],
    exit: [i32; 4],
    step: i32,
}

impl Room {
    /// The row `down` steps below EXIT GAME's original place (0 is that place). Retrofit's buttons take the first rows
    /// and EXIT GAME the next one.
    pub fn row(&self, down: i32) -> [i32; 4] {
        let [left, top, width, height] = self.exit;
        [left, top + down * self.step, width, height]
    }

    /// The button panel grown to hold `buttons` extra buttons.
    pub fn panel(&self, buttons: i32) -> [i32; 4] {
        let [left, top, width, height] = self.panel;
        [left, top, width, height + buttons * self.step]
    }
}

/// The panel's layout. The panel and the dimmer are in root coordinates; everything else is relative to the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelPlaces {
    /// Covers the whole view, behind the panel.
    pub dimmer: [i32; 4],
    pub panel: [i32; 4],
    pub header: [i32; 4],
    pub icon: [i32; 4],
    pub title: [i32; 4],
    pub close: [i32; 4],
    /// The body below the header.
    pub body: BodyPlaces,
}

/// What a frame does with the panel.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Open,
    Close,
}

/// The room for Retrofit's buttons from EXIT GAME's place downwards, given the button `panel`, OPTIONS and EXIT GAME.
/// One step is the distance from OPTIONS' top to EXIT GAME's. `None` when any position is implausible.
pub fn room(panel: [i32; 4], options: [i32; 4], exit: [i32; 4]) -> Option<Room> {
    let step = exit[1].checked_sub(options[1])?;
    let plausible = [panel, options, exit].iter().all(|place| plausible(*place))
        && (1..=MAX_SIDE).contains(&step)
        && panel[3] + MOST_BUTTONS * step <= MAX_SIDE;
    plausible.then_some(Room { panel, exit, step })
}

/// The panel along the right side of a `width` x `height` view, with its header elements; `None` for an implausible
/// view.
pub fn panel_places(width: i32, height: i32) -> Option<PanelPlaces> {
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return None;
    }
    let share = |fraction: f64| (f64::from(height) * fraction).round() as i32;
    let panel_width = share(PANEL_WIDTH).min(width);
    let header = share(HEADER_HEIGHT);
    let icon = share(ICON_SIDE);
    let close = [share(CLOSE_WIDTH), share(CLOSE_HEIGHT)];
    let body = body::body_places(panel_width, height);
    let list_width = body.card.card[0];
    Some(PanelPlaces {
        dimmer: [0, 0, width, height],
        panel: [width - panel_width, 0, panel_width, height],
        header: [0, 0, list_width, header],
        icon: [share(ICON_LEFT), (header - icon) / 2, icon, icon],
        title: [share(TITLE_LEFT), 0, share(TITLE_WIDTH), header],
        close: [
            list_width - share(CLOSE_RIGHT) - close[0],
            share(CLOSE_TOP),
            close[0],
            close[1],
        ],
        body,
    })
}

/// What this frame does with the panel, given whether it is `open`, whether MODS or CLOSE was clicked, and whether
/// Escape was pressed.
pub fn action(open: bool, mods_clicked: bool, close_clicked: bool, escape: bool) -> Action {
    if open && (close_clicked || escape) {
        Action::Close
    } else if !open && mods_clicked {
        Action::Open
    } else {
        Action::Nothing
    }
}

fn plausible([left, top, width, height]: [i32; 4]) -> bool {
    (-MAX_SIDE..=MAX_SIDE).contains(&left)
        && (-MAX_SIDE..=MAX_SIDE).contains(&top)
        && (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's button panel at 1080p (`MainMenu.layout`'s fractions of 1920 x 1080), with OPTIONS and EXIT GAME.
    const PANEL: [i32; 4] = [0, 489, 385, 313];
    const OPTIONS: [i32; 4] = [73, 189, 312, 63];
    const EXIT: [i32; 4] = [73, 250, 312, 63];

    #[test]
    fn each_button_moves_exit_game_one_step_down_in_a_panel_one_step_taller() {
        let room = room(PANEL, OPTIONS, EXIT).expect("room");
        assert_eq!((room.row(0), room.panel(0)), (EXIT, PANEL));
        assert_eq!(room.row(1), [73, 311, 312, 63]);
        assert_eq!(room.panel(1), [0, 489, 385, 374]);
        assert_eq!(room.row(2), [73, 372, 312, 63]);
        assert_eq!(room.panel(2), [0, 489, 385, 435]);
    }

    #[test]
    fn no_room_at_a_place_that_is_no_widgets_or_with_exit_game_not_below_options() {
        assert_eq!(room(PANEL, EXIT, EXIT), None);
        assert_eq!(room(PANEL, EXIT, OPTIONS), None);
        assert_eq!(room([0, 489, 0, 313], OPTIONS, EXIT), None);
        assert_eq!(room(PANEL, [73, 189, 312, 0], EXIT), None);
        assert_eq!(room(PANEL, OPTIONS, [73, 250, MAX_SIDE + 1, 63]), None);
        assert_eq!(room([0, 489, 385, MAX_SIDE], OPTIONS, EXIT), None);
        assert_eq!(room([-MAX_SIDE - 1, 489, 385, 313], OPTIONS, EXIT), None);
        assert_eq!(room([0, MAX_SIDE + 1, 385, 313], OPTIONS, EXIT), None);
        let (lowest, highest) = ([73, i32::MIN, 312, 63], [73, i32::MAX, 312, 63]);
        assert_eq!(room(PANEL, lowest, highest), None, "a step past i32");
        let one_step = [73, 190, 312, 63];
        assert!(room(PANEL, OPTIONS, one_step).is_some());
        let at_the_limit = [0, 489, 385, MAX_SIDE - 2 * 61];
        assert!(room(at_the_limit, OPTIONS, EXIT).is_some());
        let past_it = [0, 489, 385, MAX_SIDE - 2 * 61 + 1];
        assert_eq!(room(past_it, OPTIONS, EXIT), None);
    }

    #[test]
    fn the_panel_matches_the_design_at_1080p_and_768p() {
        assert_eq!(
            panel_places(1920, 1080),
            Some(PanelPlaces {
                dimmer: [0, 0, 1920, 1080],
                panel: [870, 0, 1050, 1080],
                header: [0, 0, 630, 98],
                icon: [37, 34, 30, 30],
                title: [84, 0, 324, 98],
                close: [457, 28, 140, 42],
                body: body::body_places(1050, 1080),
            })
        );
        assert_eq!(
            panel_places(1024, 768),
            Some(PanelPlaces {
                dimmer: [0, 0, 1024, 768],
                panel: [278, 0, 746, 768],
                header: [0, 0, 448, 70],
                icon: [26, 24, 22, 22],
                title: [60, 0, 230, 70],
                close: [324, 20, 100, 30],
                body: body::body_places(746, 768),
            })
        );
    }

    #[test]
    fn a_view_narrower_than_the_panel_gets_it_whole_and_an_implausible_view_none() {
        let narrow = panel_places(600, 768).expect("a plausible view");
        assert_eq!(narrow.panel, [0, 0, 600, 768]);
        assert_eq!(panel_places(0, 768), None);
        assert_eq!(panel_places(1024, 0), None);
        assert_eq!(panel_places(MAX_SIDE + 1, 768), None);
        assert_eq!(panel_places(1024, MAX_SIDE + 1), None);
        assert!(panel_places(MAX_SIDE, MAX_SIDE).is_some());
    }

    #[test]
    fn the_mods_button_opens_a_closed_panel_and_close_or_escape_close_an_open_one() {
        assert_eq!(action(false, true, false, false), Action::Open);
        assert_eq!(action(true, false, true, false), Action::Close);
        assert_eq!(action(true, false, false, true), Action::Close);
        assert_eq!(action(true, true, false, false), Action::Nothing);
        assert_eq!(action(false, false, true, true), Action::Nothing);
        assert_eq!(action(false, false, false, false), Action::Nothing);
    }
}
