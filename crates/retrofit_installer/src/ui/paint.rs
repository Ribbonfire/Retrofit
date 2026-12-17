//! Painters for the window's text, buttons, links, step list and progress bar.
//!
//! Text is letter-spaced and uppercased where its role asks for it, labels are centred on the ink of their capitals,
//! and wrapped text keeps its role's line height. Each control is drawn over the scene behind it, which the caller
//! copies first. The `Measure` implementations the layout sizes text with live here too, so measuring and drawing
//! cannot disagree.

use windows_sys::Win32::Foundation::{HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_END_ELLIPSIS, DT_NOCLIP, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, FillRect, GetDC, GetTextExtentPoint32W, HDC, ReleaseDC,
    SelectObject, SetBkMode, SetTextCharacterExtra, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::Graphics::GdiPlus::PointF;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx};

use super::layout::{Key, Kind, Mark, Measure, Parts, Rect};
use super::shapes::Canvas;
use super::theme::{Face, Font, Theme, colorref};
use super::wrap::wrap;
use crate::pages::Tone;

pub fn fill(dc: HDC, rect: &RECT, rgb: u32) {
    // SAFETY: the brush is created and freed around one FillRect on a live DC.
    unsafe {
        let brush = CreateSolidBrush(colorref(rgb));
        FillRect(dc, rect, brush);
        DeleteObject(brush);
    }
}

/// Converts a layout rectangle to a GDI RECT.
pub const fn win_rect(rect: Rect) -> RECT {
    RECT {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

const fn layout_rect(rect: &RECT) -> Rect {
    Rect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

// Runs `body` with `face` selected and its tracking set on `dc`, then restores both.
fn with_face<R>(dc: HDC, face: &Face, body: impl FnOnce() -> R) -> R {
    // SAFETY: the DC is live, and the previous font and spacing are restored after `body`.
    unsafe {
        let previous = SelectObject(dc, face.font);
        let extra = SetTextCharacterExtra(dc, face.tracking);
        let result = body();
        SetTextCharacterExtra(dc, extra);
        SelectObject(dc, previous);
        result
    }
}

fn extent(dc: HDC, face: &Face, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut size = SIZE::default();
    with_face(dc, face, || {
        // SAFETY: the DC is live with the face selected, and the text outlives the call.
        unsafe {
            GetTextExtentPoint32W(
                dc,
                wide.as_ptr(),
                i32::try_from(wide.len()).unwrap_or(i32::MAX),
                &mut size,
            );
        }
    });
    size.cx
}

fn draw(dc: HDC, face: &Face, rgb: u32, text: &str, rect: &RECT, format: u32) {
    // An empty Vec's pointer is dangling (0x2 for u16), and DrawTextW with an ellipsis flag reads it even at length 0,
    // an access violation. Empty text, such as the running action's empty "now" line, draws nothing.
    if text.is_empty() {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut rect = *rect;
    with_face(dc, face, || {
        // SAFETY: the DC is live with the face selected; the text is non-empty and, like the rectangle, outlives the
        // call.
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, colorref(rgb));
            DrawTextW(
                dc,
                wide.as_ptr(),
                i32::try_from(wide.len()).unwrap_or(i32::MAX),
                &mut rect,
                format | DT_NOPREFIX,
            );
        }
    });
}

/// Draws one line of `text` in `font` with the top of its line box at `top`.
pub fn line(dc: HDC, theme: &Theme, font: Font, rgb: u32, text: &str, x: i32, top: i32) {
    let shown = font.shown(text);
    let face = theme.face(font, &shown);
    let rect = RECT {
        left: x,
        top,
        right: x + extent(dc, face, &shown) + 1,
        bottom: top + face.height,
    };
    draw(dc, face, rgb, &shown, &rect, DT_SINGLELINE | DT_NOCLIP);
}

/// Returns the top of a line box whose capitals are centred on `centre`.
pub const fn caps_top(face: &Face, centre: i32) -> i32 {
    // The baseline sits half the cap height below the centre, rounded to the nearest pixel.
    (2 * centre + face.cap + 1).div_euclid(2) - face.ascent
}

/// Draws `text` in `font` with its capitals centred in `rect` both ways. Horizontally it centres the ink, leaving out
/// the tracking after the last character; vertically it centres the cap height rather than the line box, so short
/// uppercase labels such as "INSTALL" and "DONE" look centred.
pub fn centred(dc: HDC, theme: &Theme, font: Font, rgb: u32, text: &str, rect: Rect) {
    let shown = font.shown(text);
    let face = theme.face(font, &shown);
    let ink = extent(dc, face, &shown) - face.tracking;
    let x = rect.x + (rect.width - ink).div_euclid(2);
    line(
        dc,
        theme,
        font,
        rgb,
        text,
        x,
        caps_top(face, rect.y + rect.height / 2),
    );
}

/// Draws `text` wrapped to `rect`'s width, one line every `leading` pixels, each centred vertically in its slot.
fn wrapped(dc: HDC, theme: &Theme, font: Font, rgb: u32, text: &str, rect: Rect, leading: i32) {
    let measure = DcMeasure { dc, theme };
    let shown = font.shown(text);
    for (at, text) in wrap(&shown, rect.width, &|line| measure.width(font, line))
        .iter()
        .enumerate()
    {
        let face = theme.face(font, text);
        let top = rect.y + i32::try_from(at).unwrap_or(0) * leading + (leading - face.height) / 2;
        let rect = RECT {
            left: rect.x,
            top,
            right: rect.right(),
            bottom: top + face.height,
        };
        draw(dc, face, rgb, text, &rect, DT_SINGLELINE | DT_NOCLIP);
    }
}

// One vertically centred line in `rect`, cut with an ellipsis if too long: in the middle of a path, which keeps the
// last folder and file name, at the end of anything else. Right-aligned text ends its ink at the right edge.
fn single(dc: HDC, theme: &Theme, font: Font, rgb: u32, text: &str, rect: &RECT, right: bool) {
    let shown = font.shown(text);
    let face = theme.face(font, &shown);
    let ellipsis = if shown.contains('\\') {
        DT_PATH_ELLIPSIS
    } else {
        DT_END_ELLIPSIS
    };
    let mut rect = *rect;
    // DT_RIGHT ignores SetTextCharacterExtra: it places tracked text by its untracked width, so the text runs past the
    // edge and loses its last letter, and on a memory DC it draws untracked. So the line is left-aligned at the point
    // where its ink ends on the edge.
    if right {
        let ink = extent(dc, face, &shown) - face.tracking;
        rect.left = rect.left.max(rect.right - ink);
    }
    draw(
        dc,
        face,
        rgb,
        &shown,
        &rect,
        DT_SINGLELINE | DT_VCENTER | ellipsis,
    );
}

/// Paints a text control of `kind` in `rect`, its client area.
pub fn label(dc: HDC, rect: &RECT, kind: Kind, theme: &Theme, text: &str) {
    let palette = &theme.palette;
    let area = layout_rect(rect);
    let measure = DcMeasure { dc, theme };
    let font = kind.font();
    match kind {
        Kind::Lead | Kind::Paragraph | Kind::Notice | Kind::Credit => {
            let rgb = match kind {
                Kind::Lead => palette.text,
                Kind::Credit => palette.muted,
                _ => palette.body,
            };
            let leading = kind.leading(&measure, theme.dpi).unwrap_or(area.height);
            wrapped(dc, theme, font, rgb, text, area, leading);
        }
        _ => {
            let (rgb, right) = match kind {
                Kind::Label => (palette.body, false),
                Kind::Value => (palette.text, false),
                Kind::State(Tone::Good) => (palette.accent, true),
                Kind::State(Tone::Plain) => (palette.muted, true),
                Kind::State(Tone::Bad) => (palette.error, true),
                Kind::Count => (palette.accent, true),
                _ => (palette.muted, false),
            };
            single(dc, theme, font, rgb, text, rect, right);
        }
    }
}

/// A button's current visual state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub hover: bool,
    /// The dialog manager currently makes this the Enter button: it has the focus, or no other button does.
    pub default_now: bool,
}

/// Paints an owner-drawn button: a command in the game's style, or a link. The frame turns white on keyboard focus,
/// which Windows reports only once the keyboard has been used.
pub fn button(item: &DRAWITEMSTRUCT, kind: Kind, theme: &Theme, label: &str, look: Look) {
    let dc = item.hDC;
    let state = item.itemState;
    let disabled = state & ODS_DISABLED != 0;
    let pressed = state & ODS_SELECTED != 0;
    let focus = state & ODS_FOCUS != 0 && state & ODS_NOFOCUSRECT == 0;
    let rect = layout_rect(&item.rcItem);
    match kind {
        Kind::Link | Kind::Toggle => {
            let lit = if focus {
                Lit::Focus
            } else if look.hover {
                Lit::Hover
            } else {
                Lit::Rest
            };
            link(dc, theme, kind.font(), label, rect, lit);
        }
        Kind::Button {
            primary,
            shield,
            cap,
        } => command(
            dc,
            theme,
            label,
            rect,
            Command {
                primary,
                shield,
                cap,
                disabled,
                pressed,
                focus,
                look,
            },
        ),
        _ => {}
    }
}

// A link's state: at rest, under the pointer, or holding the keyboard focus. The control is only one text line tall,
// with no room for a focus frame, so focus uses the accent colour and a thicker underline. The change in shape keeps
// focus visible in high contrast too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lit {
    Rest,
    Hover,
    Focus,
}

fn link(dc: HDC, theme: &Theme, font: Font, label: &str, rect: Rect, lit: Lit) {
    let palette = &theme.palette;
    let face = theme.face(font, label);
    let top = rect.y + (rect.height - face.height) / 2;
    let (rgb, underline_rgb, thickness) = match lit {
        Lit::Rest => (palette.link, palette.muted, 1),
        Lit::Hover => (palette.text, palette.text, 1),
        Lit::Focus => (palette.accent, palette.accent, 2),
    };
    line(dc, theme, font, rgb, label, rect.x, top);
    let underline_top = top + face.ascent + theme.scale(2);
    let underline = RECT {
        left: rect.x,
        right: rect.x + extent(dc, face, label) - face.tracking,
        top: underline_top,
        bottom: underline_top + theme.scale(thickness),
    };
    fill(dc, &underline, underline_rgb);
}

struct Command {
    primary: bool,
    shield: bool,
    cap: Option<Key>,
    disabled: bool,
    pressed: bool,
    focus: bool,
    look: Look,
}

fn command(dc: HDC, theme: &Theme, label: &str, rect: Rect, how: Command) {
    let palette = &theme.palette;
    let measure = DcMeasure { dc, theme };
    let parts = Parts::of(&measure, theme.dpi, label, how.shield, how.cap, how.primary);
    let (fill_rgb, frame, text) = if how.disabled {
        (palette.band, palette.frame, palette.disabled)
    } else if how.primary {
        let fill_rgb = if how.pressed {
            palette.band
        } else if how.look.hover {
            palette.primary_hover
        } else {
            palette.primary_fill
        };
        (fill_rgb, palette.primary_text, palette.primary_text)
    } else {
        let fill_rgb = if how.pressed {
            palette.primary_fill
        } else {
            palette.band
        };
        let frame = if how.look.hover {
            palette.frame_hover
        } else {
            palette.frame
        };
        (fill_rgb, frame, palette.text)
    };
    let frame = if how.focus && !how.disabled {
        palette.text
    } else {
        frame
    };
    // The key cap shows which key presses the button right now: Esc always means Close, Enter the dialog manager's
    // current default button.
    let (cap_fill, cap_text) = match how.cap {
        _ if how.disabled => (palette.cap_off, palette.disabled),
        Some(Key::Enter) if !how.look.default_now => (palette.cap_off, palette.disabled),
        _ if how.primary => (palette.cap_primary, palette.cap_primary_text),
        _ => (palette.cap, palette.cap_text),
    };
    let left = rect.x + (rect.width - parts.content).div_euclid(2);
    let cap_face = theme.face(Font::Cap, "ENTER");
    let cap_rect = Rect {
        x: left,
        y: rect.y + (rect.height - cap_face.height - theme.scale(4)) / 2,
        width: parts.cap,
        height: cap_face.height + theme.scale(4),
    };
    if let Some(canvas) = Canvas::on(dc) {
        let radius = theme.scale(6) as f32;
        canvas.fill_rounded(rect, [radius; 4], fill_rgb);
        canvas.frame_rounded(rect, radius, theme.scale(2) as f32, frame);
        if how.cap.is_some() {
            canvas.fill_rounded(cap_rect, [theme.scale(4) as f32; 4], cap_fill);
        }
    }
    let mut x = left;
    if let Some(key) = how.cap {
        centred(dc, theme, Font::Cap, cap_text, key.label(), cap_rect);
        x += parts.cap + theme.scale(8);
    }
    if how.shield && !theme.shield().is_null() {
        let size = theme.scale(16);
        // SAFETY: the theme owns the stock shield icon, and the DC comes from WM_DRAWITEM.
        unsafe {
            DrawIconEx(
                dc,
                x,
                rect.y + (rect.height - size) / 2,
                theme.shield(),
                size,
                size,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
        }
        x += theme.scale(16 + 8);
    }
    let face = theme.face(Font::Button, &Font::Button.shown(label));
    line(
        dc,
        theme,
        Font::Button,
        text,
        label,
        x,
        caps_top(face, rect.y + rect.height / 2),
    );
}

/// Paints one row of the step list: the mark, then the step text in its state's colour.
pub fn step(dc: HDC, rect: &RECT, theme: &Theme, text: &str, mark: Mark) {
    let palette = &theme.palette;
    fill(dc, rect, palette.panel);
    let s = |value| theme.scale(value);
    let centre_x = (rect.left + s(8)) as f32;
    let centre_y = (rect.top + rect.bottom) as f32 / 2.0;
    if let Some(canvas) = Canvas::on(dc) {
        match mark {
            Mark::Done => {
                // A check mark designed on a 16-unit grid, drawn 14 pixels wide.
                let unit = s(14) as f32 / 16.0;
                let point = |x: f32, y: f32| PointF {
                    X: centre_x + (x - 8.0) * unit,
                    Y: centre_y + (y - 8.0) * unit,
                };
                let points = [point(3.0, 8.6), point(6.4, 12.0), point(13.0, 4.6)];
                canvas.stroke(&points, 2.4 * unit, palette.accent);
            }
            Mark::Now => canvas.fill_circle(centre_x, centre_y, s(7) as f32, palette.accent),
            Mark::Pending => canvas.fill_circle(centre_x, centre_y, s(3) as f32, palette.muted),
        }
    }
    let rgb = match mark {
        Mark::Done => palette.body,
        Mark::Now => palette.text,
        Mark::Pending => palette.muted,
    };
    let text_rect = RECT {
        left: rect.left + s(16 + 8),
        ..*rect
    };
    single(dc, theme, Font::Note, rgb, text, &text_rect, false);
}

/// Paints the progress bar in the style of the game's sliders: a rounded yellow fill on a thin dark track.
pub fn progress(dc: HDC, rect: &RECT, theme: &Theme, done: usize, total: usize) {
    let palette = &theme.palette;
    let area = layout_rect(rect);
    let radius = area.height as f32 / 2.0;
    let Some(canvas) = Canvas::on(dc) else {
        return;
    };
    canvas.fill_rounded(area, [radius; 4], palette.track);
    if total > 0 && done > 0 {
        let width = i64::from(area.width) * done.min(total) as i64 / total as i64;
        let width = i32::try_from(width).unwrap_or(area.width).max(area.height);
        canvas.fill_rounded(Rect { width, ..area }, [radius; 4], palette.accent);
    }
}

/// Measures text on a DC exactly as the painters draw it.
pub struct DcMeasure<'a> {
    pub dc: HDC,
    pub theme: &'a Theme,
}

impl Measure for DcMeasure<'_> {
    fn width(&self, font: Font, text: &str) -> i32 {
        let shown = font.shown(text);
        extent(self.dc, self.theme.face(font, &shown), &shown)
    }

    fn line(&self, font: Font) -> i32 {
        self.theme.face(font, "A").height
    }
}

/// Measures text on the window's own DC, for the layout.
pub struct WindowMeasure<'a> {
    window: HWND,
    measure: DcMeasure<'a>,
}

impl<'a> WindowMeasure<'a> {
    pub fn new(window: HWND, theme: &'a Theme) -> Self {
        // SAFETY: the window's DC is released when the measure is dropped.
        let dc = unsafe { GetDC(window) };
        Self {
            window,
            measure: DcMeasure { dc, theme },
        }
    }
}

impl Drop for WindowMeasure<'_> {
    fn drop(&mut self) {
        // SAFETY: `new` got this DC for this window.
        unsafe { ReleaseDC(self.window, self.measure.dc) };
    }
}

impl Measure for WindowMeasure<'_> {
    fn width(&self, font: Font, text: &str) -> i32 {
        self.measure.width(font, text)
    }

    fn line(&self, font: Font) -> i32 {
        self.measure.line(font)
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, GdiFlush,
    };

    use super::*;

    // DT_RIGHT with SetTextCharacterExtra is unreliable: in the window it placed the tracked word by its untracked
    // width, so a row's FOUND ran past the panel edge and lost its D.
    #[test]
    fn right_aligned_tracked_text_ends_its_ink_at_the_right_edge() {
        const WIDTH: i32 = 120;
        const HEIGHT: i32 = 40;
        let theme = Theme::new(96);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: WIDTH,
                biHeight: -HEIGHT,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a DIB section of the size above, zeroed (black) by GDI, read only after GdiFlush, freed at the end.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let previous = SelectObject(dc, bitmap);
            let right = WIDTH - 10;
            let width = DcMeasure { dc, theme: &theme }.width(Font::State, "Found");
            let rect = RECT {
                left: right - width,
                top: 0,
                right,
                bottom: HEIGHT,
            };
            label(dc, &rect, Kind::State(Tone::Good), &theme, "Found");
            GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), (WIDTH * HEIGHT) as usize);
            let inked =
                |x: i32| (0..HEIGHT).any(|y| pixels[(y * WIDTH + x) as usize] & 0xff_ffff != 0);
            let first = (0..WIDTH).find(|&x| inked(x)).expect("the word is drawn");
            let last = (0..WIDTH).rev().find(|&x| inked(x)).unwrap_or(first);
            // A pixel of ClearType fringe may reach the edge; the ink itself ends there.
            assert!(
                (right - 4..=right).contains(&last),
                "ink ends at {last}, the edge is {right}"
            );
            // Tracking must be applied: on a memory DC, DT_RIGHT drew the word without it (38 px of ink instead of 42).
            let tracking = theme.face(Font::State, "FOUND").tracking;
            assert!(
                last - first + 1 >= width - tracking - 2,
                "ink {first}..={last} for a word {width} px wide"
            );
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
    }

    // The running action's "now" line and its count start empty. Handed to DrawTextW, the empty buffer's dangling
    // pointer would crash the window with 0xC0000005.
    #[test]
    fn every_text_kind_paints_and_measures_empty_text() {
        let theme = Theme::new(96);
        let rect = RECT {
            left: 0,
            top: 0,
            right: 200,
            bottom: 40,
        };
        // SAFETY: a memory DC with a screen-compatible bitmap selected, both freed at the end.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, rect.right, rect.bottom);
            ReleaseDC(std::ptr::null_mut(), screen);
            let previous = SelectObject(dc, bitmap);
            for kind in [
                Kind::Lead,
                Kind::Section,
                Kind::Label,
                Kind::Value,
                Kind::State(Tone::Good),
                Kind::Paragraph,
                Kind::Notice,
                Kind::Summary,
                Kind::Now,
                Kind::Count,
                Kind::Credit,
            ] {
                label(dc, &rect, kind, &theme, "");
            }
            step(dc, &rect, &theme, "", Mark::Now);
            assert_eq!(DcMeasure { dc, theme: &theme }.width(Font::Note, ""), 0);
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
    }
}
