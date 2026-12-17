use super::*;

/// A world as the lookup reads it: the span's two pointers at their offsets, over a Vec of entries.
struct TestWorld {
    entries: Vec<Entry>,
    world: Box<[usize; 0x20]>,
}

impl TestWorld {
    fn new(ids: &[i32]) -> Self {
        let mut test = Self {
            entries: ids.iter().map(|&id| entry(id, 0)).collect(),
            world: Box::new([0; 0x20]),
        };
        test.point();
        test
    }

    fn point(&mut self) {
        let begin = self.entries.as_ptr() as usize;
        self.world[SPAN_BEGIN / 8] = begin;
        self.world[SPAN_END / 8] = begin + self.entries.len() * size_of::<Entry>();
    }

    fn address(&self) -> usize {
        self.world.as_ptr() as usize
    }

    fn span(&self) -> Span {
        // SAFETY: a live test world.
        unsafe { Span::of(self.address()) }
    }
}

fn entry(id: i32, control: usize) -> Entry {
    Entry {
        id,
        object: 1000 + id as usize,
        control,
    }
}

fn lookup(mode: LeverMode, counters: &BodyIndexCounters) -> Lookup<'_> {
    Lookup {
        mode,
        counters,
        flush_every: 1,
    }
}

fn find(lookup: &Lookup<'_>, index: &mut Index, world: &TestWorld, id: i32) -> Option<usize> {
    // SAFETY: a live test world.
    unsafe { lookup.find(index, world.span(), id) }
}

#[test]
fn answers_the_first_entry_with_the_id_from_the_map_and_none_for_an_absent_id() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let world = TestWorld::new(&[5, 9, 2]);
    let mut index = Index::default();
    assert_eq!(find(&on, &mut index, &world, 9), Some(1));
    assert_eq!(find(&on, &mut index, &world, 5), Some(0));
    assert_eq!(find(&on, &mut index, &world, 4), None);
    assert_eq!(
        (
            counters.indexed.get(),
            counters.scanned.get(),
            counters.rebuilt.get()
        ),
        (2, 1, 1)
    );
}

#[test]
fn an_entry_moved_within_the_same_span_is_found_by_the_scan_and_the_map_rebuilt() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let mut world = TestWorld::new(&[5, 9, 2]);
    let mut index = Index::default();
    assert_eq!(find(&on, &mut index, &world, 9), Some(1));
    world.entries.swap(1, 2);
    assert_eq!(find(&on, &mut index, &world, 9), Some(2));
    assert_eq!(find(&on, &mut index, &world, 2), Some(1));
    // Built once for the span, and again after the scan found 9 where the map had 2.
    assert_eq!(counters.rebuilt.get(), 2);
    assert_eq!(counters.scanned.get(), 1);
}

#[test]
fn a_changed_span_rebuilds_the_map_before_it_answers() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let mut world = TestWorld::new(&[5, 9]);
    let mut index = Index::default();
    assert_eq!(find(&on, &mut index, &world, 9), Some(1));
    world.entries.insert(0, entry(7, 0));
    world.point();
    assert_eq!(find(&on, &mut index, &world, 9), Some(2));
    assert_eq!(find(&on, &mut index, &world, 7), Some(0));
    assert_eq!(counters.rebuilt.get(), 2);
    assert_eq!(counters.scanned.get(), 0);
}

#[test]
fn an_id_held_twice_is_answered_by_the_scan_and_the_other_ids_by_the_map() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let mut world = TestWorld::new(&[5, 9, 5]);
    let mut index = Index::default();
    assert_eq!(find(&on, &mut index, &world, 5), Some(0));
    // The earlier copy moves behind the later one; the scan still returns the first.
    world.entries.swap(0, 1);
    assert_eq!(find(&on, &mut index, &world, 5), Some(1));
    assert_eq!((counters.indexed.get(), counters.scanned.get()), (0, 2));
    // 9 appeared once, so the map answers it after a rebuild triggered by the scan finding it moved.
    assert_eq!(find(&on, &mut index, &world, 9), Some(0));
    assert_eq!(find(&on, &mut index, &world, 9), Some(0));
    assert_eq!((counters.indexed.get(), counters.scanned.get()), (1, 3));
    assert_eq!(counters.rebuilt.get(), 2);
}

#[test]
fn a_rebuild_over_ids_held_once_answers_an_id_from_the_map_again() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let mut world = TestWorld::new(&[5, 9, 5]);
    let mut index = Index::default();
    assert_eq!(find(&on, &mut index, &world, 5), Some(0));
    world.entries.pop();
    world.point();
    assert_eq!(find(&on, &mut index, &world, 5), Some(0));
    assert_eq!((counters.indexed.get(), counters.scanned.get()), (1, 1));
}

#[test]
fn the_first_copy_of_an_id_is_the_one_mapped() {
    let counters = BodyIndexCounters::new();
    let mut world = TestWorld::new(&[5, 9, 5]);
    let mut index = Index::default();
    // SAFETY: a live test world.
    unsafe { index.rebuild(world.span()) };
    assert_eq!(index.first.get(&5), Some(&0));
    world.entries[0].id = 7;
    // SAFETY: as above.
    unsafe { index.rebuild(world.span()) };
    assert!(!index.is_repeated(5));
    let on = lookup(LeverMode::On, &counters);
    assert_eq!(find(&on, &mut index, &world, 5), Some(2));
    assert_eq!(counters.indexed.get(), 1);
}

#[test]
fn an_empty_span_answers_no_entry() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let world = TestWorld::new(&[]);
    let mut result = [7usize, 7];
    // SAFETY: a live test world and result.
    unsafe { on.answer(world.address(), &mut result, 5) };
    assert_eq!(result, [0, 0]);
    let mut empty = TestWorld::new(&[]);
    empty.world[SPAN_BEGIN / 8] = 0;
    empty.world[SPAN_END / 8] = 0;
    result = [7, 7];
    // SAFETY: as above; a span of two null ends holds nothing.
    unsafe { on.answer(empty.address(), &mut result, 5) };
    assert_eq!(result, [0, 0]);
}

#[test]
fn check_answers_with_the_scan_and_counts_where_the_map_named_another_entry() {
    let counters = BodyIndexCounters::new();
    let check = lookup(LeverMode::Check, &counters);
    let mut world = TestWorld::new(&[7, 9, 5]);
    let mut index = Index::default();
    assert_eq!(find(&check, &mut index, &world, 5), Some(2));
    assert_eq!(find(&check, &mut index, &world, 4), None);
    assert_eq!((counters.indexed.get(), counters.differed.get()), (1, 0));
    // The first entry takes the id 5 in place, with the span's ends unchanged: the map still points at the later copy,
    // which holds the id, while the game's scan finds the first.
    world.entries[0].id = 5;
    assert_eq!(find(&check, &mut index, &world, 5), Some(0));
    assert_eq!((counters.indexed.get(), counters.differed.get()), (2, 1));
    let on = lookup(LeverMode::On, &counters);
    assert_eq!(find(&on, &mut index, &world, 5), Some(2));
}

#[test]
fn the_answer_hands_out_the_entry_and_counts_one_more_use_of_its_control_block() {
    let counters = BodyIndexCounters::new();
    let on = lookup(LeverMode::On, &counters);
    let mut world = TestWorld::new(&[5, 9]);
    let uses = [const { AtomicI32::new(0) }; 4];
    world.entries[1].control = uses.as_ptr() as usize;
    let mut result = [7usize, 7];
    // SAFETY: a live test world and result.
    unsafe { on.answer(world.address(), &mut result, 9) };
    assert_eq!(result, [1009, uses.as_ptr() as usize]);
    assert_eq!(uses[2].load(Ordering::Relaxed), 1);
    // SAFETY: as above.
    unsafe { on.answer(world.address(), &mut result, 5) };
    assert_eq!(result, [1005, 0]);
    // SAFETY: as above.
    unsafe { on.answer(world.address(), &mut result, 4) };
    assert_eq!(result, [0, 0]);
}

#[test]
fn off_answers_by_the_game_s_scan_with_no_map_and_no_counts() {
    // Off happens only at runtime, through a switch: the answer is the first entry with the id, as the game finds it.
    let counters = BodyIndexCounters::new();
    let off = lookup(LeverMode::Off, &counters);
    let world = TestWorld::new(&[5, 9, 5]);
    let mut result = [7usize, 7];
    for (id, expected) in [(9, [1009, 0]), (5, [1005, 0]), (4, [0, 0])] {
        // SAFETY: a live test world and result.
        unsafe { off.answer(world.address(), &mut result, id) };
        assert_eq!(result, expected);
    }
    assert_eq!(
        (
            counters.indexed.get(),
            counters.scanned.get(),
            counters.rebuilt.get()
        ),
        (0, 0, 0)
    );
}

#[test]
fn the_shared_counters_get_a_thread_s_lookups_only_every_flush_every_lookups() {
    let counters = BodyIndexCounters::new();
    let on = Lookup {
        mode: LeverMode::On,
        counters: &counters,
        flush_every: 3,
    };
    let world = TestWorld::new(&[5, 9]);
    let mut index = Index::default();
    find(&on, &mut index, &world, 5);
    find(&on, &mut index, &world, 9);
    assert_eq!(counters.indexed.get(), 0);
    find(&on, &mut index, &world, 4);
    assert_eq!(
        (
            counters.indexed.get(),
            counters.scanned.get(),
            counters.rebuilt.get()
        ),
        (2, 1, 1)
    );
}

#[test]
fn the_hook_entry_preserves_every_register_the_game_s_lookup_leaves_untouched() {
    let _ = MODE.set(LeverMode::On);
    let world = TestWorld::new(&[5, 9, 2]);
    let mut result = [7usize, 7];
    let r8_in: u64 = 0xDEAD_BEEF_0000_0000 | 9u64;
    let r11_in: u64 = 0x1122_3344_5566_7788;
    let xmm_in: [[u64; 2]; 6] = [
        [0x0102_0304_0506_0708, 0x090A_0B0C_0D0E_0F10],
        [0x1112_1314_1516_1718, 0x191A_1B1C_1D1E_1F20],
        [0x2122_2324_2526_2728, 0x292A_2B2C_2D2E_2F30],
        [0x3132_3334_3536_3738, 0x393A_3B3C_3D3E_3F40],
        [0x4142_4344_4546_4748, 0x494A_4B4C_4D4E_4F50],
        [0x5152_5354_5556_5758, 0x595A_5B5C_5D5E_5F60],
    ];
    let mut xmm_out = [[0u64; 2]; 6];
    let target: LookupFn = super::lookup_entry;
    let result_ptr = (&mut result as *mut [usize; 2]) as usize;
    let ret: usize;
    let rdx_out: usize;
    let r8_out: u64;
    let r11_out: u64;
    // SAFETY: invokes the hook's Win64 entry point with a live TestWorld and result buffer, 32-byte shadow space,
    // and sentinel values in the registers the game's original 0x7a0e90 leaves untouched (rdx, r8, r11, xmm0..xmm5).
    unsafe {
        std::arch::asm!(
            "movups xmm0, [r9 + 0x00]",
            "movups xmm1, [r9 + 0x10]",
            "movups xmm2, [r9 + 0x20]",
            "movups xmm3, [r9 + 0x30]",
            "movups xmm4, [r9 + 0x40]",
            "movups xmm5, [r9 + 0x50]",
            "sub rsp, 0x20",
            "call rsi",
            "add rsp, 0x20",
            "movups [rdi + 0x00], xmm0",
            "movups [rdi + 0x10], xmm1",
            "movups [rdi + 0x20], xmm2",
            "movups [rdi + 0x30], xmm3",
            "movups [rdi + 0x40], xmm4",
            "movups [rdi + 0x50], xmm5",
            in("rsi") target as usize,
            in("rdi") xmm_out.as_mut_ptr(),
            in("r9") xmm_in.as_ptr(),
            in("rcx") world.address(),
            inout("rdx") result_ptr => rdx_out,
            inout("r8") r8_in => r8_out,
            inout("r11") r11_in => r11_out,
            lateout("rax") ret,
            lateout("rcx") _,
            lateout("r9") _,
            lateout("r10") _,
            out("xmm0") _,
            out("xmm1") _,
            out("xmm2") _,
            out("xmm3") _,
            out("xmm4") _,
            out("xmm5") _,
        );
    }
    assert_eq!(ret, result_ptr);
    assert_eq!(result, [1009, 0]);
    assert_eq!(rdx_out, result_ptr, "rdx clobbered");
    assert_eq!(r8_out, r8_in, "r8 clobbered");
    assert_eq!(r11_out, r11_in, "r11 clobbered");
    assert_eq!(xmm_out, xmm_in, "xmm0..xmm5 clobbered");
}
