//! Moves an editor camera's far plane past the game's own when the ground reaches farther. The World Builder builds
//! its camera with the far plane at 4500 m and the Tile Builder at 1500 m, so ground beyond that is visibly cut off in
//! front of the camera. While such ground is open the plane moves out to its farthest corner as seen from the eye,
//! and back to the game's value when ground that fits is opened.

use crate::log;

/// Added beyond the ground's corners for hills and for the eye moving before the next update.
pub const MARGIN_METRES: f32 = 500.0;
/// The farthest the plane goes: the largest world's diagonal from a camera pulled far back.
pub const MOST_METRES: f32 = 30_000.0;

/// The plane that reaches, from `eye`, every corner of the ground spanning `xs` and `ys` (metres, smaller first, at
/// height 0). Never nearer than the game's own plane, `game`.
pub fn reaching(eye: [f32; 3], xs: (f32, f32), ys: (f32, f32), game: f32) -> f32 {
    if !eye.iter().all(|axis| axis.is_finite()) {
        // The editor has lost its eye position: keep the game's plane.
        return game;
    }
    let farthest = [xs.0, xs.1]
        .into_iter()
        .flat_map(|x| [ys.0, ys.1].map(|y| (x, y)))
        .map(|(x, y)| (x - eye[0]).hypot(y - eye[1]).hypot(eye[2]))
        .fold(0.0, f32::max);
    (farthest + MARGIN_METRES).clamp(game, MOST_METRES)
}

/// What one editor update does to the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Write(f32),
    Keep,
    /// The plane holds neither the game's value nor ours. It is not the field Retrofit expects, so it is left alone.
    Foreign(f32),
}

/// A plane Retrofit moved: the editor instance and the value written.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moved {
    instance: usize,
    to: f32,
}

/// One editor's far plane; the game builds that editor's camera with the plane at `game`.
#[derive(Debug)]
pub struct Plane {
    game: f32,
    /// The camera and the corner it reaches, as the log names them.
    camera: &'static str,
    corner: &'static str,
    moved: Option<Moved>,
    /// The instance whose plane was moved out last; only its first move is logged.
    out_on: Option<usize>,
    /// A foreign plane is logged once.
    said_foreign: bool,
}

impl Plane {
    pub const fn new(game: f32, camera: &'static str, corner: &'static str) -> Self {
        Self {
            game,
            camera,
            corner,
            moved: None,
            out_on: None,
            said_foreign: false,
        }
    }

    /// Moves the plane at `field` on the editor `instance` out to `wanted`, or back to the game's with `None`.
    ///
    /// # Safety
    /// `field` is the far plane of the live editor's camera, on its update's thread.
    pub unsafe fn settle(&mut self, instance: usize, field: *mut f32, wanted: Option<f32>) {
        // SAFETY: the caller's contract.
        let current = unsafe { field.read_unaligned() };
        let step = match wanted {
            Some(wanted) => self.raise(instance, current, wanted),
            None => self.lower(instance, current),
        };
        match step {
            Step::Write(value) => {
                if value != self.game && self.first_out(instance) {
                    log::line(&format!(
                        "{} sees {value:.0} m far, {} (the game's {:.0})",
                        self.camera, self.corner, self.game
                    ));
                }
                // SAFETY: as above. The renderer reads the plane from other threads; an aligned f32 store is atomic on
                // x86-64, so a frame sees either the old plane or the new one.
                unsafe { field.write_unaligned(value) };
            }
            Step::Keep => {}
            Step::Foreign(value) => {
                if !std::mem::replace(&mut self.said_foreign, true) {
                    log::line(&format!(
                        "{}'s far plane holds {value}, not the game's {:.0}; left as it is",
                        self.camera, self.game
                    ));
                }
            }
        }
    }

    // The step that moves the plane of `instance`, now `current`, out to `wanted` for ground past the game's plane.
    fn raise(&mut self, instance: usize, current: f32, wanted: f32) -> Step {
        if wanted == self.game {
            return self.lower(instance, current);
        }
        let ours = self.holds(instance, current);
        if !ours && current != self.game {
            self.moved = None;
            return Step::Foreign(current);
        }
        if current == wanted {
            return Step::Keep;
        }
        self.moved = Some(Moved {
            instance,
            to: wanted,
        });
        Step::Write(wanted)
    }

    // The step that puts the game's plane back on `instance`, now `current`, if Retrofit moved it.
    fn lower(&mut self, instance: usize, current: f32) -> Step {
        let ours = self.holds(instance, current);
        self.moved = None;
        if ours {
            Step::Write(self.game)
        } else {
            Step::Keep
        }
    }

    // Whether this is the first move out on `instance`, which gets logged; true once per instance.
    fn first_out(&mut self, instance: usize) -> bool {
        self.out_on.replace(instance) != Some(instance)
    }

    // Whether the plane holds the value written to this instance; a new instance starts from the game's own.
    fn holds(&self, instance: usize, current: f32) -> bool {
        self.moved
            .is_some_and(|moved| moved.instance == instance && moved.to == current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDITOR: usize = 0x1000;
    const GAME: f32 = 1500.0;

    #[test]
    fn the_plane_reaches_the_farthest_corner_with_the_margin() {
        // A 64 x 64 tile, 0..4096 m, seen from 300 m above its middle: the corners are 2048 * sqrt 2 away.
        let plane = reaching([2048.0, 2048.0, 300.0], (0.0, 4096.0), (0.0, 4096.0), GAME);
        let corner = 2048.0_f32.hypot(2048.0).hypot(300.0);
        assert!((plane - (corner + MARGIN_METRES)).abs() < 1.0, "{plane}");
        // From its corner the far corner is a diagonal away.
        let plane = reaching([0.0, 0.0, 0.0], (0.0, 4096.0), (0.0, 2048.0), GAME);
        assert!((plane - (4096.0_f32.hypot(2048.0) + MARGIN_METRES)).abs() < 1.0);
    }

    #[test]
    fn never_nearer_than_the_games_plane_nor_past_the_most_and_a_lost_eye_keeps_the_games() {
        assert_eq!(
            reaching([32.0, 32.0, 10.0], (0.0, 64.0), (0.0, 64.0), GAME),
            GAME
        );
        assert_eq!(
            reaching([0.0, 0.0, 90_000.0], (0.0, 64.0), (0.0, 64.0), GAME),
            MOST_METRES
        );
        for lost in [f32::NAN, f32::INFINITY] {
            assert_eq!(
                reaching([1000.0, lost, 9000.0], (0.0, 4096.0), (0.0, 4096.0), GAME),
                GAME,
                "{lost}"
            );
        }
    }

    #[test]
    fn ground_past_the_plane_moves_the_games_plane_and_ground_that_fits_puts_it_back() {
        let mut plane = Plane::new(GAME, "the camera", "the far corner");
        assert_eq!(plane.raise(EDITOR, GAME, 9000.0), Step::Write(9000.0));
        assert_eq!(plane.raise(EDITOR, 9000.0, 9000.0), Step::Keep);
        assert_eq!(plane.raise(EDITOR, 9000.0, 9500.0), Step::Write(9500.0));
        assert_eq!(plane.lower(EDITOR, 9500.0), Step::Write(GAME));
        assert_eq!(plane.lower(EDITOR, GAME), Step::Keep);
        // The camera moved in until the game's plane suffices: back to it, and closing writes nothing more.
        assert_eq!(plane.raise(EDITOR, GAME, 9000.0), Step::Write(9000.0));
        assert_eq!(plane.raise(EDITOR, 9000.0, GAME), Step::Write(GAME));
        assert_eq!(plane.raise(EDITOR, GAME, GAME), Step::Keep);
        assert_eq!(plane.lower(EDITOR, GAME), Step::Keep);
        assert_eq!(
            plane.raise(EDITOR, GAME, 9000.0),
            Step::Write(9000.0),
            "out again"
        );
    }

    #[test]
    fn the_first_time_out_is_said_once_per_editor_instance() {
        let mut plane = Plane::new(GAME, "the camera", "the far corner");
        assert!(plane.first_out(EDITOR));
        assert!(!plane.first_out(EDITOR), "out again on the same editor");
        assert!(plane.first_out(EDITOR + 0x800));
        assert!(plane.first_out(EDITOR), "an instance made again");
    }

    #[test]
    fn a_value_neither_the_games_nor_ours_is_left_alone() {
        let mut plane = Plane::new(GAME, "the camera", "the far corner");
        assert_eq!(plane.raise(EDITOR, 1234.0, 9000.0), Step::Foreign(1234.0));
        assert_eq!(plane.lower(EDITOR, 1234.0), Step::Keep);
        // Ours, then changed by something else: no longer ours.
        assert_eq!(plane.raise(EDITOR, GAME, 9000.0), Step::Write(9000.0));
        assert_eq!(plane.raise(EDITOR, 777.0, 9000.0), Step::Foreign(777.0));
        assert_eq!(plane.lower(EDITOR, 777.0), Step::Keep);
        let mut world = Plane::new(4500.0, "the camera", "the far corner");
        assert_eq!(
            world.raise(EDITOR, GAME, 9000.0),
            Step::Foreign(GAME),
            "the game's value is the editor's own"
        );
    }

    #[test]
    fn a_new_editor_instance_starts_from_the_games_plane() {
        let mut plane = Plane::new(GAME, "the camera", "the far corner");
        assert_eq!(plane.raise(EDITOR, GAME, 9000.0), Step::Write(9000.0));
        // The editor was made again elsewhere: its plane is the game's, and the old instance's value is not ours there.
        assert_eq!(plane.lower(EDITOR + 0x800, 9000.0), Step::Keep);
        assert_eq!(
            plane.raise(EDITOR + 0x800, GAME, 9000.0),
            Step::Write(9000.0)
        );
    }
}
