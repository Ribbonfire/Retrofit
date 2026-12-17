//! A fake button maker and MyGUI for the size windows' tests, recording what the code under test asks of them. The
//! record is process-wide, so a test that uses it holds `serial()` throughout.

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::Row;
use crate::game::build::{
    ROW_LEFT, TEXTBOX_SET_FONT_SLOT, TEXTBOX_SET_TEXT_ALIGN_SLOT, WIDGET_SET_VISIBLE_SLOT, rows,
};
use crate::hooks::msvc::MsvcString;
use crate::hooks::mygui::{AlignFn, FlagFn, MyGuiCalls, TextFn};

pub const TEXT_VTABLE: usize = 0x7e47;
pub const WIDGET_VTABLE: usize = 0x3d6e;
pub const CLIENT: usize = 0xc11e;
/// The fake maker returns this plus the row as the button for a row.
pub const BUTTON: usize = 0xb000;

/// A widget the fake MyGUI makes: its vtable first, as MyGUI's are, then the UString head its getCaption returns.
#[repr(C)]
struct FakeWidget {
    vtable: usize,
    text: [u8; 32],
}

#[derive(Debug, Default)]
pub struct Seen {
    /// The maker's label, size and the row it laid the button in.
    pub buttons: Vec<(String, i32, i32)>,
    /// createWidgetT's type, skin, parent and coordinates.
    pub made: Vec<(String, String, usize, [i32; 4])>,
    /// Each caption written: the widget and the text.
    pub captions: Vec<(usize, String)>,
    /// The grow's place and value: the vector's end and the button.
    pub grown: Vec<(usize, usize)>,
    pub hidden: Vec<usize>,
    /// The window's widgets shown again through their own setVisible.
    pub shown: Vec<usize>,
    /// Each colour set on a TextBox's text.
    pub colours: Vec<(usize, [f32; 4])>,
    /// Each fill's colour, and each EditBox's font and alignment set through its vtable.
    pub fills: Vec<(usize, [f32; 4])>,
    pub fonts: Vec<(usize, String)>,
    pub aligns: Vec<(usize, u32)>,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
static SERIAL: Mutex<()> = Mutex::new(());

/// When set, the window has no client, or the second EditBox of a row comes out as some other widget.
pub static NO_CLIENT: AtomicBool = AtomicBool::new(false);
pub static WRONG_HEIGHT: AtomicBool = AtomicBool::new(false);

/// The fake EditBox's vtable: TextBox's font and alignment slots hold the fakes that record them.
static EDIT_SLOTS: OnceLock<Box<[usize; 32]>> = OnceLock::new();
/// The window's own widgets: a vtable whose setVisible slot records the show.
static WINDOW_SLOTS: OnceLock<Box<[usize; 8]>> = OnceLock::new();

/// Holds the fakes for one test, with an empty record.
pub fn serial() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    *SEEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Seen::default());
    NO_CLIENT.store(false, Ordering::Relaxed);
    WRONG_HEIGHT.store(false, Ordering::Relaxed);
    guard
}

pub fn seen() -> MappedSeen {
    MappedSeen(SEEN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The record, while its lock is held.
pub struct MappedSeen(MutexGuard<'static, Option<Seen>>);

impl std::ops::Deref for MappedSeen {
    type Target = Seen;
    fn deref(&self) -> &Seen {
        self.0.as_ref().expect("a test holds serial()")
    }
}

impl std::ops::DerefMut for MappedSeen {
    fn deref_mut(&mut self) -> &mut Seen {
        self.0.as_mut().expect("a test holds serial()")
    }
}

/// The row's calls, all fakes.
pub fn row() -> Row {
    Row {
        make_button: fake_make_button,
        grow_buttons: fake_grow,
        client: fake_client,
        caption: fake_caption,
        edit_box_vtable: edit_vtable(),
        widget_vtable: WIDGET_VTABLE,
        set_colour: fake_fill,
        mygui: MyGuiCalls {
            find: fake_find,
            create: fake_create,
            need_key_focus: fake_flag,
            need_mouse_focus: fake_flag,
            caption: fake_text,
            textbox_vtable: TEXT_VTABLE,
            set_visible: fake_set_visible,
            set_font: fake_text,
            set_text_align: fake_align,
            set_colour: fake_colour,
            set_shadow_colour: fake_colour,
            set_shadow: fake_flag,
        },
    }
}

/// A window as its constructor holds it: `widgets` MyGUI widgets, then the vector of buttons with `room` free slots.
pub struct Window {
    pub bytes: Vec<usize>,
    _slots: Box<[usize; 16]>,
}

pub fn window(widgets: usize, made: usize, room: usize) -> Window {
    let mut slots = Box::new([0usize; 16]);
    let begin = slots.as_mut_ptr();
    // SAFETY: inside `slots`.
    let (end, cap) = unsafe { (begin.add(made), begin.add(made + room)) };
    let mut bytes: Vec<usize> = (0..widgets).map(|_| window_widget()).collect();
    bytes.extend([begin as usize, end as usize, cap as usize]);
    Window {
        bytes,
        _slots: slots,
    }
}

impl Window {
    /// The vector's end.
    pub fn end(&self) -> usize {
        self.bytes[self.bytes.len() - 2]
    }

    /// Makes the maker's call after `before` buttons, through `detour`. Returns what it returned and the row count
    /// after the call.
    pub fn call(
        &mut self,
        detour: super::MakeButtonFn,
        before: i32,
        label: &CStr,
        size: i32,
    ) -> (*mut c_void, i32) {
        let mut count = before;
        let mut rows = [&raw mut count as usize, self.bytes.as_mut_ptr() as usize];
        // SAFETY: the detour with the test's fakes installed, and rows as the maker takes them.
        let last = unsafe { detour(rows.as_mut_ptr().cast(), label.as_ptr(), size) };
        (last, count)
    }
}

pub fn set_text(edit_box: usize, text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    assert!(units.len() < 8, "inline only");
    let widget = edit_box as *mut FakeWidget;
    let mut head = [0u8; 32];
    for (at, unit) in units.iter().enumerate() {
        head[at * 2..at * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
    head[16..24].copy_from_slice(&units.len().to_le_bytes());
    head[24..32].copy_from_slice(&7usize.to_le_bytes());
    // SAFETY: a FakeWidget of the fake create's, not read meanwhile.
    unsafe { (*widget).text = head };
}

/// Gives `edit_box` a text longer than the row reads.
pub fn set_unreadable(edit_box: usize) {
    set_text(edit_box, "");
    let widget = edit_box as *mut FakeWidget;
    // SAFETY: a FakeWidget of the fake create's, not read meanwhile.
    let mut head = unsafe { (*widget).text };
    head[16..24].copy_from_slice(&9usize.to_le_bytes());
    // SAFETY: as above.
    unsafe { (*widget).text = head };
}

fn edit_vtable() -> usize {
    EDIT_SLOTS
        .get_or_init(|| {
            let mut slots = Box::new([0usize; 32]);
            let set_font: TextFn = fake_edit_font;
            let set_text_align: AlignFn = fake_edit_align;
            slots[TEXTBOX_SET_FONT_SLOT as usize] = set_font as usize;
            slots[TEXTBOX_SET_TEXT_ALIGN_SLOT as usize] = set_text_align as usize;
            slots
        })
        .as_ptr() as usize
}

fn window_widget() -> usize {
    let vtable = WINDOW_SLOTS
        .get_or_init(|| {
            let mut slots = Box::new([0usize; 8]);
            let show: FlagFn = fake_window_visible;
            slots[WIDGET_SET_VISIBLE_SLOT as usize] = show as usize;
            slots
        })
        .as_ptr() as usize;
    Box::into_raw(Box::new(vtable)) as usize
}

fn text_of(string: *const MsvcString) -> String {
    // SAFETY: a string the code under test made with `over`, alive through the call.
    String::from_utf8_lossy(unsafe { (*string).bytes() }).into_owned()
}

unsafe extern "C-unwind" fn fake_edit_font(widget: *mut c_void, font: *const MsvcString) {
    seen().fonts.push((widget as usize, text_of(font)));
}

unsafe extern "C-unwind" fn fake_edit_align(widget: *mut c_void, align: u32) {
    seen().aligns.push((widget as usize, align));
}

unsafe extern "C-unwind" fn fake_fill(widget: *mut c_void, colour: *const [f32; 4]) {
    // SAFETY: the colour the code under test passes by pointer.
    seen()
        .fills
        .push((widget as usize, unsafe { colour.read() }));
}

unsafe extern "C-unwind" fn fake_make_button(
    rows: *mut u8,
    label: *const c_char,
    size: i32,
) -> *mut c_void {
    // SAFETY: the test's rows: the count's pointer first.
    let row = unsafe {
        let count = rows.add(rows::COUNT).cast::<*mut i32>().read();
        let row = count.read();
        count.write(row + 1);
        row
    };
    // SAFETY: a NUL-terminated label.
    let label = unsafe { CStr::from_ptr(label) }
        .to_string_lossy()
        .into_owned();
    seen().buttons.push((label, size, row));
    (BUTTON + row as usize) as *mut c_void
}

unsafe extern "C-unwind" fn fake_grow(
    buttons: *mut u8,
    at: *mut usize,
    value: *const usize,
) -> *mut usize {
    // SAFETY: the value the code under test passes by pointer.
    seen().grown.push((at as usize, unsafe { value.read() }));
    // SAFETY: the test's vector, whose room the fake makes by moving its end into a second array.
    unsafe {
        let spare = Box::leak(Box::new([0usize; 4])).as_mut_ptr();
        spare.write(value.read());
        buttons.add(8).cast::<*mut usize>().write(spare.add(1));
        buttons.add(16).cast::<*mut usize>().write(spare.add(4));
        spare
    }
}

unsafe extern "C-unwind" fn fake_client(_widget: *mut c_void) -> *mut c_void {
    if NO_CLIENT.load(Ordering::Relaxed) {
        std::ptr::null_mut()
    } else {
        CLIENT as *mut c_void
    }
}

unsafe extern "C-unwind" fn fake_caption(edit_box: *mut c_void) -> *const u8 {
    // SAFETY: a FakeWidget of the fake create's.
    unsafe { (*edit_box.cast::<FakeWidget>()).text.as_ptr() }
}

unsafe extern "C-unwind" fn fake_create(
    parent: *mut c_void,
    kind: *const MsvcString,
    skin: *const MsvcString,
    coord: *const [i32; 4],
    _align: u32,
    _name: *const MsvcString,
) -> *mut c_void {
    let kind = text_of(kind);
    // SAFETY: the caller's coordinates.
    let coord = unsafe { coord.read() };
    let vtable = match kind.as_str() {
        "EditBox" if !(WRONG_HEIGHT.load(Ordering::Relaxed) && coord[0] > ROW_LEFT) => {
            edit_vtable()
        }
        "Widget" => WIDGET_VTABLE,
        _ => TEXT_VTABLE,
    };
    seen()
        .made
        .push((kind, text_of(skin), parent as usize, coord));
    Box::into_raw(Box::new(FakeWidget {
        vtable,
        text: [0; 32],
    }))
    .cast()
}

unsafe extern "C-unwind" fn fake_text(widget: *mut c_void, text: *const MsvcString) {
    let text = text_of(text);
    // SAFETY: a FakeWidget of the fake create's.
    if unsafe { (*widget.cast::<FakeWidget>()).vtable } == edit_vtable() {
        // getCaption later returns the caption set here, as in MyGUI.
        set_text(widget as usize, &text);
    }
    seen().captions.push((widget as usize, text));
}

unsafe extern "C-unwind" fn fake_find(
    _widget: *mut c_void,
    _name: *const MsvcString,
) -> *mut c_void {
    std::ptr::null_mut()
}

unsafe extern "C-unwind" fn fake_flag(_widget: *mut c_void, _on: bool) {}

unsafe extern "C-unwind" fn fake_set_visible(widget: *mut c_void, on: bool) {
    if !on {
        seen().hidden.push(widget as usize);
    }
}

unsafe extern "C-unwind" fn fake_align(_widget: *mut c_void, _align: u32) {}

unsafe extern "C-unwind" fn fake_colour(widget: *mut c_void, colour: *const [f32; 4]) {
    // SAFETY: the colour the code under test passes by pointer.
    seen()
        .colours
        .push((widget as usize, unsafe { colour.read() }));
}

unsafe extern "C-unwind" fn fake_window_visible(widget: *mut c_void, on: bool) {
    assert!(
        on,
        "only Retrofit's show goes through the window's own slot"
    );
    seen().shown.push(widget as usize);
}
