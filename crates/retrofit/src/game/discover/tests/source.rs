//! Checks that the repository holds no game code: no tracked file may contain eight consecutive bytes of any reference
//! function as the stored exe has it, raw or written as hex (`0x48, 0x8d, ...`, `48 8d ...` or `\x48\x8d...`).

use super::*;

const WINDOW: usize = 8;
// A window with fewer distinct bytes than this could be anyone's data and proves nothing.
const DISTINCT: usize = 4;

fn distinct(window: &[u8]) -> usize {
    let mut seen = [false; 256];
    window
        .iter()
        .filter(|&&byte| !std::mem::replace(&mut seen[usize::from(byte)], true))
        .count()
}

// Printable text is a caption the game builds in code (the Gameplay page moves tags such as
// "#{MENU_OPTIONS_GAMEPLAY_PHYSICS_SIMPLE8}" as immediates). Any text naming those tags holds the same bytes, so it
// proves nothing about code.
fn is_text(window: &[u8]) -> bool {
    window
        .iter()
        .all(|&byte| byte.is_ascii_graphic() || byte == b' ')
}

// Two little-endian i32s below 0x10000 are a pair of small numbers. The game's code holds such pairs as two immediates
// in a row (`mov dword [rbp + 0x218], 1` ends in 0x218 and 1), and any record of ids and counts holds them too, a
// JForm fixture among them.
fn is_two_small_numbers(window: &[u8]) -> bool {
    matches!(window, [_, _, 0, 0, _, _, 0, 0])
}

#[test]
fn a_pair_of_small_numbers_says_nothing_and_code_around_it_does() {
    assert!(is_two_small_numbers(&[0x18, 0x02, 0, 0, 0x01, 0, 0, 0]));
    // The same immediates with their instruction's opcode and ModRM.
    assert!(!is_two_small_numbers(&[
        0xc7, 0x85, 0x18, 0x02, 0, 0, 0x01, 0
    ]));
    assert!(!is_two_small_numbers(&[0x18, 0x02, 0, 0, 0x01, 0, 0, 0x01]));
}

fn game_code() -> HashSet<[u8; WINDOW]> {
    let mut windows = HashSet::new();
    for exe in stored() {
        let image = exe.image();
        for (function, found) in FUNCTIONS.iter().zip(routes::find_all(&image)) {
            let root = found
                .unwrap_or_else(|why| panic!("{} {}: {why:?}", exe.version, function.name))
                .root;
            for &(offset, len) in function.ranges {
                let bytes: Vec<u8> = image
                    .read_array(root + offset, len as usize)
                    .expect("its range");
                windows.extend(
                    bytes
                        .windows(WINDOW)
                        .filter(|window| {
                            distinct(window) >= DISTINCT
                                && !is_text(window)
                                && !is_two_small_numbers(window)
                        })
                        .map(|window| <[u8; WINDOW]>::try_from(window).expect("WINDOW bytes")),
                );
            }
        }
    }
    windows
}

// Every byte the text writes as a hex token, in order: `0xHH` or `0xH` (a `u8` suffix allowed), an escaped `\xHH`, or
// a bare two-digit `HH`.
fn written_bytes(text: &str) -> Vec<u8> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|word| {
            let word = word.strip_suffix("u8").unwrap_or(word);
            let digits = match word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")) {
                Some(digits) if (1..=2).contains(&digits.len()) => digits,
                Some(_) => return None,
                None => match word.strip_prefix('x') {
                    Some(digits) if digits.len() == 2 => digits,
                    _ if word.len() == 2 => word,
                    _ => return None,
                },
            };
            u8::from_str_radix(digits, 16).ok()
        })
        .collect()
}

#[test]
#[ignore = "needs the game's exes: RETROFIT_GAME_EXES=<folder>"]
fn the_repository_holds_none_of_the_games_code() {
    let code = game_code();
    let holds = |bytes: &[u8]| {
        bytes
            .windows(WINDOW)
            .any(|window| code.contains(<&[u8; WINDOW]>::try_from(window).expect("WINDOW bytes")))
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // New files too, so the check holds before they are committed.
    let listed = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .expect("git runs");
    assert!(listed.status.success(), "git ls-files");
    let files: Vec<&str> = std::str::from_utf8(&listed.stdout)
        .expect("UTF-8 paths")
        .split('\0')
        .filter(|path| !path.is_empty())
        .collect();
    assert!(!files.is_empty());
    let holding: Vec<&str> = files
        .iter()
        .copied()
        .filter(|path| {
            let bytes =
                std::fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
            holds(&bytes)
                || std::str::from_utf8(&bytes).is_ok_and(|text| holds(&written_bytes(text)))
        })
        .collect();
    assert!(holding.is_empty(), "game code in {holding:?}");
}

#[test]
fn hex_tokens_are_read_as_bytes_and_other_words_are_not() {
    assert_eq!(
        written_bytes("[0x48, 0x8d, 0xb7], 0x1a0 48 8d u8 abc 0x0112_c5f2 0xF"),
        [0x48, 0x8d, 0xb7, 0x48, 0x8d, 0x0f]
    );
    assert_eq!(
        written_bytes(r#"b"\x48\x8d" [0x48u8, 0xb7u8] x4 xyz"#),
        [0x48, 0x8d, 0x48, 0xb7]
    );
}
