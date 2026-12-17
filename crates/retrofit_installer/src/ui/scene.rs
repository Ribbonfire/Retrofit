//! The window background, drawn once per layout into an offscreen bitmap.
//!
//! The scene holds the band, the header with the nut and the name, the step tabs, the panel with the game's two
//! rounded corners, and the layout's decorations (dividers, the notice box, the badge, the details frame). The window
//! paints its background from it, and each control copies the part behind it before drawing itself, so rounded shapes
//! stay intact under every control.

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, MapWindowPoints, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::Graphics::GdiPlus::PointF;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use super::layout::{
    self, CLIENT, Decor, HEADER, Layout, MARGIN, Measure, PANEL_TOP, Rect, TAB_GAP, TAB_HEIGHT,
    TAB_TOP,
};
use super::paint::{self, DcMeasure, caps_top, fill, win_rect};
use super::shapes::{Canvas, Fill};
use super::theme::{Font, Theme, scale, spec};
use crate::game_language::GameLanguage;
use crate::payload;

/// The second tab, shown after every action.
const DONE: &str = "Done";
const WORDMARK: &str = "RETROFIT";
const TAGLINE: &str = "Upgrades for Scrap Mechanic";

pub struct Scene {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

impl Scene {
    /// Draws `layout` for `window`'s client area. Returns None when GDI cannot allocate the bitmap.
    pub fn new(window: HWND, layout: &Layout, theme: &Theme, version: &str) -> Option<Self> {
        let mut client = RECT::default();
        // SAFETY: a memory DC and a bitmap the size of the client area, owned by the scene and freed with it.
        let scene = unsafe {
            GetClientRect(window, &mut client);
            let screen = GetDC(window);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            ReleaseDC(window, screen);
            if dc.is_null() || bitmap.is_null() {
                if !dc.is_null() {
                    DeleteDC(dc);
                }
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                return None;
            }
            let previous = SelectObject(dc, bitmap);
            Self {
                dc,
                bitmap,
                previous,
            }
        };
        draw(scene.dc, &client, layout, theme, version);
        Some(scene)
    }

    /// Copies the scene behind `rect` of the client area onto `dc` at (`x`, `y`).
    pub fn copy(&self, dc: HDC, x: i32, y: i32, rect: &RECT) {
        // SAFETY: both DCs are live; any part of the source outside the scene's bitmap reads nothing.
        unsafe {
            BitBlt(
                dc,
                x,
                y,
                rect.right - rect.left,
                rect.bottom - rect.top,
                self.dc,
                rect.left,
                rect.top,
                SRCCOPY,
            );
        }
    }

    /// Copies the scene behind `control` onto its DC, whose origin is the control's client-area corner.
    pub fn copy_behind(&self, dc: HDC, control: HWND, dialog: HWND) {
        let mut rect = RECT::default();
        // SAFETY: reads the control's client rectangle into a local and maps it into the dialog's client area.
        unsafe {
            GetClientRect(control, &mut rect);
            MapWindowPoints(control, dialog, (&raw mut rect).cast::<POINT>(), 2);
        }
        self.copy(dc, 0, 0, &rect);
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        // SAFETY: the DC and bitmap come from `new`; the bitmap is deselected before both are freed.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn draw(dc: HDC, client: &RECT, layout: &Layout, theme: &Theme, version: &str) {
    let palette = &theme.palette;
    let s = |value| theme.scale(value);
    fill(dc, client, palette.band);
    let tabs = tab_rects(dc, layout, theme);
    // GDI+ shapes go first, and the GDI+ graphics object is gone before GDI draws on the same DC.
    if let Some(canvas) = Canvas::on(dc) {
        nut(&canvas, theme);
        for (at, (rect, _)) in tabs.iter().enumerate() {
            if at == active(layout) {
                let fill = Fill::Gradient {
                    top: palette.tab_top,
                    bottom: palette.tab_bottom,
                };
                canvas.tab(*rect, s(5) as f32, fill, None);
            } else {
                let frame = Some((palette.tab_line, s(1) as f32));
                canvas.tab(*rect, s(5) as f32, Fill::Flat(palette.tab), frame);
            }
        }
        let panel = Rect {
            x: 0,
            y: s(PANEL_TOP),
            width: client.right,
            height: s(CLIENT.1 - layout::FOOTER) - s(PANEL_TOP),
        };
        let radius = s(18) as f32;
        canvas.fill_rounded(panel, [0.0, radius, 0.0, radius], palette.panel);
        for decor in &layout.decor {
            if let Decor::Badge(rect) = decor {
                badge(&canvas, theme, *rect);
            }
        }
    }
    for decor in &layout.decor {
        match *decor {
            Decor::Line(rect) => fill(dc, &win_rect(rect), palette.line),
            Decor::Notice(rect) => {
                fill(dc, &win_rect(rect), palette.notice);
                let edge = Rect {
                    width: s(3),
                    ..rect
                };
                fill(dc, &win_rect(edge), palette.error);
            }
            Decor::Field(rect) => {
                fill(dc, &win_rect(rect), palette.line);
                let one = s(1);
                let inner = Rect {
                    x: rect.x + one,
                    y: rect.y + one,
                    width: rect.width - 2 * one,
                    height: rect.height - 2 * one,
                };
                fill(dc, &win_rect(inner), palette.band);
            }
            Decor::Badge(_) => {}
        }
    }
    header(dc, theme, version);
    for (at, (rect, label)) in tabs.iter().enumerate() {
        let rgb = if at == active(layout) {
            palette.on_accent
        } else {
            palette.muted
        };
        paint::centred(dc, theme, Font::Tab, rgb, label, *rect);
    }
}

// The highlighted tab: the action until it has run, then Done.
const fn active(layout: &Layout) -> usize {
    if layout.tab.done { 1 } else { 0 }
}

fn tab_rects(dc: HDC, layout: &Layout, theme: &Theme) -> Vec<(Rect, &'static str)> {
    let measure = DcMeasure { dc, theme };
    let mut x = theme.scale(MARGIN);
    [layout.tab.action, DONE]
        .into_iter()
        .map(|label| {
            let width = layout::tab_width(&measure, theme.dpi, label);
            let rect = Rect {
                x,
                y: theme.scale(TAB_TOP),
                width,
                height: theme.scale(TAB_HEIGHT),
            };
            x += width + theme.scale(TAB_GAP);
            (rect, label)
        })
        .collect()
}

// The nut from the app icon, 24 pixels wide so its vertical edges sit on whole pixels. Only the yellow is drawn: the
// icon's dark outline would vanish against the band.
fn nut(canvas: &Canvas, theme: &Theme) {
    const WIDTH: i32 = 24;
    // In the icon drawing's units: the hexagon the rounded corners sit on, the corner radius, and the hole radius.
    const RADIUS: f32 = 69.0;
    const CORNER: f32 = 8.0;
    const HOLE: f32 = 35.0;

    let half_width = RADIUS * 30f32.to_radians().cos() + CORNER;
    let unit = theme.scale(WIDTH) as f32 / (2.0 * half_width);
    let cx = theme.scale(MARGIN) as f32 + theme.scale(30) as f32 / 2.0;
    let cy = theme.scale(HEADER) as f32 / 2.0;
    let hexagon: [PointF; 6] = std::array::from_fn(|corner| {
        let (sin, cos) = (60.0 * corner as f32 - 90.0).to_radians().sin_cos();
        PointF {
            X: cx + RADIUS * unit * cos,
            Y: cy + RADIUS * unit * sin,
        }
    });
    let [first, .., last] = hexagon;
    canvas.fill_polygon(&hexagon, theme.palette.mark);
    for edge in hexagon.windows(2).chain([[last, first].as_slice()]) {
        canvas.stroke(edge, 2.0 * CORNER * unit, theme.palette.mark);
    }
    canvas.fill_circle(cx, cy, 2.0 * HOLE * unit, theme.palette.band);
}

// The done page's badge: a check mark, designed on a 16-unit grid and drawn 30 pixels wide, in a yellow circle.
fn badge(canvas: &Canvas, theme: &Theme, rect: Rect) {
    let (cx, cy) = (
        rect.x as f32 + rect.width as f32 / 2.0,
        rect.y as f32 + rect.height as f32 / 2.0,
    );
    canvas.fill_circle(cx, cy, rect.width as f32, theme.palette.accent);
    let unit = theme.scale(30) as f32 / 16.0;
    let point = |x: f32, y: f32| PointF {
        X: cx + (x - 8.0) * unit,
        Y: cy + (y - 8.0) * unit,
    };
    let points = [point(3.0, 8.6), point(6.4, 12.0), point(13.0, 4.6)];
    canvas.stroke(&points, 2.4 * unit, theme.palette.on_accent);
}

// The name, letter-spaced like the game's OPTIONS heading, with the version beside it on the same baseline and both
// sets of capitals centred on the nut. The tagline sits at the right edge, centred the same way.
fn header(dc: HDC, theme: &Theme, version: &str) {
    let recipient = payload::test_recipient();
    header_with(
        dc,
        theme,
        version,
        recipient.as_ref().map(|name| name.as_deref()),
        GameLanguage::from_system_ui(),
    );
}

fn header_with(
    dc: HDC,
    theme: &Theme,
    version: &str,
    recipient: Option<Option<&str>>,
    language: GameLanguage,
) {
    let palette = &theme.palette;
    let measure = DcMeasure { dc, theme };
    let s = |value| theme.scale(value);
    let centre = s(HEADER) / 2;
    let wordmark = theme.face(Font::Wordmark, WORDMARK);
    let top = caps_top(wordmark, centre);
    let x = s(MARGIN) + s(30) + s(12);
    paint::line(dc, theme, Font::Wordmark, palette.text, WORDMARK, x, top);
    // Pull the version 0.2 em closer to offset the tracking after the name's last letter.
    let size = scale(spec(Font::Wordmark).size, theme.dpi);
    let version_x = x + measure.width(Font::Wordmark, WORDMARK) - (size * 2 + 5) / 10 + s(12);
    let version_face = theme.face(Font::Version, version);
    let baseline = top + wordmark.ascent;
    paint::line(
        dc,
        theme,
        Font::Version,
        palette.muted,
        version,
        version_x,
        baseline - version_face.ascent,
    );
    let right = s(CLIENT.0 - MARGIN);
    let at_right = |font: Font, rgb: u32, text: &str, centre: i32| {
        let face = theme.face(font, &font.shown(text));
        let x = right - measure.width(font, text);
        paint::line(dc, theme, font, rgb, text, x, caps_top(face, centre));
    };
    // A test build replaces the tagline with one line, in the system's game language, naming whom the build is for
    // and asking not to share it. It uses the game's yellow like the core's menu line, and the note font so long
    // names fit beside the version.
    let Some(recipient) = recipient else {
        at_right(Font::Tagline, palette.muted, TAGLINE, centre);
        return;
    };
    let room = right - (version_x + measure.width(Font::Version, version) + s(24));
    let fits = |line: &str| measure.width(Font::Note, line) <= room;
    let line = fitted(language, recipient, fits);
    at_right(Font::Note, palette.accent, &line, centre);
}

// The test build's header line with as much of `name` as fits: the whole name, else a shortened one with an ellipsis,
// else no name.
fn fitted(language: GameLanguage, name: Option<&str>, fits: impl Fn(&str) -> bool) -> String {
    let Some(name) = name else {
        return language.test_tagline(None);
    };
    let whole = language.test_tagline(Some(name));
    if fits(&whole) {
        return whole;
    }
    let chars: Vec<char> = name.chars().collect();
    (1..chars.len())
        .rev()
        .map(|kept| {
            let short: String = chars[..kept].iter().collect();
            language.test_tagline(Some(&format!("{}…", short.trim_end())))
        })
        .find(|line| fits(line))
        .unwrap_or_else(|| language.test_tagline(None))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use retrofit_installer::plan::Action;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, GdiFlush,
    };
    use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODT_BUTTON};

    use super::*;
    use crate::pages::{self, Choice, Command, Credit, Page, Row, Source, State, Tab, Working};
    use crate::subscription::{ItemState, Subscription};
    use crate::ui::Screen;
    use crate::ui::layout::{Element, Kind, Mark};
    use crate::ui::paint::Look;
    use crate::ui::shapes::Gdiplus;

    fn command(choice: Choice, label: &str, changes: usize) -> Command {
        Command {
            choice,
            label: label.to_owned(),
            note: (1..=changes).map(|at| format!("Change {at}")).collect(),
        }
    }

    fn status(action: &'static str, lead: &str, commands: Vec<Command>, source: Source) -> Screen {
        let row = |label, value: &str, state| Row {
            label,
            value: value.to_owned(),
            state,
        };
        Screen::Page(Page {
            tab: Tab {
                action,
                done: false,
            },
            lead: lead.to_owned(),
            notice: None,
            rows: vec![
                row(
                    "Scrap Mechanic",
                    r"D:\Steam\steamapps\common\Scrap Mechanic",
                    Some(State::Found),
                ),
                row("Mod loader", "SM-DLL-Injector", Some(State::InPlace)),
                row(
                    "Retrofit",
                    "0.3.1, installed by this setup",
                    Some(State::Update),
                ),
            ],
            paragraphs: Vec::new(),
            commands,
            credit: Some(Credit {
                text: "Includes SM-DLL-Injector by QuestionableM, GPL-3.0",
                source,
            }),
        })
    }

    const ITEM: u64 = 3_800_956_062;

    fn found(state: ItemState) -> Subscription {
        Subscription { item: ITEM, state }
    }

    // Retrofit installed without a Workshop subscription: four rows, with Subscribe offered beside Uninstall.
    fn unsubscribed_status() -> Screen {
        let Screen::Page(mut page) = status(
            "Subscribe",
            "Retrofit 0.4.0 is installed",
            vec![
                Command {
                    choice: Choice::Subscribe,
                    label: pages::SUBSCRIBE_ON_STEAM.to_owned(),
                    note: Vec::new(),
                },
                command(Choice::Run(Action::Uninstall), "Uninstall", 8),
            ],
            Source::Link("its source code"),
        ) else {
            unreachable!("status is a page")
        };
        page.rows[2].value = "0.4.0, installed by this setup".to_owned();
        page.rows[2].state = Some(State::InPlace);
        page.rows.push(Row {
            label: "Steam Workshop",
            value: pages::NOT_SUBSCRIBED.to_owned(),
            state: Some(State::Missing),
        });
        page.paragraphs.push(
            "Retrofit runs only while you are subscribed to its Steam Workshop item.".to_owned(),
        );
        Screen::Page(page)
    }

    // One screen per distinct layout: a single command, three buttons with the credit beside them or at the panel's
    // foot, the credit written out as text, the badge, a notice, the running action, and the Workshop pages.
    fn screens() -> Vec<(&'static str, Screen)> {
        let link = || Source::Link("its source code");
        let uninstall = || command(Choice::Run(Action::Uninstall), "Uninstall", 8);
        let install = |label, changes| command(Choice::Run(Action::Install), label, changes);
        let version = "0.4.0".parse().expect("a version");
        vec![
            (
                "install",
                status(
                    "Install",
                    "Install Retrofit 0.4.0?",
                    vec![install("Install", 9)],
                    link(),
                ),
            ),
            (
                "update",
                status(
                    "Update",
                    "Update Retrofit 0.3.1 to 0.4.0?",
                    vec![install("Update", 4), uninstall()],
                    link(),
                ),
            ),
            (
                "newer",
                status(
                    "Install",
                    "Replace Retrofit 0.10.0 with the older 0.4.0?",
                    vec![install("Install the older version", 6), uninstall()],
                    link(),
                ),
            ),
            (
                "elevated-newer",
                status(
                    "Install",
                    "Replace Retrofit 0.10.0 with the older 0.4.0?",
                    vec![install("Install the older version", 6), uninstall()],
                    Source::Text("source: github.com/QuestionableM/SM-DLL-Injector".to_owned()),
                ),
            ),
            (
                "done",
                Screen::Page(pages::done(
                    "Update",
                    Action::Install,
                    version,
                    &["retrofit.ini is kept: the settings in it stay as they are.".to_owned()],
                )),
            ),
            (
                "running",
                Screen::Page(pages::running("Install", Action::Install)),
            ),
            ("unsubscribed-status", unsubscribed_status()),
            (
                "subscribe",
                Screen::Page(pages::subscribe(
                    version,
                    found(ItemState::Absent),
                    &["retrofit.ini is kept: the settings in it stay as they are.".to_owned()],
                    false,
                )),
            ),
            (
                "elevated-subscribe",
                Screen::Page(pages::subscribe(
                    version,
                    found(ItemState::Refused),
                    &[],
                    true,
                )),
            ),
            (
                "subscribed",
                Screen::Page(pages::subscribed("Subscribe", version, &[], ITEM, false)),
            ),
            ("skipped", Screen::Page(pages::unsubscribed(version, ITEM))),
            (
                "working",
                Screen::Working(Working {
                    tab: Tab {
                        action: "Install",
                        done: false,
                    },
                    lead: "Installing Retrofit 0.4.0".to_owned(),
                    steps: (1..=9)
                        .map(|at| format!(r"Write DLLModules\file{at}.dll"))
                        .collect(),
                    done: 5,
                    now: Some(r"Write DLLModules\file6.dll".to_owned()),
                }),
            ),
        ]
    }

    // Paints a control onto the scene the way the window does: a button as WM_DRAWITEM paints it, a text control as
    // its WM_PAINT does, and the step list scrolled to the current step.
    fn paint_element(
        dc: HDC,
        theme: &Theme,
        layout: &Layout,
        element: &Element,
        working: Option<&Working>,
    ) {
        let rect = win_rect(element.rect);
        match element.kind {
            Kind::Button { .. } | Kind::Link | Kind::Toggle => {
                let item = DRAWITEMSTRUCT {
                    CtlType: ODT_BUTTON,
                    hDC: dc,
                    rcItem: rect,
                    ..Default::default()
                };
                let look = Look {
                    hover: false,
                    default_now: element.id == layout.default,
                };
                paint::button(&item, element.kind, theme, &element.text, look);
            }
            Kind::Progress { done, total } => paint::progress(dc, &rect, theme, done, total),
            Kind::Steps { item } => {
                let Some(working) = working else { return };
                let first = working.done.saturating_sub(2);
                for (row, at) in (first..working.steps.len()).enumerate() {
                    let top = rect.top + i32::try_from(row).expect("few") * item;
                    if top + item > rect.bottom {
                        break;
                    }
                    let line = RECT {
                        top,
                        bottom: top + item,
                        ..rect
                    };
                    paint::step(dc, &line, theme, &working.steps[at], Mark::of(working, at));
                }
            }
            // In the window the system edit control draws the details; this mimics its font and margins.
            Kind::Details { .. } => {
                let face = theme.face(Font::Note, &element.text);
                let margin = theme.scale(8);
                for (at, line) in element.text.split("\r\n").enumerate() {
                    let top = rect.top + margin / 2 + i32::try_from(at).expect("few") * face.height;
                    if top + face.height > rect.bottom {
                        break;
                    }
                    paint::line(
                        dc,
                        theme,
                        Font::Note,
                        theme.palette.body,
                        line,
                        rect.left + margin,
                        top,
                    );
                }
            }
            Kind::Name => {}
            _ => paint::label(dc, &rect, element.kind, theme, &element.text),
        }
    }

    // Writes a 32-bit top-down BMP, which any viewer opens, without pulling in an image crate.
    fn save_bmp(path: &Path, pixels: &[u32], width: i32, height: i32) {
        let size = u32::try_from(pixels.len() * 4).expect("a window's pixels");
        let mut bytes = Vec::with_capacity(54 + pixels.len() * 4);
        bytes.extend_from_slice(b"BM");
        for value in [54 + size, 0, 54, 40] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&(-height).to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        for value in [0, size, 2835, 2835, 0, 0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for pixel in pixels {
            bytes.extend_from_slice(&pixel.to_le_bytes());
        }
        std::fs::write(path, bytes).expect("the render is written");
    }

    #[test]
    fn a_test_build_s_header_shortens_a_long_name_and_drops_one_that_cannot_fit() {
        let within = |most: usize| move |line: &str| line.chars().count() <= most;
        let whole = GameLanguage::English.test_tagline(Some("Tester1"));
        assert_eq!(
            fitted(GameLanguage::English, Some("Tester1"), within(100)),
            whole
        );
        // "Test build for " and " · do not share" are 30 characters together.
        assert_eq!(
            fitted(
                GameLanguage::English,
                Some("Tester1 Second"),
                within(30 + 6)
            ),
            "Test build for Teste… · do not share"
        );
        // A cut that ends in a space drops it before the ellipsis.
        assert_eq!(
            fitted(
                GameLanguage::English,
                Some("Tester1 Second"),
                within(30 + 8)
            ),
            "Test build for Tester1… · do not share"
        );
        // Works with non-Latin game languages too.
        assert_eq!(
            fitted(
                GameLanguage::Russian,
                Some("Tester1 Second"),
                within(34 + 6)
            ),
            "Тестовая сборка для Teste… · не делиться"
        );
        assert_eq!(
            fitted(GameLanguage::English, Some("Tester1"), within(10)),
            GameLanguage::English.test_tagline(None)
        );
        assert_eq!(
            fitted(GameLanguage::English, None, within(100)),
            GameLanguage::English.test_tagline(None)
        );
    }

    // Renders a test build's header offscreen in each game language at 100 and 150 %, for visual review:
    //   RETROFIT_RENDER_DIR=<folder> cargo test -p retrofit_installer --bin retrofit-setup renders_test_build_headers -- --ignored
    #[test]
    #[ignore = "writes images for a person to look at"]
    fn renders_test_build_headers() {
        let folder =
            std::env::var_os("RETROFIT_RENDER_DIR").expect("RETROFIT_RENDER_DIR names the folder");
        let _gdiplus = Gdiplus::start();
        let cases = [
            ("en", GameLanguage::English),
            ("ptbr", GameLanguage::Brazilian),
            ("zh", GameLanguage::Chinese),
            ("fr", GameLanguage::French),
            ("de", GameLanguage::German),
            ("it", GameLanguage::Italian),
            ("ja", GameLanguage::Japanese),
            ("ko", GameLanguage::Korean),
            ("pl", GameLanguage::Polish),
            ("ru", GameLanguage::Russian),
            ("es", GameLanguage::Spanish),
        ];
        for dpi in [96, 144] {
            let theme = Theme::new(dpi);
            let width = scale(CLIENT.0, dpi);
            let height = scale(HEADER, dpi);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            for (tag, language) in cases {
                // SAFETY: a DIB section of the header's size on a memory DC, read after GdiFlush and freed at the end.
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
                    let rect = RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    };
                    fill(dc, &rect, theme.palette.band);
                    if let Some(canvas) = Canvas::on(dc) {
                        nut(&canvas, &theme);
                    }
                    header_with(dc, &theme, "0.5.5", Some(Some("Tester1")), language);
                    GdiFlush();
                    let count = usize::try_from(width * height).expect("a header's pixels");
                    let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), count);
                    save_bmp(
                        &Path::new(&folder).join(format!("header-{dpi}-{tag}.bmp")),
                        pixels,
                        width,
                        height,
                    );
                    SelectObject(dc, previous);
                    DeleteObject(bitmap);
                    DeleteDC(dc);
                }
            }
        }
    }

    // Renders the client area offscreen at 100, 125 and 150 % with the window's own painters, to review scales a
    // 96-dpi monitor cannot show:
    //   RETROFIT_RENDER_DIR=<folder> cargo test -p retrofit_installer --bin retrofit-setup renders -- --ignored
    #[test]
    #[ignore = "writes images for a person to look at"]
    fn renders_each_screen_at_three_scales() {
        let folder =
            std::env::var_os("RETROFIT_RENDER_DIR").expect("RETROFIT_RENDER_DIR names the folder");
        let _gdiplus = Gdiplus::start();
        for dpi in [96, 120, 144] {
            let theme = Theme::new(dpi);
            let (width, height) = (scale(CLIENT.0, dpi), scale(CLIENT.1, dpi));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            for (name, screen) in screens() {
                // SAFETY: a DIB section of the client area's size on a memory DC, read after GdiFlush and freed at the
                // end.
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
                    let layout =
                        layout::layout(&screen, false, &DcMeasure { dc, theme: &theme }, dpi);
                    let client = RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    };
                    draw(dc, &client, &layout, &theme, "0.4.0");
                    let working = match &screen {
                        Screen::Working(working) => Some(working),
                        Screen::Page(_) => None,
                    };
                    for element in &layout.elements {
                        paint_element(dc, &theme, &layout, element, working);
                    }
                    GdiFlush();
                    let count = usize::try_from(width * height).expect("a window's pixels");
                    let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), count);
                    save_bmp(
                        &Path::new(&folder).join(format!("{dpi}-{name}.bmp")),
                        pixels,
                        width,
                        height,
                    );
                    SelectObject(dc, previous);
                    DeleteObject(bitmap);
                    DeleteDC(dc);
                }
            }
        }
    }
}
