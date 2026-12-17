//! Remarks for a skin's author. The first left-out piece is also kept separately: when no piece survives, it is the
//! reason given for refusing the item.

use retrofit_modfiles::notes;

#[derive(Debug, Default, PartialEq)]
pub struct Notes {
    notes: notes::Notes,
    first_left_out: Option<String>,
}

impl Notes {
    pub fn add(&mut self, note: String) {
        self.notes.add(note);
    }

    /// Records that the piece at index `place` cannot be worn.
    pub fn leave_out(&mut self, place: u8, why: &str) {
        let piece = format!("piece {}: {why}", usize::from(place) + 1);
        self.add(format!("{piece}; left out"));
        self.first_left_out.get_or_insert(piece);
    }

    pub fn first_left_out(&self) -> Option<&str> {
        self.first_left_out.as_deref()
    }

    pub fn finish(self) -> Vec<String> {
        self.notes.finish()
    }
}

#[cfg(test)]
mod tests {
    use retrofit_modfiles::notes::NOTES;

    use super::*;

    #[test]
    fn the_first_piece_left_out_is_kept_apart() {
        let mut notes = Notes::default();
        assert_eq!(notes.first_left_out(), None);
        (0..NOTES).for_each(|at| notes.add(at.to_string()));
        notes.leave_out(2, "it has no \"icon\"");
        notes.leave_out(4, "it has no \"name\"");
        assert_eq!(notes.first_left_out(), Some("piece 3: it has no \"icon\""));
        assert_eq!(notes.finish()[NOTES], "and 2 more remarks");
    }
}
