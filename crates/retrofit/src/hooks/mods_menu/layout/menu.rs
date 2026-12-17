//! Layout of the show/sort menu, which opens below the search, over the list, with the two section toggles and the
//! WORKSHOP section's five sort orders. The menu is positioned in the panel, its elements in the menu, and a choice's
//! contents in the choice. Values are pixels at 1080, scaled with the view height.

use super::body::scaled;
use retrofit_ugc::order::Sort;

const MENU: [i32; 4] = [36, 174, 400, 290];
const SHOW_TITLE: [i32; 4] = [22, 18, 300, 24];
const SHOW: [[i32; 4]; 2] = [[22, 50, 172, 40], [204, 50, 172, 40]];
const SORT_TITLE: [i32; 4] = [22, 100, 300, 24];
const FIRST_SORT: [i32; 4] = [22, 132, 172, 40];
const SORT_STEP: [i32; 2] = [182, 48];
/// A show choice's tick, label and count, and a sort choice's label, relative to the choice.
const TICK: [i32; 4] = [12, 10, 20, 20];
const SHOW_WORDS: [i32; 4] = [40, 0, 96, 40];
const COUNT: [i32; 4] = [130, 0, 30, 40];
const SORT_WORDS: [i32; 4] = [16, 0, 150, 40];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuPlaces {
    pub menu: [i32; 4],
    pub show_title: [i32; 4],
    /// RETROFIT, then WORKSHOP.
    pub show: [[i32; 4]; 2],
    pub sort_title: [i32; 4],
    /// One per sort order, in `Sort::ALL` order.
    pub sorts: [[i32; 4]; Sort::ALL.len()],
    pub tick: [i32; 4],
    pub show_words: [i32; 4],
    pub count: [i32; 4],
    pub sort_words: [i32; 4],
}

pub fn menu_places(height: i32) -> MenuPlaces {
    let at = |place| scaled(place, height);
    MenuPlaces {
        menu: at(MENU),
        show_title: at(SHOW_TITLE),
        show: SHOW.map(at),
        sort_title: at(SORT_TITLE),
        sorts: std::array::from_fn(|index| {
            let [left, top, width, choice] = FIRST_SORT;
            let (column, row) = ((index % 2) as i32, (index / 2) as i32);
            at([
                left + SORT_STEP[0] * column,
                top + SORT_STEP[1] * row,
                width,
                choice,
            ])
        }),
        tick: at(TICK),
        show_words: at(SHOW_WORDS),
        count: at(COUNT),
        sort_words: at(SORT_WORDS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_1080p_the_menu_matches_the_design_two_choices_a_line() {
        let menu = menu_places(1080);
        assert_eq!(menu.menu, MENU);
        assert_eq!(menu.sorts[1], [204, 132, 172, 40], "Recently updated");
        assert_eq!(menu.sorts[4], [22, 228, 172, 40], "Name A-Z");
    }

    #[test]
    fn every_choice_stands_inside_the_menu_and_clear_of_the_others() {
        for height in [720, 768, 1080, 2160] {
            let menu = menu_places(height);
            let [_, _, width, tall] = menu.menu;
            let choices: Vec<[i32; 4]> = menu.show.iter().chain(&menu.sorts).copied().collect();
            for (index, a) in choices.iter().enumerate() {
                assert!(
                    a[0] >= 0 && a[0] + a[2] <= width && a[1] + a[3] <= tall,
                    "{height}"
                );
                for b in &choices[index + 1..] {
                    let apart = a[0] + a[2] <= b[0]
                        || b[0] + b[2] <= a[0]
                        || a[1] + a[3] <= b[1]
                        || b[1] + b[3] <= a[1];
                    assert!(apart, "{height}: {a:?} {b:?}");
                }
            }
        }
    }
}
