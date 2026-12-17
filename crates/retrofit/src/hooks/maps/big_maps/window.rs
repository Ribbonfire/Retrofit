//! The streaming window around the editor's camera: which worlds need it, where it is centred, and switching the
//! surface's parts to it and back.

use crate::game::build::{
    CELL_METRES, ENGINE_CELLS, WHOLE, WHOLE_MOST_CELLS, WINDOW, assets, ground, surface,
};

/// An editor world's extent in cells on each axis: the first cell and one past the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: [i32; 2],
    pub y: [i32; 2],
}

impl Bounds {
    /// Reads the editor's four i32 (first x, one past the last x, first y, one past the last y), if they describe a
    /// world the engine can hold.
    pub fn of([x_least, x_past, y_least, y_past]: [i32; 4]) -> Option<Self> {
        let [least, past] = ENGINE_CELLS;
        let side = |from: i32, to: i32| least <= from && from < to && to <= past;
        (side(x_least, x_past) && side(y_least, y_past)).then_some(Self {
            x: [x_least, x_past],
            y: [y_least, y_past],
        })
    }

    pub fn width(&self) -> i32 {
        self.x[1] - self.x[0]
    }

    pub fn height(&self) -> i32 {
        self.y[1] - self.y[0]
    }

    /// Whether the world is too big for the editor to draw whole.
    pub fn needs_window(&self) -> bool {
        self.width() > WHOLE_MOST_CELLS || self.height() > WHOLE_MOST_CELLS
    }

    /// SetCentre's centre for a camera looking at `target` (metres): the target, clamped to the world.
    pub fn centre(&self, [x, y]: [f32; 2]) -> (i32, i32) {
        // The cast saturates out-of-range floats and turns NaN into 0; the clamp then handles either.
        let inside = |metres: f32, [least, past]: [i32; 2]| {
            (metres as i32).clamp(least * CELL_METRES, past * CELL_METRES)
        };
        (inside(x, self.x), inside(y, self.y))
    }
}

/// A part of the surface: its offset in the surface, the offset of its mode field, and its name for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    offset: usize,
    mode: usize,
    pub name: &'static str,
}

pub const PARTS: [Part; 2] = [
    Part {
        offset: surface::GROUND,
        mode: ground::MODE,
        name: "ground",
    },
    Part {
        offset: surface::ASSETS,
        mode: assets::MODE,
        name: "objects",
    },
];

/// What happened to a part when the window opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// It drew the whole map and now uses the window.
    Switched,
    /// It already used the window, or the surface has no such part.
    Unchanged,
    /// Its mode is neither the editor's nor the window's, so it is left alone.
    Other(i32),
}

/// The mode fields this hook switched, by address, so that only those are switched back.
#[derive(Debug, Default)]
pub struct Switched(Vec<usize>);

impl Switched {
    pub const fn new() -> Self {
        Self(Vec::new())
    }
}

impl Switched {
    /// Switches each part of `surface` that draws the whole map to the window.
    ///
    /// # Safety
    /// `surface` is the editor's terrain surface, on the thread that runs the editor's update, while no update of its
    /// parts runs (SetCentre has waited for it).
    pub unsafe fn open(&mut self, surface: *mut u8) -> [Opened; 2] {
        PARTS.map(|part| {
            // SAFETY: the caller's contract; discovery pins the parts' offsets and the offsets of their modes.
            let Some(mode) = (unsafe { part.mode_of(surface) }) else {
                return Opened::Unchanged;
            };
            // SAFETY: as above.
            match unsafe { mode.read() } {
                WHOLE => {
                    // SAFETY: as above; the part's own update reads the field each time it runs.
                    unsafe { mode.write(WINDOW) };
                    self.0.push(mode as usize);
                    Opened::Switched
                }
                WINDOW => Opened::Unchanged,
                other => Opened::Other(other),
            }
        })
    }

    /// Switches each part this switched, and that still uses the window, back to the whole map.
    ///
    /// # Safety
    /// As for `open`.
    pub unsafe fn close(&mut self, surface: *mut u8) {
        if self.0.is_empty() {
            return;
        }
        for part in PARTS {
            // SAFETY: the caller's contract.
            let Some(mode) = (unsafe { part.mode_of(surface) }) else {
                continue;
            };
            // SAFETY: as above.
            if self.0.contains(&(mode as usize)) && unsafe { mode.read() } == WINDOW {
                // SAFETY: as above.
                unsafe { mode.write(WHOLE) };
            }
        }
        self.0.clear();
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        !self.0.is_empty()
    }
}

impl Part {
    // The address of the part's mode field, if the surface has the part.
    //
    // # Safety
    // `surface` is a live terrain surface.
    unsafe fn mode_of(self, surface: *mut u8) -> Option<*mut i32> {
        // SAFETY: the caller's contract; the surface holds the part's pointer there, null when it has no such part.
        let part = unsafe { surface.add(self.offset).cast::<*mut u8>().read_unaligned() };
        (!part.is_null()).then(|| part.wrapping_add(self.mode).cast::<i32>())
    }
}

#[cfg(test)]
mod tests;
