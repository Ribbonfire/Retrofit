//! The panel's slide in and out. It slides in from the right edge of the view while a dimmer, `rgba(8, 10, 12, 0.42)`,
//! fades in over the menu behind it, and leaves the same way.
//!
//! Timing follows a typical drawer, 250 ms in and a quicker 180 ms out, on a single ease-out cubic `1 - (1 - p)^3`.
//! Run forward it decelerates as the panel lands; run backward it accelerates as the panel leaves. A reversal halfway
//! continues from the panel's current position without a jump.

/// Full duration of the slide in and the slide out, in seconds.
const IN_SECONDS: f32 = 0.25;
const OUT_SECONDS: f32 = 0.18;
/// The dimmer's colour, and its alpha once the panel is fully in.
pub const DIM_COLOUR: [f32; 4] = [8.0 / 255.0, 10.0 / 255.0, 12.0 / 255.0, 1.0];
pub const DIM_ALPHA: f32 = 0.42;

/// Progress of the slide in: 0 is off-screen, 1 is in place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    progress: f32,
}

/// The panel and dimmer state for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Horizontal offset from the resting place, as a fraction of the panel width: 1 is just off-screen, 0 in place.
    pub shift: f32,
    pub dim: f32,
    /// The slide out has finished; both widgets are hidden.
    pub gone: bool,
}

impl Pose {
    /// The panel's left edge, given `left`, the resting place's.
    pub fn left(&self, left: i32, width: i32) -> i32 {
        left + (self.shift * width as f32).round() as i32
    }
}

impl Motion {
    /// Advances by `seconds`, towards the resting place while `open` and off-screen otherwise, and returns the pose if
    /// anything moved. The frame in which the panel `starts` showing moves nothing and always returns the pose: the
    /// start of the slide in, or wherever an interrupted slide out left the panel.
    pub fn step(&mut self, seconds: f32, open: bool, starts: bool) -> Option<Pose> {
        let before = self.progress;
        if !starts {
            let seconds = if seconds.is_finite() {
                seconds.max(0.0)
            } else {
                0.0
            };
            self.progress = if open {
                (before + seconds / IN_SECONDS).min(1.0)
            } else {
                (before - seconds / OUT_SECONDS).max(0.0)
            };
        }
        (starts || self.progress != before).then(|| self.pose(open))
    }

    /// The current pose, while the panel is mid-slide.
    pub fn on_its_way(&self, open: bool) -> Option<Pose> {
        (self.progress > 0.0 && self.progress < 1.0).then(|| self.pose(open))
    }

    fn pose(&self, open: bool) -> Pose {
        let shown = 1.0 - (1.0 - self.progress).powi(3);
        Pose {
            shift: 1.0 - shown,
            dim: DIM_ALPHA * shown,
            gone: !open && self.progress == 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    /// The poses of a slide run frame by frame until it stops.
    fn run(motion: &mut Motion, open: bool) -> Vec<Pose> {
        std::iter::from_fn(|| motion.step(FRAME, open, false)).collect()
    }

    #[test]
    fn the_way_in_starts_out_of_sight_and_lands_in_its_place_in_a_quarter_second() {
        let mut motion = Motion::default();
        let start = motion
            .step(FRAME, true, true)
            .expect("the first frame places it");
        assert_eq!((start.shift, start.dim, start.gone), (1.0, 0.0, false));
        let poses = run(&mut motion, true);
        assert_eq!(poses.len(), 15, "250 ms at 60 frames a second");
        let last = poses.last().expect("a pose");
        assert_eq!((last.shift, last.dim), (0.0, DIM_ALPHA));
        assert!(
            poses.windows(2).all(|pair| pair[1].shift < pair[0].shift),
            "always on its way"
        );
        let steps: Vec<f32> = poses
            .windows(2)
            .map(|pair| pair[0].shift - pair[1].shift)
            .collect();
        assert!(
            steps.windows(2).all(|pair| pair[1] < pair[0]),
            "slowing as it lands: {steps:?}"
        );
        assert_eq!(motion.step(FRAME, true, false), None, "still once in");
    }

    #[test]
    fn the_way_out_is_faster_speeds_up_as_it_leaves_and_ends_hidden() {
        let mut motion = Motion::default();
        let _ = motion.step(FRAME, true, true);
        let _ = run(&mut motion, true);
        let poses = run(&mut motion, false);
        assert_eq!(poses.len(), 11, "180 ms");
        let steps: Vec<f32> = poses
            .windows(2)
            .map(|pair| pair[1].shift - pair[0].shift)
            .collect();
        let (whole, last) = steps.split_at(steps.len() - 1);
        assert!(
            whole.windows(2).all(|pair| pair[1] >= pair[0]),
            "leaving slower first, then faster: {steps:?}"
        );
        assert!(last[0] > 0.0, "the last frame only what was left");
        assert!(
            poses[..10].iter().all(|pose| !pose.gone),
            "seen until the end"
        );
        let last = poses.last().expect("a pose");
        assert_eq!((last.shift, last.dim, last.gone), (1.0, 0.0, true));
    }

    #[test]
    fn a_reversal_mid_way_goes_on_from_where_the_panel_is() {
        let mut motion = Motion::default();
        let _ = motion.step(FRAME, true, true);
        let way_in: Vec<Pose> = (0..6)
            .filter_map(|_| motion.step(FRAME, true, false))
            .collect();
        let back = motion.step(FRAME, false, false).expect("it moves");
        let at = way_in.last().expect("a pose").shift;
        assert!(
            back.shift > at && back.shift - at < 0.15,
            "{at} then {}",
            back.shift
        );
        let again = motion.step(0.0, true, true).expect("shown again");
        assert_eq!(
            again.shift, back.shift,
            "a click on MODS takes it from there"
        );
    }

    #[test]
    fn a_long_frame_ends_the_way_and_a_bad_one_moves_nothing() {
        let mut motion = Motion::default();
        let _ = motion.step(FRAME, true, true);
        assert_eq!(motion.step(f32::NAN, true, false), None);
        assert_eq!(motion.step(-1.0, true, false), None);
        let pose = motion.step(2.0, true, false).expect("in at once");
        assert_eq!(pose.shift, 0.0);
    }

    #[test]
    fn the_left_edge_is_the_place_plus_the_shift_of_the_width() {
        let pose = |shift| Pose {
            shift,
            dim: 0.0,
            gone: false,
        };
        assert_eq!(pose(1.0).left(870, 1050), 1920);
        assert_eq!(pose(0.0).left(870, 1050), 870);
        assert_eq!(pose(0.5).left(870, 1050), 1395);
    }
}
