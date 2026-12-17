//! The customization slots a piece can fill, with the names authors write and the game's category indices.
//! Face (category 0) is excluded: it carries the skin colour and is not part of an outfit.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Hair,
    FacialHair,
    Torso,
    Gloves,
    Shoes,
    Legs,
    Hat,
    Backpack,
}

// In enum order: `Display` indexes this by discriminant.
const ALL: [(Slot, &str); 8] = [
    (Slot::Hair, "hair"),
    (Slot::FacialHair, "facial_hair"),
    (Slot::Torso, "torso"),
    (Slot::Gloves, "gloves"),
    (Slot::Shoes, "shoes"),
    (Slot::Legs, "legs"),
    (Slot::Hat, "hat"),
    (Slot::Backpack, "backpack"),
];

impl Slot {
    pub fn parse(text: &str) -> Option<Self> {
        ALL.iter()
            .find(|(_, name)| *name == text)
            .map(|&(slot, _)| slot)
    }

    /// The game's category index, which is also the slot's position in character data.
    pub fn category(self) -> usize {
        match self {
            Self::Hair => 1,
            Self::FacialHair => 2,
            Self::Torso => 3,
            Self::Gloves => 4,
            Self::Shoes => 5,
            Self::Legs => 6,
            Self::Hat => 7,
            Self::Backpack => 8,
        }
    }

    /// The accepted names, for remarks that list them.
    pub fn names() -> impl Iterator<Item = &'static str> {
        ALL.iter().map(|&(_, name)| name)
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(ALL[*self as usize].1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_reads_back_as_its_slot() {
        for name in Slot::names() {
            let slot = Slot::parse(name).expect("a slot's name");
            assert_eq!(slot.to_string(), name);
        }
        for text in ["", "face", "Hat", "hat ", "facial hair", "head"] {
            assert_eq!(Slot::parse(text), None, "{text}");
        }
    }

    #[test]
    fn the_categories_are_the_games_one_to_eight() {
        let categories: Vec<usize> = Slot::names()
            .filter_map(Slot::parse)
            .map(Slot::category)
            .collect();
        assert_eq!(categories, [1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
