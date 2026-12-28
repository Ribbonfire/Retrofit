//! Check mode: compares what our loop would do for the parts of a body with what the game's loop then does.

use super::Act;
use crate::game::buoyancy::Part;
use crate::game::impulse::Impulse;

pub struct Checked {
    /// What our loop would do for the current body, in order. `None` for a body left to the game.
    acts: Option<Vec<Expected>>,
    queue: usize,
    /// Index in `acts` of the next push.
    next: usize,
    /// The part whose flags the game has changed since the last push, and the new flags. That part's push must come
    /// next.
    flagged: Option<(*const Part, u8)>,
    equal: u64,
    differed: u64,
}

struct Expected {
    impulse: Impulse,
    flagged: Option<(*const Part, u8)>,
}

impl Checked {
    pub const fn new() -> Self {
        Self {
            acts: None,
            queue: 0,
            next: 0,
            flagged: None,
            equal: 0,
            differed: 0,
        }
    }

    pub fn body_starts(&mut self, queue: usize) {
        self.acts = Some(Vec::new());
        self.queue = queue;
        self.next = 0;
        self.flagged = None;
    }

    pub fn expect(&mut self, act: &Act) {
        if let Some(acts) = &mut self.acts {
            acts.push(Expected {
                impulse: act.impulse,
                flagged: act.flags.map(|flags| (act.part, flags)),
            });
        }
    }

    pub fn flagged(&mut self, part: *const Part, flags: u8) {
        let before = self.flagged.replace((part, flags));
        self.no_push_for(before);
    }

    pub fn queued(&mut self, queue: usize, impulse: &Impulse) {
        let flagged = self.flagged.take();
        let Some(acts) = &self.acts else { return };
        let same = acts.get(self.next).is_some_and(|expected| {
            queue == self.queue
                && expected.flagged == flagged
                && expected.impulse.bits() == impulse.bits()
        });
        self.next += 1;
        self.count(same);
    }

    /// Pushes of ours that the game never made count as differences too.
    pub fn body_ends(&mut self) {
        let flagged = self.flagged.take();
        self.no_push_for(flagged);
        if let Some(acts) = self.acts.take() {
            self.differed += acts.len().saturating_sub(self.next) as u64;
        }
    }

    // Our loop changes a part's flags only when it pushes the part.
    fn no_push_for(&mut self, flagged: Option<(*const Part, u8)>) {
        if self.acts.is_some() && flagged.is_some() {
            self.differed += 1;
        }
    }

    pub fn take_counts(&mut self) -> (u64, u64) {
        (
            std::mem::take(&mut self.equal),
            std::mem::take(&mut self.differed),
        )
    }

    fn count(&mut self, same: bool) {
        *(if same {
            &mut self.equal
        } else {
            &mut self.differed
        }) += 1;
    }
}
