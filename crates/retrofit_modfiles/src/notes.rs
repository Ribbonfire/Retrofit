//! Remarks for a mod's author, capped at [`NOTES`] lines plus one line that counts the rest.

/// The most remarks kept for one mod.
pub const NOTES: usize = 16;

#[derive(Debug, Default, PartialEq)]
pub struct Notes {
    kept: Vec<String>,
    unsaid: usize,
}

impl Notes {
    pub fn add(&mut self, note: String) {
        if self.kept.len() < NOTES {
            self.kept.push(note);
        } else {
            self.unsaid += 1;
        }
    }

    pub fn finish(mut self) -> Vec<String> {
        match self.unsaid {
            0 => {}
            1 => self.kept.push("and 1 more remark".to_owned()),
            more => self.kept.push(format!("and {more} more remarks")),
        }
        self.kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_limit_the_rest_are_counted() {
        let last = |many: usize| {
            let mut notes = Notes::default();
            (0..many).for_each(|at| notes.add(at.to_string()));
            let kept = notes.finish();
            (kept.len(), kept.last().cloned().unwrap_or_default())
        };
        assert_eq!(last(NOTES), (NOTES, (NOTES - 1).to_string()));
        assert_eq!(last(NOTES + 1), (NOTES + 1, "and 1 more remark".to_owned()));
        assert_eq!(
            last(NOTES + 3),
            (NOTES + 1, "and 3 more remarks".to_owned())
        );
    }
}
