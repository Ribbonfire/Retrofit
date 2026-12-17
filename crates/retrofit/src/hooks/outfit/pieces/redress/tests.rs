use super::*;
use crate::game::build::character;
use crate::hooks::outfit::pieces::fixture::PIECES;
use crate::hooks::outfit::pieces::slots::{self, SLOTS};
use crate::hooks::outfit::pieces::table::Tag;
use crate::hooks::outfit::pieces::table::tests::with_skin;
use crate::hooks::outfit::pieces::under;
use crate::hooks::outfit::pieces::under::tests::{Lists, vanilla as listed};
use crate::hooks::outfit::pieces::wire::Named;
use crate::hooks::outfit::pieces::wire::codec::tests::{as_sent, hold_look, wearing_items};

const DRESS: [u8; 16] = [0xe1; 16];
const JACKET: usize = 3;
const PLAYER_SIZE: usize = 0x140;
/// The player known to wear `six_and_the_cap`.
const OVER_FIVE: u64 = 9;

/// A list node as MSVC's `unordered_map<int, shared_ptr<Player>>` keeps it: links, key, then the player.
#[repr(C)]
struct Node {
    next: *const Node,
    previous: *const Node,
    key: usize,
    player: *mut u8,
}

/// A template per piece, the skin's two included.
fn templates() -> Templates {
    (0..PIECES.len() + 2)
        .map(|at| Some([0xa0 + at as u8; 16]))
        .collect()
}

fn vanilla() -> Character {
    let mut character = [0; character::SIZE];
    for slot in 0..SLOTS {
        slots::set_uuid(&mut character, slot, listed(slot, 0));
    }
    character
}

/// The skin's dress worn over the jacket at index 2 of its list.
fn in_the_dress() -> Character {
    let mut character = vanilla();
    slots::set_uuid(&mut character, JACKET, DRESS);
    let mark = under::mark(&with_skin(), &Lists, JACKET, &listed(JACKET, 2));
    slots::set_mark(&mut character, JACKET, mark);
    character
}

fn player(look: &Character, revision: i32) -> Box<[u8; PLAYER_SIZE]> {
    let mut player = Box::new([0; PLAYER_SIZE]);
    player[player::CUSTOMIZATION..][..character::SIZE].copy_from_slice(look);
    player[player::REVISION..][..4].copy_from_slice(&revision.to_le_bytes());
    player
}

fn look(player: &[u8; PLAYER_SIZE]) -> Character {
    player[player::CUSTOMIZATION..][..character::SIZE]
        .try_into()
        .expect("the customization's size")
}

fn revision(player: &[u8; PLAYER_SIZE]) -> i32 {
    i32::from_le_bytes(player[player::REVISION..][..4].try_into().expect("4 bytes"))
}

/// A PlayerManager whose list holds `players` in order, its head at `PLAYERS`.
struct Manager {
    words: Box<[usize; 4]>,
    _head: Box<Node>,
    /// Filled before any node is linked, so no node moves once another points at it.
    nodes: Vec<Node>,
}

impl Manager {
    fn new(players: &mut [Box<[u8; PLAYER_SIZE]>]) -> Self {
        let mut head = Box::new(Node {
            next: ptr::null(),
            previous: ptr::null(),
            key: 0,
            player: ptr::null_mut(),
        });
        let head_at: *const Node = &raw const *head;
        let mut nodes: Vec<Node> = (players.iter_mut().enumerate())
            .map(|(key, player)| Node {
                next: head_at,
                previous: head_at,
                key,
                player: player.as_mut_ptr(),
            })
            .collect();
        for at in 1..nodes.len() {
            let next: *const Node = &raw const nodes[at];
            nodes[at - 1].next = next;
        }
        head.next = nodes.first().map_or(head_at, |node| &raw const *node);
        let mut words = Box::new([0usize; 4]);
        words[player_manager::PLAYERS / 8] = head_at as usize;
        Self {
            words,
            _head: head,
            nodes,
        }
    }

    fn manager(&mut self) -> *mut u8 {
        self.words.as_mut_ptr().cast()
    }

    /// Rereads every player as `shown` says, as the tick after a switch does.
    fn redress(&mut self, shown: Skins) -> usize {
        self.pass(&templates(), shown, true, false, || {})
    }

    fn pass(
        &mut self,
        templates: &Templates,
        shown: Skins,
        requested: bool,
        watching: bool,
        tick: impl FnOnce(),
    ) -> usize {
        let table = with_skin();
        let pass = Pass {
            table: &table,
            templates,
            shown,
            known: |steam_id| (steam_id == OVER_FIVE).then(six_and_the_cap),
            requested,
            watching,
        };
        // SAFETY: a whole list of live players, held by `self` and the caller, which `tick` leaves whole.
        unsafe { pass.around(self.manager(), &Lists, tick) }
    }
}

/// Writes `look` and `revision` into the player at `at`, as the game's tick does.
///
/// # Safety
/// `at` is a player made by `player`, alive and not borrowed meanwhile.
unsafe fn dress(at: *mut u8, look: &Character, revision: i32) {
    // SAFETY: the caller's contract.
    let player = unsafe { &mut *at.cast::<[u8; PLAYER_SIZE]>() };
    *player = *self::player(look, revision);
}

#[test]
fn the_switch_dresses_again_only_the_players_it_changes_each_with_its_revision_stepped() {
    // The dressed player second, so a walk that stops early leaves it.
    let mut players = [player(&vanilla(), 5), player(&in_the_dress(), 7)];
    let mut manager = Manager::new(&mut players);
    assert_eq!(manager.redress(Skins::Plain), 1);
    let plain = look(&players[1]);
    assert_eq!(
        slots::uuid(&plain, JACKET),
        listed(JACKET, 2),
        "the jacket under the dress"
    );
    assert_eq!((revision(&players[0]), revision(&players[1])), (5, 8));
    assert_eq!(look(&players[0]), vanilla());
    assert_eq!(manager.redress(Skins::Plain), 0, "plain already");
    assert_eq!(manager.redress(Skins::Shown), 1);
    assert_eq!(look(&players[1]), in_the_dress());
    assert_eq!(revision(&players[1]), 9);
    assert_eq!(manager.redress(Skins::Shown), 0);
}

#[test]
fn an_empty_list_or_none_changes_nothing() {
    let mut manager = Manager::new(&mut []);
    assert_eq!(manager.redress(Skins::Plain), 0);
    let mut words = [0usize; 4];
    // SAFETY: a manager whose list head is null, which the walk reads and stops at.
    let none = unsafe { players(words.as_mut_ptr().cast()) };
    assert!(none.is_empty());
}

#[test]
fn a_list_that_never_comes_back_to_its_head_is_left_after_the_most_players() {
    let mut players = [player(&in_the_dress(), 0)];
    let mut manager = Manager::new(&mut players);
    // The node leads to itself, never to the head.
    let node: *const Node = &raw const manager.nodes[0];
    manager.nodes[0].next = node;
    assert_eq!(manager.redress(Skins::Plain), 1);
    assert_eq!(revision(&players[0]), 1);
    // SAFETY: the list as made above, its one node leading to itself.
    let walked = unsafe { super::players(manager.manager()) };
    assert_eq!(walked.len(), MOST_PLAYERS);
}

#[test]
fn a_change_of_marks_alone_steps_no_revision() {
    // The Santa hat worn with no mark, its template a listed item: rereading marks the template as the item under it,
    // which the game never sees.
    let hat = &PIECES[0];
    let mut templates = templates();
    templates[0] = Some(listed(hat.category, 1));
    let mut worn = vanilla();
    slots::set_uuid(&mut worn, hat.category, hat.uuid);
    let mut players = [player(&worn, 3)];
    let mut manager = Manager::new(&mut players);
    let dressed = manager.pass(&templates, Skins::Shown, true, false, || {});
    assert_eq!(dressed, 0);
    assert!(slots::looks_alike(&look(&players[0]), &worn));
    assert_eq!(slots::mark(&look(&players[0]), hat.category), 0x8001);
    assert_eq!(revision(&players[0]), 3);
}

/// Six items not installed here, plus the skin's cap.
fn six_and_the_cap() -> Look {
    let mut look = wearing_items(&[1, 2, 3, 4, 5, 6]);
    look[7] = Some(Named::Piece(Tag::Skin { item: 42, place: 1 }));
    look
}

#[test]
fn a_look_past_five_skins_is_completed_for_the_player_it_is_known_of() {
    let mut received = vanilla();
    hold_look(&mut received, &as_sent(&six_and_the_cap()));
    let mut players = [player(&received, 1), player(&received, 1)];
    players[1][player::STEAM_ID..][..8].copy_from_slice(&OVER_FIVE.to_le_bytes());
    let mut manager = Manager::new(&mut players);
    assert_eq!(manager.redress(Skins::Shown), 1);
    assert_eq!((revision(&players[0]), revision(&players[1])), (1, 2));
    let worn = look(&players[1]);
    assert_eq!(slots::uuid(&worn, 7), [0xe2; 16]);
    assert_eq!(
        wire::full_look(&with_skin(), &templates(), &worn),
        six_and_the_cap()
    );
    assert_eq!(manager.redress(Skins::Shown), 0);
}

#[test]
fn once_the_switch_moved_the_players_a_tick_dresses_are_read_again_and_no_others() {
    for watching in [false, true] {
        // The tick dresses the second player in a look read with the skins shown, and changes the first's look without
        // stepping its revision, which no tick of the game does.
        let mut players = [player(&vanilla(), 5), player(&vanilla(), 7)];
        let (first, second) = (players[0].as_mut_ptr(), players[1].as_mut_ptr());
        let mut manager = Manager::new(&mut players);
        let tick = || {
            // SAFETY: the players made above, alive, and not borrowed while the pass runs.
            unsafe {
                dress(first, &in_the_dress(), 5);
                dress(second, &in_the_dress(), 8);
            }
        };
        let dressed = manager.pass(&templates(), Skins::Plain, false, watching, tick);
        assert_eq!(look(&players[0]), in_the_dress());
        assert_eq!(revision(&players[0]), 5);
        if watching {
            assert_eq!(dressed, 1);
            assert_eq!(slots::uuid(&look(&players[1]), JACKET), listed(JACKET, 2));
            assert_eq!(revision(&players[1]), 9);
        } else {
            assert_eq!(dressed, 0);
            assert_eq!(look(&players[1]), in_the_dress());
            assert_eq!(revision(&players[1]), 8);
        }
    }
}
