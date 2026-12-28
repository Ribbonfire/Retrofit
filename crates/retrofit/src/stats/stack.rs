//! The stats line of the speed-ups beside the solver. Each installed lever writes its part of the line from its own
//! counters.

use super::body::{BODY, BodySnapshot};
use super::body_index::{BODY_INDEX, BodyIndexSnapshot};
use super::buoyancy::{BUOYANCY, BuoyancySnapshot};
use super::cell_search::{CELL_SEARCH, CellSearchSnapshot};
use super::ignored_touch::{IGNORED_TOUCH, IgnoredTouchSnapshot};
use super::impulse_queue::{IMPULSE_QUEUE, ImpulseQueueSnapshot};
use super::lift_aim::{LIFT_AIM, LiftAimSnapshot};
use super::lift_place::{LIFT_PLACE, LiftPlaceSnapshot};
use super::light_place::{LIGHT_PLACE, LightPlaceSnapshot};
use super::manifolds::{MANIFOLDS, ManifoldSnapshot};
use super::part_cull::{PART_CULL, PartCullSnapshot};
use super::row_solve::{ROW_SOLVE, RowSolveSnapshot};
use super::sensor_keep::{SENSOR_KEEP, SensorKeepSnapshot};
use super::split::{SPLIT, SplitSnapshot};
use super::texture_mark::{TEXTURE_MARK, TextureMarkSnapshot};
use super::thruster_ray::{THRUSTER_RAY, ThrusterRaySnapshot};
use super::tree_insert::{TREE_INSERT, TreeInsertSnapshot};
use super::tree_pairs::{TREE_PAIRS, TreePairSnapshot};
use super::trigger_contacts::{TRIGGER_CONTACTS, TriggerContactSnapshot};
use super::trigger_once::{TRIGGER_ONCE, TriggerOnceSnapshot};
use super::trigger_pairs::{TRIGGER_PAIRS, TriggerPairSnapshot};
use super::trigger_walk::{TRIGGER_WALK, TriggerWalkSnapshot};
use super::weld_aim::{WELD_AIM, WeldAimSnapshot};
use crate::config::LeverMode;

/// Declares the levers with their counters, in the order of the line. A lever listed here gets its field, its snapshot
/// and its part of the line.
macro_rules! stack {
    ($($lever:ident: $COUNTERS:ident => $Snapshot:ident,)+) => {
        /// The installed levers, each with its mode.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct Levers {
            $(pub $lever: Option<LeverMode>,)+
        }

        impl Levers {
            pub fn any(&self) -> bool {
                [$(self.$lever),+].iter().any(Option::is_some)
            }
        }

        /// Every lever's counters at one moment.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct StackSnapshot {
            $($lever: $Snapshot,)+
        }

        pub fn stack_snapshot() -> StackSnapshot {
            StackSnapshot {
                $($lever: $COUNTERS.snapshot(),)+
            }
        }

        impl StackSnapshot {
            pub fn line(&self, levers: Levers) -> String {
                let parts: Vec<String> = [$(levers.$lever.map(|mode| self.$lever.part(mode))),+]
                    .into_iter()
                    .flatten()
                    .collect();
                format!("stack: {}", parts.join("; "))
            }
        }

        #[cfg(test)]
        impl Levers {
            const NAMES: &[&str] = &[$(stringify!($lever)),+];

            fn all(mode: LeverMode) -> Self {
                Self { $($lever: Some(mode),)+ }
            }
        }
    };
}

stack! {
    manifolds: MANIFOLDS => ManifoldSnapshot,
    tree_pairs: TREE_PAIRS => TreePairSnapshot,
    trigger_contacts: TRIGGER_CONTACTS => TriggerContactSnapshot,
    trigger_pairs: TRIGGER_PAIRS => TriggerPairSnapshot,
    body_index: BODY_INDEX => BodyIndexSnapshot,
    impulse_queue: IMPULSE_QUEUE => ImpulseQueueSnapshot,
    trigger_walk: TRIGGER_WALK => TriggerWalkSnapshot,
    trigger_once: TRIGGER_ONCE => TriggerOnceSnapshot,
    part_cull: PART_CULL => PartCullSnapshot,
    buoyancy: BUOYANCY => BuoyancySnapshot,
    tree_insert: TREE_INSERT => TreeInsertSnapshot,
    sensor_keep: SENSOR_KEEP => SensorKeepSnapshot,
    lift_aim: LIFT_AIM => LiftAimSnapshot,
    lift_place: LIFT_PLACE => LiftPlaceSnapshot,
    ignored_touch: IGNORED_TOUCH => IgnoredTouchSnapshot,
    cell_search: CELL_SEARCH => CellSearchSnapshot,
    thruster_ray: THRUSTER_RAY => ThrusterRaySnapshot,
    texture_mark: TEXTURE_MARK => TextureMarkSnapshot,
    light_place: LIGHT_PLACE => LightPlaceSnapshot,
    weld_aim: WELD_AIM => WeldAimSnapshot,
    row_solve: ROW_SOLVE => RowSolveSnapshot,
    split: SPLIT => SplitSnapshot,
    body: BODY => BodySnapshot,
}

#[cfg(test)]
mod tests {
    use super::super::body::BodyCounters;
    use super::super::body_index::BodyIndexCounters;
    use super::super::manifolds::ManifoldCounters;
    use super::super::split::SplitCounters;
    use super::super::tree_pairs::TreePairCounters;
    use super::super::trigger_contacts::TriggerContactCounters;
    use super::super::trigger_pairs::TriggerPairCounters;
    use super::*;
    use crate::features::Part;

    fn snapshot(counters: &SplitCounters) -> StackSnapshot {
        StackSnapshot {
            split: counters.snapshot(),
            ..StackSnapshot::default()
        }
    }

    fn split_only(mode: LeverMode) -> Levers {
        Levers {
            split: Some(mode),
            ..Levers::default()
        }
    }

    #[test]
    fn the_line_names_the_split_s_mode_and_its_counts() {
        let counters = SplitCounters::new();
        counters.solved.add(3);
        counters.parts.add(7);
        counters.one_part.add(10);
        counters.crossing.bump();
        let line = snapshot(&counters).line(split_only(LeverMode::On));
        assert_eq!(
            line,
            "stack: split on, 3 of 14 calls solved in parts (7 parts); whole: 10 one part, 1 with a dependency across \
             parts, 0 with a failed part"
        );
    }

    #[test]
    fn check_mode_adds_the_comparison_with_the_largest_difference_and_the_bound() {
        let counters = SplitCounters::new();
        counters.solved.add(4);
        counters.parts.add(9);
        counters.equal.add(2);
        counters.differed(2.8e-8);
        counters.differed(3e-6);
        counters.lost.bump();
        let line = snapshot(&counters).line(split_only(LeverMode::Check));
        assert!(
            line.ends_with(
                "; against the whole: 2 equal, 2 differ (largest rel 3.0e-6, 1 over 1e-6), 1 lost where the whole \
                 solved, 0 answered where the whole failed"
            ),
            "{line}"
        );
    }

    #[test]
    fn every_speed_up_with_a_mode_is_in_the_line() {
        let mut named = Levers::NAMES.to_vec();
        // These have log lines of their own.
        named.extend(["mode", "hold", "lua_jit", "physics_level"]);
        named.sort_unstable();
        let mut settings = Part::Optimization.settings().to_vec();
        settings.sort_unstable();
        assert_eq!(named, settings);
        for mode in [LeverMode::On, LeverMode::Check] {
            let line = StackSnapshot::default().line(Levers::all(mode));
            let mut from = 0;
            for name in Levers::NAMES {
                let part = format!("{} {}, ", name.replace('_', " "), mode.name());
                let at = line[from..]
                    .find(&part)
                    .unwrap_or_else(|| panic!("{part}: {line}"));
                from += at + part.len();
            }
        }
    }

    #[test]
    fn no_lever_means_no_line_to_write() {
        assert!(!Levers::default().any());
        assert!(split_only(LeverMode::Check).any());
        let manifolds_only = Levers {
            manifolds: Some(LeverMode::On),
            ..Levers::default()
        };
        assert!(manifolds_only.any());
    }

    #[test]
    fn the_manifolds_part_comes_first_and_counts_every_call_the_game_took() {
        let manifolds = ManifoldCounters::new();
        manifolds.filed.add(90);
        manifolds.null_body.bump();
        manifolds.foreign_dispatcher.add(2);
        manifolds.after_stop.add(3);
        manifolds.alloc_failed.bump();
        manifolds.panicked.bump();
        let split = SplitCounters::new();
        split.one_part.bump();
        let both = StackSnapshot {
            manifolds: manifolds.snapshot(),
            split: split.snapshot(),
            ..StackSnapshot::default()
        };
        let line = both.line(Levers {
            manifolds: Some(LeverMode::On),
            split: Some(LeverMode::On),
            ..Levers::default()
        });
        assert!(
            line.starts_with(
                "stack: manifolds on, 90 of 97 calls filed by ours; to the game: 1 with a null body, 2 with another \
                 dispatcher, 3 after ours stopped (1 manifolds lost to a failed allocation, 1 panics); split on, 0 of \
                 1 calls"
            ),
            "{line}"
        );
    }

    #[test]
    fn manifolds_in_check_mode_add_the_comparison_with_the_game() {
        let manifolds = ManifoldCounters::new();
        manifolds.filed.add(5);
        manifolds.equal.add(4);
        manifolds.differ.bump();
        let line = StackSnapshot {
            manifolds: manifolds.snapshot(),
            ..StackSnapshot::default()
        }
        .line(Levers {
            manifolds: Some(LeverMode::Check),
            ..Levers::default()
        });
        assert!(
            line.ends_with("0 panics); against the game: 4 equal, 1 differ"),
            "{line}"
        );
    }

    #[test]
    fn the_tree_pairs_part_sits_between_the_others_and_counts_every_call_the_game_took() {
        let tree_pairs = TreePairCounters::new();
        tree_pairs.traversed.add(70);
        tree_pairs.leaf_calls.add(900);
        tree_pairs.null_child.bump();
        tree_pairs.panicked.bump();
        tree_pairs.after_stop.add(8);
        let snapshot = StackSnapshot {
            tree_pairs: tree_pairs.snapshot(),
            ..StackSnapshot::default()
        };
        let all = Levers {
            manifolds: Some(LeverMode::On),
            tree_pairs: Some(LeverMode::On),
            split: Some(LeverMode::On),
            ..Levers::default()
        };
        let line = snapshot.line(all);
        assert!(
            line.contains(
                "0 panics); tree pairs on, 70 of 80 calls traversed by ours (900 leaf calls); to the game: 1 with a \
                 null child, 8 after ours stopped (1 panics); split on, "
            ),
            "{line}"
        );
        assert!(
            Levers {
                tree_pairs: Some(LeverMode::Check),
                ..Levers::default()
            }
            .any()
        );
    }

    #[test]
    fn tree_pairs_in_check_mode_add_the_comparison_with_the_game() {
        let tree_pairs = TreePairCounters::new();
        tree_pairs.traversed.add(3);
        tree_pairs.equal.add(2);
        tree_pairs.differ.bump();
        let line = StackSnapshot {
            tree_pairs: tree_pairs.snapshot(),
            ..StackSnapshot::default()
        }
        .line(Levers {
            tree_pairs: Some(LeverMode::Check),
            ..Levers::default()
        });
        assert_eq!(
            line,
            "stack: tree pairs check, 3 of 3 calls traversed by ours (0 leaf calls); to the game: 0 with a null child, \
             0 after ours stopped (0 panics); against the game: 2 equal, 1 differ"
        );
    }

    #[test]
    fn the_trigger_contacts_part_follows_the_tree_pairs_and_alone_makes_a_line() {
        let trigger_contacts = TriggerContactCounters::new();
        trigger_contacts.skipped.add(500);
        trigger_contacts.to_game.add(20);
        trigger_contacts.took_over.bump();
        let snapshot = StackSnapshot {
            trigger_contacts: trigger_contacts.snapshot(),
            ..StackSnapshot::default()
        };
        let line = snapshot.line(Levers {
            tree_pairs: Some(LeverMode::On),
            trigger_contacts: Some(LeverMode::On),
            split: Some(LeverMode::On),
            ..Levers::default()
        });
        assert!(
            line.contains(
                "0 panics); trigger contacts on, 500 points of no-response pairs skipped, 20 to the game's lookup; \
                 taken over after 1 physics inits, 0 held another callback, 0 could not be written; split on, "
            ),
            "{line}"
        );
        let alone = Levers {
            trigger_contacts: Some(LeverMode::Check),
            ..Levers::default()
        };
        assert!(alone.any());
        assert!(
            snapshot
                .line(alone)
                .starts_with("stack: trigger contacts check, 500 points"),
        );
    }

    #[test]
    fn the_trigger_pairs_part_follows_the_trigger_contacts_and_alone_makes_a_line() {
        let trigger_pairs = TriggerPairCounters::new();
        trigger_pairs.kept.add(300);
        trigger_pairs.to_game.add(30);
        let snapshot = StackSnapshot {
            trigger_pairs: trigger_pairs.snapshot(),
            ..StackSnapshot::default()
        };
        let line = snapshot.line(Levers {
            trigger_contacts: Some(LeverMode::On),
            trigger_pairs: Some(LeverMode::On),
            split: Some(LeverMode::On),
            ..Levers::default()
        });
        assert!(
            line.contains(
                "0 could not be written; trigger pairs on, 300 part-against-water calls kept their point, 30 other \
                 convex-convex calls to the game's narrowphase; split on, "
            ),
            "{line}"
        );
        let alone = Levers {
            trigger_pairs: Some(LeverMode::Check),
            ..Levers::default()
        };
        assert!(alone.any());
        assert!(snapshot.line(alone).starts_with(
            "stack: trigger pairs check, the game's narrowphase on every convex-convex call"
        ),);
    }

    #[test]
    fn the_body_index_part_follows_the_trigger_pairs_and_alone_makes_a_line() {
        let body_index = BodyIndexCounters::new();
        body_index.indexed.add(500);
        body_index.scanned.add(5);
        body_index.rebuilt.add(2);
        let snapshot = StackSnapshot {
            body_index: body_index.snapshot(),
            ..StackSnapshot::default()
        };
        let line = snapshot.line(Levers {
            trigger_pairs: Some(LeverMode::On),
            body_index: Some(LeverMode::On),
            split: Some(LeverMode::On),
            ..Levers::default()
        });
        assert!(
            line.contains(
                "the game's narrowphase; body index on, 500 lookups from the map, 5 by the game's scan, 2 rebuilds; \
                 split on, "
            ),
            "{line}"
        );
        let alone = Levers {
            body_index: Some(LeverMode::Check),
            ..Levers::default()
        };
        assert!(alone.any());
        assert!(
            snapshot
                .line(alone)
                .starts_with("stack: body index check, the game's scan on every lookup")
        );
    }

    #[test]
    fn the_body_part_comes_last_and_alone_makes_a_line() {
        let body = BodyCounters::new();
        body.solved.add(3);
        let snapshot = StackSnapshot {
            body: body.snapshot(),
            ..StackSnapshot::default()
        };
        let line = snapshot.line(Levers {
            split: Some(LeverMode::On),
            body: Some(LeverMode::On),
            ..Levers::default()
        });
        assert!(
            line.ends_with(
                "0 with a failed part; body on, 3 of 3 calls answered in body space; to the dense path: 0 under the \
                 size threshold, 0 with no A in body space, 0 failed"
            ),
            "{line}"
        );
        let alone = Levers {
            body: Some(LeverMode::Check),
            ..Levers::default()
        };
        assert!(alone.any());
        let line = snapshot.line(alone);
        assert!(
            line.starts_with("stack: body check, 3 of 3 calls"),
            "{line}"
        );
    }
}
