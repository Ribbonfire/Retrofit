use super::*;
use crate::game::image::Image;

const CLOSED: Switch = Switch {
    open: false,
    ours: false,
};

#[test]
fn opening_the_editor_asks_for_the_games_picture_and_closing_it_gives_sm_rtxs_back() {
    let mut switch = CLOSED;
    assert_eq!(switch.frame(true, false), Some(true));
    assert_eq!(
        switch.frame(true, true),
        None,
        "nothing more while it stays open"
    );
    assert_eq!(switch.frame(false, true), Some(false));
    assert_eq!(switch, CLOSED);
}

#[test]
fn a_game_picture_the_player_chose_before_the_editor_is_left_as_it_is() {
    let mut switch = CLOSED;
    assert_eq!(switch.frame(true, true), None);
    assert_eq!(switch.frame(false, true), None);
}

#[test]
fn sm_rtxs_picture_the_player_took_back_with_f9_in_the_editor_stays() {
    let mut switch = CLOSED;
    assert_eq!(switch.frame(true, false), Some(true));
    assert_eq!(switch.frame(true, false), None);
    assert_eq!(switch.frame(false, false), None);
    assert_eq!(switch, CLOSED);
}

#[test]
fn the_games_picture_the_player_turned_on_again_with_f9_in_the_editor_stays_on_leaving() {
    let mut switch = CLOSED;
    assert_eq!(switch.frame(true, false), Some(true));
    assert_eq!(switch.frame(true, false), None);
    assert_eq!(switch.frame(true, true), None);
    assert_eq!(switch.frame(false, true), None);
    assert_eq!(switch, CLOSED);
}

#[test]
fn each_visit_to_the_editor_asks_again() {
    let mut switch = CLOSED;
    for _ in 0..3 {
        assert_eq!(switch.frame(true, false), Some(true));
        assert_eq!(switch.frame(false, true), Some(false));
    }
}

#[test]
fn a_frame_of_a_closed_editor_asks_nothing() {
    let mut switch = CLOSED;
    assert_eq!(switch.frame(false, true), None);
    assert_eq!(switch.frame(false, false), None);
}

// Beta 3's ShowOriginal at 0x31b780 (SM RTX's own table): `mov [rip+0x180ea38], cl; mov byte [rip+0x180ea32], 0; ret`.
const BETA3_BODY: [u8; BODY_SIZE] = [
    0x88, 0x0d, 0x38, 0xea, 0x80, 0x01, 0xc6, 0x05, 0x32, 0xea, 0x80, 0x01, 0x00, 0xc3,
];

#[test]
fn beta_3s_function_gives_its_two_flags_one_byte_apart() {
    assert_eq!(
        flag_rvas(0x0031_b780, &BETA3_BODY),
        Some((0x01b2_a1be, 0x01b2_a1bf))
    );
}

#[test]
fn any_other_body_is_refused() {
    for at in [0, 1, 6, 7, 12, 13] {
        let mut body = BETA3_BODY;
        body[at] ^= 0x01;
        assert_eq!(flag_rvas(0x0031_b780, &body), None, "byte {at}");
    }
}

#[test]
fn a_flag_before_the_image_is_refused() {
    let mut body = BETA3_BODY;
    body[2..6].copy_from_slice(&(-0x0040_0000i32).to_le_bytes());
    assert_eq!(flag_rvas(0x0031_b780, &body), None);
}

#[test]
fn a_process_without_sm_rtx_has_it_absent() {
    let exe = std::env::current_exe().expect("the test binary's path");
    assert!(matches!(install(&exe), Ok(Outcome::Absent)));
}

/// The `dxgi.dll` of a known build, with its `SM-RTX` folder next to it; the test using it is ignored by default.
const DLL_VARIABLE: &str = "RETROFIT_SMRTX_DLL";

#[test]
#[ignore = "needs SM RTX's dxgi.dll and its symbol table: RETROFIT_SMRTX_DLL=<Release/dxgi.dll>"]
fn the_installed_builds_table_names_a_show_original_of_the_known_shape() {
    let dll = PathBuf::from(
        std::env::var_os(DLL_VARIABLE).expect("RETROFIT_SMRTX_DLL names SM RTX's dxgi.dll"),
    );
    let mapped = crate::game::stored_exe::map(&std::fs::read(&dll).expect("the dll reads"))
        .expect("the dll maps");
    let image = Image::over(&mapped);
    let table = std::fs::read(smrtx::symbols_file(dll.parent().expect("a folder")))
        .expect("the table reads");
    let rva = smrtx::function_rva(&table, image.codeview().expect("a signature"), NAME)
        .expect("the table names it once");
    let body = image.read_at::<[u8; BODY_SIZE]>(rva).expect("its bytes");
    let (requested, until_traced) = flag_rvas(rva, &body).expect("the known shape");
    assert!(image.within(rva, BODY_SIZE, Section::is_executable));
    assert!(
        image.within(requested, 1, Section::is_writable)
            && image.within(until_traced, 1, Section::is_writable)
    );
}
