//! Stored exes changed where the optimization features read them.

use super::*;

// Two vtables holding vf27 and vf39 twelve slots apart, and four that do not count.
#[test]
fn the_sender_slots_are_rdata_qwords_holding_vf39_with_vf27_in_place() {
    let (vf27, vf39) = (TEXT + 0x100, TEXT + 0x200);
    let gap = (SET_MOTOR_VELOCITY_SLOT - MOTOR_UPDATE_SLOT) * 8;
    let mut image = TestImage::new();
    for vtable in [RDATA + 0x100, RDATA + 0x200] {
        image.put_pointer(vtable, vf27);
        image.put_pointer(vtable + gap, vf39);
    }
    // vf39 alone.
    image.put_pointer(RDATA + 0x360, vf39);
    // Both, in .data.
    image.put_pointer(DATA + 0x100, vf27);
    image.put_pointer(DATA + 0x100 + gap, vf39);
    // vf39 so near .rdata's start that its neighbour is in .text.
    image.put_pointer(RDATA + 8 - gap, vf27);
    image.put_pointer(RDATA + 8, vf39);
    // Both, off the 8-byte grid.
    image.put_pointer(RDATA + 0x404, vf27);
    image.put_pointer(RDATA + 0x404 + gap, vf39);
    assert_eq!(
        sender_slots(&image.image(), vf39, vf27),
        [RDATA + 0x100 + gap, RDATA + 0x200 + gap]
    );
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_sender_slots_hold_rotational_joints_own_and_each_holds_vf39() {
    let (class, _) = rtti_route(function::BEARING_SET_MOTOR_VELOCITY);
    for exe in stored() {
        let image = exe.image();
        let senders = exe.senders();
        let vtable = rtti::primary_vtable(&image, class).expect("RotationalJoint's vtable");
        let own = rtti::slot_rva(vtable, SET_MOTOR_VELOCITY_SLOT).expect("a slot");
        assert!(senders.slots.contains(&own), "{}", exe.version);
        let vf39 = image.base() as u64 + u64::from(senders.set_motor_velocity.rva);
        for &slot in &senders.slots {
            assert_eq!(image.read_at::<u64>(slot), Some(vf39), "{}", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_formation_turns_off_full_mode_alone() {
    for exe in stored() {
        let formation = exe.full_mode().formation.rva;
        let found = mutant(exe, |image| {
            // lea rsi, [rdi + 0x1a0] becomes lea rsi, [rdi + 0x1a8].
            assert_eq!(image.read_at::<u8>(formation + 3), Some(0xa0));
            vec![(formation + 3, vec![0xa8])]
        });
        let root = formation - place::FORMATION.offset;
        assert_eq!(
            changed(&exe.discovery, &found),
            ["full mode"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.full_mode,
            missing(name(function::CREATE_MLCP_FAST), Why::Changed(root))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_second_copy_of_the_tree_caller_turns_off_tree_pairs_alone() {
    let caller = &FUNCTIONS[function::TREE_TRAVERSAL_CALLER];
    let &[(_, len)] = caller.ranges else {
        panic!("the copy covers a caller of one range");
    };
    for exe in stored() {
        let root = exe.tree_pairs().call_site.rva - place::CALL_SITE.offset;
        let found = mutant(exe, |image| {
            let (directory, _) = image.exception_directory().expect("a function table");
            let table = FunctionTable::of(image).expect("a function table");
            // An entry no known place is near: it grows to the caller's length and takes its bytes.
            let (index, entry) = table
                .entries()
                .iter()
                .enumerate()
                .find(|(_, entry)| {
                    entry.begin >= 0x20_0000
                        && FunctionTable::is_fragment(image, **entry) == Some(false)
                })
                .expect("an entry past 0x200000");
            assert!(entry.begin + len < 0x30_0000);
            let end_field = directory + index as u32 * 12 + 4;
            let bytes: Vec<u8> = image.read_array(root, len as usize).expect("the caller");
            vec![
                (end_field, (entry.begin + len).to_le_bytes().to_vec()),
                (entry.begin, bytes),
            ]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["tree pairs"],
            "{}",
            exe.version
        );
        assert_eq!(found.tree_pairs, missing(caller.name, Why::Candidates(2)));
        // The caller, the traversal and the leaf.
        assert_eq!(found.accepted, FUNCTIONS.len() - 3);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn rotational_joints_type_information_gone_turns_off_what_reads_the_joint() {
    let (class, _) = rtti_route(function::BEARING_MOTOR_UPDATE);
    for exe in stored() {
        let found = mutant(exe, |image| {
            let vtable = rtti::primary_vtable(image, class).expect("RotationalJoint's vtable");
            let locator = image
                .read_at::<u64>(vtable - 8)
                .and_then(|address| image.rva_of(address))
                .expect("the locator pointer before the vtable");
            assert_eq!(image.read_at::<u32>(locator), Some(1), "the x64 signature");
            vec![(locator, vec![0; 4])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["hold", "senders", "manifolds"],
            "{}",
            exe.version
        );
        let gone = Why::Vtable(rtti::VtableError::NoLocator);
        assert_eq!(
            found.hold,
            missing(name(function::BEARING_MOTOR_UPDATE), gone)
        );
        assert_eq!(
            found.senders,
            missing(name(function::BEARING_SET_MOTOR_VELOCITY), gone)
        );
        assert_eq!(
            found.manifolds,
            missing(name(function::BEARING_MOTOR_UPDATE), gone)
        );
        // vf27, vf39, and activate and getHingeAngle, reached through vf27.
        assert_eq!(found.accepted, FUNCTIONS.len() - 4);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_add_manifolds_turns_off_manifolds_alone() {
    for exe in stored() {
        let at = exe.manifolds().add_manifolds.rva;
        let found = mutant(exe, |image| {
            let first: u8 = image.read_at(at).expect("addManifoldsToIslands");
            vec![(at, vec![!first])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["manifolds"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.manifolds,
            missing(name(function::ADD_MANIFOLDS), Why::Candidates(0))
        );
        // addManifolds, and buildAndProcessIslands, getIsland and the two allocators, reached through it.
        assert_eq!(found.accepted, FUNCTIONS.len() - 5);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_tree_caller_turns_off_tree_pairs_alone() {
    for exe in stored() {
        let root = exe.tree_pairs().call_site.rva - place::CALL_SITE.offset;
        let found = mutant(exe, |image| {
            let first: u8 = image.read_at(root).expect("the caller");
            vec![(root, vec![!first])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["tree pairs"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.tree_pairs,
            missing(name(function::TREE_TRAVERSAL_CALLER), Why::Candidates(0))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 3);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_point_count_offset_in_process_collision_turns_off_trigger_pairs_alone() {
    const POINT_COUNT: [u8; 4] = 0x360u32.to_le_bytes();
    for exe in stored() {
        let at = exe.trigger_pairs().process.rva;
        let found = mutant(exe, |image| {
            let bytes: [u8; 0x800] = image.read_at(at).expect("processCollision");
            let held = bytes
                .windows(4)
                .position(|window| window == POINT_COUNT)
                .expect("processCollision reads the manifold's point count")
                as u32;
            vec![(at + held, 0x364u32.to_le_bytes().to_vec())]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["trigger pairs"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.trigger_pairs,
            missing(name(function::CONVEX_PROCESS), Why::Candidates(0))
        );
        // processCollision, and getAllContactManifolds, reached through it.
        assert_eq!(found.accepted, FUNCTIONS.len() - 2);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_entry_size_or_span_offset_in_the_body_lookup_turns_off_the_body_index_alone() {
    // `add rax, 0x18` steps to the next entry; `mov rax, [rcx + 0xd8]` reads the span's start.
    let changes: [(&[u8], &[u8]); 2] = [
        (&[0x48, 0x83, 0xc0, 0x18], &[0x48, 0x83, 0xc0, 0x20]),
        (
            &[0x48, 0x8b, 0x81, 0xd8, 0, 0, 0],
            &[0x48, 0x8b, 0x81, 0xd0, 0, 0, 0],
        ),
    ];
    for exe in stored() {
        let at = exe.body_index().lookup.rva;
        for (from, to) in changes {
            let found = mutant(exe, |image| {
                let bytes: [u8; 0x6c] = image.read_at(at).expect("the body lookup");
                let held = bytes
                    .windows(from.len())
                    .position(|window| window == from)
                    .expect("the body lookup holds the instruction")
                    as u32;
                vec![(at + held, to.to_vec())]
            });
            assert_eq!(
                changed(&exe.discovery, &found),
                ["body index"],
                "{}",
                exe.version
            );
            assert_eq!(
                found.body_index,
                missing(name(function::BODY_LOOKUP), Why::Candidates(0))
            );
            assert_eq!(found.accepted, FUNCTIONS.len() - 1);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_manifold_offset_in_get_all_contact_manifolds_turns_off_trigger_pairs_alone() {
    for exe in stored() {
        let slot = exe.trigger_pairs().process_slot_rva + (MANIFOLDS_SLOT - PROCESS_SLOT) * 8;
        let found = mutant(exe, |image| {
            let address: u64 = image.read_at(slot).expect("the vtable");
            let function = image.rva_of(address).expect("in the image");
            // cmp qword [rcx+0x60], 0 becomes cmp qword [rcx+0x68], 0.
            assert_eq!(
                image.read_at::<[u8; 5]>(function + 0xa),
                Some([0x48, 0x83, 0x79, 0x60, 0x00])
            );
            vec![(function + 0xd, vec![0x68])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["trigger pairs"],
            "{}",
            exe.version
        );
        assert!(
            matches!(
                found.trigger_pairs,
                Err(Missing {
                    why: Why::Changed(_),
                    ..
                })
            ),
            "{:?}",
            found.trigger_pairs
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_own_manifold_offset_in_get_all_contact_manifolds_turns_off_trigger_pairs_alone() {
    const OWN_MANIFOLD: [u8; 4] = [0x80, 0x79, 0x58, 0x00];
    for exe in stored() {
        let slot = exe.trigger_pairs().process_slot_rva + (MANIFOLDS_SLOT - PROCESS_SLOT) * 8;
        let found = mutant(exe, |image| {
            let address: u64 = image.read_at(slot).expect("the vtable");
            let function = image.rva_of(address).expect("in the image");
            let bytes: [u8; 0x40] = image.read_at(function).expect("getAllContactManifolds");
            // cmp byte [rcx+0x58], 0 becomes cmp byte [rcx+0x59], 0.
            let held = bytes
                .windows(4)
                .position(|window| window == OWN_MANIFOLD)
                .expect("getAllContactManifolds reads whether the manifold is the algorithm's own")
                as u32;
            vec![(function + held + 2, vec![0x59])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["trigger pairs"],
            "{}",
            exe.version
        );
        assert!(
            matches!(
                found.trigger_pairs,
                Err(Missing {
                    why: Why::Changed(_),
                    ..
                })
            ),
            "{:?}",
            found.trigger_pairs
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_user_pointer_offset_in_the_contact_processed_callback_turns_off_trigger_pairs_alone() {
    // cmp qword [rdx+0x120], 0: the callback's first read of an object's user pointer, its disp32 after the opcode
    // and ModRM.
    const CMP_RDX: [u8; 2] = [0x83, 0xba];
    let user_pointer = 0x120u32.to_le_bytes();
    for exe in stored() {
        let at = exe.trigger_pairs().processed.rva;
        let found = mutant(exe, |image| {
            let bytes: [u8; 0x80] = image.read_at(at).expect("the callback");
            let held = (2..bytes.len() - 4)
                .find(|&k| bytes[k - 2..k] == CMP_RDX && bytes[k..k + 4] == user_pointer)
                .expect("the callback reads the user pointer") as u32;
            vec![(at + held, 0x128u32.to_le_bytes().to_vec())]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["trigger pairs"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.trigger_pairs,
            missing(name(function::CONTACT_PROCESSED), Why::Candidates(0))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_renumbered_water_trigger_type_turns_off_trigger_pairs_alone() {
    for exe in stored() {
        let vtable = exe.trigger_pairs().water_trigger_vtable_rva;
        let found = mutant(exe, |image| {
            let address: u64 = image.read_at(vtable).expect("the vtable");
            let function = image.rva_of(address).expect("in the image");
            // mov al, 11; ret becomes mov al, 12; ret.
            assert_eq!(image.read_at::<[u8; 3]>(function), Some([0xb0, 0x0b, 0xc3]));
            vec![(function + 1, vec![0x0c])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["trigger pairs"],
            "{}",
            exe.version
        );
        assert!(
            matches!(
                found.trigger_pairs,
                Err(Missing {
                    why: Why::Changed(_),
                    ..
                })
            ),
            "{:?}",
            found.trigger_pairs
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_process_collision_slot_turns_off_trigger_pairs_alone() {
    const HOOK: u64 = 0x7ff8_0000_5000;
    for exe in stored() {
        let slot = exe.trigger_pairs().process_slot_rva;
        let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["trigger pairs"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.trigger_pairs,
            missing(
                name(function::CONVEX_MANIFOLDS),
                Why::Unheld(function::CONVEX_PROCESS)
            )
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_second_qword_holding_add_manifolds_turns_off_manifolds_alone() {
    for exe in stored() {
        let at = exe.manifolds().add_manifolds.rva;
        let found = mutant(exe, |image| {
            let rdata = image.section(".rdata").expect(".rdata");
            // Three zero qwords in a row: padding no table reads.
            let zeros: Vec<u32> = image
                .scan::<[u64; 3]>(rdata, 8)
                .filter(|&(_, qwords)| qwords == [0; 3])
                .map(|(rva, _)| rva)
                .take(1)
                .collect();
            let address = image.base() as u64 + u64::from(at);
            vec![(zeros[0] + 8, address.to_le_bytes().to_vec())]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["manifolds"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.manifolds,
            missing(name(function::BUILD_AND_PROCESS), Why::Candidates(2))
        );
        // buildAndProcessIslands, reached through the island manager's vtable.
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_solve_mlcp_slot_turns_off_the_solver_alone() {
    const HOOK: u64 = 0x7ff8_0000_1000;
    for exe in stored() {
        let slot = exe.solver().slot_rva;
        let found = mutant(exe, |image| {
            assert_eq!(image.rva_of(HOOK), None, "outside the mapping");
            vec![(slot, HOOK.to_le_bytes().to_vec())]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["solver"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.solver,
            missing(name(function::SOLVE_MLCP), Why::SlotHolds(HOOK))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_hooked_island_manager_slot_turns_off_manifolds_alone() {
    const HOOK: u64 = 0x7ff8_0000_3000;
    for exe in stored() {
        let vtable = exe.manifolds().island_manager_vtable_rva;
        let slot = rtti::slot_rva(vtable, ADD_MANIFOLDS_SLOT).expect("a slot");
        let found = mutant(exe, |_| vec![(slot, HOOK.to_le_bytes().to_vec())]);
        assert_eq!(
            changed(&exe.discovery, &found),
            ["manifolds"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.manifolds,
            missing(
                name(function::BUILD_AND_PROCESS),
                Why::Unheld(function::ADD_MANIFOLDS)
            )
        );
        // buildAndProcessIslands, reached through the slot no longer there.
        assert_eq!(found.accepted, FUNCTIONS.len() - 1);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_retargeted_bearing_wake_turns_off_hold_alone() {
    for exe in stored() {
        let site = exe.hold().bearing_wake_b.rva;
        // The call reaches the next instruction: inside the exe, but not activate.
        let elsewhere = mutant(exe, |_| vec![(site + 1, 0_i32.to_le_bytes().to_vec())]);
        // The call reaches 2 GB on, outside the exe, where another module's detour would lie.
        let mut target = 0;
        let detoured = mutant(exe, |image| {
            target = image.base() as u64 + u64::from(site) + 5 + i32::MAX as u64;
            vec![(site + 1, i32::MAX.to_le_bytes().to_vec())]
        });
        for (found, why) in [
            (&elsewhere, Why::Changed(site)),
            (&detoured, Why::BranchOut { site, target }),
        ] {
            assert_eq!(
                changed(&exe.discovery, found),
                ["hold"],
                "{} {why:?}",
                exe.version
            );
            assert_eq!(
                found.hold,
                missing(name(function::BEARING_MOTOR_UPDATE), why)
            );
            // The digest zeroes the call's target, so every function is still accepted.
            assert_eq!(found.accepted, FUNCTIONS.len());
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_level_switch_or_setting_check_turns_off_level_hold_and_what_shares_its_function() {
    for exe in stored() {
        let sites = exe.level_hold();
        // Each test for Advanced (`cmp ..., 8` after the site) compares with 7 instead: the world's after its 6-byte
        // load, the setting's after `cmp esi, 0xb; ja; mov eax, esi`. The alert reads its manager in the setting
        // check's function, so it turns off too; the readout reads the physics level through both functions' offsets,
        // so it keeps running without the level.
        for (site, level_at, place, function, features) in [
            (
                &sites.world_read,
                8,
                place::WORLD_LEVEL_READ,
                function::PHYSICS_STEP,
                &["level hold", "readout"][..],
            ),
            (
                &sites.setting_check,
                13,
                place::SETTING_CHECK,
                function::HANG_CHECK,
                &["level hold", "alert", "readout"],
            ),
        ] {
            let at = site.rva + level_at;
            let found = mutant(exe, |image| {
                assert_eq!(image.read_at::<u8>(at), Some(8), "{}", exe.version);
                vec![(at, vec![7])]
            });
            assert_eq!(
                changed(&exe.discovery, &found),
                features,
                "{} {}",
                exe.version,
                name(function)
            );
            let why = Why::Changed(site.rva - place.offset);
            assert_eq!(found.level_hold, missing(name(function), why));
            if features.contains(&"alert") {
                assert_eq!(found.alert, missing(name(function), why));
            }
            assert_without_the_level(exe, found.readout);
            // The hang check takes the world tick it calls with it.
            let lost = if function == function::HANG_CHECK {
                2
            } else {
                1
            };
            assert_eq!(found.accepted, FUNCTIONS.len() - lost);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn nothing_in_a_level_sites_function_branches_into_the_bytes_its_jump_replaces() {
    for exe in stored() {
        let image = exe.image();
        let sites = exe.level_hold();
        for (site, place) in [
            (&sites.world_read, place::WORLD_LEVEL_READ),
            (&sites.setting_check, place::SETTING_CHECK),
        ] {
            let root = site.rva - place.offset;
            // The jump's bytes and the rest of the site's instructions after them, which no longer run.
            let replaced = site.rva + 1..site.rva + site.bytes.len() as u32;
            let mut branches = 0;
            for &(offset, len) in FUNCTIONS[place.function].ranges {
                let code: Vec<u8> = image
                    .read_array(root + offset, len as usize)
                    .expect("its range");
                let ip = u64::from(root + offset);
                for instruction in Decoder::with_ip(64, &code, ip, DecoderOptions::NONE) {
                    let near = matches!(
                        instruction.op0_kind(),
                        OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
                    );
                    if !near {
                        continue;
                    }
                    branches += 1;
                    let target = instruction.near_branch_target();
                    assert!(
                        !u32::try_from(target).is_ok_and(|target| replaced.contains(&target)),
                        "{} {}: the branch at {:#x} lands inside the site",
                        exe.version,
                        name(place.function),
                        instruction.ip()
                    );
                }
            }
            assert!(branches > 0, "{}: the decode saw branches", exe.version);
        }
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_tick_read_pointing_elsewhere_turns_off_hold_and_the_readout() {
    let &(at, displacement_at, _) = TICK_COUNTERS.reads.first().expect("a tick read");
    for exe in stored() {
        let root = routes::find_all(&exe.image())[TICK_COUNTERS.function]
            .expect("the tick")
            .root;
        let field = root + at + u32::from(displacement_at);
        let found = mutant(exe, |image| {
            let displacement: i32 = image.read_at(field).expect("the displacement");
            vec![(field, (displacement + 8).to_le_bytes().to_vec())]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["hold", "readout"],
            "{}",
            exe.version
        );
        assert_eq!(found.hold, missing("the tick counters", Why::Candidates(2)));
        assert_eq!(
            found.readout,
            missing("the tick counters", Why::Candidates(2))
        );
        // The digest zeroes the displacement, so the tick is still accepted.
        assert_eq!(found.accepted, FUNCTIONS.len());
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_changed_fragment_of_add_manifolds_turns_off_manifolds_alone() {
    let add_manifolds = &FUNCTIONS[function::ADD_MANIFOLDS];
    let &(fragment, len) = add_manifolds
        .ranges
        .get(1)
        .expect("addManifoldsToIslands has a fragment");
    let in_field = |at: u32| {
        add_manifolds
            .fields
            .iter()
            .any(|&(field, width)| (field..field + u32::from(width)).contains(&at))
    };
    let at = (fragment..fragment + len)
        .find(|&at| !in_field(at))
        .expect("a byte outside every field");
    for exe in stored() {
        let root = exe.manifolds().add_manifolds.rva - place::ADD_MANIFOLDS.offset;
        let found = mutant(exe, |image| {
            let byte: u8 = image.read_at(root + at).expect("the fragment");
            vec![(root + at, vec![!byte])]
        });
        assert_eq!(
            changed(&exe.discovery, &found),
            ["manifolds"],
            "{}",
            exe.version
        );
        assert_eq!(
            found.manifolds,
            missing(name(function::ADD_MANIFOLDS), Why::Candidates(0))
        );
        assert_eq!(found.accepted, FUNCTIONS.len() - 5);
    }
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn a_moved_field_outside_every_place_changes_no_feature() {
    let create = function::CREATE_MLCP_FAST;
    // The rel32 fields in createMLCPFast that a route reads: they must keep their targets.
    let followed: Vec<u32> = FUNCTIONS
        .iter()
        .enumerate()
        .filter_map(|(at, other)| match other.route {
            Route::CallIn { function, offset } | Route::JumpIn { function, offset }
                if function == create =>
            {
                Some(offset + 1)
            }
            Route::SingleCallerOf { call_at, .. } if at == create => Some(call_at + 1),
            _ => None,
        })
        .collect();
    let outside_places = |at: u32, width: u32| {
        ALL.iter().all(|(_, place)| {
            place.function != create || at + width <= place.offset || place.offset + place.len <= at
        })
    };
    let &(at, width) = FUNCTIONS[create]
        .fields
        .iter()
        .find(|&&(at, width)| !followed.contains(&at) && outside_places(at, width.into()))
        .expect("a field outside every place");
    assert_eq!(width, 4);
    for exe in stored() {
        let root = exe.full_mode().formation.rva - place::FORMATION.offset;
        let found = mutant(exe, |image| {
            let value: u32 = image.read_at(root + at).expect("the field");
            vec![(root + at, (value ^ 0x10).to_le_bytes().to_vec())]
        });
        assert!(
            changed(&exe.discovery, &found).is_empty(),
            "{}",
            exe.version
        );
        assert_eq!(found.accepted, FUNCTIONS.len());
    }
}
