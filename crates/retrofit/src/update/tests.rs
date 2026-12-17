use std::cell::Cell;

use retrofit_testfolder::TestFolder;
use retrofit_update::slots::Slot;

use super::check::fake::FakeFeed;
use super::*;

const NOW: u64 = 1_763_700_000;

struct Folder(TestFolder);

impl Folder {
    fn new(name: &str) -> Self {
        let path = TestFolder::new(name);
        Self(path)
    }

    fn with_slots(name: &str, slots: &Slots) -> Self {
        let folder = Self::new(name);
        slots.save(&folder.0).expect("slots written");
        folder
    }

    fn slots(&self) -> Slots {
        Slots::load(&self.0).expect("slots read")
    }
}

fn version(text: &str) -> Version {
    text.parse().expect("a version")
}

fn at(text: &str) -> Slots {
    Slots::installed(Slot {
        version: version(text),
        sha256: "0".repeat(64),
    })
}

// A feed `run` must not open.
fn never() -> Result<FakeFeed, String> {
    panic!("the feed was opened")
}

const ITEM: u64 = 7;

/// A Steam library under `root` holding the game; returns its `Release` folder.
fn library(root: &Path) -> PathBuf {
    let release = root
        .join("steamapps")
        .join("common")
        .join("Scrap Mechanic")
        .join("Release");
    fs::create_dir_all(&release).expect("the game's folder");
    release
}

/// The item's `content` or `downloads` folder in the library under `root`.
fn item_dir(root: &Path, kind: &str) -> PathBuf {
    root.join("steamapps")
        .join("workshop")
        .join(kind)
        .join("387990")
        .join(ITEM.to_string())
}

#[test]
fn the_source_is_the_item_unless_the_feed_is_chosen_and_each_needs_the_build_to_carry_it() {
    let modules = Path::new("C:/Games/Scrap Mechanic/Release/DLLModules");
    let feed = "https://example.org/retrofit/";
    assert_eq!(
        source(UpdateSource::Workshop, Some(ITEM), None, modules),
        Ok(Source::Item {
            release: PathBuf::from("C:/Games/Scrap Mechanic/Release"),
            item: ITEM
        })
    );
    assert_eq!(
        source(UpdateSource::Workshop, None, Some(feed), modules),
        Err(
            "auto-update: no Workshop item in this build (update_source=http asks the feed)"
                .to_owned()
        )
    );
    // A build with neither has no other source to suggest.
    assert_eq!(
        source(UpdateSource::Workshop, None, None, modules),
        Err("auto-update: no Workshop item in this build".to_owned())
    );
    assert_eq!(
        source(UpdateSource::Http, Some(ITEM), Some(feed), modules),
        Ok(Source::Feed(Url::parse(feed).expect("an address")))
    );
    // A build bound to an item but with no feed uses the item whatever the settings say.
    assert_eq!(
        source(UpdateSource::Http, Some(ITEM), None, modules),
        Ok(Source::Item {
            release: PathBuf::from("C:/Games/Scrap Mechanic/Release"),
            item: ITEM
        })
    );
    assert_eq!(
        source(UpdateSource::Http, None, None, modules),
        Err("auto-update: no feed in this build".to_owned())
    );
    assert_eq!(
        source(
            UpdateSource::Http,
            None,
            Some("ftp://example.org/"),
            modules
        ),
        Err("auto-update: off, the address 'ftp://example.org/' is not https://".to_owned())
    );
    assert_eq!(
        source(UpdateSource::Workshop, Some(ITEM), None, Path::new("")),
        Err("auto-update: off,  has no parent".to_owned())
    );
}

#[test]
fn an_item_not_on_disk_or_still_downloading_waits_and_keeps_nothing() {
    let root = Folder::new("item-away");
    let release = library(&root.0);
    let folder = Folder::with_slots("item-away-slots", &at("0.4.0"));
    let line = run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
        item_feed(&release, ITEM)
    })
    .line;
    assert!(
        line.starts_with("auto-update: off, the Workshop item 7: ")
            && line.ends_with("does not exist"),
        "{line}"
    );
    fs::create_dir_all(item_dir(&root.0, "downloads")).expect("Steam's download folder");
    assert_eq!(
        run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
            item_feed(&release, ITEM)
        })
        .line,
        "auto-update: off, Steam is still downloading the Workshop item 7; the next look reads it"
    );
    assert_eq!(folder.slots(), at("0.4.0"));
}

#[cfg(not(any(feature = "test-key", feature = "dev-key")))]
#[test]
fn the_item_is_read_at_every_start_and_its_answer_is_not_kept() {
    let checked = Slots {
        checked: Some(NOW - 60),
        ..at("0.4.0")
    };
    let folder = Folder::with_slots("item-every-start", &checked);
    let mut item = FakeFeed::default();
    item.files.insert(
        "retrofit-update.txt".to_owned(),
        b"product retrofit\r\n".to_vec(),
    );
    item.files
        .insert(retrofit_update::verify::FILE.to_owned(), b"00".to_vec());
    let line = run(&folder.0, version("0.4.0"), NOW, Origin::Item, || Ok(item)).line;
    assert!(
        line.starts_with("auto-update: refused, retrofit-update.txt: "),
        "{line}"
    );
    assert_eq!(folder.slots(), checked);
}

#[test]
fn a_start_the_loader_fell_back_on_leaves_slots_alone() {
    let named = Slots {
        previous: Some(at("0.4.0").current),
        ..at("0.4.1")
    };
    let folder = Folder::with_slots("fell-back", &named);
    assert_eq!(
        run(&folder.0, version("0.4.0"), NOW, Origin::Feed, never).line,
        "auto-update: not this start, 0.4.0 runs but slots.txt names 0.4.1"
    );
    assert_eq!(folder.slots(), named);
}

#[test]
fn the_item_is_looked_at_again_unless_nothing_in_this_run_can_change_and_the_feed_is_asked_once() {
    let root = Folder::new("then-item");
    let release = library(&root.0);
    let folder = Folder::with_slots("then-item-slots", &at("0.4.0"));
    let absent = run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
        item_feed(&release, ITEM)
    });
    assert_eq!(absent.then, Then::LookAgain);
    let incomplete = run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
        Ok(FakeFeed::default())
    });
    assert_eq!(incomplete.then, Then::LookAgain);
    let feed_down = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
        Ok(FakeFeed::default())
    });
    assert_eq!(feed_down.then, Then::Stop);

    let staged = Folder::with_slots(
        "then-staged",
        &at("0.4.0")
            .stage(
                Slot {
                    version: version("0.4.1"),
                    sha256: "1".repeat(64),
                },
                true,
            )
            .expect("staged"),
    );
    let look = run(&staged.0, version("0.4.0"), NOW, Origin::Item, never);
    assert_eq!(look.then, Then::Stop, "{}", look.line);
    let no_slots = Folder::new("then-no-slots");
    assert_eq!(
        run(&no_slots.0, version("0.4.0"), NOW, Origin::Item, never).then,
        Then::Stop
    );
}

#[test]
fn a_version_that_needs_a_new_setup_is_told_once_and_a_newer_one_again() {
    let folder = Folder::new("told");
    let told = folder.0.join(layout::TOLD_FILE);
    let running = version("0.4.1");
    // The player sees the notice as soon as it is posted.
    let shown_at_once = |line: &'static str| {
        move |notice: Notice, shown: Option<Shown>| {
            assert!(
                matches!(notice, Notice::NeedsSetup { running: r, .. } if r == version("0.4.1"))
            );
            (shown.expect("it keeps the version once shown"))();
            Ok(format!("{line} {notice:?}"))
        }
    };
    let not_posted = |_, _| -> Result<String, String> { panic!("told twice") };

    let line = tell_once(&folder.0, version("0.5.0"), running, shown_at_once("shown"));
    assert!(line.starts_with("shown NeedsSetup"), "{line}");
    assert_eq!(fs::read_to_string(&told).expect("told"), "0.5.0");
    assert_eq!(
        tell_once(&folder.0, version("0.5.0"), running, not_posted),
        "menu notice: 0.5.0 needs a new setup, told at an earlier start"
    );

    let line = tell_once(
        &folder.0,
        version("0.6.0"),
        running,
        shown_at_once("shown again"),
    );
    assert!(line.starts_with("shown again"), "{line}");
    assert_eq!(fs::read_to_string(&told).expect("told"), "0.6.0");
}

#[test]
fn a_notice_not_shown_waiting_or_not_kept_is_told_again_at_the_next_start() {
    let folder = Folder::new("untold");
    let told = folder.0.join(layout::TOLD_FILE);
    let running = version("0.4.1");
    let refused =
        "notice: update needs a new setup not shown, the main menu cannot show it in this run";
    let line = tell_once(&folder.0, version("0.5.0"), running, |_, _| {
        Err(refused.to_owned())
    });
    assert_eq!(line, refused);
    assert!(!told.exists());

    // Posted, but the game closed before the player saw it.
    let line = tell_once(&folder.0, version("0.5.0"), running, |_, shown| {
        drop(shown);
        Ok("waits for the main menu".to_owned())
    });
    assert_eq!(line, "waits for the main menu");
    assert!(!told.exists(), "kept only once shown");

    let gone = folder.0.join("gone");
    let ((), lines) = log::capture::lines(|| {
        tell_once(&gone, version("0.5.0"), running, |_, shown| {
            (shown.expect("it keeps the version once shown"))();
            Ok("shown".to_owned())
        });
    });
    let [line] = &lines[..] else {
        panic!("one line: {lines:?}")
    };
    assert!(
        line.starts_with(&format!(
            "menu notice: {} not written (",
            gone.join(layout::TOLD_FILE).display()
        )),
        "{line}"
    );
    assert!(
        line.ends_with("), so the next start tells it again"),
        "{line}"
    );
}

#[test]
fn a_due_check_is_one_never_made_six_hours_old_or_from_the_future() {
    assert!(due(NOW - INTERVAL_SECS, NOW));
    assert!(!due(NOW - INTERVAL_SECS + 1, NOW));
    assert!(!due(NOW, NOW));
    assert!(due(NOW + 60, NOW));
}

#[test]
fn a_check_made_within_six_hours_does_not_open_the_feed() {
    let folder = Folder::with_slots(
        "recent",
        &Slots {
            checked: Some(NOW - 3600),
            ..at("0.4.0")
        },
    );
    assert_eq!(
        run(&folder.0, version("0.4.0"), NOW, Origin::Feed, never).line,
        "auto-update: asked 60 min ago; asks again after 6 hours"
    );
}

// The loader could not write slots.txt, so the file still marks the running version as not yet started.
#[test]
fn a_version_slots_txt_calls_fresh_asks_its_feed() {
    let staged = at("0.4.0")
        .stage(
            Slot {
                version: "0.4.1".parse().expect("a version"),
                sha256: "1".repeat(64),
            },
            true,
        )
        .expect("staged");
    let folder = Folder::with_slots("fresh", &staged);
    let line = run(&folder.0, version("0.4.1"), NOW, Origin::Feed, || {
        Ok(FakeFeed::default())
    })
    .line;
    assert!(
        line.starts_with("auto-update: the feed did not answer ("),
        "{line}"
    );
}

#[test]
fn a_test_build_updates_whatever_the_settings_say_and_any_other_follows_them() {
    assert_eq!(wanted(true, true), Ok(None));
    assert_eq!(wanted(true, false), Ok(None));
    assert!(
        wanted(false, true).is_ok_and(|line| line.is_some_and(|line| line
            .starts_with("auto-update: on, a test build bound to a Workshop item always updates")))
    );
    assert_eq!(
        wanted(false, false),
        Err("auto-update: off (auto_update=0 in retrofit.ini)".to_owned())
    );
}

#[test]
fn no_slots_file_means_no_check() {
    let folder = Folder::new("no-slots");
    assert!(
        run(&folder.0, version("0.4.0"), NOW, Origin::Feed, never)
            .line
            .starts_with("auto-update: off, slots.txt not read ("),
    );
}

#[test]
fn a_feed_that_is_down_is_asked_again_at_the_next_start() {
    let folder = Folder::with_slots("down", &at("0.4.0"));
    let opened = Cell::new(false);
    let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
        opened.set(true);
        Ok(FakeFeed::default())
    })
    .line;
    assert!(opened.get());
    assert_eq!(
        line,
        "auto-update: the feed did not answer (retrofit-update.txt: HTTP 404); the next start asks again"
    );
    assert_eq!(folder.slots().checked, None);
}

#[test]
fn a_failed_open_is_said_and_nothing_is_kept() {
    let folder = Folder::with_slots("no-winhttp", &at("0.4.0"));
    assert_eq!(
        run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || Err::<
            FakeFeed,
            _,
        >(
            "winhttp.dll did not load (error 126)".to_owned()
        ))
        .line,
        "auto-update: off, winhttp.dll did not load (error 126)"
    );
    assert_eq!(folder.slots().checked, None);
}

#[cfg(not(any(feature = "test-key", feature = "dev-key")))]
#[test]
fn a_refusal_keeps_the_time_of_the_check() {
    let folder = Folder::with_slots("release", &at("0.4.0"));
    let mut feed = FakeFeed::default();
    feed.files.insert(
        "retrofit-update.txt".to_owned(),
        b"product retrofit\r\n".to_vec(),
    );
    feed.files
        .insert(retrofit_update::verify::FILE.to_owned(), b"00".to_vec());
    let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || Ok(feed)).line;
    assert!(
        line.starts_with("auto-update: refused, retrofit-update.txt: "),
        "{line}"
    );
    assert_eq!(folder.slots().checked, Some(NOW));
    assert_eq!(fs::read_dir(&folder.0).expect("listed").count(), 1);
}

#[cfg(feature = "test-key")]
mod test_key {
    use retrofit_update::manifest::Manifest;

    use super::super::check::tests::{CORE, feed_offering, manifest_text};
    use super::*;

    /// A library under `root` whose item holds `version` with `core`, signed under the test key; returns the
    /// game's `Release` folder and the item's folder.
    fn item_holding(root: &Path, version: &str, core: &[u8]) -> (PathBuf, PathBuf) {
        let release = library(root);
        let item = item_dir(root, "content");
        fs::create_dir_all(&item).expect("the item's folder");
        for (name, bytes) in feed_offering(version, 1, core).files {
            fs::write(item.join(name), bytes).expect("an item file");
        }
        (release, item)
    }

    #[test]
    fn a_newer_core_in_the_item_is_copied_and_staged_without_keeping_a_time() {
        let root = Folder::new("item-newer");
        let (release, _) = item_holding(&root.0, "0.4.1", CORE);
        let folder = Folder::with_slots("item-newer-slots", &at("0.4.0"));
        let look = || {
            run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
                item_feed(&release, ITEM)
            })
        };
        assert_eq!(
            look(),
            Look {
                line: "auto-update: 0.4.1 copied from the Workshop item and checked; it runs from the next start"
                    .to_owned(),
                then: Then::Staged(version("0.4.1")),
            }
        );
        // A look after the staging, if the watch made one, would stop.
        assert_eq!(look().then, Then::Stop);
        assert_eq!(
            fs::read(folder.0.join("0.4.1").join(layout::CORE_FILE)).expect("the core"),
            CORE
        );
        let slots = folder.slots();
        assert_eq!(slots.current.version, version("0.4.1"));
        assert!(slots.fresh);
        assert_eq!(slots.previous, Some(at("0.4.0").current));
        assert_eq!(slots.checked, None);
    }

    #[test]
    fn a_tampered_core_in_the_item_is_refused_at_every_start_and_writes_nothing() {
        let root = Folder::new("item-tampered");
        let (release, item) = item_holding(&root.0, "0.4.1", CORE);
        fs::write(item.join("retrofit_core-0.4.1.dll"), b"MZ evil").expect("a swapped core");
        let folder = Folder::with_slots("item-tampered-slots", &at("0.4.0"));
        for _ in 0..2 {
            let line = run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
                item_feed(&release, ITEM)
            })
            .line;
            assert!(line.starts_with("auto-update: refused, "), "{line}");
        }
        assert!(!folder.0.join("0.4.1").exists());
        assert_eq!(folder.slots(), at("0.4.0"));
    }

    #[test]
    fn an_item_not_above_the_highest_or_missing_its_core_changes_nothing() {
        let root = Folder::new("item-older");
        let (release, item) = item_holding(&root.0, "0.4.0", CORE);
        let folder = Folder::with_slots("item-older-slots", &at("0.4.1"));
        let read = || {
            run(&folder.0, version("0.4.1"), NOW, Origin::Item, || {
                item_feed(&release, ITEM)
            })
            .line
        };
        assert_eq!(
            read(),
            "auto-update: the Workshop item offers 0.4.0, not above 0.4.1, the highest accepted here"
        );
        assert_eq!(folder.slots(), at("0.4.1"));

        fs::remove_dir_all(&item).expect("0.4.0 gone from the item");
        let (release, item) = item_holding(&root.0, "0.4.2", CORE);
        fs::remove_file(item.join("retrofit_core-0.4.2.dll")).expect("the core removed");
        let line = run(&folder.0, version("0.4.1"), NOW, Origin::Item, || {
            item_feed(&release, ITEM)
        })
        .line;
        assert!(
            line.starts_with(
                "auto-update: the Workshop item is incomplete (retrofit_core-0.4.2.dll: "
            ) && line.ends_with("); the next look reads it again"),
            "{line}"
        );
        assert_eq!(folder.slots(), at("0.4.1"));
    }

    #[test]
    fn an_install_that_fails_keeps_the_time_of_the_check() {
        let folder = Folder::with_slots("unwritable", &at("0.4.0"));
        // A file where the version's folder goes.
        fs::write(folder.0.join("0.4.1"), b"in the way").expect("a file in the way");
        let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.1", 1, CORE))
        })
        .line;
        assert!(
            line.starts_with("auto-update: 0.4.1 checked but not installed ("),
            "{line}"
        );
        assert_eq!(
            folder.slots(),
            Slots {
                checked: Some(NOW),
                ..at("0.4.0")
            }
        );
    }

    #[test]
    fn an_item_offer_that_cannot_be_written_ends_the_looks_and_keeps_nothing() {
        let root = Folder::new("item-unwritable");
        let (release, _) = item_holding(&root.0, "0.4.1", CORE);
        let folder = Folder::with_slots("item-unwritable-slots", &at("0.4.0"));
        fs::write(folder.0.join("0.4.1"), b"in the way").expect("a file in the way");
        let look = run(&folder.0, version("0.4.0"), NOW, Origin::Item, || {
            item_feed(&release, ITEM)
        });
        assert!(
            look.line
                .starts_with("auto-update: 0.4.1 checked but not installed ("),
            "{}",
            look.line
        );
        assert_eq!(look.then, Then::Stop);
        assert_eq!(folder.slots(), at("0.4.0"));
    }

    #[test]
    fn a_newer_core_for_another_loader_needs_the_setup_writes_no_core_and_the_feed_keeps_its_time()
    {
        let abi = retrofit_update::abi::ABI;
        let line = format!(
            "auto-update: 0.5.0 is built for loader ABI {}, this loader has {abi}: the setup brings that \
             version",
            abi + 1
        );
        for origin in [Origin::Item, Origin::Feed] {
            let folder = Folder::with_slots("needs-setup", &at("0.4.0"));
            let look = run(&folder.0, version("0.4.0"), NOW, origin, || {
                Ok(feed_offering("0.5.0", abi + 1, CORE))
            });
            assert_eq!(
                look,
                Look {
                    line: line.clone(),
                    then: Then::NeedsSetup(version("0.5.0")),
                },
                "{origin:?}"
            );
            let checked = (origin == Origin::Feed).then_some(NOW);
            assert_eq!(
                folder.slots(),
                Slots {
                    checked,
                    ..at("0.4.0")
                }
            );
            assert_eq!(fs::read_dir(&folder.0).expect("listed").count(), 1);
        }
    }

    #[test]
    fn slots_that_stopped_naming_the_running_version_are_not_staged() {
        let folder = Folder::with_slots("moved-on", &at("0.4.1"));
        let manifest =
            Manifest::parse(manifest_text("0.4.2", 1, CORE).as_bytes()).expect("a manifest");
        let refused = install(&folder.0, version("0.4.0"), &manifest, CORE, Some(NOW))
            .expect_err("not staged");
        assert_eq!(
            refused.to_string(),
            "slots.txt now names 0.4.1, not the running 0.4.0"
        );
        assert_eq!(folder.slots(), at("0.4.1"));
    }

    #[test]
    fn a_newer_core_is_written_and_staged_with_the_running_one_before_it() {
        let folder = Folder::with_slots("offer", &at("0.4.0"));
        let dir = folder.0.join("0.4.1");
        fs::create_dir_all(&dir).expect("a leftover folder");
        for file in layout::RUN_FILES {
            fs::write(dir.join(file), b"left over").expect("a stale file");
        }
        let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.1", 1, CORE))
        })
        .line;
        assert_eq!(
            line,
            "auto-update: 0.4.1 downloaded and checked; it runs from the next start"
        );
        assert_eq!(
            fs::read(dir.join(layout::CORE_FILE)).expect("the core"),
            CORE
        );
        for file in layout::RUN_FILES {
            assert!(!dir.join(file).exists(), "{file}");
        }
        let slots = folder.slots();
        assert_eq!(slots.current.version.to_string(), "0.4.1");
        assert_eq!(
            slots.current.sha256,
            retrofit_update::sha256::hex_digest(CORE).expect("hashed")
        );
        assert!(slots.fresh);
        assert_eq!(slots.previous, Some(at("0.4.0").current));
        assert_eq!(slots.highest.to_string(), "0.4.1");
        assert_eq!(slots.checked, Some(NOW));
    }

    // 0.4.1 hangs before reaching the menu while its updater still runs: 0.4.0 is the version that works.
    #[test]
    fn a_running_version_on_trial_is_not_kept_to_go_back_to() {
        let slots = Slots {
            previous: Some(at("0.4.0").current),
            ..at("0.4.1")
        };
        let folder = Folder::with_slots("on-trial", &slots);
        let running = folder.0.join("0.4.1");
        fs::create_dir_all(&running).expect("the running version's folder");
        retrofit_update::trial::count(&running).expect("counted");
        let staged = run(&folder.0, version("0.4.1"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.2", 1, CORE))
        });
        assert_eq!(staged.then, Then::Staged(version("0.4.2")));
        assert_eq!(folder.slots().current.version, version("0.4.2"));
        assert_eq!(folder.slots().previous, slots.previous);
        let marker = fs::read_to_string(running.join(layout::CRASH_MARKER_FILE));
        assert!(marker.is_ok_and(|why| why.contains("0.4.2 came before")));
    }

    // With no previous version there is no trial, whatever the folder holds.
    #[test]
    fn a_running_version_with_none_before_it_is_kept_to_go_back_to() {
        let folder = Folder::with_slots("no-trial", &at("0.4.0"));
        let running = folder.0.join("0.4.0");
        fs::create_dir_all(&running).expect("the running version's folder");
        retrofit_update::trial::count(&running).expect("counted");
        let staged = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.1", 1, CORE))
        });
        assert_eq!(staged.then, Then::Staged(version("0.4.1")));
        assert_eq!(folder.slots().previous, Some(at("0.4.0").current));
        assert!(!running.join(layout::CRASH_MARKER_FILE).exists());
    }

    #[test]
    fn the_newest_and_an_older_offer_keep_only_the_time_of_the_check() {
        let folder = Folder::with_slots("newest", &at("0.4.1"));
        assert_eq!(
            run(&folder.0, version("0.4.1"), NOW, Origin::Feed, || Ok(
                feed_offering("0.4.1", 1, CORE)
            ))
            .line,
            "auto-update: 0.4.1 is the newest"
        );
        assert_eq!(
            folder.slots(),
            Slots {
                checked: Some(NOW),
                ..at("0.4.1")
            }
        );
        let later = NOW + INTERVAL_SECS;
        assert_eq!(
            run(&folder.0, version("0.4.1"), later, Origin::Feed, || Ok(
                feed_offering("0.4.0", 1, CORE)
            ))
            .line,
            "auto-update: the feed offers 0.4.0, not above 0.4.1, the highest accepted here"
        );
        assert_eq!(folder.slots().checked, Some(later));
        assert!(!folder.0.join("0.4.0").exists());
    }

    #[test]
    fn a_tampered_core_writes_nothing_but_the_time_of_the_check() {
        let folder = Folder::with_slots("tampered", &at("0.4.0"));
        let mut feed = feed_offering("0.4.1", 1, CORE);
        feed.files
            .insert("retrofit_core-0.4.1.dll".to_owned(), b"MZ evil".to_vec());
        assert!(
            run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || Ok(feed))
                .line
                .starts_with("auto-update: refused, ")
        );
        assert!(!folder.0.join("0.4.1").exists());
        assert_eq!(
            folder.slots(),
            Slots {
                checked: Some(NOW),
                ..at("0.4.0")
            }
        );
    }

    const OLD_CORE: &[u8] = b"MZ retrofit_core.dll 0.3.9";

    // 0.4.0 runs with 0.3.9 before it; 0.3.9's folder holds its core and every file a version leaves there.
    fn with_previous(name: &str) -> Folder {
        let old = Slot {
            version: "0.3.9".parse().expect("a version"),
            sha256: retrofit_update::sha256::hex_digest(OLD_CORE).expect("hashed"),
        };
        let folder = Folder::with_slots(
            name,
            &Slots {
                previous: Some(old),
                ..at("0.4.0")
            },
        );
        let dir = folder.0.join("0.3.9");
        fs::create_dir_all(&dir).expect("0.3.9's folder");
        fs::write(dir.join(layout::CORE_FILE), OLD_CORE).expect("its core");
        for file in layout::RUN_FILES {
            fs::write(dir.join(file), b"0.3.9's").expect("what it left");
        }
        folder
    }

    #[test]
    fn the_version_slots_no_longer_names_is_removed_so_two_stay() {
        let folder = with_previous("retire");
        let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.1", 1, CORE))
        })
        .line;
        assert!(
            line.ends_with("it runs from the next start; 0.3.9 removed"),
            "{line}"
        );
        assert!(!folder.0.join("0.3.9").exists());
        assert_eq!(folder.slots().previous, Some(at("0.4.0").current));
    }

    #[test]
    fn a_previous_core_changed_by_hand_keeps_its_folder() {
        let folder = with_previous("retire-changed");
        let core = folder.0.join("0.3.9").join(layout::CORE_FILE);
        fs::write(&core, b"MZ rebuilt by hand").expect("a changed core");
        let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.1", 1, CORE))
        })
        .line;
        assert!(
            line.ends_with("; 0.3.9's folder kept, its core is not the one slots.txt named"),
            "{line}"
        );
        assert_eq!(fs::read(&core).expect("still there"), b"MZ rebuilt by hand");
    }

    #[test]
    fn a_previous_folder_holding_other_files_is_kept_with_them() {
        let folder = with_previous("retire-other");
        let dir = folder.0.join("0.3.9");
        fs::write(dir.join("notes.txt"), b"the player's").expect("another file");
        let line = run(&folder.0, version("0.4.0"), NOW, Origin::Feed, || {
            Ok(feed_offering("0.4.1", 1, CORE))
        })
        .line;
        assert!(line.contains("; 0.3.9's folder kept ("), "{line}");
        assert!(!dir.join(layout::CORE_FILE).exists());
        assert!(
            layout::RUN_FILES
                .iter()
                .all(|file| !dir.join(file).exists())
        );
        assert_eq!(
            fs::read(dir.join("notes.txt")).expect("kept"),
            b"the player's"
        );
    }
}
