//! What a character names: for each slot, the skin piece its tag stands for.

use super::super::slots::SLOTS;
use super::super::table::Tag;
use super::block;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Piece(Tag),
    /// A skin piece the block (`block`) had no room for; the block records only that there is one.
    More,
}

/// Indexed by slot.
pub type Look = [Option<Named>; SLOTS];

/// Whether a slot of `look` names a piece without saying which.
pub fn has_more(look: &Look) -> bool {
    look.contains(&Some(Named::More))
}

/// Whether `look` names pieces of more skin items than a block has room for.
pub fn overflows(look: &Look) -> bool {
    !has_more(look) && block::unpack(&block::pack(look)).is_some_and(|sent| has_more(&sent))
}

/// Whether `a` and `b` go out as the same block.
pub fn same_block(a: &Look, b: &Look) -> bool {
    block::pack(a) == block::pack(b)
}

/// The first of `known` that is `look` with every piece named, else `look`.
pub fn completed(look: &Look, known: &[Look]) -> Look {
    if !has_more(look) {
        return *look;
    }
    let whole = |known: &&Look| !has_more(known) && same_block(known, look);
    *known.iter().find(whole).unwrap_or(look)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A look naming place 0 of each item, from slot 1 on.
    pub fn wearing(items: &[u64]) -> Look {
        let mut look = [None; SLOTS];
        for (slot, &item) in look[1..].iter_mut().zip(items) {
            *slot = Some(Named::Piece(Tag::Skin { item, place: 0 }));
        }
        look
    }

    /// `look` as it comes out of a block.
    pub fn sent(look: &Look) -> Look {
        block::unpack(&block::pack(look)).expect("a block")
    }

    #[test]
    fn five_items_fit_and_a_sixth_overflows() {
        let five = wearing(&[1, 2, 3, 4, 5, 5, 1, 2]);
        assert!(!overflows(&five));
        assert_eq!(sent(&five), five);
        let six = wearing(&[1, 2, 3, 4, 5, 6]);
        assert!(overflows(&six));
        assert!(!overflows(&sent(&six)), "it does not know what it names");
    }

    #[test]
    fn a_look_is_completed_by_the_one_it_was_sent_from_and_no_other() {
        let six = wearing(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(completed(&sent(&six), &[sent(&six), six]), six);
        assert_eq!(completed(&sent(&six), &[]), sent(&six));
        let other = wearing(&[1, 2, 3, 4, 7, 6]);
        assert_eq!(completed(&sent(&six), &[other]), sent(&six));
        assert_eq!(completed(&sent(&six), &[other, six]), six);
    }
}
