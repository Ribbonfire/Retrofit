//! Fuzz tests for hostile input: thousands of mutated skin files and rends must parse without panicking, and every
//! accepted result must stay within the limits. A seeded xorshift drives the mutations, so failures reproduce.

use crate::limits::PIECES;
use crate::{manifest, rend};

const ID: &str = "0a1b2c3d-4e5f-6789-abcd-ef0123456789";
const ROUNDS: usize = 4000;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        usize::try_from(self.next() % end as u64).expect("below a usize")
    }
}

// Replaces, inserts or drops a few bytes, mostly JSON punctuation.
fn mutated(rng: &mut Rng, seed: &[u8]) -> Vec<u8> {
    const PICKS: &[u8] = b"{}[]\",:\\/0123456789.-eE tfn\0\xff";
    let mut bytes = seed.to_vec();
    for _ in 0..1 + rng.below(6) {
        let at = rng.below(bytes.len() + 1);
        let byte = PICKS[rng.below(PICKS.len())];
        match (rng.below(3), at < bytes.len()) {
            (0, true) => bytes[at] = byte,
            (2, true) => {
                bytes.remove(at);
            }
            _ => bytes.insert(at, byte),
        }
    }
    bytes
}

#[test]
fn a_mutated_skin_file_never_panics_and_stays_in_bounds() {
    let seed = r#"{"version": 1, "pieces": [{"slot": "hat", "name": "Helmet", "names": {"German": "Helm"},
        "female": "a.rend", "male": "b.rend", "icon": "a.png", "template": "char_female_outfit_golf_hat.rend"},
        {"slot": "torso", "name": "Suit", "female": "s.rend", "icon": "s.png", "template": "char_female_body_jacket.rend"}]}"#;
    let mut rng = Rng(0x5eed_cafe_f00d_0001);
    let mut read = 0;
    for _ in 0..ROUNDS {
        let bytes = mutated(&mut rng, seed.as_bytes());
        if let Ok(manifest) = manifest::parse(&bytes) {
            read += 1;
            let places: Vec<u8> = manifest.pieces.iter().map(|piece| piece.place).collect();
            assert!(
                places.windows(2).all(|pair| pair[0] < pair[1]),
                "{places:?}"
            );
            assert!(places.iter().all(|&place| usize::from(place) < PIECES));
        }
    }
    // Make sure enough mutants parse that the checks above actually ran.
    assert!(read > ROUNDS / 20, "{read}");
}

#[test]
fn a_mutated_rend_never_panics_and_names_only_inside_files() {
    let seed = format!(
        r#"{{"lodList": [{{"mesh": "$CONTENT_{ID}/m.dae", "subMeshList": [{{"textureList": ["$CONTENT_{ID}/t.tga",
        "$SURVIVAL_DATA/x.tga"]}}]}}]}}"#
    );
    let mut rng = Rng(0x5eed_cafe_f00d_0002);
    let mut read = 0;
    for _ in 0..ROUNDS {
        let bytes = mutated(&mut rng, seed.as_bytes());
        if let Ok(files) = rend::own_files(&bytes, ID) {
            read += 1;
            for (path, _) in files {
                let inside = path.as_str();
                assert!(
                    !inside
                        .split('/')
                        .any(|part| part == ".." || part.is_empty()),
                    "{inside}"
                );
                assert!(!inside.contains('\\') && !inside.contains(':'), "{inside}");
            }
        }
    }
    // The rend rules reject most mutants by design; a hundred accepted ones are enough.
    assert!(read > ROUNDS / 40, "{read}");
}
