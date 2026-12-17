//! Reconstructs drags on watched widgets from the mouse events MyGUI delivers: moves over a widget, moves while a
//! button holds it, the click, and the mouse leaving. Only the vertical position is tracked.
//!
//! MyGUI passes no position with a click, so a click is placed where the mouse last moved on the widget.

use std::ffi::c_void;

/// The left button held on `widget`, moving from view row `from` to `to`. `gesture` stays the same until the button
/// is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag {
    pub widget: *mut c_void,
    pub gesture: u32,
    pub from: i32,
    pub to: i32,
}

/// Mouse state over the watched widgets, which are identified by address.
#[derive(Debug)]
pub struct Pointer {
    /// The widget the mouse last moved or dragged on, and the mouse's distance from the top of the view.
    at: Option<(usize, i32)>,
    /// The widget being dragged, and where the drag began.
    held: Option<(usize, i32)>,
    gesture: u32,
    /// The latest drag not yet taken: widget, gesture, `from` and `to`.
    drag: Option<(usize, u32, i32, i32)>,
}

impl Pointer {
    pub const NONE: Self = Self {
        at: None,
        held: None,
        gesture: 0,
        drag: None,
    };

    pub fn moved(&mut self, widget: usize, top: i32) {
        self.at = Some((widget, top));
    }

    pub fn dragged(&mut self, widget: usize, top: i32) {
        let from = match self.held {
            Some((held, from)) if held == widget => from,
            _ => self.place_on(widget).unwrap_or(top),
        };
        self.held = Some((widget, from));
        self.at = Some((widget, top));
        self.drag = Some((widget, self.gesture, from, top));
    }

    /// The button was released over `widget`. Records a drag that stays in place, unless a real drag just ended.
    pub fn clicked(&mut self, widget: usize) {
        if self.held.is_none()
            && let Some(top) = self.place_on(widget)
        {
            self.drag = Some((widget, self.gesture, top, top));
        }
        self.let_go();
    }

    /// The mouse left `widget`. MyGUI reports this only once no button holds the widget, so a drag released off the
    /// widget ends here.
    pub fn left(&mut self, widget: usize) {
        if self.at.is_some_and(|(at, _)| at == widget) {
            self.at = None;
        }
        self.let_go();
    }

    pub fn take(&mut self) -> Option<Drag> {
        let (widget, gesture, from, to) = self.drag.take()?;
        Some(Drag {
            widget: widget as *mut c_void,
            gesture,
            from,
            to,
        })
    }

    fn place_on(&self, widget: usize) -> Option<i32> {
        self.at.and_then(|(at, top)| (at == widget).then_some(top))
    }

    fn let_go(&mut self) {
        self.held = None;
        self.gesture = self.gesture.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: usize = 0x10;
    const ROW: usize = 0x20;

    /// Takes the drag, without its gesture.
    fn taken(pointer: &mut Pointer) -> Option<(usize, i32, i32)> {
        let drag = pointer.take()?;
        Some((drag.widget as usize, drag.from, drag.to))
    }

    #[test]
    fn a_drag_goes_from_where_the_mouse_was_on_the_widget_and_is_one_gesture_until_let_go() {
        let mut pointer = Pointer::NONE;
        pointer.moved(TRACK, 100);
        pointer.dragged(TRACK, 104);
        let first = pointer.take().expect("a drag");
        assert_eq!((first.from, first.to), (100, 104));
        assert_eq!(pointer.take(), None, "taken once");
        pointer.dragged(TRACK, 110);
        pointer.dragged(TRACK, 150);
        let second = pointer.take().expect("the drag goes on");
        assert_eq!((second.from, second.to), (100, 150));
        assert_eq!(second.gesture, first.gesture);
        pointer.clicked(TRACK);
        assert_eq!(pointer.take(), None, "the drag's end is no click");
        pointer.dragged(TRACK, 151);
        let next = pointer.take().expect("another drag");
        assert_ne!(next.gesture, first.gesture);
        assert_eq!(next.to, 151);
    }

    #[test]
    fn a_click_is_a_drag_that_stays_where_the_mouse_last_moved() {
        let mut pointer = Pointer::NONE;
        pointer.clicked(TRACK);
        assert_eq!(pointer.take(), None, "no place known");
        pointer.moved(ROW, 40);
        pointer.clicked(TRACK);
        assert_eq!(pointer.take(), None, "another widget's place");
        pointer.moved(TRACK, 70);
        pointer.clicked(TRACK);
        assert_eq!(taken(&mut pointer), Some((TRACK, 70, 70)));
        pointer.clicked(TRACK);
        assert_eq!(taken(&mut pointer), Some((TRACK, 70, 70)), "once more");
    }

    #[test]
    fn a_click_after_a_drag_is_where_the_drag_ended() {
        let mut pointer = Pointer::NONE;
        pointer.moved(TRACK, 100);
        pointer.dragged(TRACK, 160);
        pointer.take();
        pointer.clicked(TRACK);
        pointer.clicked(TRACK);
        assert_eq!(taken(&mut pointer), Some((TRACK, 160, 160)));
    }

    #[test]
    fn a_drag_let_go_off_the_widget_ends_as_the_mouse_leaves_and_its_place_is_forgotten() {
        let mut pointer = Pointer::NONE;
        pointer.moved(TRACK, 100);
        pointer.dragged(TRACK, 300);
        let first = pointer.take().expect("a drag");
        pointer.left(TRACK);
        pointer.dragged(TRACK, 20);
        let next = pointer.take().expect("another drag");
        assert_ne!(next.gesture, first.gesture);
        assert_eq!((next.from, next.to), (20, 20));
    }
}
