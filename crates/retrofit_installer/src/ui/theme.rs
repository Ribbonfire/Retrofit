//! The window's colours and fonts.
//!
//! The colours are sampled from the game's Options screen, or taken from the system when high contrast is on. The
//! fonts are Bahnschrift faces created for one DPI, each with its tracking and cap height. Bahnschrift has no font
//! link, so Segoe UI stands in for any string it lacks a glyph for: a path in another script, a mod's name, or
//! Windows' own error text.

use std::borrow::Cow;

use windows_sys::Win32::Foundation::COLORREF;
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, CreateFontIndirectW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_QUALITY,
    DeleteObject, FIXED, GDI_ERROR, GGO_METRICS, GLYPHMETRICS, GLYPHSET, GetDC,
    GetFontUnicodeRanges, GetGlyphOutlineW, GetSysColor, GetTextFaceW, GetTextMetricsW, HBRUSH,
    HDC, HFONT, LOGFONTW, MAT2, ReleaseDC, SelectObject, TEXTMETRICW,
};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Shell::{
    SHGSI_ICON, SHGSI_SMALLICON, SHGetStockIconInfo, SHSTOCKICONINFO, SIID_SHIELD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
};

/// Every colour the window draws with, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The title bar, header, tab row and footer, drawn as one band without a seam.
    pub band: u32,
    /// The panel behind the page.
    pub panel: u32,
    /// Row dividers and the details box's frame.
    pub line: u32,
    /// A button's frame, and the same frame under the pointer.
    pub frame: u32,
    pub frame_hover: u32,
    pub tab: u32,
    pub tab_line: u32,
    /// The current step's tab: the game's yellow, a shade lighter at the top.
    pub tab_top: u32,
    pub tab_bottom: u32,
    pub text: u32,
    /// Paragraphs and row labels.
    pub body: u32,
    pub muted: u32,
    /// The game's yellow, used for good news, the count and the step marks.
    pub accent: u32,
    pub on_accent: u32,
    /// The nut in the header, in the icon's own yellow.
    pub mark: u32,
    /// The default (Enter) button, in the game's selected style.
    pub primary_fill: u32,
    pub primary_hover: u32,
    pub primary_text: u32,
    pub cap: u32,
    pub cap_text: u32,
    pub cap_primary: u32,
    pub cap_primary_text: u32,
    /// A key cap whose key is currently inactive.
    pub cap_off: u32,
    pub disabled: u32,
    pub error: u32,
    pub notice: u32,
    pub track: u32,
    pub link: u32,
    pub high_contrast: bool,
}

impl Palette {
    pub const GAME: Self = Self {
        band: 0x1d1e21,
        panel: 0x25272b,
        line: 0x3a3b3e,
        frame: 0x767676,
        frame_hover: 0xa8a8a8,
        tab: 0x19191c,
        tab_line: 0x35373c,
        tab_top: 0xffd74f,
        tab_bottom: 0xffcb40,
        text: 0xf2f2f2,
        body: 0xc2c2c2,
        muted: 0x949494,
        accent: 0xffd24a,
        on_accent: 0x1c1c1e,
        mark: 0xffc62e,
        primary_fill: 0x3a3626,
        primary_hover: 0x4a4431,
        primary_text: 0xffd24a,
        cap: 0xe9e9e9,
        cap_text: 0x1c1c1e,
        cap_primary: 0xffd24a,
        cap_primary_text: 0x1c1c1e,
        cap_off: 0x3a3b3e,
        disabled: 0x6f6f73,
        error: 0xff7a5c,
        notice: 0x2d2626,
        track: 0x141517,
        link: 0xc2c2c2,
        high_contrast: false,
    };

    /// The system's high-contrast colours, each used on the background Windows pairs it with.
    fn system() -> Self {
        let window = system_colour(COLOR_WINDOW);
        let text = system_colour(COLOR_WINDOWTEXT);
        let highlight = system_colour(COLOR_HIGHLIGHT);
        let on_highlight = system_colour(COLOR_HIGHLIGHTTEXT);
        let gray = system_colour(COLOR_GRAYTEXT);
        Self {
            band: window,
            panel: window,
            line: text,
            frame: text,
            frame_hover: highlight,
            tab: window,
            tab_line: text,
            tab_top: highlight,
            tab_bottom: highlight,
            text,
            body: text,
            muted: text,
            accent: text,
            on_accent: on_highlight,
            mark: text,
            primary_fill: highlight,
            primary_hover: highlight,
            primary_text: on_highlight,
            cap: text,
            cap_text: window,
            cap_primary: on_highlight,
            cap_primary_text: highlight,
            cap_off: gray,
            disabled: gray,
            error: text,
            notice: window,
            track: gray,
            link: system_colour(COLOR_HOTLIGHT),
            high_contrast: true,
        }
    }

    /// Returns the palette for the current system settings.
    pub fn current() -> Self {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        // SAFETY: the struct is live with its size field set; a failed call leaves the flags clear.
        unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&raw mut contrast).cast(),
                0,
            );
        }
        if contrast.dwFlags & HCF_HIGHCONTRASTON == 0 {
            Self::GAME
        } else {
            Self::system()
        }
    }
}

fn system_colour(index: i32) -> u32 {
    // SAFETY: a plain query with no pointers.
    let colour = unsafe { GetSysColor(index) };
    ((colour & 0xff) << 16) | (colour & 0xff00) | ((colour >> 16) & 0xff)
}

/// Converts `rgb` (0xRRGGBB) to GDI's COLORREF (0x00BBGGRR).
pub const fn colorref(rgb: u32) -> COLORREF {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff)
}

/// Scales `value` device-independent pixels to `dpi`, rounded to the nearest pixel.
pub fn scale(value: i32, dpi: u32) -> i32 {
    let dpi = i32::try_from(dpi).unwrap_or(96);
    (value * dpi + 48).div_euclid(96)
}

/// The window's text styles, by role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Wordmark,
    Version,
    Tagline,
    Tab,
    Lead,
    Section,
    /// Row labels and values, paragraphs.
    Body,
    /// A row's state word.
    State,
    /// The details line, notices, the step list and the "what happens now" text.
    Note,
    Count,
    Credit,
    Button,
    Cap,
}

const FONTS: [Font; 13] = [
    Font::Wordmark,
    Font::Version,
    Font::Tagline,
    Font::Tab,
    Font::Lead,
    Font::Section,
    Font::Body,
    Font::State,
    Font::Note,
    Font::Count,
    Font::Credit,
    Font::Button,
    Font::Cap,
];

/// A role's style: weight, size in device-independent pixels, tracking in thousandths of an em, and whether it is set
/// in capitals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub weight: i32,
    pub size: i32,
    pub tracking: i32,
    pub upper: bool,
}

pub const fn spec(font: Font) -> Spec {
    let (weight, size, tracking, upper) = match font {
        Font::Wordmark => (700, 22, 450, true),
        Font::Version => (600, 13, 80, false),
        Font::Tagline => (400, 11, 160, true),
        Font::Tab => (600, 13, 140, true),
        Font::Lead => (700, 22, 60, true),
        Font::Section => (600, 12, 140, true),
        Font::Body => (400, 14, 0, false),
        Font::State => (600, 12, 80, true),
        Font::Note => (400, 13, 0, false),
        Font::Count => (600, 13, 0, false),
        Font::Credit => (400, 11, 0, false),
        Font::Button => (700, 14, 60, true),
        Font::Cap => (700, 10, 40, true),
    };
    Spec {
        weight,
        size,
        tracking,
        upper,
    }
}

/// Returns the pixels `font` adds after every character at `dpi`, like CSS letter-spacing.
pub fn tracking(font: Font, dpi: u32) -> i32 {
    let spec = spec(font);
    (spec.tracking * scale(spec.size, dpi) + 500).div_euclid(1000)
}

/// Returns the line height of wrapped `font` text at `dpi` (145 %, 140 % for credits).
pub fn leading(font: Font, dpi: u32) -> i32 {
    let percent = if font == Font::Credit { 140 } else { 145 };
    (percent * scale(spec(font).size, dpi) + 50).div_euclid(100)
}

impl Font {
    /// Returns `text` as this role displays it, uppercased for roles set in capitals.
    pub fn shown(self, text: &str) -> Cow<'_, str> {
        if spec(self).upper {
            Cow::Owned(text.to_uppercase())
        } else {
            Cow::Borrowed(text)
        }
    }
}

/// A created font and its metrics, in device pixels.
#[derive(Debug)]
pub struct Face {
    pub font: HFONT,
    /// Added after every character, like CSS letter-spacing.
    pub tracking: i32,
    pub ascent: i32,
    /// The height of capitals above the baseline.
    pub cap: i32,
    /// Ascent plus descent: the line box of `line-height: normal`.
    pub height: i32,
}

// GDI face names for a weight. "Bahnschrift" holds Regular and Bold while SemiBold is a separate family; Segoe UI is
// split the same way.
fn faces(weight: i32) -> (&'static str, &'static str) {
    if weight == 600 {
        ("Bahnschrift SemiBold", "Segoe UI Semibold")
    } else {
        ("Bahnschrift", "Segoe UI")
    }
}

/// The palette, fonts, control brushes and UAC shield icon for one DPI.
pub struct Theme {
    pub dpi: u32,
    pub palette: Palette,
    /// For each role in declaration order, its Bahnschrift face followed by its Segoe UI face.
    faces: Vec<Face>,
    /// The UTF-16 ranges Bahnschrift has glyphs for, as (first, count). Empty when Bahnschrift is not installed.
    coverage: Vec<(u32, u32)>,
    band: HBRUSH,
    panel: HBRUSH,
    shield: HICON,
}

impl Theme {
    pub fn new(dpi: u32) -> Self {
        let palette = Palette::current();
        // SAFETY: the screen DC is released below, and each font is selected only while it is measured.
        let (faces, coverage) = unsafe {
            let dc = GetDC(std::ptr::null_mut());
            let faces: Vec<Face> = FONTS
                .iter()
                .flat_map(|font| {
                    let (own, stand_in) = faces(spec(*font).weight);
                    [own, stand_in].map(|face| made(dc, face, *font, dpi))
                })
                .collect();
            let coverage = coverage(dc, &faces[0]);
            ReleaseDC(std::ptr::null_mut(), dc);
            (faces, coverage)
        };
        let mut stock = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `stock` is live with its size field set; a failed call leaves its icon null.
        unsafe { SHGetStockIconInfo(SIID_SHIELD, SHGSI_ICON | SHGSI_SMALLICON, &mut stock) };
        // SAFETY: plain brush creation; the brushes are deleted with the theme.
        let (band, panel) = unsafe {
            (
                CreateSolidBrush(colorref(palette.band)),
                CreateSolidBrush(colorref(palette.panel)),
            )
        };
        Self {
            dpi,
            palette,
            faces,
            coverage,
            band,
            panel,
            shield: stock.hIcon,
        }
    }

    /// Returns the face to draw `text` in for `font`: Bahnschrift when it has every glyph, Segoe UI otherwise. `text`
    /// must already be in its displayed form, capitals included.
    pub fn face(&self, font: Font, text: &str) -> &Face {
        let at = font as usize * 2;
        if self.covers(text) {
            &self.faces[at]
        } else {
            &self.faces[at + 1]
        }
    }

    // Control characters such as line breaks and tabs draw no glyph, so multi-line details text stays in Bahnschrift.
    fn covers(&self, text: &str) -> bool {
        !self.coverage.is_empty()
            && text.encode_utf16().all(|unit| {
                let unit = u32::from(unit);
                unit < 0x20
                    || self
                        .coverage
                        .iter()
                        .any(|&(first, count)| unit >= first && unit < first + count)
            })
    }

    /// The background brush for read-only edit controls.
    pub fn band_brush(&self) -> HBRUSH {
        self.band
    }

    /// The background brush for the step list.
    pub fn panel_brush(&self) -> HBRUSH {
        self.panel
    }

    /// The administrator shield icon, or null if Windows did not provide one.
    pub fn shield(&self) -> HICON {
        self.shield
    }

    pub fn scale(&self, value: i32) -> i32 {
        scale(value, self.dpi)
    }
}

impl Drop for Theme {
    fn drop(&mut self) {
        // SAFETY: the theme created these objects, and the controls that used them are destroyed before it is dropped.
        unsafe {
            for face in &self.faces {
                DeleteObject(face.font);
            }
            DeleteObject(self.band);
            DeleteObject(self.panel);
            if !self.shield.is_null() {
                DestroyIcon(self.shield);
            }
        }
    }
}

// SAFETY (callers): `dc` is a live DC.
unsafe fn made(dc: HDC, face: &str, role: Font, dpi: u32) -> Face {
    let spec = spec(role);
    let size = scale(spec.size, dpi);
    let mut logfont = LOGFONTW {
        lfHeight: -size,
        lfWeight: spec.weight,
        lfCharSet: DEFAULT_CHARSET,
        // The system's smoothing setting (usually ClearType), the same as the edit controls and title bar use, so one
        // window never mixes two renderings.
        lfQuality: DEFAULT_QUALITY,
        ..Default::default()
    };
    for (slot, unit) in logfont
        .lfFaceName
        .iter_mut()
        .zip(face.encode_utf16().take(31))
    {
        *slot = unit;
    }
    // SAFETY: `logfont` is fully initialised above, and the font is selected on the caller's DC only while measured.
    unsafe {
        let font = CreateFontIndirectW(&logfont);
        let previous = SelectObject(dc, font);
        let mut metrics = TEXTMETRICW::default();
        GetTextMetricsW(dc, &mut metrics);
        // Cap height is the top of a hinted H at this size. OUTLINETEXTMETRIC's otmsCapEmHeight is not usable: for
        // Bahnschrift at 22 px it reports 11, the x-height.
        let one = FIXED { fract: 0, value: 1 };
        let identity = MAT2 {
            eM11: one,
            eM22: one,
            ..Default::default()
        };
        let mut glyph = GLYPHMETRICS::default();
        let measured = GetGlyphOutlineW(
            dc,
            u32::from('H'),
            GGO_METRICS,
            &mut glyph,
            0,
            std::ptr::null_mut(),
            &identity,
        );
        let cap = if measured != GDI_ERROR as u32 && glyph.gmptGlyphOrigin.y > 0 {
            glyph.gmptGlyphOrigin.y
        } else {
            metrics.tmAscent * 7 / 10
        };
        SelectObject(dc, previous);
        Face {
            font,
            tracking: tracking(role, dpi),
            ascent: metrics.tmAscent,
            cap,
            height: metrics.tmAscent + metrics.tmDescent,
        }
    }
}

// The ranges `face` has glyphs for. Empty when the font mapper substituted another family, i.e. Bahnschrift is not
// installed.
// SAFETY (callers): `dc` is a live DC.
unsafe fn coverage(dc: HDC, face: &Face) -> Vec<(u32, u32)> {
    // SAFETY: the face is selected only while it is read, and the glyph set goes into a buffer of the size GDI reports.
    unsafe {
        let previous = SelectObject(dc, face.font);
        let mut name = [0u16; 32];
        let length = GetTextFaceW(dc, name.len() as i32, name.as_mut_ptr());
        let named = String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or(0)]);
        let mut ranges = Vec::new();
        if named.trim_end_matches('\0').starts_with("Bahnschrift") {
            let size = GetFontUnicodeRanges(dc, std::ptr::null_mut()) as usize;
            if size >= size_of::<GLYPHSET>() {
                // u64 words keep the buffer aligned for GLYPHSET.
                let mut buffer = vec![0u64; size.div_ceil(8)];
                let set = buffer.as_mut_ptr().cast::<GLYPHSET>();
                if GetFontUnicodeRanges(dc, set) != 0 {
                    let count = (*set).cRanges as usize;
                    let first = (&raw const (*set).ranges)
                        .cast::<windows_sys::Win32::Graphics::Gdi::WCRANGE>();
                    for at in 0..count {
                        let range = *first.add(at);
                        ranges.push((u32::from(range.wcLow), u32::from(range.cGlyphs)));
                    }
                }
            }
        }
        SelectObject(dc, previous);
        ranges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_swap_into_gdi_order() {
        assert_eq!(colorref(0xffd24a), 0x004ad2ff);
    }

    #[test]
    fn the_font_list_follows_the_roles_declared_order() {
        for (at, font) in FONTS.iter().enumerate() {
            assert_eq!(*font as usize, at);
        }
    }

    #[test]
    fn sizes_scale_to_the_nearest_pixel() {
        assert_eq!(scale(24, 96), 24);
        assert_eq!(scale(24, 144), 36);
        assert_eq!(scale(13, 120), 16);
        assert_eq!(scale(1, 144), 2);
    }

    #[test]
    fn roles_in_capitals_are_shown_in_capitals() {
        assert_eq!(Font::Button.shown("Close"), "CLOSE");
        assert_eq!(Font::Body.shown("Close"), "Close");
    }

    // Uses the installed fonts; Bahnschrift ships with Windows 10 1709 and later.
    #[test]
    fn bahnschrift_covers_latin_and_hands_other_scripts_to_segoe_ui() {
        let theme = Theme::new(96);
        let latin = theme.face(Font::Body, r"D:\Steam\steamapps\common\Scrap Mechanic");
        let other = theme.face(Font::Body, r"D:\ゲーム\Scrap Mechanic");
        assert!(!std::ptr::eq(latin, other));
        // A line break is not a missing glyph, so multi-line details text stays in Bahnschrift.
        let lines = theme.face(
            Font::Note,
            "Make the DLLModules folder\r\nWrite retrofit.ini",
        );
        assert!(std::ptr::eq(lines, theme.face(Font::Note, "Make")));
        let wordmark = theme.face(Font::Wordmark, "RETROFIT");
        // Bahnschrift capitals are about 0.7 em, so 15 px at 22 px.
        assert!((14..=17).contains(&wordmark.cap), "{wordmark:?}");
        assert_eq!(wordmark.tracking, 10);
        assert!(wordmark.ascent > wordmark.cap);
    }
}
