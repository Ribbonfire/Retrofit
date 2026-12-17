use super::*;

const HAT: &str = r#"{"slot": "hat", "name": "Space helmet", "female": "helmet.rend", "icon": "icons/helmet.png",
    "template": "char_female_outfit_golf_hat.rend"}"#;

fn file_with(pieces: &[&str]) -> String {
    format!(r#"{{"version": 1, "pieces": [{}]}}"#, pieces.join(","))
}

struct Parsed {
    pieces: Vec<PieceFile>,
    notes: Vec<String>,
}

fn parsed(text: &str) -> Parsed {
    let manifest = parse(text.as_bytes()).expect("a skin file");
    Parsed {
        pieces: manifest.pieces,
        notes: manifest.notes.finish(),
    }
}

#[test]
fn a_piece_is_read_with_every_field() {
    let manifest = parsed(&file_with(&[r#"{"slot": "torso", "name": "Space suit",
        "names": {"German": "Raumanzug", "Russian": "Скафандр"},
        "female": "suit.rend", "male": "$CONTENT_DATA/suit_male.rend", "icon": "icons/suit.PNG",
        "template": "char_female_body_jacket.rend"}"#]));
    assert_eq!(manifest.notes, Vec::<String>::new());
    let piece = &manifest.pieces[0];
    assert_eq!(piece.place, 0);
    assert_eq!(piece.slot, Slot::Torso);
    assert_eq!(piece.name, "Space suit");
    assert_eq!(
        piece.names,
        [
            ("German".to_owned(), "Raumanzug".to_owned()),
            ("Russian".to_owned(), "Скафандр".to_owned())
        ]
    );
    assert_eq!(piece.female.as_str(), "suit.rend");
    assert_eq!(
        piece.male.as_ref().map(ModPath::as_str),
        Some("suit_male.rend")
    );
    assert_eq!(piece.icon.as_str(), "icons/suit.PNG");
    assert_eq!(piece.template, "char_female_body_jacket.rend");
}

#[test]
fn a_broken_piece_is_left_out_and_the_others_keep_their_places() {
    let broken = r#"{"slot": "face", "name": "A face", "female": "f.rend", "icon": "f.png",
        "template": "char_female_head_01.rend"}"#;
    let manifest = parsed(&file_with(&[broken, HAT, HAT]));
    let places: Vec<u8> = manifest.pieces.iter().map(|piece| piece.place).collect();
    assert_eq!(places, [1, 2]);
    assert_eq!(manifest.notes.len(), 1);
    assert!(
        manifest.notes[0].starts_with("piece 1: \"slot\" is none of hair, facial_hair"),
        "{:?}",
        manifest.notes
    );
    assert!(manifest.notes[0].ends_with("; left out"));
}

#[test]
fn an_unknown_field_is_named_and_passed_over() {
    let manifest = parsed(&format!(
        r#"{{"version": 1, "author": "me", "pieces": [{}]}}"#,
        HAT.replace("\"slot\"", "\"glow\": true, \"slot\"")
    ));
    assert_eq!(manifest.pieces.len(), 1);
    assert_eq!(
        manifest.notes,
        [
            "\"author\": unknown, passed over",
            "piece 1: \"glow\": unknown, passed over"
        ]
    );
    let odd = parsed(&file_with(&[
        &HAT.replace("\"slot\"", "\"a b\": 1, \"slot\"")
    ]));
    assert_eq!(odd.notes, ["piece 1: a field: unknown, passed over"]);
}

#[test]
fn every_required_field_is_asked_for() {
    for (field, why) in [
        ("slot", "it has no \"slot\""),
        ("name", "it has no \"name\""),
        ("female", "it has no \"female\" rend"),
        ("icon", "it has no \"icon\""),
        ("template", "it has no \"template\""),
    ] {
        let fields: Vec<&str> = [
            r#""slot": "hat""#,
            r#""name": "Helmet""#,
            r#""female": "h.rend""#,
            r#""icon": "h.png""#,
            r#""template": "char_female_outfit_golf_hat.rend""#,
        ]
        .into_iter()
        .filter(|pair| !pair.starts_with(&format!("\"{field}\"")))
        .collect();
        let manifest = parsed(&file_with(&[&format!("{{{}}}", fields.join(","))]));
        assert!(manifest.pieces.is_empty(), "{field}");
        assert_eq!(manifest.notes, [format!("piece 1: {why}; left out")]);
    }
}

#[test]
fn a_field_of_the_wrong_kind_or_shape_is_refused() {
    for (replace, with, why) in [
        (
            "\"Space helmet\"",
            "\"\"",
            "\"name\" is not 1 to 40 characters",
        ),
        (
            "\"Space helmet\"",
            "\" helmet\"",
            "\"name\" has a control character or spaces at an end",
        ),
        (
            "\"Space helmet\"",
            "\"a\\nb\"",
            "\"name\" has a control character or spaces at an end",
        ),
        ("\"Space helmet\"", "7", "\"name\" is a number"),
        (
            "\"helmet.rend\"",
            "\"helmet.dae\"",
            "\"female\" is no .rend file",
        ),
        (
            "\"helmet.rend\"",
            "\"$CONTENT_0a1b2c3d-4e5f-6789-abcd-ef0123456789/helmet.rend\"",
            "\"female\" is written with a folder variable; write a path inside this skin's folder",
        ),
        (
            "\"helmet.rend\"",
            "\"../helmet.rend\"",
            "\"female\" a path inside the mod's folder was expected",
        ),
        (
            "\"icons/helmet.png\"",
            "\"icons/helmet.tga\"",
            "\"icon\" is no .png file",
        ),
        (
            "\"char_female_outfit_golf_hat.rend\"",
            "\"outfit_golf_hat.rend\"",
            "\"template\" is not the file name of a vanilla item's female rend",
        ),
        (
            "\"char_female_outfit_golf_hat.rend\"",
            "\"char_female_../x.rend\"",
            "\"template\" is not the file name of a vanilla item's female rend",
        ),
        (
            "\"char_female_outfit_golf_hat.rend\"",
            "\"char_female_outfit_golf_hat.dae\"",
            "\"template\" is not the file name of a vanilla item's female rend",
        ),
    ] {
        let manifest = parsed(&file_with(&[&HAT.replace(replace, with)]));
        assert!(manifest.pieces.is_empty(), "{with}");
        assert!(
            manifest.notes[0].starts_with(&format!("piece 1: {why}")),
            "{with}: {:?}",
            manifest.notes
        );
    }
    let long = format!("\"{}\"", "a".repeat(NAME_CHARS));
    assert_eq!(
        parsed(&file_with(&[&HAT.replace("\"Space helmet\"", &long)]))
            .pieces
            .len(),
        1
    );
    for (template, why) in [
        (
            "char_shared_outfit_default_backpack.rend",
            "a backpack's shared rend",
        ),
        (
            "char_male_facialhair_01.rend",
            "facial hair gives a female character the male rend",
        ),
    ] {
        let piece = HAT.replace("char_female_outfit_golf_hat.rend", template);
        assert_eq!(
            parsed(&file_with(&[&piece])).pieces[0].template,
            template,
            "{why}"
        );
    }
    let longer = format!("\"{}\"", "a".repeat(NAME_CHARS + 1));
    assert!(
        parsed(&file_with(&[&HAT.replace("\"Space helmet\"", &longer)]))
            .pieces
            .is_empty()
    );
}

#[test]
fn languages_are_named_by_folder_and_bounded() {
    let names = |object: &str| {
        let manifest =
            parsed(&file_with(&[&HAT.replace(
                "\"slot\"",
                &format!("\"names\": {object}, \"slot\""),
            )]));
        manifest.notes
    };
    assert_eq!(names(r#"{"German": "Raumhelm"}"#), Vec::<String>::new());
    assert!(names(r#"{"de-DE": "Raumhelm"}"#)[0].contains("not a game language folder's name"));
    assert!(
        names(r#"{"German": ""}"#)[0].contains("\"names\" in German is not 1 to 40 characters")
    );
    assert!(names(r#"["German"]"#)[0].contains("\"names\" is a list"));
    let keys = |count: usize| {
        let pairs: Vec<String> = (0..count)
            .map(|at| {
                let letter =
                    |index: usize| char::from(b'a' + u8::try_from(index % 26).expect("a letter"));
                format!("\"L{}{}\": \"x\"", letter(at / 26), letter(at))
            })
            .collect();
        format!("{{{}}}", pairs.join(","))
    };
    assert_eq!(names(&keys(LANGUAGES)), Vec::<String>::new());
    assert_eq!(
        names(&keys(LANGUAGES + 1)),
        [format!(
            "piece 1: \"names\" gives over {LANGUAGES} languages; left out"
        )]
    );
}

#[test]
fn the_file_itself_must_hold_a_version_and_pieces() {
    for (text, why) in [
        ("[]", "its value is not an object"),
        (r#"{"pieces": []}"#, "it has no \"version\": 1"),
        (
            r#"{"version": 2, "pieces": []}"#,
            "it is of version 2; this Retrofit reads 1",
        ),
        (r#"{"version": 1}"#, "it has no \"pieces\""),
        (
            r#"{"version": 1, "pieces": []}"#,
            "its \"pieces\" list is empty",
        ),
        (r#"{"version": "1", "pieces": []}"#, "\"version\" is a text"),
        (r#"{"version": 1, "pieces": {}}"#, "\"pieces\" is an object"),
    ] {
        assert_eq!(parse(text.as_bytes()), Err(why.to_owned()), "{text}");
    }
    let too_many = file_with(&vec![HAT; PIECES + 1]);
    assert_eq!(
        parse(too_many.as_bytes()),
        Err(format!("it lists over {PIECES} pieces"))
    );
    assert_eq!(parsed(&file_with(&vec![HAT; PIECES])).pieces.len(), PIECES);
    let big = vec![b' '; MANIFEST_BYTES as usize + 1];
    assert_eq!(
        parse(&big),
        Err(format!("it is over {} KB", MANIFEST_BYTES >> 10))
    );
    assert!(
        parse(b"{\"version\": 1, \"pieces\": [}")
            .expect_err("broken JSON")
            .starts_with("line 1, column")
    );
}
