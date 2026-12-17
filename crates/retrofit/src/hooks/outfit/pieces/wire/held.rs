//! Skin pieces that a character in memory names but does not wear: the skin is not installed, the skins are shown
//! plain, or no one has said which piece it is. Their names do not fit beside the worn pieces' marks, so this process
//! keeps them and the character carries a number for them. The number is written to both words 7 and 8, because a slot
//! the game resets loses its word. Each slot they are for has `HELD` in its half.
//!
//! Any look another player sends may be a new one, so the look least recently sent or read is dropped first. The looks
//! from the player's own character file are kept apart, where nobody else's can push them out.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::super::slots::{Character, SLOTS, colour, mark, set_colour, set_mark};
use super::super::table::Tag;
use super::codec::TAG;
use super::look::{Look, Named};

/// A tag half the Santa outfit's numbers never reach.
pub const HELD: u16 = TAG | 0x2000;
const WORDS: [usize; 2] = [7, 8];
/// The high byte of a number's word, which 0.5.8's tags never have.
const NUMBER: u32 = 0x5200_0000;
const NUMBER_BITS: u32 = 0x00ff_ffff;
/// Far more looks than the players of one world wear; past it, the least recently used goes.
const MOST: usize = 1024;
const MOST_OWN: usize = 64;

static LOOKS: Mutex<Looks> = Mutex::new(Looks {
    next: 0,
    kept: VecDeque::new(),
    own: VecDeque::new(),
});

struct Looks {
    next: u32,
    kept: VecDeque<(u32, Look)>,
    /// The looks of the player's own character file.
    own: VecDeque<(u32, Look)>,
}

impl Looks {
    fn number(&mut self, look: Look) -> u32 {
        if let Some((number, _)) = self.find(|(_, kept)| *kept == look) {
            return number;
        }
        if self.kept.len() == MOST {
            self.kept.pop_front();
        }
        let number = self.next;
        self.next = (number + 1) & NUMBER_BITS;
        self.kept.push_back((number, look));
        number
    }

    fn get(&mut self, number: u32) -> Option<Look> {
        let (_, look) = self.find(|(kept, _)| *kept == number)?;
        Some(look)
    }

    // A found look of another player's moves to the back of the queue, the last to go.
    fn find(&mut self, wanted: impl Fn(&(u32, Look)) -> bool) -> Option<(u32, Look)> {
        if let Some(&own) = self.own.iter().find(|look| wanted(look)) {
            return Some(own);
        }
        let at = self.kept.iter().rposition(wanted)?;
        let found = self.kept.remove(at)?;
        self.kept.push_back(found);
        Some(found)
    }

    fn pin(&mut self, number: u32) {
        let Some(at) = self.kept.iter().rposition(|(kept, _)| *kept == number) else {
            return;
        };
        if self.own.len() == MOST_OWN {
            self.own.pop_front();
        }
        self.own.extend(self.kept.remove(at));
    }
}

fn looks() -> MutexGuard<'static, Looks> {
    LOOKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes what `look` names into `character`: the outfit's pieces as their tags, the skins' pieces as held. Other
/// slots' halves are left alone.
pub fn hold(character: &mut Character, look: &Look) {
    let mut held = [None; SLOTS];
    for (slot, &named) in look.iter().enumerate() {
        match named {
            None => {}
            Some(Named::Piece(Tag::Outfit(number))) => set_mark(character, slot, TAG | number),
            Some(_) => {
                held[slot] = named;
                set_mark(character, slot, HELD);
            }
        }
    }
    forget(character);
    if held != [None; SLOTS] {
        let number = NUMBER | looks().number(held);
        for word in WORDS {
            set_colour(character, word, number);
        }
    }
}

/// What `slot`, whose half is `HELD`, names.
pub fn named(character: &Character, slot: usize) -> Option<Named> {
    let number = (WORDS.iter()).find_map(|&word| number(character, word))?;
    looks().get(number)?[slot]
}

/// Moves the look held by `character`, the player's own, out of reach of other players' looks.
pub fn pin(character: &Character) {
    if let Some(number) = (WORDS.iter()).find_map(|&word| number(character, word)) {
        looks().pin(number);
    }
}

/// Clears the number `character` carries.
pub fn forget(character: &mut Character) {
    for word in WORDS {
        if number(character, word).is_some() {
            set_colour(character, word, 0);
        }
    }
}

/// Clears the held slots and the number of a character that came from outside: a number means nothing outside the
/// process that wrote it.
pub fn distrust(character: &mut Character) {
    forget(character);
    for slot in 0..SLOTS {
        if mark(character, slot) == HELD {
            set_mark(character, slot, 0);
        }
    }
}

fn number(character: &Character, word: usize) -> Option<u32> {
    let value = colour(character, word);
    (value & !NUMBER_BITS == NUMBER).then_some(value & NUMBER_BITS)
}

#[cfg(test)]
mod tests {
    use super::super::look::tests::wearing;
    use super::*;
    use crate::game::build::character;

    #[test]
    fn what_a_character_holds_is_read_back_and_survives_the_loss_of_one_word() {
        let mut look = wearing(&[70, 80, 90]);
        look[6] = Some(Named::Piece(Tag::Outfit(5)));
        look[8] = Some(Named::More);
        let mut whole = [0; character::SIZE];
        hold(&mut whole, &look);
        assert_eq!((mark(&whole, 6), mark(&whole, 4)), (0x4005, 0));
        for lost in WORDS {
            let mut character = whole;
            set_colour(&mut character, lost, 0);
            for slot in [1, 2, 3, 8] {
                assert_eq!(mark(&character, slot), HELD);
                assert_eq!(named(&character, slot), look[slot], "slot {slot}");
            }
        }
    }

    #[test]
    fn a_character_that_holds_nothing_carries_no_number_and_keeps_0_5_8s_words() {
        let mut character = [0; character::SIZE];
        hold(&mut character, &wearing(&[70]));
        assert_ne!(colour(&character, 8), 0);
        hold(&mut character, &[None; SLOTS]);
        assert_eq!((colour(&character, 7), colour(&character, 8)), (0, 0));
        set_colour(&mut character, 7, 0x5653_4300);
        hold(&mut character, &[None; SLOTS]);
        assert_eq!(colour(&character, 7), 0x5653_4300);
    }

    #[test]
    fn a_look_has_one_number_the_one_unused_longest_goes_first_and_the_players_own_never() {
        let mut looks = Looks {
            next: NUMBER_BITS,
            kept: VecDeque::new(),
            own: VecDeque::new(),
        };
        let [first, second, third, own] = [1, 2, 3, 4].map(|item| looks.number(wearing(&[item])));
        assert_eq!([first, second], [NUMBER_BITS, 0]);
        looks.pin(own);
        assert_eq!(looks.number(wearing(&[1])), first);
        assert_eq!(looks.get(second), Some(wearing(&[2])));
        for item in 5..=MOST as u64 + 2 {
            looks.number(wearing(&[item]));
        }
        assert_eq!(looks.kept.len(), MOST);
        assert_eq!(looks.get(third), None);
        assert_eq!(looks.get(first), Some(wearing(&[1])));
        assert_eq!(looks.get(second), Some(wearing(&[2])));
        for item in 0..2 * MOST as u64 {
            looks.number(wearing(&[10_000 + item]));
        }
        assert_eq!(looks.get(first), None);
        assert_eq!(looks.get(own), Some(wearing(&[4])));
        assert_eq!(looks.number(wearing(&[4])), own);
    }

    #[test]
    fn a_number_from_outside_is_cleared_with_its_slots() {
        let mut character = [0; character::SIZE];
        hold(&mut character, &wearing(&[70, 80]));
        distrust(&mut character);
        assert_eq!(character, [0; character::SIZE]);
    }
}
