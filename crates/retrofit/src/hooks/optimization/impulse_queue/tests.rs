use std::collections::VecDeque;

use super::*;
use crate::game::bullet::shape::Aligned;

/// An impulse with `id` as its body and in the last lane of its matrix.
fn impulse(id: i32) -> Impulse {
    let mut place = [[0.0; 4]; 4];
    place[3][3] = f32::from_bits(id.cast_unsigned());
    Impulse {
        body: id,
        force: Aligned([0.0; 4]),
        arm: Aligned([0.0; 4]),
        place,
        flag: 1,
    }
}

impl Queue {
    const EMPTY: Self = Self {
        proxy: 0,
        map: ptr::null_mut(),
        slots: 0,
        first: 0,
        len: 0,
    };

    /// A deque of `slots` slots with `ids` from slot `first` on, as pops from the front leave one.
    fn of(slots: usize, first: usize, ids: &[i32]) -> Self {
        let map = Box::leak(vec![ptr::null_mut(); slots].into_boxed_slice());
        let queue = Self {
            proxy: 0,
            map: map.as_mut_ptr(),
            slots,
            first,
            len: ids.len(),
        };
        for (at, &id) in ids.iter().enumerate() {
            // SAFETY: a slot of the map above.
            unsafe { *queue.slot(at) = Box::into_raw(Box::new(impulse(id))) };
        }
        queue
    }

    fn ids(&self) -> Vec<i32> {
        (0..self.len)
            .map(|at| {
                // SAFETY: a slot in use points at an impulse.
                let held = unsafe { **self.slot(at) };
                assert_eq!(held.place[3][3].to_bits(), held.body.cast_unsigned());
                held.body
            })
            .collect()
    }

    /// Every block in the slots, in use or kept.
    fn blocks(&self) -> Vec<*mut Impulse> {
        (0..self.slots)
            // SAFETY: slots of the map.
            .map(|at| unsafe { *self.map.add(at) })
            .filter(|block| !block.is_null())
            .collect()
    }

    /// Frees the blocks and the map, as the game does to clear a deque.
    fn clear(&mut self) {
        for block in self.blocks() {
            // SAFETY: each block is a box, held by one slot.
            drop(unsafe { Box::from_raw(block) });
        }
        if !self.map.is_null() {
            // SAFETY: the map is a leaked boxed slice of this length.
            drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(self.map, self.slots)) });
        }
        (self.map, self.slots, self.first, self.len) = (ptr::null_mut(), 0, 0, 0);
    }
}

/// A world's physics, as far as the turn reads it.
#[repr(C, align(16))]
struct Physics([u8; 0x400]);

impl Physics {
    fn new(sent: Queue, held: Queue, queued: Queue) -> Box<Self> {
        let mut physics = Box::new(Self([0; 0x400]));
        for (offset, queue) in [(SENT, sent), (HELD, held), (QUEUED, queued)] {
            // SAFETY: the offsets lie in the buffer and are 8-aligned.
            unsafe {
                physics
                    .0
                    .as_mut_ptr()
                    .add(offset)
                    .cast::<Queue>()
                    .write(queue)
            };
        }
        physics
    }

    fn address(&mut self) -> usize {
        self.0.as_mut_ptr() as usize
    }

    fn queue(&mut self, offset: usize) -> &mut Queue {
        // SAFETY: a queue written by `new`.
        unsafe { &mut *((self.address() + offset) as *mut Queue) }
    }
}

impl Drop for Physics {
    fn drop(&mut self) {
        for offset in [SENT, HELD, QUEUED] {
            self.queue(offset).clear();
        }
    }
}

// The game's turn, modelled on its code: clear `held`, move `sent` into it, append copies of `queued`.
unsafe extern "C-unwind" fn game_turn(physics: usize) {
    // SAFETY: the test's physics.
    let (sent, held, queued) = unsafe {
        (
            &mut *((physics + SENT) as *mut Queue),
            &mut *((physics + HELD) as *mut Queue),
            &mut *((physics + QUEUED) as *mut Queue),
        )
    };
    held.clear();
    held.exchange(sent);
    if queued.len == 0 {
        return;
    }
    let mut ids: VecDeque<i32> = held.ids().into();
    ids.extend(queued.ids());
    let ids: Vec<i32> = ids.into();
    held.clear();
    *held = Queue::of((ids.len() + 1).next_power_of_two().max(8), 0, &ids);
    queued.forget_impulses();
}

fn turned(mode: LeverMode, mut physics: Box<Physics>) -> (Box<Physics>, ImpulseQueueCounters) {
    let counters = ImpulseQueueCounters::new();
    // SAFETY: the test's physics and turn.
    unsafe { take_turn(physics.address(), mode, &counters, game_turn) };
    (physics, counters)
}

#[test]
fn the_game_and_the_lever_hold_the_same_impulses_in_the_same_order() {
    // (sent, its first slot, queued, its first slot): queued alone, wrapped around the ring's end, and behind impulses
    // in sent.
    let scenes: [(&[i32], usize, &[i32], usize); 6] = [
        (&[], 0, &[1, 2, 3], 0),
        (&[], 0, &[1, 2, 3, 4, 5], 6),
        (&[9, 8], 0, &[1, 2, 3], 0),
        (&[9, 8, 7], 7, &[1, 2, 3], 1),
        (&[9], 3, &[1], 8),
        (&[9, 8], 0, &[], 0),
    ];
    for (sent, sent_first, queued, queued_first) in scenes {
        let build = || {
            Physics::new(
                Queue::of(8, sent_first, sent),
                Queue::of(8, 2, &[70, 71]),
                Queue::of(8, queued_first, queued),
            )
        };
        let (mut game, _) = turned(LeverMode::Off, build());
        let (mut ours, _) = turned(LeverMode::On, build());
        let expected = [sent, queued].concat();
        for physics in [&mut game, &mut ours] {
            assert_eq!(physics.queue(HELD).ids(), expected);
            assert_eq!(physics.queue(QUEUED).len, 0);
            assert_eq!(physics.queue(SENT).len, 0);
        }
    }
}

#[test]
fn the_queued_blocks_are_passed_on_and_the_read_ones_come_back_for_the_next_tick() {
    let mut physics = Physics::new(
        Queue::EMPTY,
        Queue::of(8, 0, &[70, 71]),
        Queue::of(8, 0, &[1, 2]),
    );
    let (read, queued) = (physics.queue(HELD).blocks(), physics.queue(QUEUED).blocks());
    let (mut physics, counters) = turned(LeverMode::On, physics);
    assert_eq!(physics.queue(HELD).blocks(), queued);
    assert_eq!(physics.queue(QUEUED).blocks(), read);
    assert_eq!((counters.handed.get(), counters.impulses.get()), (1, 2));
}

#[test]
fn a_queue_without_room_for_the_impulses_ahead_is_left_to_the_game() {
    let full: Vec<i32> = (0..7).collect();
    let physics = Physics::new(Queue::of(8, 0, &[9]), Queue::EMPTY, Queue::of(8, 0, &full));
    let (mut physics, counters) = turned(LeverMode::On, physics);
    assert_eq!(physics.queue(HELD).ids(), [&[9], full.as_slice()].concat());
    assert_eq!((counters.handed.get(), counters.refused.get()), (0, 1));
}

#[test]
fn a_ring_that_is_not_a_power_of_two_is_refused_untouched() {
    let mut physics = Physics::new(Queue::EMPTY, Queue::EMPTY, Queue::of(6, 0, &[]));
    physics.queue(QUEUED).len = 2;
    let base = physics.address();
    let queue = |offset: usize| (base + offset) as *mut Queue;
    // SAFETY: the test's queues; the ring's size is refused before any slot is read.
    let handover = unsafe { hand_over(&mut *queue(SENT), &mut *queue(HELD), &mut *queue(QUEUED)) };
    assert_eq!(handover, Handover::Refused);
    assert_eq!(physics.queue(QUEUED).len, 2);
    physics.queue(QUEUED).len = 0;
}

#[test]
fn check_mode_leaves_the_turn_to_the_game_and_finds_the_same_impulses() {
    let physics = Physics::new(
        Queue::of(8, 5, &[9, 8]),
        Queue::of(8, 0, &[70]),
        Queue::of(8, 6, &[1, 2, 3]),
    );
    let (mut physics, counters) = turned(LeverMode::Check, physics);
    assert_eq!(physics.queue(HELD).ids(), [9, 8, 1, 2, 3]);
    assert_eq!((counters.equal.get(), counters.differed.get()), (1, 0));
    assert_eq!((counters.handed.get(), counters.impulses.get()), (1, 5));
}

#[test]
fn check_mode_counts_a_turn_that_left_other_impulses() {
    unsafe extern "C-unwind" fn forgetful(physics: usize) {
        // SAFETY: the test's physics.
        unsafe {
            game_turn(physics);
            (*((physics + HELD) as *mut Queue)).len -= 1;
        }
    }
    let mut physics = Physics::new(Queue::EMPTY, Queue::EMPTY, Queue::of(8, 0, &[1, 2]));
    let counters = ImpulseQueueCounters::new();
    // SAFETY: the test's physics and turn.
    unsafe {
        take_turn(physics.address(), LeverMode::Check, &counters, forgetful);
    }
    assert_eq!((counters.equal.get(), counters.differed.get()), (0, 1));
}
