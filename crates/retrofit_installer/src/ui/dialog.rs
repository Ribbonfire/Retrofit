//! The setup window: creation, message loop, placement and DPI handling.
//!
//! The window is a modeless dialog built from an in-memory template, so the dialog manager provides Tab, Enter, Esc
//! and default-button handling. This module also colours the title bar to match the band, keeps the window open
//! while an action runs, and exposes the calls the controller uses to change the screen.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_GETSEL, ODT_BUTTON, ODT_LISTBOX, SetWindowThemeAttribute, WTA_NONCLIENT,
    WTA_OPTIONS, WTNCA_NODRAWICON,
};
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DDC_DISABLE_ALL, GetDpiForMonitor, GetDpiForWindow,
    MDT_EFFECTIVE_DPI, SetDialogDpiChangeBehavior,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetDoubleClickTime, GetFocus, GetKeyState, VK_CONTROL, VK_MENU,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CreateDialogIndirectParamW, DM_SETDEFID, DS_MODALFRAME, DWLP_MSGRESULT,
    DestroyWindow, DispatchMessageW, EnableMenuItem, GW_CHILD, GW_HWNDNEXT, GWL_EXSTYLE, GWL_STYLE,
    GetClientRect, GetCursorPos, GetDlgCtrlID, GetDlgItem, GetMessageW, GetSystemMenu, GetWindow,
    GetWindowLongPtrW, GetWindowLongW, IsDialogMessageW, IsWindow, MF_BYCOMMAND, MF_ENABLED,
    MF_GRAYED, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, SC_CLOSE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_INITDIALOG, WM_KEYDOWN, WM_NCDESTROY,
    WM_NEXTDLGCTL, WM_QUERYENDSESSION, WM_QUIT, WM_SETREDRAW, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE,
    WM_THEMECHANGED, WS_CAPTION, WS_CLIPCHILDREN, WS_POPUP, WS_SYSMENU,
};

use super::icon::Icons;
use super::layout::{self, CLIENT};
use super::paint::{self, WindowMeasure};
use super::scene::Scene;
use super::shapes::Gdiplus;
use super::theme::{Palette, Theme, colorref, scale};
use super::{Screen, controls};
use crate::pages::{INJECTOR_SOURCE, Working};
use crate::payload;
use crate::shell::{self, wide};

// winuser.h's DWLP_USER, which follows two pointer-sized slots (message result and dialog procedure). windows-sys
// only defines the 32-bit DWL_USER.
const DWLP_USER: i32 = (2 * size_of::<isize>()) as i32;
/// Posted by a worker thread; the controller then reads what the worker sent.
const WAKE: u32 = WM_APP + 1;
const HOLD_REASON: &str = "Retrofit setup is changing the game folder.";

/// Callbacks from the window to the controller.
pub trait Events {
    /// The window exists but is not shown yet; the controller shows the first screen.
    fn opened(&self, dialog: HWND);
    /// The player chose the command at `index` on the current page.
    fn chose(&self, dialog: HWND, index: usize);
    /// A worker called [`Waker::wake`].
    fn woken(&self, dialog: HWND);
}

/// Wakes the window from another thread. It holds the window handle only to post to it.
#[derive(Clone, Copy, Debug)]
pub struct Waker(isize);

impl Waker {
    pub fn new(dialog: HWND) -> Self {
        Self(dialog as isize)
    }

    pub fn wake(self) {
        // SAFETY: posting to a stale window handle is harmless; the call simply fails.
        unsafe { PostMessageW(self.0 as HWND, WAKE, 0, 0) };
    }
}

struct Host<'a> {
    events: &'a dyn Events,
    theme: RefCell<Option<Theme>>,
    /// Shown on the window and dropped with the host, after the window is gone.
    icons: RefCell<Option<Icons>>,
    /// The current screen, kept for relayout on a DPI or colour change and for Ctrl+C.
    screen: RefCell<Option<Screen>>,
    /// The current screen's background.
    scene: RefCell<Option<Scene>>,
    /// The page shows the list of changes its commands make instead of its rows.
    details: Cell<bool>,
    /// An action is running, so Close, Esc, the title bar's X and a shutdown wait for it.
    held: Cell<bool>,
    /// Set while `initialise` moves the window onto its monitor.
    placing: Cell<bool>,
    swapped: Cell<Option<Instant>>,
    panic: RefCell<Option<String>>,
}

/// Shows the window until it is closed. Returns Err with the message of a panic in the window or the controller.
pub fn run(title: &str, events: &dyn Events) -> Result<(), String> {
    // Created first so it is dropped last, after the window and everything that drew on it.
    let _gdiplus = Gdiplus::start();
    let host = Host {
        events,
        theme: RefCell::new(None),
        icons: RefCell::new(None),
        screen: RefCell::new(None),
        scene: RefCell::new(None),
        details: Cell::new(false),
        held: Cell::new(false),
        placing: Cell::new(false),
        swapped: Cell::new(None),
        panic: RefCell::new(None),
    };
    let template = template(title);
    // SAFETY: the template is a DWORD-aligned DLGTEMPLATE that outlives the call, the procedure catches every panic,
    // and the host outlives the window, which is destroyed before this function returns.
    let dialog = unsafe {
        CreateDialogIndirectParamW(
            GetModuleHandleW(ptr::null()),
            template.as_ptr().cast(),
            ptr::null_mut(),
            Some(dialog_proc),
            ptr::from_ref(&host) as LPARAM,
        )
    };
    if dialog.is_null() {
        return Err(format!(
            "the setup's window could not open: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut message = MSG::default();
    // SAFETY: the modeless dialog loop runs on the thread that created the dialog, and the dialog is destroyed before
    // the host is dropped.
    unsafe {
        ShowWindow(dialog, SW_SHOW);
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            if is_copy(&message) && copy(dialog, &host) {
                continue;
            }
            if IsDialogMessageW(dialog, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if IsWindow(dialog) != 0 {
            DestroyWindow(dialog);
        }
    }
    drop_quit();
    host.panic.take().map_or(Ok(()), Err)
}

/// Removes any WM_QUIT pending on this thread. When a failure ends the loop, destroying the window afterwards posts
/// another WM_QUIT from WM_DESTROY. The error box shown next would close at once on it, because a modal loop that
/// receives WM_QUIT re-posts it and returns.
fn drop_quit() {
    let mut message = MSG::default();
    // SAFETY: removes WM_QUIT from this thread's own queue; PeekMessageW retrieves it regardless of the filter.
    while unsafe { PeekMessageW(&mut message, ptr::null_mut(), WM_QUIT, WM_QUIT, PM_REMOVE) } != 0 {
    }
}

/// Replaces the current screen with `screen` and focuses its default button.
pub fn show(dialog: HWND, screen: Screen) {
    if let Some(host) = host(dialog) {
        host.details.set(false);
        lay_out(dialog, host, screen, None);
    }
}

/// Updates the running action's screen in place.
pub fn progress(dialog: HWND, working: &Working) {
    let Some(host) = host(dialog) else {
        return;
    };
    controls::set_progress(dialog, layout::PROGRESS, working.done, working.steps.len());
    controls::set_label(
        dialog,
        layout::NOW,
        working.now.as_deref().unwrap_or_default(),
    );
    controls::set_label(dialog, layout::COUNT, &working.count());
    controls::set_steps(dialog, layout::DETAILS, working);
    *host.screen.borrow_mut() = Some(Screen::Working(working.clone()));
}

/// Holds the window open while an action runs: the buttons, Close, Esc, the title bar's X and a shutdown all wait.
pub fn hold(dialog: HWND, on: bool) {
    let Some(host) = host(dialog) else {
        return;
    };
    host.held.set(on);
    apply_hold(dialog, on);
    // SAFETY: sets or clears the dialog's own shutdown block reason; the string outlives the call.
    unsafe {
        if on {
            ShutdownBlockReasonCreate(dialog, wide(HOLD_REASON).as_ptr());
        } else {
            ShutdownBlockReasonDestroy(dialog);
        }
    }
}

/// Enables or disables input to the window while a Windows prompt is up.
pub fn enable(dialog: HWND, on: bool) {
    // SAFETY: the dialog belongs to this thread.
    unsafe { EnableWindow(dialog, i32::from(on)) };
}

pub fn close(dialog: HWND) {
    // SAFETY: destroys this thread's own dialog; the loop then ends on WM_QUIT.
    unsafe { DestroyWindow(dialog) };
}

/// Closes the window on an internal error; `run` returns `message`.
pub fn fail(dialog: HWND, message: String) {
    if let Some(host) = host(dialog)
        && let Ok(mut panic) = host.panic.try_borrow_mut()
    {
        panic.get_or_insert(message);
    }
    // SAFETY: ends this thread's message loop; `run` then destroys the window.
    unsafe { PostQuitMessage(1) };
}

/// Runs `body` for a window procedure and turns a panic into a closed window, since unwinding out of an
/// `extern "system"` function aborts the process.
pub(super) fn guarded(dialog: HWND, fallback: isize, body: impl FnOnce() -> isize) -> isize {
    panic::catch_unwind(AssertUnwindSafe(body)).unwrap_or_else(|payload| {
        fail(
            dialog,
            format!(
                "the setup stopped on an internal error: {}",
                panic_message(payload.as_ref())
            ),
        );
        fallback
    })
}

/// Runs `paint` with the window's theme, if it has one.
pub(super) fn with_theme<R>(dialog: HWND, paint: impl FnOnce(&Theme) -> R) -> Option<R> {
    let host = host(dialog)?;
    let theme = host.theme.try_borrow().ok()?;
    theme.as_ref().map(paint)
}

/// Runs `paint` with the window's theme and the current scene, if it has both.
pub(super) fn with_scene<R>(dialog: HWND, paint: impl FnOnce(&Theme, &Scene) -> R) -> Option<R> {
    let host = host(dialog)?;
    let theme = host.theme.try_borrow().ok()?;
    let scene = host.scene.try_borrow().ok()?;
    Some(paint(theme.as_ref()?, scene.as_ref()?))
}

/// Extracts the message from a panic payload.
pub fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "no message".to_owned())
}

// The host `run` created for the setup's dialog. Callers use it only within one message, never beyond.
fn host<'h>(dialog: HWND) -> Option<&'h Host<'h>> {
    // SAFETY: only the setup's dialog is passed here. Its DWLP_USER holds `run`'s host from WM_INITDIALOG until
    // WM_NCDESTROY clears it, and `run` keeps the host alive until the window is destroyed.
    unsafe { (GetWindowLongPtrW(dialog, DWLP_USER) as *const Host<'h>).as_ref() }
}

/// Builds a DLGTEMPLATE with no items, stored as DWORDs so the pointer has the alignment CreateDialogIndirect needs.
fn template(title: &str) -> Vec<u32> {
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN | DS_MODALFRAME as u32;
    // style, extended style, item count, x, y, cx, cy (resized in WM_INITDIALOG), no menu, the default class.
    let mut words: Vec<u16> = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        200,
        150,
        0,
        0,
    ];
    words.extend(title.encode_utf16().chain([0]));
    if words.len() % 2 == 1 {
        words.push(0);
    }
    words
        .chunks(2)
        .map(|pair| u32::from(pair[0]) | (u32::from(pair[1]) << 16))
        .collect()
}

unsafe extern "system" fn dialog_proc(
    dialog: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    if message == WM_INITDIALOG {
        // SAFETY: stores `run`'s host, passed as lParam, in the new dialog's DWLP_USER.
        unsafe { SetWindowLongPtrW(dialog, DWLP_USER, lparam) };
    }
    guarded(dialog, 0, || {
        let Some(host) = host(dialog) else {
            return 0;
        };
        on_message(dialog, host, message, wparam, lparam)
    })
}

/// Sets the result for messages whose dialog-procedure result goes through DWLP_MSGRESULT.
fn answer(dialog: HWND, result: isize) -> isize {
    // SAFETY: writes DWLP_MSGRESULT of a live dialog.
    unsafe { SetWindowLongPtrW(dialog, DWLP_MSGRESULT as i32, result) };
    1
}

fn on_message(
    dialog: HWND,
    host: &Host<'_>,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    match message {
        WM_INITDIALOG => {
            initialise(dialog, host);
            // `show` sets the focus.
            0
        }
        WM_ERASEBKGND => {
            let dc = wparam as HDC;
            let mut client = RECT::default();
            // SAFETY: reads the dialog's client rectangle into a local.
            unsafe { GetClientRect(dialog, &mut client) };
            let painted = with_scene(dialog, |_, scene| scene.copy(dc, 0, 0, &client));
            if painted.is_none() {
                with_theme(dialog, |theme| paint::fill(dc, &client, theme.palette.band));
            }
            answer(dialog, 1)
        }
        WM_DRAWITEM => {
            // SAFETY: for WM_DRAWITEM, lParam points at a DRAWITEMSTRUCT valid for the duration of the message.
            let item = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
            if item.CtlType != ODT_BUTTON && item.CtlType != ODT_LISTBOX {
                return 0;
            }
            with_theme(dialog, |theme| controls::draw(dialog, item, theme));
            answer(dialog, 1)
        }
        // Only the read-only details edit sends this; the statics paint themselves.
        WM_CTLCOLORSTATIC => with_theme(dialog, |theme| {
            let dc = wparam as HDC;
            // SAFETY: the DC the edit passed with this message.
            unsafe {
                SetTextColor(dc, colorref(theme.palette.body));
                SetBkColor(dc, colorref(theme.palette.band));
            }
            theme.band_brush() as isize
        })
        .unwrap_or(0),
        // The step list: items are owner-drawn, and the space below them takes the panel colour.
        WM_CTLCOLORLISTBOX => with_theme(dialog, |theme| theme.panel_brush() as isize).unwrap_or(0),
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            colours_changed(dialog, host);
            0
        }
        WM_COMMAND => {
            command(
                dialog,
                host,
                (wparam & 0xffff) as i32,
                (wparam >> 16) as u32,
            );
            1
        }
        WM_CLOSE => {
            if !host.held.get() {
                close(dialog);
            }
            1
        }
        WM_QUERYENDSESSION => answer(dialog, isize::from(!host.held.get())),
        WM_DPICHANGED => {
            // SAFETY: for WM_DPICHANGED, lParam points at the suggested window rectangle for the duration of the
            // message.
            let suggested = unsafe { *(lparam as *const RECT) };
            dpi_changed(dialog, host, (wparam & 0xffff) as u32, &suggested);
            1
        }
        WAKE => {
            host.events.woken(dialog);
            1
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            1
        }
        WM_NCDESTROY => {
            // SAFETY: clears the dialog's own DWLP_USER as the window is destroyed.
            unsafe { SetWindowLongPtrW(dialog, DWLP_USER, 0) };
            0
        }
        _ => 0,
    }
}

fn command(dialog: HWND, host: &Host<'_>, id: i32, code: u32) {
    if code != BN_CLICKED {
        return;
    }
    // A click within one double-click time after a screen change belongs to the previous page, so it is ignored.
    // SAFETY: a plain query.
    let settle = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
    if host.swapped.get().is_some_and(|at| at.elapsed() < settle) {
        return;
    }
    match id {
        layout::CLOSE if !host.held.get() => close(dialog),
        // The credit's link to the injector's source.
        layout::LINK => shell::open(dialog, INJECTOR_SOURCE),
        layout::TOGGLE if !host.held.get() => {
            host.details.set(!host.details.get());
            let screen = host.screen.borrow().clone();
            if let Some(screen) = screen {
                lay_out(dialog, host, screen, Some(layout::TOGGLE));
            }
        }
        _ => {
            if let Some(index) = layout::command_index(id)
                && !host.held.get()
            {
                host.events.chose(dialog, index);
            }
        }
    }
}

// The window is created on the primary monitor and moved to the one under the cursor, which may have a different DPI.
// The theme and icons are made for that monitor before the move, and `dpi_changed` keeps the rectangle `place` set.
fn initialise(dialog: HWND, host: &Host<'_>) {
    // SAFETY: the dialog is being created on this thread. On a DPI change the layout owns every size, so the dialog
    // manager scales nothing.
    unsafe { SetDialogDpiChangeBehavior(dialog, DDC_DISABLE_ALL, DDC_DISABLE_ALL) };
    let monitor = monitor_under_cursor();
    let dpi = monitor_dpi(monitor).unwrap_or_else(|| {
        // SAFETY: a plain query on the dialog being created.
        unsafe { GetDpiForWindow(dialog) }
    });
    let theme = Theme::new(dpi);
    caption(dialog, &theme.palette);
    *host.theme.borrow_mut() = Some(theme);
    show_icons(dialog, host, dpi);
    host.placing.set(true);
    place(dialog, monitor, dpi);
    host.placing.set(false);
    // If the move brought a DPI other than the monitor reported, the theme already follows it; resize to match.
    let settled = host.theme.borrow().as_ref().map_or(dpi, |theme| theme.dpi);
    if settled != dpi {
        place(dialog, monitor, settled);
    }
    host.events.opened(dialog);
}

fn monitor_under_cursor() -> HMONITOR {
    let mut cursor = POINT::default();
    // SAFETY: plain queries; MonitorFromPoint with MONITOR_DEFAULTTONEAREST always returns a monitor.
    unsafe {
        GetCursorPos(&mut cursor);
        MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
    }
}

fn monitor_dpi(monitor: HMONITOR) -> Option<u32> {
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: a plain query writing two locals.
    let status = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    (status >= 0 && x > 0).then_some(x)
}

// Replaces the window's icons with ones for `dpi`. The old icons are destroyed only after the window stops using them.
fn show_icons(dialog: HWND, host: &Host<'_>, dpi: u32) {
    let icons = Icons::load(dpi);
    icons.show_on(dialog);
    let old = host.icons.replace(Some(icons));
    drop(old);
}

fn lay_out(dialog: HWND, host: &Host<'_>, screen: Screen, focus: Option<i32>) {
    // No RefCell may be mutably borrowed while controls are created or destroyed, since both call back into the
    // window procedures.
    let made = {
        let theme = host.theme.borrow();
        let Some(theme) = theme.as_ref() else {
            return;
        };
        let measure = WindowMeasure::new(dialog, theme);
        let layout = layout::layout(&screen, host.details.get(), &measure, theme.dpi);
        let scene = Scene::new(dialog, &layout, theme, payload::VERSION);
        // The old scene is dropped only once the new one is in place, so nothing paints from a freed scene.
        let old = host.scene.replace(scene);
        drop(old);
        // SAFETY: pauses drawing on this thread's dialog while its controls are swapped.
        unsafe { SendMessageW(dialog, WM_SETREDRAW, 0, 0) };
        controls::clear(dialog);
        let made = controls::create(dialog, &layout, theme);
        // SAFETY: as above.
        unsafe { SendMessageW(dialog, WM_SETREDRAW, 1, 0) };
        made.map(|()| layout.default)
    };
    if made.is_ok()
        && let Screen::Working(working) = &screen
    {
        // A relayout mid-action (after a DPI or colour change) must mark the steps already done in the new list.
        controls::set_steps(dialog, layout::DETAILS, working);
    }
    *host.screen.borrow_mut() = Some(screen);
    host.swapped.set(Some(Instant::now()));
    match made {
        Ok(default) => {
            apply_hold(dialog, host.held.get());
            // While an action runs every button is disabled and cannot take focus, so the step list takes it and the
            // keyboard and screen readers stay on the window. Before the steps appear (the folder is checked first)
            // there is no list, and focus goes to the next control that accepts it.
            let target = if host.held.get() {
                layout::DETAILS
            } else {
                focus.unwrap_or(default)
            };
            // SAFETY: messages to this thread's dialog. WM_NEXTDLGCTL rather than SetFocus, so the dialog manager
            // moves the default-button style along with the focus (WiX's thmutil focuses a page the same way).
            unsafe {
                SendMessageW(dialog, DM_SETDEFID, default as usize, 0);
                let target = GetDlgItem(dialog, target);
                // lParam 1 means wParam is the control; lParam 0 with a null wParam means the next control in Tab
                // order.
                PostMessageW(
                    dialog,
                    WM_NEXTDLGCTL,
                    target as usize,
                    isize::from(!target.is_null()),
                );
                RedrawWindow(
                    dialog,
                    ptr::null(),
                    ptr::null_mut(),
                    RDW_ERASE | RDW_FRAME | RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
        }
        Err(error) => fail(
            dialog,
            format!("the window's controls could not be made: {error}"),
        ),
    }
}

// Disables or enables every button except the source link, and the title bar's X.
fn apply_hold(dialog: HWND, on: bool) {
    // SAFETY: walks the dialog's own children and system menu on its thread.
    unsafe {
        let mut control = GetWindow(dialog, GW_CHILD);
        while !control.is_null() {
            let id = GetDlgCtrlID(control);
            if id == layout::CLOSE || id == layout::TOGGLE || layout::command_index(id).is_some() {
                EnableWindow(control, i32::from(!on));
            }
            control = GetWindow(control, GW_HWNDNEXT);
        }
        let state = if on { MF_GRAYED } else { MF_ENABLED };
        EnableMenuItem(GetSystemMenu(dialog, 0), SC_CLOSE, MF_BYCOMMAND | state);
    }
}

fn dpi_changed(dialog: HWND, host: &Host<'_>, dpi: u32, suggested: &RECT) {
    if host.placing.get() {
        // `initialise` is moving the window and `place` sets the rectangle. Only a DPI that differs from the theme's
        // needs a new theme and icons.
        if host
            .theme
            .borrow()
            .as_ref()
            .is_some_and(|theme| theme.dpi != dpi)
        {
            show_icons(dialog, host, dpi);
            let old = host.theme.replace(Some(Theme::new(dpi)));
            drop(old);
        }
        return;
    }
    // SAFETY: sets the dialog's own position and reads the focused control on its thread.
    let focus = unsafe {
        SetWindowPos(
            dialog,
            ptr::null_mut(),
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        GetDlgCtrlID(GetFocus())
    };
    show_icons(dialog, host, dpi);
    let Ok(mut theme) = host.theme.try_borrow_mut() else {
        return;
    };
    // Keep the old theme's fonts alive until the controls using them are replaced.
    let old = theme.replace(Theme::new(dpi));
    drop(theme);
    let screen = host.screen.borrow().clone();
    if let Some(screen) = screen {
        lay_out(dialog, host, screen, (focus != 0).then_some(focus));
    }
    drop(old);
}

// Applies new colours, title bar included, after high contrast is turned on or off.
fn colours_changed(dialog: HWND, host: &Host<'_>) {
    let palette = Palette::current();
    let Ok(mut theme) = host.theme.try_borrow_mut() else {
        return;
    };
    let Some(dpi) = theme
        .as_ref()
        .filter(|theme| theme.palette != palette)
        .map(|theme| theme.dpi)
    else {
        return;
    };
    // SAFETY: a plain focus query on the dialog's thread.
    let focus = unsafe { GetDlgCtrlID(GetFocus()) };
    let old = theme.replace(Theme::new(dpi));
    drop(theme);
    caption(dialog, &palette);
    let screen = host.screen.borrow().clone();
    if let Some(screen) = screen {
        lay_out(dialog, host, screen, (focus != 0).then_some(focus));
    }
    drop(old);
}

/// Sizes the client area to CLIENT at `dpi` and centres the window on `monitor`'s work area.
fn place(dialog: HWND, monitor: HMONITOR, dpi: u32) {
    // SAFETY: reads and sets this dialog's own geometry; every struct is a live local.
    unsafe {
        let style = GetWindowLongW(dialog, GWL_STYLE) as u32;
        let extended = GetWindowLongW(dialog, GWL_EXSTYLE) as u32;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: scale(CLIENT.0, dpi),
            bottom: scale(CLIENT.1, dpi),
        };
        AdjustWindowRectExForDpi(&mut rect, style, 0, extended, dpi);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        SetWindowPos(
            dialog,
            ptr::null_mut(),
            work.left + (work.right - work.left - width) / 2,
            work.top + (work.bottom - work.top - height) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Colours the title bar like the band on Windows 11 (dark on Windows 10) and hides the caption icon; in high
/// contrast the system colours are kept. Each call may fail on older Windows, leaving the default look.
fn caption(dialog: HWND, palette: &Palette) {
    // DWMWA_COLOR_DEFAULT: let the system choose.
    const SYSTEM: u32 = 0xFFFF_FFFF;
    let dark = i32::from(!palette.high_contrast);
    let (band, text) = if palette.high_contrast {
        (SYSTEM, SYSTEM)
    } else {
        (colorref(palette.band), colorref(palette.text))
    };
    let options = WTA_OPTIONS {
        dwFlags: WTNCA_NODRAWICON,
        dwMask: WTNCA_NODRAWICON,
    };
    // SAFETY: each attribute is read from a live local of the size passed.
    unsafe {
        DwmSetWindowAttribute(
            dialog,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            4,
        );
        DwmSetWindowAttribute(
            dialog,
            DWMWA_CAPTION_COLOR as u32,
            (&raw const band).cast(),
            4,
        );
        DwmSetWindowAttribute(
            dialog,
            DWMWA_BORDER_COLOR as u32,
            (&raw const band).cast(),
            4,
        );
        DwmSetWindowAttribute(dialog, DWMWA_TEXT_COLOR as u32, (&raw const text).cast(), 4);
        SetWindowThemeAttribute(
            dialog,
            WTA_NONCLIENT,
            (&raw const options).cast(),
            size_of::<WTA_OPTIONS>() as u32,
        );
    }
}

fn is_copy(message: &MSG) -> bool {
    // SAFETY: plain key-state queries for this thread.
    message.message == WM_KEYDOWN
        && message.wParam == usize::from(b'C')
        && unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0
        && unsafe { GetKeyState(i32::from(VK_MENU)) } >= 0
}

// Ctrl+C copies the whole page, as in a Windows task dialog, unless the details edit has a selection to copy.
fn copy(dialog: HWND, host: &Host<'_>) -> bool {
    // SAFETY: reads the focused window and, if it is the details edit, its selection into two locals.
    let selected = unsafe {
        let focus = GetFocus();
        let (mut start, mut end) = (0u32, 0u32);
        if focus == GetDlgItem(dialog, layout::DETAILS) {
            SendMessageW(
                focus,
                EM_GETSEL,
                (&raw mut start) as WPARAM,
                (&raw mut end) as LPARAM,
            );
        }
        start != end
    };
    if selected {
        return false;
    }
    let text = host.screen.borrow().as_ref().map(Screen::text);
    if let Some(text) = text {
        shell::copy_text(dialog, &text);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quit_pending() -> bool {
        let mut message = MSG::default();
        // SAFETY: peeks at this thread's own queue without removing anything.
        unsafe { PeekMessageW(&mut message, ptr::null_mut(), WM_QUIT, WM_QUIT, 0) != 0 }
    }

    #[test]
    fn no_quit_is_left_for_the_error_box_after_the_loop() {
        // A failure ends the loop with one WM_QUIT, and destroying the window posts another.
        // SAFETY: posts to this test thread's own queue.
        unsafe {
            PostQuitMessage(1);
            PostQuitMessage(0);
        }
        assert!(quit_pending());
        drop_quit();
        assert!(!quit_pending());
    }

    #[test]
    fn the_template_is_dword_aligned_and_ends_with_the_terminated_title() {
        let words = template("Retrofit 0.4.0 setup");
        let halves: Vec<u16> = words
            .iter()
            .flat_map(|word| [*word as u16, (word >> 16) as u16])
            .collect();
        // 11 header words, then the title and its terminator, padded to whole DWORDs.
        let title: Vec<u16> = "Retrofit 0.4.0 setup".encode_utf16().chain([0]).collect();
        assert_eq!(&halves[11..11 + title.len()], title.as_slice());
        assert_eq!(halves.len() % 2, 0);
        let style = u32::from(halves[0]) | (u32::from(halves[1]) << 16);
        assert_eq!(style & (WS_POPUP | WS_CAPTION), WS_POPUP | WS_CAPTION);
    }
}
