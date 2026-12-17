//! Creates the page's controls from its layout.
//!
//! Text goes into self-painting statics, commands into owner-drawn buttons that still follow the dialog manager's
//! default-button rules, long text into a read-only edit, and the running action into an owner-drawn list and a
//! self-painting progress bar. Because these are real controls carrying their text, screen readers read out
//! everything on the page.

use std::io;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETMARGINS, ODT_BUTTON, ODT_LISTBOX, PBM_GETPOS, PBM_GETRANGE, PBM_SETPOS,
    PBM_SETRANGE32, PBRANGE, PBS_SMOOTH, PROGRESS_CLASSW, SetWindowTheme, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_SETSTYLE, BS_DEFPUSHBUTTON, BS_NOTIFY, BS_OWNERDRAW, BS_TYPEMASK, CreateWindowExW,
    DLGC_DEFPUSHBUTTON, DLGC_UNDEFPUSHBUTTON, DefWindowProcW, DestroyWindow, EC_LEFTMARGIN,
    EC_RIGHTMARGIN, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GW_CHILD, GW_HWNDNEXT,
    GWLP_USERDATA, GetClientRect, GetDlgItem, GetParent, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, IDC_HAND, LB_ADDSTRING, LB_GETTEXT, LB_GETTEXTLEN,
    LB_SETITEMDATA, LB_SETITEMHEIGHT, LB_SETTOPINDEX, LBS_HASSTRINGS, LBS_NOINTEGRALHEIGHT,
    LBS_NOSEL, LBS_OWNERDRAWFIXED, LoadCursorW, SendMessageW, SetCursor, SetWindowLongPtrW,
    SetWindowTextW, WM_ERASEBKGND, WM_GETDLGCODE, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SETFONT,
    WM_SETTEXT, WM_UPDATEUISTATE, WS_CHILD, WS_EX_NOPARENTNOTIFY, WS_TABSTOP, WS_VISIBLE,
    WS_VSCROLL,
};
use windows_sys::core::{PCWSTR, w};

use super::dialog;
use super::layout::{Element, Key, Kind, Layout, Mark};
use super::paint::{self, Look};
use super::theme::{Font, Theme};
use crate::pages::{Tone, Working};
use crate::shell::wide;

// Shows '&' literally instead of as a mnemonic, which matters for paths.
const SS_NOPREFIX: u32 = 0x80;
// A control's GWLP_USERDATA holds the code of its kind. Buttons also keep two flags there: whether they are currently
// the default button and whether the pointer is over them.
const DEFAULT: isize = 0x100;
const HOVER: isize = 0x200;
const FLAGS: isize = DEFAULT | HOVER;

pub fn create(dialog: HWND, layout: &Layout, theme: &Theme) -> io::Result<()> {
    for element in &layout.elements {
        let control = match element.kind {
            Kind::Details { scroll } => edit(dialog, element, scroll, theme),
            Kind::Progress { done, total } => progress(dialog, element, done, total),
            Kind::Steps { item } => steps(dialog, element, item, theme),
            Kind::Button { .. } | Kind::Link | Kind::Toggle => {
                let style = (BS_OWNERDRAW | BS_NOTIFY) as u32 | WS_TABSTOP;
                let button = child(
                    dialog,
                    w!("BUTTON"),
                    &doubled(&element.text),
                    style,
                    element,
                )?;
                // SAFETY: the control was just created on this thread.
                unsafe { SetWindowSubclass(button, Some(button_proc), 0, 0) };
                Ok(button)
            }
            _ => {
                let text = child(
                    dialog,
                    w!("STATIC"),
                    &doubled(&element.text),
                    SS_NOPREFIX,
                    element,
                )?;
                // SAFETY: the control was just created on this thread.
                unsafe { SetWindowSubclass(text, Some(static_proc), 0, 0) };
                Ok(text)
            }
        }?;
        // SAFETY: the control was just created, and none of these system classes uses GWLP_USERDATA.
        unsafe { SetWindowLongPtrW(control, GWLP_USERDATA, code(element.kind)) };
    }
    Ok(())
}

/// Destroys every control on the dialog.
pub fn clear(dialog: HWND) {
    // SAFETY: walks the dialog's own children, reading the next sibling before destroying the current one.
    unsafe {
        let mut control = GetWindow(dialog, GW_CHILD);
        while !control.is_null() {
            let next = GetWindow(control, GW_HWNDNEXT);
            DestroyWindow(control);
            control = next;
        }
    }
}

/// Sets a text control's text, doubling '&' as `create` does.
pub fn set_label(dialog: HWND, id: i32, text: &str) {
    // SAFETY: the handle is a control of this dialog or null, which SetWindowTextW rejects.
    unsafe { SetWindowTextW(GetDlgItem(dialog, id), wide(&doubled(text)).as_ptr()) };
}

pub fn set_progress(dialog: HWND, id: i32, done: usize, total: usize) {
    // SAFETY: the handle is the dialog's progress bar or null, which ignores messages.
    unsafe {
        let bar = GetDlgItem(dialog, id);
        SendMessageW(
            bar,
            PBM_SETRANGE32,
            0,
            isize::try_from(total.max(1)).unwrap_or(1),
        );
        SendMessageW(bar, PBM_SETPOS, done, 0);
        InvalidateRect(bar, std::ptr::null(), 0);
    }
}

/// Updates the marks in step list `id` from `working` and scrolls so the current step shows with the two before it.
pub fn set_steps(dialog: HWND, id: i32, working: &Working) {
    // SAFETY: the handle is the dialog's list or null, which ignores messages.
    unsafe {
        let list = GetDlgItem(dialog, id);
        for at in 0..working.steps.len() {
            SendMessageW(list, LB_SETITEMDATA, at, mark_code(Mark::of(working, at)));
        }
        SendMessageW(list, LB_SETTOPINDEX, working.done.saturating_sub(2), 0);
        InvalidateRect(list, std::ptr::null(), 0);
    }
}

/// Paints an owner-drawn button or step for WM_DRAWITEM.
pub fn draw(dialog: HWND, item: &DRAWITEMSTRUCT, theme: &Theme) {
    match item.CtlType {
        ODT_BUTTON => {
            // SAFETY: reads GWLP_USERDATA of one of this dialog's buttons, which `create` set.
            let data = unsafe { GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) };
            let Some(kind) = decode(data) else {
                return;
            };
            dialog::with_scene(dialog, |_, scene| {
                scene.copy_behind(item.hDC, item.hwndItem, dialog);
            });
            let look = Look {
                hover: data & HOVER != 0,
                default_now: data & DEFAULT != 0,
            };
            paint::button(item, kind, theme, &undoubled(item.hwndItem), look);
        }
        // An empty list sends WM_DRAWITEM with itemID -1.
        ODT_LISTBOX if item.itemID != u32::MAX => {
            let text = list_text(item.hwndItem, item.itemID as usize);
            paint::step(
                item.hDC,
                &item.rcItem,
                theme,
                &text,
                mark_of(item.itemData as isize),
            );
        }
        _ => {}
    }
}

fn child(
    dialog: HWND,
    class: PCWSTR,
    text: &str,
    style: u32,
    element: &Element,
) -> io::Result<HWND> {
    let rect = element.rect;
    let shown = if element.kind == Kind::Name {
        0
    } else {
        WS_VISIBLE
    };
    // SAFETY: a child of this thread's dialog; the class is a terminated constant and the text outlives the call.
    let control = unsafe {
        CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            class,
            wide(text).as_ptr(),
            WS_CHILD | shown | style,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            dialog,
            element.id as usize as _,
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    };
    if control.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(control)
    }
}

fn edit(dialog: HWND, element: &Element, scroll: bool, theme: &Theme) -> io::Result<HWND> {
    let mut style = (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32 | WS_TABSTOP;
    if scroll {
        style |= WS_VSCROLL;
    }
    let edit = child(dialog, w!("EDIT"), &element.text, style, element)?;
    let margin = theme.scale(8) as isize;
    let font = theme.face(Font::Note, &element.text).font;
    // SAFETY: the edit was just created, and the font outlives it because a theme is dropped after its controls.
    unsafe {
        SendMessageW(edit, WM_SETFONT, font as usize, 0);
        SendMessageW(
            edit,
            EM_SETMARGINS,
            (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
            margin | (margin << 16),
        );
        dark_scroll_bar(edit, theme);
    }
    Ok(edit)
}

fn steps(dialog: HWND, element: &Element, item: i32, theme: &Theme) -> io::Result<HWND> {
    let style = (LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOSEL | LBS_NOINTEGRALHEIGHT) as u32
        | WS_TABSTOP
        | WS_VSCROLL;
    let list = child(dialog, w!("LISTBOX"), "", style, element)?;
    // SAFETY: the list was just created, and each string outlives its call.
    unsafe {
        SendMessageW(list, LB_SETITEMHEIGHT, 0, item as isize);
        for step in element.text.split('\n').filter(|step| !step.is_empty()) {
            SendMessageW(list, LB_ADDSTRING, 0, wide(step).as_ptr() as isize);
        }
        dark_scroll_bar(list, theme);
    }
    Ok(list)
}

// Gives the control a dark scroll bar. The theme name is undocumented but widely used; where it is missing the bar
// stays light. In high contrast the system bar is kept.
// SAFETY (callers): `control` is a live control.
unsafe fn dark_scroll_bar(control: HWND, theme: &Theme) {
    if !theme.palette.high_contrast {
        // SAFETY: the control is live and the name is NUL-terminated.
        unsafe {
            SetWindowTheme(
                control,
                wide("DarkMode_Explorer").as_ptr(),
                std::ptr::null(),
            )
        };
    }
}

fn progress(dialog: HWND, element: &Element, done: usize, total: usize) -> io::Result<HWND> {
    let bar = child(dialog, PROGRESS_CLASSW, "", PBS_SMOOTH, element)?;
    let empty = wide("");
    // SAFETY: the bar was just created. Clearing its visual style stops the animation; `progress_proc` paints it.
    unsafe {
        SetWindowTheme(bar, empty.as_ptr(), empty.as_ptr());
        SetWindowSubclass(bar, Some(progress_proc), 0, 0);
    }
    set_progress(dialog, element.id, done, total);
    Ok(bar)
}

// oleacc strips '&' from a static's or button's accessible name as a mnemonic, even with SS_NOPREFIX. Doubling it
// makes it read as one '&'; the painters undo the doubling.
fn doubled(text: &str) -> String {
    text.replace('&', "&&")
}

fn undoubled(control: HWND) -> String {
    // SAFETY: reads a live control's text into a buffer one longer than its length.
    let text = unsafe {
        let length = usize::try_from(GetWindowTextLengthW(control)).unwrap_or(0);
        let mut text = vec![0u16; length + 1];
        let read = GetWindowTextW(
            control,
            text.as_mut_ptr(),
            i32::try_from(text.len()).unwrap_or(i32::MAX),
        );
        text.truncate(usize::try_from(read).unwrap_or(0));
        text
    };
    String::from_utf16_lossy(&text).replace("&&", "&")
}

fn list_text(list: HWND, at: usize) -> String {
    // SAFETY: reads a live list's item into a buffer one longer than its length.
    let text = unsafe {
        let length = usize::try_from(SendMessageW(list, LB_GETTEXTLEN, at, 0)).unwrap_or(0);
        let mut text = vec![0u16; length + 1];
        let read = SendMessageW(list, LB_GETTEXT, at, text.as_mut_ptr() as isize);
        text.truncate(usize::try_from(read).unwrap_or(0));
        text
    };
    String::from_utf16_lossy(&text)
}

const fn mark_code(mark: Mark) -> isize {
    match mark {
        Mark::Pending => 0,
        Mark::Now => 1,
        Mark::Done => 2,
    }
}

const fn mark_of(code: isize) -> Mark {
    match code {
        1 => Mark::Now,
        2 => Mark::Done,
        _ => Mark::Pending,
    }
}

fn code(kind: Kind) -> isize {
    match kind {
        Kind::Lead => 1,
        Kind::Section => 2,
        Kind::Label => 3,
        Kind::Value => 4,
        Kind::State(Tone::Good) => 5,
        Kind::State(Tone::Plain) => 6,
        Kind::State(Tone::Bad) => 7,
        Kind::Paragraph => 8,
        Kind::Notice => 9,
        Kind::Summary => 10,
        Kind::Now => 11,
        Kind::Count => 12,
        Kind::Credit => 13,
        Kind::Link => 14,
        Kind::Toggle => 15,
        Kind::Details { .. } => 16,
        Kind::Progress { .. } => 17,
        Kind::Steps { .. } => 18,
        Kind::Name => 19,
        Kind::Button {
            primary,
            shield,
            cap,
        } => {
            let cap = match cap {
                None => 0,
                Some(Key::Escape) => 1,
                Some(Key::Enter) => 2,
            };
            0x20 | isize::from(primary) | isize::from(shield) << 1 | cap << 2
        }
    }
}

// The kind of a control this module paints. The edit, list and progress bar paint themselves, so they decode to None.
fn decode(code: isize) -> Option<Kind> {
    let code = code & !FLAGS;
    Some(match code {
        1 => Kind::Lead,
        2 => Kind::Section,
        3 => Kind::Label,
        4 => Kind::Value,
        5 => Kind::State(Tone::Good),
        6 => Kind::State(Tone::Plain),
        7 => Kind::State(Tone::Bad),
        8 => Kind::Paragraph,
        9 => Kind::Notice,
        10 => Kind::Summary,
        11 => Kind::Now,
        12 => Kind::Count,
        13 => Kind::Credit,
        14 => Kind::Link,
        15 => Kind::Toggle,
        0x20..=0x2b => Kind::Button {
            primary: code & 1 != 0,
            shield: code & 2 != 0,
            cap: match (code >> 2) & 3 {
                1 => Some(Key::Escape),
                2 => Some(Key::Enter),
                _ => None,
            },
        },
        _ => return None,
    })
}

fn kind_of(control: HWND) -> Option<Kind> {
    // SAFETY: reads GWLP_USERDATA of a control, which `create` set.
    decode(unsafe { GetWindowLongPtrW(control, GWLP_USERDATA) })
}

unsafe extern "system" fn static_proc(
    control: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: queries the parent of a live control.
    let dialog = unsafe { GetParent(control) };
    dialog::guarded(dialog, 0, || match message {
        WM_PAINT => {
            paint_static(dialog, control);
            0
        }
        WM_ERASEBKGND => 1,
        // The static's own handling of these messages draws its text over ours outside WM_PAINT (Raymond Chen, The
        // Old New Thing, 2016-12-12). They bypass it: the default procedure stores the text and our paint follows.
        WM_UPDATEUISTATE => {
            // SAFETY: the default window procedure for a live window.
            unsafe { DefWindowProcW(control, message, wparam, lparam) }
        }
        WM_SETTEXT => {
            // SAFETY: as above.
            unsafe {
                let result = DefWindowProcW(control, message, wparam, lparam);
                InvalidateRect(control, std::ptr::null(), 0);
                result
            }
        }
        // SAFETY: forwards to the next procedure in this control's subclass chain.
        _ => unsafe { DefSubclassProc(control, message, wparam, lparam) },
    })
}

fn paint_static(dialog: HWND, control: HWND) {
    let text = undoubled(control);
    let kind = kind_of(control).unwrap_or(Kind::Paragraph);
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: a BeginPaint/EndPaint pair on this control.
    unsafe {
        let dc = BeginPaint(control, &mut paint);
        let mut rect = RECT::default();
        GetClientRect(control, &mut rect);
        dialog::with_scene(dialog, |theme, scene| {
            scene.copy_behind(dc, control, dialog);
            paint::label(dc, &rect, kind, theme, &text);
        });
        EndPaint(control, &paint);
    }
}

unsafe extern "system" fn progress_proc(
    bar: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: queries the parent of a live control.
    let dialog = unsafe { GetParent(bar) };
    dialog::guarded(dialog, 0, || match message {
        WM_PAINT => {
            paint_progress(dialog, bar);
            0
        }
        WM_ERASEBKGND => 1,
        // SAFETY: forwards to the next procedure in this control's subclass chain.
        _ => unsafe { DefSubclassProc(bar, message, wparam, lparam) },
    })
}

fn paint_progress(dialog: HWND, bar: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let mut range = PBRANGE::default();
    // SAFETY: queries a live progress bar, then runs a BeginPaint/EndPaint pair on it.
    unsafe {
        let done = usize::try_from(SendMessageW(bar, PBM_GETPOS, 0, 0)).unwrap_or(0);
        SendMessageW(bar, PBM_GETRANGE, 0, (&raw mut range) as isize);
        let total = usize::try_from(range.iHigh - range.iLow).unwrap_or(0);
        let dc = BeginPaint(bar, &mut paint);
        let mut rect = RECT::default();
        GetClientRect(bar, &mut rect);
        dialog::with_scene(dialog, |theme, scene| {
            scene.copy_behind(dc, bar, dialog);
            paint::progress(dc, &rect, theme, done, total);
        });
        EndPaint(bar, &paint);
    }
}

unsafe extern "system" fn button_proc(
    button: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: queries the parent of a live control.
    let dialog = unsafe { GetParent(button) };
    dialog::guarded(dialog, 0, || on_button(button, message, wparam, lparam))
}

fn on_button(button: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwards to the next procedure in this control's subclass chain with this message's arguments.
    let next = |wparam: WPARAM| unsafe { DefSubclassProc(button, message, wparam, lparam) };
    // SAFETY: reads this button's GWLP_USERDATA, set by `create` and updated here.
    let data = unsafe { GetWindowLongPtrW(button, GWLP_USERDATA) };
    // SAFETY: writes this button's GWLP_USERDATA and invalidates it.
    let keep = |data: isize| unsafe {
        SetWindowLongPtrW(button, GWLP_USERDATA, data);
        InvalidateRect(button, std::ptr::null(), 0);
    };
    match message {
        // An owner-drawn button tells the dialog manager it is not a push button, so Enter on a focused Close would
        // run the default command. Answering as a push button makes the manager move the default to the focused one.
        WM_GETDLGCODE => {
            let own = next(wparam) as u32;
            let push = if data & DEFAULT != 0 {
                DLGC_DEFPUSHBUTTON
            } else {
                DLGC_UNDEFPUSHBUTTON
            };
            ((own & !(DLGC_DEFPUSHBUTTON | DLGC_UNDEFPUSHBUTTON)) | push) as LRESULT
        }
        // The manager moves the default with BM_SETSTYLE(BS_DEFPUSHBUTTON / BS_PUSHBUTTON), which would drop owner
        // draw. Keep BS_OWNERDRAW and record the default flag in GWLP_USERDATA instead.
        BM_SETSTYLE => {
            let default = (wparam as i32 & BS_TYPEMASK) == BS_DEFPUSHBUTTON;
            let result = next((wparam & !(BS_TYPEMASK as usize)) | BS_OWNERDRAW as usize);
            keep(if default {
                data | DEFAULT
            } else {
                data & !DEFAULT
            });
            result
        }
        WM_MOUSEMOVE => {
            if data & HOVER == 0 {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: button,
                    dwHoverTime: 0,
                };
                // SAFETY: a live struct naming this button; Windows posts WM_MOUSELEAVE when the pointer leaves.
                unsafe { TrackMouseEvent(&mut track) };
                keep(data | HOVER);
            }
            next(wparam)
        }
        WM_MOUSELEAVE => {
            keep(data & !HOVER);
            next(wparam)
        }
        WM_SETCURSOR if matches!(kind_of(button), Some(Kind::Link | Kind::Toggle)) => {
            // SAFETY: loads a system cursor and sets it while the pointer is over this control.
            unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND)) };
            1
        }
        // WM_DRAWITEM fills the whole button.
        WM_ERASEBKGND => 1,
        _ => next(wparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_painted_kind_is_read_back_from_its_code() {
        let mut kinds = vec![
            Kind::Lead,
            Kind::Section,
            Kind::Label,
            Kind::Value,
            Kind::State(Tone::Good),
            Kind::State(Tone::Plain),
            Kind::State(Tone::Bad),
            Kind::Paragraph,
            Kind::Notice,
            Kind::Summary,
            Kind::Now,
            Kind::Count,
            Kind::Credit,
            Kind::Link,
            Kind::Toggle,
        ];
        for primary in [false, true] {
            for shield in [false, true] {
                for cap in [None, Some(Key::Escape), Some(Key::Enter)] {
                    kinds.push(Kind::Button {
                        primary,
                        shield,
                        cap,
                    });
                }
            }
        }
        for kind in kinds {
            let code = code(kind);
            assert_eq!(decode(code), Some(kind), "{kind:?}");
            assert_eq!(
                decode(code | FLAGS),
                Some(kind),
                "{kind:?} as the default under the pointer"
            );
        }
        for kind in [
            Kind::Details { scroll: true },
            Kind::Progress { done: 1, total: 2 },
            Kind::Steps { item: 27 },
            Kind::Name,
        ] {
            assert_eq!(
                decode(code(kind)),
                None,
                "{kind:?} paints itself or is hidden"
            );
        }
    }

    #[test]
    fn step_marks_round_trip_through_item_data() {
        for mark in [Mark::Done, Mark::Now, Mark::Pending] {
            assert_eq!(mark_of(mark_code(mark)), mark);
        }
    }
}
