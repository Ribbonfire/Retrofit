use std::fs;

use retrofit_testfolder::TestFolder;

use super::*;
use crate::limits::PIECES;
use crate::texture::tga_header;
use crate::uuid::piece_uuid;

/// A temporary folder, removed when the test ends, pass or fail.
pub struct Folder(pub TestFolder);

impl Folder {
    pub fn new(name: &str) -> Self {
        let folder = TestFolder::new(name);
        Self(folder)
    }
}

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("a file in a folder")).expect("its folder");
    fs::write(path, bytes).expect("a file for the test");
}

// A file of `length` bytes that starts with a small texture's header. The rest is never written; NTFS only reserves
// the space while the test runs.
fn put_long(path: &Path, length: u64) {
    put(path, &tga_header(8, 8));
    let file = (fs::OpenOptions::new().write(true))
        .open(path)
        .expect("a file for the test");
    file.set_len(length).expect("its length");
}

fn rend(local_id: &str, mesh: &str) -> String {
    format!(
        r#"{{"lodList": [{{"mesh": "$CONTENT_{local_id}/{mesh}", "subMeshList": [{{"textureList": [
        "$CONTENT_{local_id}/tex/dif.tga", "$SURVIVAL_DATA/Character/Textures/skin_asg.tga"]}}]}}]}}"#
    )
}

// A rend referencing the mesh and the textures `tex/<start>.tga` up to `tex/<end - 1>.tga`.
fn rend_with_textures(local_id: &str, textures: std::ops::Range<usize>) -> String {
    let textures: Vec<String> = textures
        .map(|at| format!("\"$CONTENT_{local_id}/tex/{at}.tga\""))
        .collect();
    format!(
        r#"{{"mesh": "$CONTENT_{local_id}/helmet.dae", "textureList": [{}]}}"#,
        textures.join(",")
    )
}

const HAT: &str = r#"{"slot": "hat", "name": "Helmet", "female": "helmet.rend", "icon": "icons/helmet.png",
    "template": "char_female_outfit_golf_hat.rend"}"#;

/// Writes a complete one-piece skin to `folder`: description, manifest, rend, mesh, texture and icon.
pub fn write_skin(folder: &Path, local_id: &str) {
    let description = format!(r#"{{"localId": "{local_id}", "type": "Blocks and Parts"}}"#);
    put(&folder.join("description.json"), description.as_bytes());
    write_pieces(folder, &[HAT]);
    put(
        &folder.join("helmet.rend"),
        rend(local_id, "helmet.dae").as_bytes(),
    );
    put(&folder.join("helmet.dae"), b"<COLLADA/>");
    put(&folder.join("tex/dif.tga"), &tga_header(8, 8));
    put(&folder.join("icons/helmet.png"), &png::header(128, 128));
}

fn write_pieces(folder: &Path, pieces: &[&str]) {
    let manifest = format!(r#"{{"version": 1, "pieces": [{}]}}"#, pieces.join(","));
    put(&folder.join("retrofit_skin.json"), manifest.as_bytes());
}

const ID: &str = "0a1b2c3d-4e5f-6789-abcd-ef0123456789";
const ITEM: u64 = 3_848_801_747;

fn skin_in(folder: &Folder) -> Result<Skin, String> {
    read_skin(ITEM, &folder.0).expect("the item holds a skin file")
}

fn places(skin: &Skin) -> Vec<u8> {
    skin.pieces.iter().map(|piece| piece.place).collect()
}

#[test]
fn a_whole_skin_is_read_with_its_uuids() {
    let folder = Folder::new("whole");
    write_skin(&folder.0, ID);
    let skin = skin_in(&folder).expect("a skin");
    assert_eq!(skin.item, ITEM);
    assert_eq!(skin.folder, &*folder.0);
    assert_eq!(skin.local_id, ID);
    assert_eq!(skin.notes, Vec::<String>::new());
    assert_eq!(skin.pieces.len(), 1);
    let piece = &skin.pieces[0];
    assert_eq!((piece.slot, piece.name.as_str()), (Slot::Hat, "Helmet"));
    assert_eq!(piece.template, "char_female_outfit_golf_hat.rend");
    assert_eq!(piece.uuid, piece_uuid(ITEM, 0));
}

#[test]
fn an_item_without_a_skin_file_is_no_skin() {
    let folder = Folder::new("none");
    put(
        &folder.0.join("description.json"),
        format!(r#"{{"localId": "{ID}"}}"#).as_bytes(),
    );
    assert_eq!(read_skin(1, &folder.0), None);
}

#[test]
fn the_local_id_comes_from_the_description() {
    for (description, why) in [
        (None, "description.json: "),
        (
            Some(r#"{"name": "x"}"#),
            "description.json: it has no \"localId\" uuid",
        ),
        (
            Some(r#"{"localId": "not-a-uuid"}"#),
            "description.json: it has no \"localId\" uuid",
        ),
        (
            Some(r#"{"localId": 5}"#),
            "description.json: it has no \"localId\" uuid",
        ),
        (Some("[]"), "description.json: its value is not an object"),
        (Some("{"), "description.json: line 1"),
    ] {
        let folder = Folder::new("description");
        write_skin(&folder.0, ID);
        match description {
            Some(text) => put(&folder.0.join("description.json"), text.as_bytes()),
            None => fs::remove_file(folder.0.join("description.json")).expect("removed"),
        }
        let refused = skin_in(&folder).expect_err("no local id");
        assert!(refused.starts_with(why), "{description:?}: {refused}");
    }
}

#[test]
fn a_broken_skin_file_refuses_the_item_and_says_which_file() {
    let folder = Folder::new("broken_manifest");
    write_skin(&folder.0, ID);
    put(
        &folder.0.join("retrofit_skin.json"),
        br#"{"version": 2, "pieces": []}"#,
    );
    let why = "retrofit_skin.json: it is of version 2; this Retrofit reads 1";
    assert_eq!(skin_in(&folder), Err(why.to_owned()));
    put(
        &folder.0.join("retrofit_skin.json"),
        &vec![b' '; MANIFEST_BYTES as usize + 1],
    );
    assert_eq!(
        skin_in(&folder),
        Err("retrofit_skin.json: it is over 64 KB".to_owned())
    );
}

#[test]
fn a_piece_whose_files_fail_is_left_out_and_the_rest_stay() {
    let folder = Folder::new("left_out");
    write_skin(&folder.0, ID);
    let visor = HAT.replace("helmet.rend", "visor.rend");
    let male = HAT.replace("\"slot\"", "\"male\": \"none.rend\", \"slot\"");
    write_pieces(&folder.0, &[&visor, HAT, &male]);
    let skin = skin_in(&folder).expect("a skin");
    assert_eq!(places(&skin), [1]);
    assert_eq!(skin.pieces[0].uuid, piece_uuid(ITEM, 1));
    assert_eq!(skin.notes.len(), 2);
    assert!(
        skin.notes[0].starts_with("piece 1: visor.rend: "),
        "{:?}",
        skin.notes
    );
    assert!(
        skin.notes[1].starts_with("piece 3: none.rend: "),
        "{:?}",
        skin.notes
    );
    assert!(skin.notes.iter().all(|note| note.ends_with("; left out")));
}

#[test]
fn an_item_none_of_whose_pieces_survive_says_why_the_first_was_left_out() {
    let folder = Folder::new("refused_why");
    write_skin(&folder.0, ID);
    let manifest = format!(r#"{{"version": 1, "author": "me", "pieces": [{HAT}]}}"#);
    put(&folder.0.join("retrofit_skin.json"), manifest.as_bytes());
    fs::remove_file(folder.0.join("icons/helmet.png")).expect("removed");
    let refused = skin_in(&folder).expect_err("no piece");
    assert!(
        refused.starts_with("no piece of it can be worn: piece 1: icons/helmet.png: "),
        "{refused}"
    );
}

#[test]
fn remarks_of_the_skin_file_and_of_the_pieces_are_counted_together() {
    let folder = Folder::new("remarks");
    write_skin(&folder.0, ID);
    let unknown: Vec<String> = (0..20).map(|at| format!("\"field{at}\": 1")).collect();
    let visor = HAT.replace("helmet.rend", "visor.rend");
    let manifest = format!(
        r#"{{"version": 1, {}, "pieces": [{HAT}, {visor}]}}"#,
        unknown.join(",")
    );
    put(&folder.0.join("retrofit_skin.json"), manifest.as_bytes());
    let skin = skin_in(&folder).expect("a skin");
    // Twenty remarks on fields and one on a piece: sixteen kept, five counted.
    assert_eq!(skin.notes.len(), 17);
    assert_eq!(skin.notes[16], "and 5 more remarks");
}

#[test]
fn each_file_a_piece_needs_is_checked() {
    type BreakIt = fn(&Path);
    let cases: [(&str, BreakIt); 8] = [
        (
            "tex/dif.tga, which helmet.rend names: it is 8x4097; a texture's side is 1 to 4096 pixels",
            |folder| put(&folder.join("tex/dif.tga"), &tga_header(8, 4097)),
        ),
        ("helmet.dae, which helmet.rend names: ", |folder| {
            fs::remove_file(folder.join("helmet.dae")).expect("removed");
        }),
        (
            "helmet.dae, which helmet.rend names: it is over 32 MB",
            |folder| {
                put_long(&folder.join("helmet.dae"), MESH_BYTES + 1);
            },
        ),
        (
            "helmet.rend: it names a file outside this skin's folder",
            |folder| {
                let other = rend("00000000-0000-0000-0000-000000000001", "helmet.dae");
                put(&folder.join("helmet.rend"), other.as_bytes());
            },
        ),
        ("helmet.rend: it is over 256 KB", |folder| {
            put(
                &folder.join("helmet.rend"),
                &vec![b' '; REND_BYTES as usize + 1],
            );
        }),
        ("icons/helmet.png: it is no PNG file", |folder| {
            put(
                &folder.join("icons/helmet.png"),
                b"GIF89a, not a PNG at all",
            );
        }),
        (
            "icons/helmet.png: it is 128x64; an icon is square, 64 to 512 pixels",
            |folder| {
                put(&folder.join("icons/helmet.png"), &png::header(128, 64));
            },
        ),
        ("icons/helmet.png: it is over 1 MB", |folder| {
            put_long(&folder.join("icons/helmet.png"), ICON_BYTES + 1);
        }),
    ];
    for (why, break_it) in cases {
        let folder = Folder::new("checked");
        write_skin(&folder.0, ID);
        break_it(&folder.0);
        let refused = skin_in(&folder).expect_err(why);
        let expected = format!("no piece of it can be worn: piece 1: {why}");
        assert!(refused.starts_with(&expected), "{why}: {refused}");
    }
}

#[test]
fn the_icon_sides_at_the_limits_pass_and_past_them_do_not() {
    for (side, fits) in [(63, false), (64, true), (512, true), (513, false)] {
        let folder = Folder::new("icon_sides");
        write_skin(&folder.0, ID);
        put(&folder.0.join("icons/helmet.png"), &png::header(side, side));
        assert_eq!(skin_in(&folder).is_ok(), fits, "{side}");
    }
}

#[test]
fn an_item_is_bounded_by_its_files_count() {
    let folder = Folder::new("item_files");
    write_skin(&folder.0, ID);
    for at in 0..ITEM_FILES {
        put(&folder.0.join(format!("tex/{at}.tga")), &tga_header(8, 8));
    }
    // Rend, mesh and icon plus these textures: one file over the limit.
    put(
        &folder.0.join("helmet.rend"),
        rend_with_textures(ID, 0..ITEM_FILES - 2).as_bytes(),
    );
    let over = format!(
        "no piece of it can be worn: piece 1: with it the skin names over {ITEM_FILES} files"
    );
    assert_eq!(skin_in(&folder), Err(over));
    put(
        &folder.0.join("helmet.rend"),
        rend_with_textures(ID, 0..ITEM_FILES - 3).as_bytes(),
    );
    assert!(skin_in(&folder).is_ok());
}

#[test]
fn a_file_two_pieces_name_is_counted_once() {
    let folder = Folder::new("item_shared");
    write_skin(&folder.0, ID);
    for at in 0..ITEM_FILES {
        put(&folder.0.join(format!("tex/{at}.tga")), &tga_header(8, 8));
    }
    put(
        &folder.0.join("helmet.rend"),
        rend_with_textures(ID, 0..ITEM_FILES - 4).as_bytes(),
    );
    // The second piece adds only its own rend, reaching 256 files; the third's rend makes 257.
    put(
        &folder.0.join("visor.rend"),
        rend_with_textures(ID, 0..ITEM_FILES - 4).as_bytes(),
    );
    let visor = HAT.replace("helmet.rend", "visor.rend");
    put(
        &folder.0.join("third.rend"),
        rend_with_textures(ID, 0..ITEM_FILES - 3).as_bytes(),
    );
    let third = HAT.replace("helmet.rend", "third.rend");
    write_pieces(&folder.0, &[HAT, &visor, &third, HAT]);
    let skin = skin_in(&folder).expect("a skin");
    assert_eq!(places(&skin), [0, 1, 3]);
    let over = format!("piece 3: with it the skin names over {ITEM_FILES} files; left out");
    assert_eq!(skin.notes, [over]);
}

#[test]
fn an_item_is_bounded_by_its_textures_pixels() {
    let folder = Folder::new("item_pixels");
    write_skin(&folder.0, ID);
    for at in 0..4 {
        put(
            &folder.0.join(format!("tex/{at}.tga")),
            &tga_header(4096, 4096),
        );
    }
    put(&folder.0.join("tex/4.tga"), &tga_header(1, 1));
    for (named, fits) in [(0..4, true), (0..5, false)] {
        put(
            &folder.0.join("helmet.rend"),
            rend_with_textures(ID, named).as_bytes(),
        );
        let read = skin_in(&folder);
        assert_eq!(read.is_ok(), fits, "{read:?}");
    }
    assert_eq!(
        skin_in(&folder),
        Err(
            "no piece of it can be worn: piece 1: with it the skin's textures are over 67 million pixels together"
                .to_owned()
        )
    );
}

#[test]
fn an_item_is_bounded_by_its_files_bytes() {
    let folder = Folder::new("item_bytes");
    write_skin(&folder.0, ID);
    let count = usize::try_from(ITEM_BYTES / TEXTURE_BYTES).expect("a small count");
    for at in 0..=count {
        put_long(&folder.0.join(format!("tex/{at}.tga")), TEXTURE_BYTES);
    }
    // The first piece stays under the limit; the second pushes the item past it.
    put(
        &folder.0.join("helmet.rend"),
        rend_with_textures(ID, 0..count - 1).as_bytes(),
    );
    put(
        &folder.0.join("visor.rend"),
        rend_with_textures(ID, count - 1..count + 1).as_bytes(),
    );
    let visor = HAT.replace("helmet.rend", "visor.rend");
    write_pieces(&folder.0, &[HAT, &visor]);
    let skin = skin_in(&folder).expect("a skin");
    assert_eq!(places(&skin), [0]);
    let over = format!(
        "piece 2: with it the skin's files are over {} MB together; left out",
        ITEM_BYTES >> 20
    );
    assert_eq!(skin.notes, [over]);
}

#[test]
fn every_place_up_to_the_limit_gets_its_own_uuid() {
    let folder = Folder::new("places");
    write_skin(&folder.0, ID);
    write_pieces(&folder.0, &vec![HAT; PIECES]);
    let skin = skin_in(&folder).expect("a skin");
    let mut uuids: Vec<[u8; 16]> = skin.pieces.iter().map(|piece| piece.uuid).collect();
    uuids.sort_unstable();
    uuids.dedup();
    assert_eq!(uuids.len(), PIECES);
}

#[test]
fn the_stamp_changes_with_any_file_the_skin_uses_and_no_other() {
    let folder = Folder::new("stamped");
    write_skin(&folder.0, ID);
    let first = skin_in(&folder).expect("a skin").stamp;
    assert_eq!(skin_in(&folder).expect("a skin").stamp, first);
    put(&folder.0.join("Cache/helmet.mco"), b"compiled");
    assert_eq!(
        skin_in(&folder).expect("a skin").stamp,
        first,
        "the game's cache"
    );
    let mut last = first;
    for used in [
        "helmet.dae",
        "tex/dif.tga",
        "icons/helmet.png",
        "helmet.rend",
        "retrofit_skin.json",
        "description.json",
    ] {
        let path = folder.0.join(used);
        let bytes = fs::read(&path).expect("the file");
        put(&path, &[bytes.as_slice(), b" "].concat());
        let now = skin_in(&folder).expect("a skin").stamp;
        assert_ne!(now, last, "{used}");
        last = now;
    }
}
