//! Positions every element of a screen, in pixels at the window's DPI.
//!
//! Text is measured through `Measure`, so the tests lay out screens with a fake measure and no window. Elements are
//! listed in creation order, which is also the Tab order: the body top to bottom, then the footer left to right.
//! Things that are drawn but are not controls (dividers, the notice box, the badge, the details frame) are listed
//! separately as `Decor` for the scene, which also draws the header, the tabs and the panel.

use super::Screen;
use super::theme::{Font, leading, scale, tracking};
use super::wrap::wrap;
use crate::pages::{Choice, Command, Credit, Page, Source, Tab, Tone, Working};

/// The client area in device-independent pixels.
pub const CLIENT: (i32, i32) = (640, 440);
pub const HEADER: i32 = 52;
pub const TAB_TOP: i32 = 64;
pub const TAB_HEIGHT: i32 = 30;
pub const PANEL_TOP: i32 = TAB_TOP + TAB_HEIGHT;
pub const FOOTER: i32 = 64;
pub const MARGIN: i32 = 24;
/// The gap between tabs, and the horizontal padding around a tab's label.
pub const TAB_GAP: i32 = 6;
pub const TAB_PADDING: i32 = 30;
const BODY_TOP: i32 = PANEL_TOP + 16;
const BODY_PADDING_BOTTOM: i32 = 12;
const ROW_HEIGHT: i32 = 38;
// The smallest row height when rows have to shrink; centred row text still has room above and below.
const LEAST_ROW_HEIGHT: i32 = 30;
const LABEL_WIDTH: i32 = 128;
const GAP: i32 = 12;
const BADGE: i32 = 56;
const BUTTON_HEIGHT: i32 = 36;
const BUTTON_FRAME: i32 = 2;
// Height reserved for a details box when other text competes for the body: three lines plus margins.
const DETAILS_MIN: i32 = 76;

/// Windows' IDCANCEL, so the Close button, Esc and the title bar's X are one command.
pub const CLOSE: i32 = 2;
/// The injector's source link.
pub const LINK: i32 = 90;
/// Shows or hides the details of what each command changes.
pub const TOGGLE: i32 = 91;
/// The first command's button; the rest follow in page order.
pub const FIRST_COMMAND: i32 = 100;
pub const PROGRESS: i32 = 300;
pub const NOW: i32 = 301;
pub const COUNT: i32 = 302;
/// The details box, or the running action's step list, which holds the focus while the action runs.
pub const DETAILS: i32 = 303;
const FIRST_STATIC: i32 = 200;

pub trait Measure {
    /// The advance of `text` in `font` as displayed (uppercased where the role says so), tracking included.
    fn width(&self, font: Font, text: &str) -> i32;
    /// The height of one line of `font`: ascent plus descent.
    fn line(&self, font: Font) -> i32;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

/// The key shown on a button's key cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
}

impl Key {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Escape => "Esc",
            Self::Enter => "Enter",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Lead,
    Section,
    Label,
    Value,
    State(Tone),
    Paragraph,
    Notice,
    /// The line summarising how much the commands change, next to the details toggle.
    Summary,
    Toggle,
    /// The read-only box for long text, with a scroll bar only when the text is taller than the box.
    Details {
        scroll: bool,
    },
    Progress {
        done: usize,
        total: usize,
    },
    Now,
    Count,
    /// The running action's step list, with items `item` pixels tall.
    Steps {
        item: i32,
    },
    /// A hidden label that names the next control: an edit or list box takes its accessible name from the static just
    /// before it.
    Name,
    Credit,
    Link,
    Button {
        primary: bool,
        shield: bool,
        cap: Option<Key>,
    },
}

impl Kind {
    pub const fn font(self) -> Font {
        match self {
            Self::Lead => Font::Lead,
            Self::Section => Font::Section,
            Self::Label | Self::Value | Self::Paragraph => Font::Body,
            Self::State(_) => Font::State,
            Self::Notice
            | Self::Summary
            | Self::Toggle
            | Self::Details { .. }
            | Self::Progress { .. }
            | Self::Now
            | Self::Steps { .. }
            | Self::Name => Font::Note,
            Self::Count => Font::Count,
            Self::Credit | Self::Link => Font::Credit,
            Self::Button { .. } => Font::Button,
        }
    }

    /// The line height of wrapping text at `dpi`; None for single-line kinds.
    pub fn leading(self, measure: &dyn Measure, dpi: u32) -> Option<i32> {
        match self {
            Self::Lead => Some(measure.line(Font::Lead)),
            Self::Paragraph | Self::Notice | Self::Credit => Some(leading(self.font(), dpi)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub kind: Kind,
    pub id: i32,
    pub text: String,
    pub rect: Rect,
}

/// What the scene draws that is not a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decor {
    /// A one-pixel divider in the line colour.
    Line(Rect),
    /// A notice box, with a coloured edge on the left.
    Notice(Rect),
    /// The done page's check mark in a circle.
    Badge(Rect),
    /// The frame around a details box.
    Field(Rect),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub elements: Vec<Element>,
    pub decor: Vec<Decor>,
    pub tab: Tab,
    /// The id of the button Enter presses.
    pub default: i32,
}

/// Lays out `screen`. With `details`, the page lists what its commands change instead of its rows.
pub fn layout(screen: &Screen, details: bool, measure: &dyn Measure, dpi: u32) -> Layout {
    let builder = Builder {
        measure,
        dpi,
        elements: Vec::new(),
        decor: Vec::new(),
        next_static: FIRST_STATIC,
        panel_credit: 0,
    };
    match screen {
        Screen::Page(page) => builder.page(page, details),
        Screen::Working(working) => builder.working(working),
    }
}

/// A step's state in the running action's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    Now,
    Pending,
}

impl Mark {
    pub const fn of(working: &Working, at: usize) -> Self {
        if at < working.done {
            Self::Done
        } else if at == working.done && working.now.is_some() {
            Self::Now
        } else {
            Self::Pending
        }
    }
}

/// The sizes inside a button: the key cap width, the content width and the padding on each side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub cap: i32,
    pub content: i32,
    pub padding: i32,
}

impl Parts {
    pub fn of(
        measure: &dyn Measure,
        dpi: u32,
        label: &str,
        shield: bool,
        cap: Option<Key>,
        primary: bool,
    ) -> Self {
        let s = |value| scale(value, dpi);
        let cap = cap.map_or(0, |key| ink(measure, dpi, Font::Cap, key.label()) + s(10));
        let mut content = ink(measure, dpi, Font::Button, label);
        if cap > 0 {
            content += cap + s(8);
        }
        if shield {
            content += s(16 + 8);
        }
        Self {
            cap,
            content,
            padding: s(if primary { 24 } else { 16 }),
        }
    }

    pub fn width(self, dpi: u32) -> i32 {
        self.content + 2 * self.padding + 2 * scale(BUTTON_FRAME, dpi)
    }
}

/// The ink width of `text` in `font`: its advance minus the tracking after the last character, so a label centres on
/// what is actually drawn.
pub fn ink(measure: &dyn Measure, dpi: u32, font: Font, text: &str) -> i32 {
    measure.width(font, text) - tracking(font, dpi)
}

/// The width of a step tab labelled `label`.
pub fn tab_width(measure: &dyn Measure, dpi: u32, label: &str) -> i32 {
    measure.width(Font::Tab, label) + 2 * scale(TAB_PADDING, dpi)
}

struct Builder<'a> {
    measure: &'a dyn Measure,
    dpi: u32,
    elements: Vec<Element>,
    decor: Vec<Decor>,
    next_static: i32,
    /// The credit's height when it sits at the panel's foot because the footer buttons leave it too little room;
    /// zero when it stays in the footer.
    panel_credit: i32,
}

impl Builder<'_> {
    fn s(&self, value: i32) -> i32 {
        scale(value, self.dpi)
    }

    fn left(&self) -> i32 {
        self.s(MARGIN)
    }

    fn width(&self) -> i32 {
        self.s(CLIENT.0 - 2 * MARGIN)
    }

    fn footer_top(&self) -> i32 {
        self.s(CLIENT.1 - FOOTER)
    }

    // The bottom of the panel's content area, above its bottom padding.
    fn foot(&self) -> i32 {
        self.footer_top() - self.s(BODY_PADDING_BOTTOM)
    }

    // The lowest y the body may reach: above the credit when that sits at the panel's foot.
    fn bottom(&self) -> i32 {
        if self.panel_credit > 0 {
            self.foot() - self.panel_credit - self.s(GAP)
        } else {
            self.foot()
        }
    }

    fn push(&mut self, kind: Kind, id: Option<i32>, text: String, rect: Rect) {
        let id = id.unwrap_or_else(|| {
            self.next_static += 1;
            self.next_static - 1
        });
        self.elements.push(Element {
            kind,
            id,
            text,
            rect,
        });
    }

    fn lines(&self, kind: Kind, text: &str, width: i32) -> i32 {
        let font = kind.font();
        let shown = font.shown(text);
        let count = wrap(&shown, width, &|line| self.measure.width(font, line)).len();
        let leading = kind.leading(self.measure, self.dpi).unwrap_or(0);
        i32::try_from(count).unwrap_or(1) * leading
    }

    // Adds a full-width text block at `y` and returns its bottom.
    fn block(&mut self, kind: Kind, text: &str, y: i32) -> i32 {
        let (x, width) = (self.left(), self.width());
        let height = self.lines(kind, text, width);
        self.push(
            kind,
            None,
            text.to_owned(),
            Rect {
                x,
                y,
                width,
                height,
            },
        );
        y + height
    }

    fn page(mut self, page: &Page, details: bool) -> Layout {
        if let Some(credit) = &page.credit
            && !self.credit_fits_footer(page, credit)
        {
            self.panel_credit = self.panel_credit_height(credit);
        }
        let top = self.s(BODY_TOP);
        let mut y = top;
        if page.tab.done {
            let size = self.s(BADGE);
            self.decor.push(Decor::Badge(Rect {
                x: self.left(),
                y,
                width: size,
                height: size,
            }));
            y += size + self.s(16);
        }
        if !page.lead.is_empty() {
            y = self.block(Kind::Lead, &page.lead, y);
        }
        let lead = y;
        match page.summary() {
            Some(summary) if details => {
                y = self.summary(&summary, "Hide details", y + self.s(GAP));
                let text: Vec<String> = page
                    .notice
                    .iter()
                    .chain(&page.paragraphs)
                    .cloned()
                    .chain(notes(page))
                    .collect();
                self.details(&text.join("\r\n\r\n"), y + self.s(GAP));
            }
            // Whatever does not fit is shown in the details, together with the changes.
            Some(summary) => {
                let line = self.s(GAP) + self.summary_height(&summary, "Show details");
                y = self.rows(page, y, line);
                y = self.notice(page.notice.as_deref(), y, line).0;
                let gap = self.first_gap(y, top, lead);
                y = self.paragraphs(&page.paragraphs, y, gap, line).0;
                self.summary(&summary, "Show details", y + self.s(GAP));
            }
            // Whatever does not fit goes into a details box below the rest.
            None => {
                y = self.rows(page, y, 0);
                let reserve = if page.paragraphs.is_empty() {
                    0
                } else {
                    self.s(DETAILS_MIN)
                };
                let (after, moved) = self.notice(page.notice.as_deref(), y, reserve);
                let gap = self.first_gap(after, top, lead);
                let all = self.paragraphs_height(&page.paragraphs, gap);
                let reserve = if moved.is_none() && after + all <= self.bottom() {
                    0
                } else {
                    self.s(DETAILS_MIN)
                };
                let (after, overflow) = self.paragraphs(&page.paragraphs, after, gap, reserve);
                let text: Vec<String> = moved.into_iter().chain(overflow).collect();
                if !text.is_empty() {
                    self.details(&text.join("\r\n\r\n"), after + self.s(GAP));
                }
            }
        }
        self.footer(page)
    }

    // The space above the first paragraph: a small one under the lead, a wider one under rows or a notice.
    fn first_gap(&self, y: i32, top: i32, lead: i32) -> i32 {
        if y == top {
            0
        } else if y == lead {
            self.s(8)
        } else {
            self.s(GAP)
        }
    }

    // Adds the section heading and one row per item, each with a divider, keeping `below` pixels free above the
    // body's bottom. When the rows do not all fit at full height (four rows, a summary and the credit at the panel's
    // foot), they shrink down to LEAST_ROW_HEIGHT. Returns the bottom.
    fn rows(&mut self, page: &Page, mut y: i32, below: i32) -> i32 {
        if page.rows.is_empty() {
            return y;
        }
        let (left, width) = (self.left(), self.width());
        if !page.lead.is_empty() {
            y += self.s(GAP);
        }
        let section = self.measure.line(Font::Section);
        self.push(
            Kind::Section,
            None,
            "Game".to_owned(),
            Rect {
                x: left,
                y,
                width,
                height: section,
            },
        );
        y += section + self.s(8);
        self.divider(y);
        y += self.s(1);
        let count = i32::try_from(page.rows.len()).unwrap_or(i32::MAX);
        let fitting = (self.bottom() - below - y) / count - self.s(1);
        let row = self
            .s(ROW_HEIGHT - 1)
            .min(fitting)
            .max(self.s(LEAST_ROW_HEIGHT - 1));
        let (label_width, gap) = (self.s(LABEL_WIDTH), self.s(GAP));
        for item in &page.rows {
            let rect = |x, width| Rect {
                x,
                y,
                width,
                height: row,
            };
            self.push(
                Kind::Label,
                None,
                item.label.to_owned(),
                rect(left, label_width),
            );
            let value_left = left + label_width + gap;
            let state_width = item
                .state
                .map_or(0, |state| self.measure.width(Font::State, state.word()));
            let value_right = if state_width > 0 {
                left + width - state_width - gap
            } else {
                left + width
            };
            self.push(
                Kind::Value,
                None,
                item.value.clone(),
                rect(value_left, value_right - value_left),
            );
            if let Some(state) = item.state {
                self.push(
                    Kind::State(state.tone()),
                    None,
                    state.word().to_owned(),
                    rect(left + width - state_width, state_width),
                );
            }
            y += row;
            self.divider(y);
            y += self.s(1);
        }
        y
    }

    fn divider(&mut self, y: i32) {
        self.decor.push(Decor::Line(Rect {
            x: self.left(),
            y,
            width: self.width(),
            height: self.s(1),
        }));
    }

    // Adds the notice in its box below `y`, keeping `reserve` pixels free under it. A notice too long for that is
    // returned whole for the details box, with the bottom unchanged.
    fn notice(&mut self, notice: Option<&str>, y: i32, reserve: i32) -> (i32, Option<String>) {
        let Some(text) = notice else {
            return (y, None);
        };
        let (left, width) = (self.left(), self.width());
        let (edge, pad_x, pad_y) = (self.s(3), self.s(16), self.s(GAP));
        let inner = width - edge - 2 * pad_x;
        let top = y + self.s(16);
        let height = self.lines(Kind::Notice, text, inner) + 2 * pad_y;
        if top + height > self.bottom() - reserve {
            return (y, Some(text.to_owned()));
        }
        self.decor.push(Decor::Notice(Rect {
            x: left,
            y: top,
            width,
            height,
        }));
        self.push(
            Kind::Notice,
            None,
            text.to_owned(),
            Rect {
                x: left + edge + pad_x,
                y: top + pad_y,
                width: inner,
                height: height - 2 * pad_y,
            },
        );
        (top + height, None)
    }

    fn paragraphs_height(&self, paragraphs: &[String], first_gap: i32) -> i32 {
        paragraphs
            .iter()
            .enumerate()
            .map(|(at, text)| {
                let gap = if at == 0 { first_gap } else { self.s(8) };
                gap + self.lines(Kind::Paragraph, text, self.width())
            })
            .sum()
    }

    // Adds the paragraphs that fit above `reserve` pixels; the rest are returned whole and in order for the details
    // box.
    fn paragraphs(
        &mut self,
        paragraphs: &[String],
        y: i32,
        first_gap: i32,
        reserve: i32,
    ) -> (i32, Vec<String>) {
        let mut y = y;
        let mut overflow = Vec::new();
        for (at, text) in paragraphs.iter().enumerate() {
            let height = self.lines(Kind::Paragraph, text, self.width());
            let top = y + if at == 0 { first_gap } else { self.s(8) };
            if overflow.is_empty() && top + height <= self.bottom() - reserve {
                y = self.block(Kind::Paragraph, text, top);
            } else {
                overflow.push(text.replace('\n', "\r\n"));
            }
        }
        (y, overflow)
    }

    // The summary's wrapped lines, and whether the toggle must go on its own line because the last one is full.
    fn summary_lines(&self, summary: &str, toggle: &str) -> (Vec<String>, bool) {
        let width = self.width();
        let lines = wrap(summary, width, &|text| self.measure.width(Font::Note, text));
        let last = lines
            .last()
            .map_or(0, |text| self.measure.width(Font::Note, text));
        let toggle_width = self.measure.width(Font::Note, toggle) + self.s(4);
        let under = last + self.s(6) + toggle_width > width;
        (lines, under)
    }

    fn summary_height(&self, summary: &str, toggle: &str) -> i32 {
        let (lines, under) = self.summary_lines(summary, toggle);
        let count = i32::try_from(lines.len()).unwrap_or(1) + i32::from(under);
        count * leading(Font::Note, self.dpi)
    }

    // Adds the summary with the toggle after its last line, or below it when that line is full. Returns the bottom.
    fn summary(&mut self, summary: &str, toggle: &str, mut y: i32) -> i32 {
        let left = self.left();
        let line = leading(Font::Note, self.dpi);
        let toggle_width = self.measure.width(Font::Note, toggle) + self.s(4);
        let (lines, under) = self.summary_lines(summary, toggle);
        let mut last = 0;
        for (at, text) in lines.iter().enumerate() {
            if at > 0 {
                y += line;
            }
            last = self.measure.width(Font::Note, text);
            self.push(
                Kind::Summary,
                None,
                text.clone(),
                Rect {
                    x: left,
                    y,
                    width: last + self.s(1),
                    height: line,
                },
            );
        }
        let x = if under {
            y += line;
            left
        } else {
            left + last + self.s(6)
        };
        self.push(
            Kind::Toggle,
            Some(TOGGLE),
            toggle.to_owned(),
            Rect {
                x,
                y,
                width: toggle_width,
                height: line,
            },
        );
        y + line
    }

    fn details(&mut self, text: &str, top: i32) {
        let (left, width) = (self.left(), self.width());
        let height = (self.bottom() - top).max(self.s(40));
        let frame = self.s(1);
        self.decor.push(Decor::Field(Rect {
            x: left,
            y: top,
            width,
            height,
        }));
        let inner = Rect {
            x: left + frame,
            y: top + frame,
            width: width - 2 * frame,
            height: height - 2 * frame,
        };
        // Subtract the edit's margins and a scroll bar's width from the text width.
        let text_width = inner.width - self.s(16 + 20);
        let lines = wrap(text, text_width, &|line| {
            self.measure.width(Font::Note, line)
        })
        .len();
        let scroll = i32::try_from(lines).unwrap_or(i32::MAX) * self.measure.line(Font::Note)
            > inner.height - self.s(8);
        self.name("Details", inner);
        self.push(
            Kind::Details { scroll },
            Some(DETAILS),
            text.to_owned(),
            inner,
        );
    }

    // Adds a zero-size label at the next control's corner; screen readers use it as that control's name.
    fn name(&mut self, text: &str, control: Rect) {
        self.push(
            Kind::Name,
            None,
            text.to_owned(),
            Rect {
                width: 0,
                height: 0,
                ..control
            },
        );
    }

    fn button_rect(&self, x: i32, width: i32) -> Rect {
        let height = self.s(BUTTON_HEIGHT);
        Rect {
            x,
            y: self.footer_top() + (self.s(FOOTER) - height) / 2,
            width,
            height,
        }
    }

    fn button(
        &mut self,
        id: i32,
        label: &str,
        shield: bool,
        cap: Option<Key>,
        primary: bool,
        x: i32,
    ) -> Rect {
        let width = self.button_width(label, shield, cap, primary);
        let rect = self.button_rect(x, width);
        self.push(
            Kind::Button {
                primary,
                shield,
                cap,
            },
            Some(id),
            label.to_owned(),
            rect,
        );
        rect
    }

    fn button_width(&self, label: &str, shield: bool, cap: Option<Key>, primary: bool) -> i32 {
        Parts::of(self.measure, self.dpi, label, shield, cap, primary).width(self.dpi)
    }

    // Computes the footer columns: the left edges of Close and of the default command, and the span between the
    // other commands and Close where the credit may go.
    fn footer_columns(&self, page: &Page) -> Columns {
        let (right, gap) = (self.s(CLIENT.0 - MARGIN), self.s(GAP));
        let default = page.default_command();
        let primary = default.map_or(right, |index| {
            right
                - self.button_width(
                    &page.commands[index].label,
                    shielded(&page.commands[index]),
                    Some(Key::Enter),
                    true,
                )
        });
        let close = if default.is_some() {
            primary - gap - self.button_width("Close", false, Some(Key::Escape), false)
        } else {
            right - self.button_width("Close", false, Some(Key::Enter), true)
        };
        let credit_left = page
            .commands
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != default)
            .fold(self.left(), |x, (_, command)| {
                x + self.button_width(&command.label, shielded(command), None, false) + gap
            });
        Columns {
            close,
            primary,
            credit: (credit_left, close - gap),
        }
    }

    // The credit stays beside the buttons if it fits in two lines with the link below (three lines for a written-out
    // source, which has no link). Otherwise it moves to the panel's foot.
    fn credit_fits_footer(&self, page: &Page, credit: &Credit) -> bool {
        let (left, right) = self.footer_columns(page).credit;
        let (text, link) = credit_text(credit);
        let lines = if link.is_some() { 2 } else { 3 };
        self.lines(Kind::Credit, &text, right - left) <= lines * leading(Font::Credit, self.dpi)
    }

    // At the panel's foot the credit and its link share one line, since a page full of rows plus a summary leaves no
    // room for a second. A written-out source wraps; the injector credit fits on one line in the window's fonts at
    // every scale (`every_footer_fits_in_the_window_fonts`).
    fn panel_credit_height(&self, credit: &Credit) -> i32 {
        match credit_text(credit) {
            (_, Some(_)) => leading(Font::Credit, self.dpi),
            (text, None) => self.lines(Kind::Credit, &text, self.width()),
        }
    }

    // Left to right: the non-default commands, the credit, Close, then the default command at the right edge. On a
    // page without a default command, Close becomes the Enter button and takes its style. A credit at the panel's
    // foot comes first in Tab order, matching reading order above the buttons.
    fn footer(mut self, page: &Page) -> Layout {
        let gap = self.s(GAP);
        let default = page.default_command();
        let columns = self.footer_columns(page);
        if let Some(credit) = &page.credit
            && self.panel_credit > 0
        {
            self.credit_at_foot(credit);
        }
        let mut x_left = self.left();
        for (index, command) in page.commands.iter().enumerate() {
            if Some(index) != default {
                let rect = self.button(
                    command_id(index),
                    &command.label,
                    shielded(command),
                    None,
                    false,
                    x_left,
                );
                x_left = rect.right() + gap;
            }
        }
        if let Some(credit) = &page.credit
            && self.panel_credit == 0
        {
            self.credit(credit, columns.credit);
        }
        let close_cap = if default.is_some() {
            Key::Escape
        } else {
            Key::Enter
        };
        self.button(
            CLOSE,
            "Close",
            false,
            Some(close_cap),
            default.is_none(),
            columns.close,
        );
        let enter = if let Some(index) = default {
            let command = &page.commands[index];
            self.button(
                command_id(index),
                &command.label,
                shielded(command),
                Some(Key::Enter),
                true,
                columns.primary,
            );
            command_id(index)
        } else {
            CLOSE
        };
        Layout {
            elements: self.elements,
            decor: self.decor,
            tab: page.tab,
            default: enter,
        }
    }

    // Places the credit at the panel's foot, its bottom where the body padding begins, with the link a gap after the
    // text. Both rectangles get two pixels beyond the text's advance, like the footer link.
    fn credit_at_foot(&mut self, credit: &Credit) {
        let (x, y, width) = (self.left(), self.foot() - self.panel_credit, self.width());
        let (text, link) = credit_text(credit);
        let Some(label) = link else {
            let height = self.panel_credit;
            self.push(
                Kind::Credit,
                None,
                text,
                Rect {
                    x,
                    y,
                    width,
                    height,
                },
            );
            return;
        };
        let (gap, height) = (self.s(GAP), self.panel_credit);
        let link_width = self.measure.width(Font::Credit, label) + self.s(2);
        let text_width =
            (self.measure.width(Font::Credit, &text) + self.s(2)).min(width - gap - link_width);
        self.push(
            Kind::Credit,
            None,
            text,
            Rect {
                x,
                y,
                width: text_width,
                height,
            },
        );
        let link = Rect {
            x: x + text_width + gap,
            y,
            width: link_width,
            height,
        };
        self.push(Kind::Link, Some(LINK), label.to_owned(), link);
    }

    // Places the credit beside the buttons, wrapped and centred vertically in the footer, with the link on the line
    // below.
    fn credit(&mut self, credit: &Credit, (x_left, x_right): (i32, i32)) {
        let width = (x_right - x_left).max(0);
        let leading = leading(Font::Credit, self.dpi);
        let (top, height) = (self.footer_top(), self.s(FOOTER));
        let (text, link) = credit_text(credit);
        let under = if link.is_some() { leading } else { 0 };
        let wrapped = self.lines(Kind::Credit, &text, width).min(height - under);
        let y = top + (height - wrapped - under) / 2;
        self.push(
            Kind::Credit,
            None,
            text,
            Rect {
                x: x_left,
                y,
                width,
                height: wrapped,
            },
        );
        if let Some(label) = link {
            let rect = Rect {
                x: x_left,
                y: y + wrapped,
                width: (self.measure.width(Font::Credit, label) + self.s(2)).min(width),
                height: leading,
            };
            self.push(Kind::Link, Some(LINK), label.to_owned(), rect);
        }
    }

    fn working(mut self, working: &Working) -> Layout {
        let (left, width) = (self.left(), self.width());
        let mut y = self.block(Kind::Lead, &working.lead, self.s(BODY_TOP));
        y += self.s(16);
        let bar = Rect {
            x: left,
            y,
            width,
            height: self.s(6),
        };
        self.push(
            Kind::Progress {
                done: working.done,
                total: working.steps.len(),
            },
            Some(PROGRESS),
            String::new(),
            bar,
        );
        y = bar.bottom() + self.s(8);
        let line = self.measure.line(Font::Note);
        let most = "9".repeat(working.steps.len().to_string().len());
        let count_width = (self.measure).width(Font::Count, &format!("{most} of {most}"));
        self.push(
            Kind::Now,
            Some(NOW),
            working.now.clone().unwrap_or_default(),
            Rect {
                x: left,
                y,
                width: width - count_width - self.s(GAP),
                height: line,
            },
        );
        self.push(
            Kind::Count,
            Some(COUNT),
            working.count(),
            Rect {
                x: left + width - count_width,
                y,
                width: count_width,
                height: line,
            },
        );
        y += line + self.s(16);
        let item = line + self.s(10);
        let rows = ((self.bottom() - y) / item).max(1);
        let list = Rect {
            x: left,
            y,
            width,
            height: rows * item,
        };
        self.name("Steps", list);
        self.push(
            Kind::Steps { item },
            Some(DETAILS),
            working.steps.join("\n"),
            list,
        );
        let close = self.button_width("Close", false, Some(Key::Escape), false);
        self.button(
            CLOSE,
            "Close",
            false,
            Some(Key::Escape),
            false,
            self.s(CLIENT.0 - MARGIN) - close,
        );
        Layout {
            elements: self.elements,
            decor: self.decor,
            tab: working.tab,
            default: CLOSE,
        }
    }
}

// The left edges of Close and of the default command, and the horizontal span the credit may take.
struct Columns {
    close: i32,
    primary: i32,
    credit: (i32, i32),
}

// A command that restarts the setup as administrator shows the UAC shield.
fn shielded(command: &Command) -> bool {
    command.choice == Choice::Elevate
}

// The credit text as shown, plus the link label if there is one; a written-out source is appended to the text.
fn credit_text(credit: &Credit) -> (String, Option<&'static str>) {
    match &credit.source {
        Source::Link(label) => (credit.text.to_owned(), Some(label)),
        Source::Text(source) => (format!("{}, {source}", credit.text), None),
    }
}

/// The button id for the page's command at `index`.
pub fn command_id(index: usize) -> i32 {
    FIRST_COMMAND + i32::try_from(index).unwrap_or(0)
}

/// The command index for a button id, if the id belongs to a command.
pub fn command_index(id: i32) -> Option<usize> {
    (FIRST_COMMAND..FIRST_STATIC)
        .contains(&id)
        .then(|| usize::try_from(id - FIRST_COMMAND).ok())
        .flatten()
}

// The change notes for the details box: a single command's lines as they are, several commands' under their labels.
fn notes(page: &Page) -> Vec<String> {
    let noted: Vec<_> = page
        .commands
        .iter()
        .filter(|command| !command.note.is_empty())
        .collect();
    match noted.as_slice() {
        [] => Vec::new(),
        [only] => vec![only.note.join("\r\n")],
        several => several
            .iter()
            .map(|command| {
                [command.label.clone()]
                    .into_iter()
                    .chain(command.note.iter().map(|line| format!("    {line}")))
                    .collect::<Vec<_>>()
                    .join("\r\n")
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests;
