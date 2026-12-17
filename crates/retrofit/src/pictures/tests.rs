use std::fs;

use retrofit_testfolder::TestFolder;

use super::*;

const HASH: &str = "0B984E8AED388E7132FC41504D84DA9F13972F97";

/// A temp folder of a test's own, removed at its end.
pub struct Folder(pub TestFolder);

impl Folder {
    pub fn new(name: &str) -> Self {
        let folder = TestFolder::new(name);
        Self(folder)
    }

    fn files(&self) -> Vec<String> {
        let mut files: Vec<String> = fs::read_dir(&self.0)
            .expect("the folder")
            .map(|entry| entry.expect("a file").file_name().into_string())
            .collect::<Result<_, _>>()
            .expect("Unicode names");
        files.sort_unstable();
        files
    }
}

fn preview() -> String {
    format!("https://images.steamusercontent.com/ugc/17/{HASH}/")
}

/// A PNG of one size, as GDI+ writes it.
fn png(folder: &Folder) -> Vec<u8> {
    let source = folder.0.join("source.bmp");
    fs::write(&source, draw::tests::bmp(16, 9, |_, _| [10, 20, 30])).expect("written");
    let to = folder.0.join("source.png");
    draw::draw(&source, &to, [16, 9], Fit::Fill).expect("drawn");
    fs::read(to).expect("read")
}

fn wanted(address: &str) -> Wanted {
    (address.to_owned(), Place::Row)
}

fn row(address: &str) -> Option<(&str, Place)> {
    Some((address, Place::Row))
}

fn none_kept(_: &Wanted) -> bool {
    false
}

/// `Pictures::next`, but failing the test where the real one would block with nothing to fetch.
fn next(pictures: &Pictures, is_kept: impl Fn(&Wanted) -> bool) -> Wanted {
    assert!(pictures.state().free().next().is_some(), "nothing to have");
    pictures.next(is_kept)
}

#[test]
fn nothing_is_wanted_before_the_panel_opens() {
    let pictures = Pictures::new();
    assert_eq!(pictures.in_sight(&[row("a"), None], &[]), [None, None]);
    assert!(pictures.state().wanted.is_empty());
}

#[test]
fn what_is_in_sight_is_had_in_its_order_and_what_left_it_is_let_go() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    assert_eq!(
        pictures.in_sight(&[None, row("a"), row("b")], &[]),
        [None, None, None]
    );
    assert_eq!(next(&pictures, none_kept), wanted("a"));
    pictures.answer(wanted("a"), Some("a.png".to_owned()));
    assert_eq!(next(&pictures, none_kept), wanted("b"));
    assert_eq!(
        pictures.in_sight(&[row("c"), row("a")], &[]),
        [None, Some("a.png".to_owned())]
    );
    assert_eq!(next(&pictures, none_kept), wanted("c"), "b scrolled away");
    assert_eq!(pictures.state().wanted, [wanted("c")]);
}

#[test]
fn one_on_the_disk_does_not_wait_for_a_download() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    pictures.in_sight(&[row("a"), row("b"), row("c")], &[]);
    assert_eq!(next(&pictures, |(address, _)| address != "a"), wanted("b"));
}

#[test]
fn a_cards_picture_is_had_apart_from_its_rows() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    pictures.in_sight(&[row("a")], &[]);
    pictures.answer(wanted("a"), Some("small.png".to_owned()));
    assert_eq!(
        pictures.in_sight(&[Some(("a", Place::Card)), row("a")], &[]),
        [None, Some("small.png".to_owned())]
    );
    assert_eq!(
        pictures.state().wanted,
        [("a".to_owned(), Place::Card)],
        "the card's alone"
    );
}

#[test]
fn one_new_picture_is_given_a_frame_and_those_given_stay() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    let previews = [row("a"), row("b"), row("c")];
    pictures.in_sight(&previews, &[]);
    pictures.answer(wanted("a"), None);
    for address in ["b", "c"] {
        pictures.answer(wanted(address), Some(address.to_owned()));
    }
    let [b, c] = ["b", "c"].map(|file| Some(file.to_owned()));
    assert_eq!(pictures.in_sight(&previews, &[]), [None, b.clone(), None]);
    for _ in 0..2 {
        assert_eq!(
            pictures.in_sight(&previews, &[]),
            [None, b.clone(), c.clone()]
        );
    }
}

#[test]
fn one_that_could_not_be_had_is_asked_for_again_when_the_panel_opens_again() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    let previews = [row("a"), row("b")];
    pictures.in_sight(&previews, &[]);
    pictures.answer(wanted("a"), None);
    pictures.answer(wanted("b"), Some("b.png".to_owned()));
    pictures.in_sight(&previews, &[]);
    assert!(pictures.state().wanted.is_empty(), "not while it is open");
    assert!(!pictures.begin(), "one thread a process");
    assert_eq!(
        pictures.in_sight(&previews, &[]),
        [None, Some("b.png".to_owned())]
    );
    assert_eq!(pictures.state().wanted, [wanted("a")]);
}

#[test]
fn one_that_could_not_be_had_is_tried_again_in_sight_after_a_wait_that_doubles_up_to_80_seconds() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    for failures in 1..=2 {
        pictures.in_sight(&[row("a")], &[]);
        assert_eq!(pictures.state().wanted, [wanted("a")]);
        pictures.answer(wanted("a"), None);
        pictures.in_sight(&[row("a")], &[]);
        assert!(pictures.state().wanted.is_empty(), "not at once");
        let mut state = pictures.state();
        assert_eq!(state.failures(&wanted("a")), failures);
        let found = state.found.get_mut(&wanted("a")).expect("its failure");
        let wait = found.again - Instant::now();
        assert!(wait <= pause(failures) && wait > pause(failures) / 2);
        found.again = Instant::now();
    }
    assert_eq!([1, 2, 5, 6].map(|n| pause(n).as_secs()), [5, 10, 80, 80]);
}

#[test]
fn a_cards_download_gives_the_row_the_picture_it_could_not_have() {
    let image = png(&Folder::new("row-source"));
    let folder = Folder::new("row");
    let pictures = Pictures::new();
    assert!(pictures.begin());
    let address = preview();
    pictures.have(&folder.0, wanted(&address), |_| Err("stalled".to_owned()));
    pictures.in_sight(&[row(&address)], &[]);
    assert!(pictures.state().wanted.is_empty(), "it waits");
    pictures.have(&folder.0, (address.clone(), Place::Card), |_| Ok(image));
    assert!(is_kept(&folder.0, &address, Place::Row));
    pictures.in_sight(&[row(&address)], &[]);
    assert_eq!(pictures.state().wanted, [wanted(&address)], "no longer");
}

#[test]
fn the_rows_ahead_are_had_after_those_in_sight_and_give_nothing_yet() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    pictures.in_sight(&[row("a")], &["b"]);
    assert_eq!(pictures.state().wanted, [wanted("a"), wanted("b")]);
    for address in ["a", "b"] {
        pictures.answer(wanted(address), Some(address.to_owned()));
    }
    let a = Some("a".to_owned());
    assert_eq!(pictures.in_sight(&[row("a")], &["b"])[0], a);
    assert_eq!(
        pictures.in_sight(&[row("a"), row("b")], &[]),
        [a, Some("b".to_owned())]
    );
}

#[test]
fn an_image_a_thread_is_at_work_on_is_left_to_it() {
    let pictures = Pictures::new();
    assert!(pictures.begin());
    let twin = "https://host/ugc/2/a/";
    pictures.in_sight(
        &[row("a"), Some(("a", Place::Card)), row(twin), row("b")],
        &[],
    );
    assert_eq!(next(&pictures, none_kept), wanted("a"));
    assert_eq!(
        next(&pictures, none_kept),
        wanted("b"),
        "the card's and the same image elsewhere wait"
    );
    pictures.answer(wanted("a"), None);
    assert_eq!(pictures.state().free().count(), 0);
    pictures.release("a");
    assert_eq!(next(&pictures, none_kept), ("a".to_owned(), Place::Card));
}

#[test]
fn only_the_first_failure_in_a_row_is_said() {
    let pictures = Pictures::new();
    let said =
        [None, None, Some("b".to_owned()), None].map(|file| pictures.answer(wanted("a"), file));
    assert_eq!(said, [true, false, false, true]);
}

#[test]
fn a_rows_download_gives_its_cards_picture_too_and_both_are_taken_from_the_disk_later() {
    let image = png(&Folder::new("have-source"));
    let folder = Folder::new("have");
    let pictures = Pictures::new();
    let address = preview();
    pictures.have(&folder.0, wanted(&address), |_| Ok(image));
    let files =
        ["280x160", "840x472"].map(|size| format!("{}_{size}.png", HASH.to_ascii_lowercase()));
    assert_eq!(folder.files(), files);
    let bytes = |file| fs::metadata(folder.0.join(file)).expect("the file").len();
    assert_eq!(pictures.state().kept, files.iter().map(bytes).sum::<u64>());
    for (place, file) in [Place::Row, Place::Card].into_iter().zip(files) {
        assert!(is_kept(&folder.0, &address, place));
        pictures.have(&folder.0, (address.clone(), place), |_| {
            panic!("a picture on the disk is not downloaded")
        });
        let found = pictures.state().found[&(address.clone(), place)]
            .file
            .clone();
        assert_eq!(found, Some(file));
    }
}

#[test]
fn a_full_disk_share_keeps_the_rows_picture_alone_and_a_card_has_its_own_download() {
    let image = png(&Folder::new("full-source"));
    let folder = Folder::new("full");
    let pictures = Pictures::new();
    pictures.state().kept = store::MOST_KEPT;
    pictures.have(&folder.0, wanted(&preview()), |_| Ok(image.clone()));
    assert_eq!(folder.files().len(), 1);
    pictures.have(&folder.0, (preview(), Place::Card), |_| Ok(image));
    assert_eq!(folder.files().len(), 2);
    assert_eq!(
        [Place::Row, Place::Card].map(Place::fit),
        [Fit::Fill, Fit::Whole(CARD_COLOUR)]
    );
}

#[test]
fn a_failed_download_and_a_file_that_is_no_image_leave_nothing() {
    let folder = Folder::new("failed");
    let why = |fetched| make(&folder.0, &preview(), Place::Row, |_| fetched).err();
    assert_eq!(why(Err("offline".to_owned())), Some("offline".to_owned()));
    assert_eq!(
        why(Ok(b"<html>".to_vec())),
        Some(format!("{HASH}/ is no JPEG, PNG or GIF"))
    );
    assert!(
        why(Ok(b"GIF89a broken".to_vec())).is_some(),
        "no image in it"
    );
    assert!(folder.files().is_empty(), "{:?}", folder.files());
}

#[test]
fn an_address_that_is_not_steams_is_never_asked() {
    let folder = Folder::new("foreign");
    let made = make(&folder.0, "https://example.org/ugc/1/", Place::Row, |_| {
        panic!("a foreign address was asked")
    });
    assert!(made.is_err());
}
