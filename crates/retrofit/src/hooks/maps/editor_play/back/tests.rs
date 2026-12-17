use std::cell::Cell;
use std::ptr;

use super::*;
use crate::hooks::maps::editor_play::test_editor::FakeEditor;

const PATH: &str = "$CONTENT_abc/hills.world";
const WORLD: [i32; 4] = [-8, 8, -4, 4];

thread_local! {
    static SHOWN: Cell<Option<(usize, u8)>> = const { Cell::new(None) };
}

unsafe extern "C-unwind" fn show_browser(browser: *mut u8, shown: u8) {
    SHOWN.set(Some((browser as usize, shown)));
}

fn calls(editor: &FakeEditor) -> Calls {
    Calls {
        editor: editor.cell as usize,
        show_browser,
    }
}

#[test]
fn the_world_is_open_again_once_the_editor_has_its_path_and_its_bounds() {
    let editor = FakeEditor::with(c"$CONTENT_abc/hills.world");
    let calls = calls(&editor);
    // SAFETY: the stand-in editor, never freed.
    let Back::World(back) = (unsafe { capture_world(editor.editor, PATH.to_owned()) }) else {
        unreachable!("a world's way back");
    };
    let back = WorldBack {
        bounds: WORLD,
        ..back
    };
    // SAFETY: as above.
    let reopened = |back: &WorldBack| unsafe { calls.reopened(back) };
    assert!(!reopened(&back), "the path is there before the world is");
    editor.put(BOUNDS, WORLD);
    assert!(reopened(&back));
    let other = WorldBack {
        path: "$CONTENT_abc/lakes.world".to_owned(),
        ..back.clone()
    };
    assert!(!reopened(&other));
    editor.put(CORE, ptr::null_mut::<u8>());
    assert!(!reopened(&back), "no core yet");
    // SAFETY: the stand-in exe's pointer.
    unsafe { *editor.cell = ptr::null_mut() };
    assert!(!reopened(&back), "no editor yet");
}

#[test]
fn the_camera_goes_back_where_the_click_found_it_and_the_browser_is_hidden() {
    let editor = FakeEditor::with(c"$CONTENT_abc/hills.world");
    let calls = calls(&editor);
    let camera: [f32; CAMERA_FLOATS] = std::array::from_fn(|index| index as f32 + 0.5);
    editor.put(CAMERA, camera);
    editor.put(BOUNDS, WORLD);
    // SAFETY: the stand-in editor, never freed.
    let back = unsafe { capture_world(editor.editor, PATH.to_owned()) };
    let back = back.world().expect("a world's way back");
    assert_eq!((back.bounds, back.camera), (WORLD, camera));

    editor.put(CAMERA, [0.0f32; CAMERA_FLOATS]);
    // SAFETY: as above.
    unsafe { calls.put_back(back) };
    assert_eq!(editor.get::<[f32; CAMERA_FLOATS]>(CAMERA), camera);
    assert_eq!(SHOWN.take(), None, "no browser to hide");
    editor.put(BROWSER, 0x1230usize);
    // SAFETY: as above; the browser goes only to the stand-in call.
    unsafe { calls.put_back(back) };
    assert_eq!(SHOWN.take(), Some((0x1230, 0)));
}
