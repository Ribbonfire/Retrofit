//! The names of the items' authors. `RequestUserInformation` returns `false` once Steam has fetched a user's name,
//! and only then is the name read. Until then a user is asked for at most once per [`ASK_AGAIN_MS`], so a list of
//! authors costs a few calls a second rather than one per author per frame.

use std::collections::HashMap;

use crate::steam::Steam;

pub const ASK_AGAIN_MS: u64 = 1000;

#[derive(Debug, Default)]
pub struct Names {
    known: HashMap<u64, String>,
    /// When each user whose name is still unknown was last asked for, in ms.
    asked: HashMap<u64, u64>,
}

impl Names {
    /// `user`'s name, once Steam has it. Asks Steam again if the last request is old enough.
    pub fn get(&mut self, steam: &mut impl Steam, user: u64, now_ms: u64) -> Option<&str> {
        if !self.known.contains_key(&user) {
            let due = self
                .asked
                .get(&user)
                .is_none_or(|&asked| now_ms.saturating_sub(asked) >= ASK_AGAIN_MS);
            if !due {
                return None;
            }
            self.asked.insert(user, now_ms);
            if steam.request_name(user) {
                return None;
            }
            let name = steam.name(user);
            if name.is_empty() {
                return None;
            }
            self.asked.remove(&user);
            self.known.insert(user, name);
        }
        self.known.get(&user).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    #[test]
    fn a_name_steam_has_is_read_at_once_and_kept() {
        let mut steam = Fake::default();
        steam.names.insert(5, ("Ann".to_owned(), 0));
        let mut names = Names::default();
        assert_eq!(names.get(&mut steam, 5, 0), Some("Ann"));
        steam.names.clear();
        assert_eq!(
            names.get(&mut steam, 5, 1),
            Some("Ann"),
            "kept, not asked again"
        );
    }

    #[test]
    fn a_name_being_fetched_is_asked_again_only_after_the_pause() {
        let mut steam = Fake::default();
        steam.names.insert(5, ("Ann".to_owned(), 2));
        let mut names = Names::default();
        assert_eq!(names.get(&mut steam, 5, 0), None);
        assert_eq!(
            names.get(&mut steam, 5, ASK_AGAIN_MS - 1),
            None,
            "too soon to ask"
        );
        assert_eq!(steam.names[&5].1, 1, "one ask so far");
        assert_eq!(names.get(&mut steam, 5, ASK_AGAIN_MS), None);
        assert_eq!(names.get(&mut steam, 5, 2 * ASK_AGAIN_MS), Some("Ann"));
    }

    #[test]
    fn an_empty_name_is_not_kept() {
        let mut steam = Fake::default();
        let mut names = Names::default();
        assert_eq!(names.get(&mut steam, 9, 0), None);
        steam.names.insert(9, ("Bo".to_owned(), 0));
        assert_eq!(names.get(&mut steam, 9, 1), None, "asked again too soon");
        assert_eq!(names.get(&mut steam, 9, ASK_AGAIN_MS), Some("Bo"));
    }
}
