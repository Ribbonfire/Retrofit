use std::fs;

use super::*;
use crate::files::tests::{Folder, write_skin};
use crate::uuid::piece_uuid;

const ID: &str = "0a1b2c3d-4e5f-6789-abcd-ef0123456789";
const ITEM: u64 = 3_848_801_747;

fn write_manifest(folder: &Path, text: &str) {
    fs::write(folder.join(MANIFEST_NAME), text).expect("a skin file for the test");
}

#[test]
fn a_skin_is_reported_piece_by_piece_with_its_uuids() {
    let folder = Folder::new("check_whole");
    write_skin(&folder.0, ID);
    let report = check(ITEM, &folder.0);
    assert_eq!(report.verdict, Verdict::Skin);
    let expected = format!(
        "{}\na skin: 1 piece can be worn\n  piece 1, hat: \"Helmet\"\n    female rend helmet.rend, male rend none, a \
         male character wears the template\n    icon icons/helmet.png\n    copies char_female_outfit_golf_hat.rend, \
         worn in its place where the piece is unknown\n    uuid {}\n{IN_THE_GAME}\n",
        folder.0.display(),
        uuid::text(&piece_uuid(ITEM, 0))
    );
    assert_eq!(report.text, expected);
}

#[test]
fn other_languages_a_male_rend_and_the_remarks_are_shown() {
    let folder = Folder::new("check_remarks");
    write_skin(&folder.0, ID);
    write_manifest(
        &folder.0,
        r#"{"version": 1, "colour": "red", "pieces": [{"slot": "hat", "name": "Helmet",
        "names": {"German": "Helm"}, "female": "helmet.rend", "male": "helmet.rend", "icon": "icons/helmet.png",
        "template": "char_female_outfit_golf_hat.rend"}, {"slot": "head", "name": "Cap", "female": "cap.rend",
        "icon": "icons/cap.png", "template": "char_female_outfit_golf_hat.rend"}]}"#,
    );
    let report = check(0, &folder.0);
    assert_eq!(report.verdict, Verdict::Skin);
    for line in [
        "    in German: \"Helm\"\n",
        "    female rend helmet.rend, male rend helmet.rend\n",
        "remarks:\n  - \"colour\": unknown, passed over\n  - piece 2: \"slot\" is none of",
        &format!("    uuid {}\n", uuid::text(&piece_uuid(0, 0))),
    ] {
        assert!(report.text.contains(line), "{line:?} in\n{}", report.text);
    }
}

#[test]
fn a_refused_item_says_why_and_a_folder_without_the_skin_file_is_no_skin() {
    let folder = Folder::new("check_refused");
    write_skin(&folder.0, ID);
    write_manifest(&folder.0, r#"{"version": 2, "pieces": []}"#);
    let report = check(ITEM, &folder.0);
    assert_eq!(report.verdict, Verdict::Refused);
    assert_eq!(
        report.text,
        format!(
            "{}\nrefused: {MANIFEST_NAME}: it is of version 2; this Retrofit reads 1\n",
            folder.0.display()
        )
    );

    fs::remove_file(folder.0.join(MANIFEST_NAME)).expect("the skin file goes");
    let report = check(ITEM, &folder.0);
    assert_eq!(report.verdict, Verdict::NoSkin);
    assert!(report.text.ends_with("no retrofit_skin.json: not a skin\n"));
}

#[test]
fn a_path_that_is_no_folder_is_said_so() {
    let folder = Folder::new("check_no_folder");
    let missing = folder.0.join("helmt");
    let report = check(ITEM, &missing);
    assert_eq!(report.verdict, Verdict::NoFolder);
    assert_eq!(
        report.text,
        format!("{}\nno such folder\n", missing.display())
    );
}

#[test]
fn the_fixture_skin_is_a_skin_without_remarks() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/skin");
    let report = check(0, &example);
    assert_eq!(report.verdict, Verdict::Skin, "{}", report.text);
    assert!(
        report
            .text
            .contains("a skin: 1 piece can be worn\n  piece 1, backpack: \"Example backpack\"\n"),
        "{}",
        report.text
    );
    assert!(!report.text.contains("remarks:"), "{}", report.text);
}

fn parsed(words: &[&str]) -> Result<(PathBuf, u64), String> {
    arguments(words.iter().map(OsString::from))
}

#[test]
fn the_arguments_are_a_folder_and_maybe_a_workshop_id() {
    assert_eq!(parsed(&["skin"]), Ok((PathBuf::from("skin"), 0)));
    assert_eq!(
        parsed(&["--item", "42", "skin"]),
        Ok((PathBuf::from("skin"), 42))
    );
    assert_eq!(
        parsed(&["skin", "--item", "42"]),
        Ok((PathBuf::from("skin"), 42))
    );
    for (words, why) in [
        (&[][..], "no item folder given"),
        (&["skin", "--item"][..], "--item needs a Workshop id"),
        (
            &["skin", "--item", "4x"][..],
            "the Workshop id is not a whole number",
        ),
        (
            &["skin", "--item", "-1"][..],
            "the Workshop id is not a whole number",
        ),
        (&["one", "two"][..], "one item folder at a time"),
    ] {
        assert_eq!(parsed(words), Err(why.to_owned()), "{words:?}");
    }
}
