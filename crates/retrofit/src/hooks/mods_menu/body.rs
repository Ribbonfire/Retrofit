//! The panel body as plain data: every widget below the header, what it is (`Spec`, fixed across frames) and how it
//! looks right now (`Look`), computed from the view, the body layout and the view height. The MyGUI side creates the
//! widgets once in this order and afterwards applies only the looks that changed, so this module stays pure and can
//! run inside `catch_unwind`.
//!
//! Every colour is opaque: MyGUI keeps a widget's alpha separate from its colour, so a translucent design colour is
//! given here as its blend over the background. The fonts are the game's (`Data/Gui/Language/*/Fonts.xml`), each the
//! closest to the design size; the icons are the game's own GUI images, under the names its layouts use.

use std::borrow::Cow;
use std::ffi::CStr;

use retrofit_ugc::card;

use super::layout::body::{self, BodyPlaces, FOOT_NOTE_CHARS, FOOT_NOTE_LINES};
use super::layout::list::WORKSHOP_SLOTS;
use super::scene::Choices;
use super::view::{Target, View};
use super::workshop::WorkshopView;
use crate::pictures;

mod head;
mod item_card;
pub mod list;
mod menu;
mod part_card;

pub(super) const WIDGET: &CStr = c"Widget";
pub(super) const BUTTON: &CStr = c"Button";
const TEXT_BOX: &CStr = c"TextBox";
pub(super) const IMAGE_BOX: &CStr = c"ImageBox";
const EDIT_BOX: &CStr = c"EditBox";
/// A plain white texel, tinted by the widget colour.
pub(super) const PLAIN_SKIN: &CStr = c"WhiteSkin";
/// Transparent; only clips its children.
const CLEAR_SKIN: &CStr = c"PanelEmpty";
/// The game's text field without a frame, as in the World Builder.
const EDIT_SKIN: &CStr = c"EditBoxEmpty";
/// The game's highlighted button, its plain one, and its solid yellow one.
const ACTIVE_BUTTON_SKIN: &CStr = c"ActiveButton";
pub(super) const IDLE_BUTTON_SKIN: &CStr = c"SecondaryButton";
const PRIMARY_BUTTON_SKIN: &CStr = c"PrimaryButton";

const SEARCH_ICON: &str = "gui_inventory_icon_search.png";
const ALERT_ICON: &str = "gui_icon_popup_alert.png";
const TICK_ICON: &str = "IconCheckmarkSelected.png";
/// The Workshop icon from the game's mod lists, shown in place of an item's missing picture.
const WORKSHOP_ICON: &str = "IconMods.png";

/// MyGUI's alignments: `Left VCenter`, `HCenter VCenter`, `Right VCenter`, `Left Top`.
const LEFT: u32 = 2;
const CENTRE: u32 = 0;
const RIGHT: u32 = 4;
const LEFT_TOP: u32 = 2 | 8;

/// Only fonts the game rasterizes in full, marked "Allow all" in `Data/Gui/Fonts/ManualFontDataInput.xml`. Every other
/// font holds only the glyphs the game's own text needs and draws a box for the rest (SM_LabelMini lacks B, U, N, H, G,
/// P and Y; SM_HeaderTiny lacks Cyrillic, which a Workshop title may contain).
const NAME_FONT: &CStr = c"SM_ButtonTiny";
const TEXT_FONT: &CStr = c"SM_TextTiny";
const LABEL_FONT: &CStr = c"SM_LabelTiny";
const TAG_FONT: &CStr = c"SM_HotbarBinding";
const TITLE_FONT: &CStr = c"SM_Header";
const SWITCH_FONT: &CStr = c"SM_ButtonSmall";
const BUTTON_FONT: &CStr = c"SM_ButtonTiny";

const fn rgb(red: u8, green: u8, blue: u8) -> [f32; 4] {
    [
        red as f32 / 255.0,
        green as f32 / 255.0,
        blue as f32 / 255.0,
        1.0,
    ]
}

const WHITE: [f32; 4] = rgb(255, 255, 255);
/// The game's yellow, as on its menu button captions; used for every highlight here.
pub(super) const YELLOW: [f32; 4] = rgb(255, 212, 73);
const FOOT: [f32; 4] = rgb(33, 36, 41);
const ROW: [f32; 4] = rgb(34, 34, 37);
const PICKED_ROW: [f32; 4] = rgb(75, 68, 44);
const CARD: [f32; 4] = {
    let [red, green, blue] = pictures::CARD_COLOUR;
    rgb(red, green, blue)
};
const LABEL: [f32; 4] = rgb(142, 148, 153);
const MUTED: [f32; 4] = rgb(160, 163, 166);
const OUTLINE: [f32; 4] = rgb(150, 152, 155);
const GREY_TAG: [f32; 4] = rgb(221, 221, 221);
const DESCRIPTION: [f32; 4] = rgb(196, 199, 202);
const INCLUDE: [f32; 4] = rgb(214, 216, 218);
const NOTE: [f32; 4] = rgb(230, 215, 170);
const HINT: [f32; 4] = rgb(130, 134, 138);
const SEARCH_EDGE: [f32; 4] = rgb(90, 94, 99);
/// rgba(0, 0, 0, 0.22) over the body grey.
const SEARCH_FILL: [f32; 4] = rgb(30, 34, 37);
/// rgba(255, 255, 255, 0.10) over the body grey and over the card colour.
const LINE_ON_BODY: [f32; 4] = rgb(61, 64, 68);
const LINE_ON_CARD: [f32; 4] = rgb(62, 70, 76);
/// The blueprint grid behind a picture, in the colours of the panel design.
const GRID: [f32; 4] = rgb(36, 74, 120);
const GRID_LINE: [f32; 4] = rgb(52, 96, 146);

const DEFAULT_TEXT: &str = "DEFAULT";

/// The MyGUI widget class to create.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Widget,
    Button,
    TextBox,
    ImageBox,
    EditBox,
}

impl Kind {
    pub fn name(self) -> &'static CStr {
        match self {
            Self::Widget => WIDGET,
            Self::Button => BUTTON,
            Self::TextBox => TEXT_BOX,
            Self::ImageBox => IMAGE_BOX,
            Self::EditBox => EDIT_BOX,
        }
    }
}

/// A widget's parent: the panel, or an earlier body widget by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parent {
    Panel,
    Widget(usize),
}

/// The input a widget accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// None; clicks fall through to the widget underneath.
    Nothing,
    /// Watched clicks (a Button).
    Click(Target),
    /// Keyboard input (an EditBox).
    Typing,
}

/// What a widget is; the same in every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub kind: Kind,
    pub skin: &'static CStr,
    pub parent: Parent,
    /// Drawn above all of the panel's child widgets, including their text (`panel::OVERLAPPED`).
    pub overlaps: bool,
    /// A text widget's font and alignment.
    pub text: Option<(&'static CStr, u32)>,
    pub takes: Takes,
}

/// How a widget looks in this frame. The colour tints a Widget or a Button, and sets a TextBox's text colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub coord: [i32; 4],
    pub visible: bool,
    pub colour: Option<[f32; 4]>,
    pub text: Option<String>,
    pub texture: Option<Cow<'static, str>>,
}

impl Look {
    fn at(coord: [i32; 4]) -> Self {
        Self {
            coord,
            visible: true,
            colour: None,
            text: None,
            texture: None,
        }
    }

    fn shown(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    fn colour(mut self, colour: [f32; 4]) -> Self {
        self.colour = Some(colour);
        self
    }

    fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    fn texture(mut self, texture: impl Into<Cow<'static, str>>) -> Self {
        self.texture = Some(texture.into());
        self
    }
}

/// The body's widgets in creation order; a parent always comes before its children.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Body {
    pub specs: Vec<Spec>,
    pub looks: Vec<Look>,
}

impl Body {
    fn add(&mut self, spec: Spec, look: Look) -> usize {
        self.specs.push(spec);
        self.looks.push(look);
        self.specs.len() - 1
    }

    fn fill(&mut self, parent: Parent, look: Look) -> usize {
        self.add(plain(PLAIN_SKIN, parent), look)
    }

    fn label(&mut self, parent: Parent, font: &'static CStr, align: u32, look: Look) -> usize {
        let spec = Spec {
            kind: Kind::TextBox,
            text: Some((font, align)),
            ..plain(TEXT_BOX, parent)
        };
        self.add(spec, look)
    }

    fn image(&mut self, parent: Parent, look: Look) -> usize {
        self.add(
            Spec {
                kind: Kind::ImageBox,
                ..plain(IMAGE_BOX, parent)
            },
            look,
        )
    }

    /// A Button in `skin`, with its caption in `font` if it has one. A Button with a game skin keeps the skin's colours.
    fn button(
        &mut self,
        parent: Parent,
        skin: &'static CStr,
        font: Option<&'static CStr>,
        target: Target,
        look: Look,
    ) -> usize {
        self.add(
            Spec {
                kind: Kind::Button,
                text: font.map(|font| (font, CENTRE)),
                takes: Takes::Click(target),
                ..plain(skin, parent)
            },
            look,
        )
    }

    /// The four edges of a frame around `coord` in `parent`, `thickness` pixels wide.
    fn frame(&mut self, parent: Parent, coord: [i32; 4], thickness: i32, look: &Look) {
        let [left, top, width, height] = coord;
        for line in [
            [left, top, width, thickness],
            [left, top + height - thickness, width, thickness],
            [left, top, thickness, height],
            [left + width - thickness, top, thickness, height],
        ] {
            self.fill(
                parent,
                Look {
                    coord: line,
                    ..look.clone()
                },
            );
        }
    }

    /// A blueprint grid filling `coord` in `parent`, with `lines` drawn on it. Returns the grid widget.
    fn grid(&mut self, parent: Parent, coord: [i32; 4], lines: &[[i32; 4]]) -> usize {
        let grid = self.fill(parent, Look::at(coord).colour(GRID));
        for &line in lines {
            self.fill(Parent::Widget(grid), Look::at(line).colour(GRID_LINE));
        }
        grid
    }

    /// A blueprint grid with a game image laid out by `places` on top. Returns the image widget.
    fn picture(
        &mut self,
        parent: Parent,
        coord: [i32; 4],
        lines: &[[i32; 4]],
        places: body::PicturePlaces,
        texture: &'static str,
    ) -> usize {
        let grid = Parent::Widget(self.grid(parent, coord, lines));
        let clip = self.add(plain(CLEAR_SKIN, grid), Look::at(places.clip));
        self.image(
            Parent::Widget(clip),
            Look::at(places.image).texture(texture),
        )
    }

    /// A Workshop item's picture: a blueprint grid with the item's preview `picture` over it, or the Workshop icon at
    /// `icon` while there is no picture. The picture leaves `frame` pixels free at the left, top and bottom for the
    /// row's frame, because MyGUI draws the frame underneath it.
    fn item_picture(
        &mut self,
        parent: Parent,
        coord: [i32; 4],
        lines: &[[i32; 4]],
        icon: [i32; 4],
        (picture, frame): (Option<&String>, i32),
    ) {
        let grid = Parent::Widget(self.grid(parent, coord, lines));
        self.image(
            grid,
            Look::at(icon)
                .texture(WORKSHOP_ICON)
                .shown(picture.is_none()),
        );
        let [_, _, width, height] = coord;
        let look =
            Look::at([frame, frame, width - frame, height - 2 * frame]).shown(picture.is_some());
        self.image(
            grid,
            match picture {
                Some(picture) => look.texture(picture.clone()),
                None => look,
            },
        );
    }

    /// A button at `coord` that can be highlighted. The game fixes a widget's skin at creation, so this makes two: a
    /// highlighted one captioned `words[0]` and a plain one captioned `words[1]`. `stands_out` picks which is shown;
    /// `None` hides both (no card).
    fn pair(
        &mut self,
        font: &'static CStr,
        target: Target,
        coord: [i32; 4],
        words: [&str; 2],
        stands_out: Option<bool>,
    ) {
        for (skin, words, standing_out) in [
            (ACTIVE_BUTTON_SKIN, words[0], true),
            (IDLE_BUTTON_SKIN, words[1], false),
        ] {
            self.button(
                Parent::Panel,
                skin,
                Some(font),
                target,
                Look::at(coord)
                    .text(words)
                    .shown(stands_out == Some(standing_out)),
            );
        }
    }

    /// A tag: an outline around a fill matching the background, with the label on top.
    fn tag(&mut self, parent: Parent, tag: &Tag<'_>) {
        let outline = self.fill(
            parent,
            Look::at(tag.coord).colour(tag.edge).shown(tag.shown),
        );
        let inside = inside(tag.coord, tag.border);
        self.fill(Parent::Widget(outline), Look::at(inside).colour(tag.fill));
        self.label(
            parent,
            TAG_FONT,
            CENTRE,
            Look::at(tag.coord)
                .colour(tag.ink)
                .text(tag.words)
                .shown(tag.shown),
        );
    }
}

/// The area inside a frame of width `line` around `coord`, relative to the frame.
fn inside([_, _, width, height]: [i32; 4], line: i32) -> [i32; 4] {
    [
        line,
        line,
        (width - 2 * line).max(0),
        (height - 2 * line).max(0),
    ]
}

/// A tag's place, border width, label, outline, text and fill colours (the fill matches the background), and
/// visibility.
struct Tag<'a> {
    coord: [i32; 4],
    border: i32,
    words: &'a str,
    edge: [f32; 4],
    ink: [f32; 4],
    fill: [f32; 4],
    shown: bool,
}

impl<'a> Tag<'a> {
    /// A yellow tag (an enabled part, a skin item) or a grey one, on `fill`, in a view `height` pixels high.
    fn new(coord: [i32; 4], height: i32, words: &'a str, yellow: bool, fill: [f32; 4]) -> Self {
        Self {
            coord,
            border: body::border(height),
            words,
            edge: if yellow { YELLOW } else { OUTLINE },
            ink: if yellow { YELLOW } else { GREY_TAG },
            fill,
            shown: true,
        }
    }

    fn shown(self, shown: bool) -> Self {
        Self { shown, ..self }
    }
}

/// A Widget in `skin` that takes no input.
fn plain(skin: &'static CStr, parent: Parent) -> Spec {
    Spec {
        kind: Kind::Widget,
        skin,
        parent,
        overlaps: false,
        text: None,
        takes: Takes::Nothing,
    }
}

/// Converts a place inside the card at `card` to panel coordinates. A card's buttons are children of the panel, since a
/// widget that takes no clicks hides its children's clicks from MyGUI.
fn in_card(card: [i32; 4], [left, top, width, height]: [i32; 4]) -> [i32; 4] {
    [card[0] + left, card[1] + top, width, height]
}

/// The content the body shows in this frame.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    pub parts: &'a View,
    /// The WORKSHOP section, while it is shown.
    pub workshop: Option<&'a WorkshopView>,
    pub choices: &'a Choices,
    /// Number of items read, for the show menu's count, whether or not the section is shown.
    pub workshop_count: usize,
    /// The community skin count for the Outfit card and whether skins are shown, once the skin table is loaded.
    pub skins: Option<Skins>,
    pub note: Option<&'a str>,
    pub pictures: &'a ItemPictures,
}

/// Preview pictures that are loaded and visible, as texture names MyGUI can read.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ItemPictures {
    /// The card's picture.
    pub art: Option<String>,
    /// The thumbnail of each WORKSHOP slot.
    pub thumbs: [Option<String>; WORKSHOP_SLOTS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skins {
    pub loaded: usize,
    pub shown: bool,
}

/// Builds the body for `shown` at `places` in a view `height` pixels high.
pub fn body(places: &BodyPlaces, height: i32, shown: &Shown<'_>) -> Body {
    let mut body = Body::default();
    head::head(&mut body, places, height, shown.choices);
    list::list(&mut body, places, height, shown);
    foot(&mut body, places, shown.note);
    part_card::card(&mut body, places, height, shown.parts, shown.skins);
    item_card::card(
        &mut body,
        places,
        height,
        shown.workshop.and_then(|workshop| workshop.card.as_ref()),
        shown.pictures.art.as_ref(),
    );
    // Last, so it draws over the list.
    menu::menu(&mut body, height, shown);
    body
}

/// The author line under an item's title.
fn by_line(by: &str) -> String {
    format!("By: {by}")
}

fn foot(body: &mut Body, places: &BodyPlaces, note: Option<&str>) {
    let band = body.fill(Parent::Panel, Look::at(places.foot).colour(FOOT));
    let [_, top, _, _] = places.foot;
    let in_band =
        |[left, place_top, width, height]: [i32; 4]| [left, place_top - top, width, height];
    let lines = note.map_or_else(Vec::new, |note| {
        card::wrap(note, FOOT_NOTE_CHARS, FOOT_NOTE_LINES)
    });
    let noted = !lines.is_empty();
    body.image(
        Parent::Widget(band),
        Look::at(in_band(places.note_icon))
            .texture(ALERT_ICON)
            .shown(noted),
    );
    body.label(
        Parent::Widget(band),
        TEXT_FONT,
        LEFT,
        Look::at(in_band(places.foot_note))
            .colour(NOTE)
            .text(lines.join("\n"))
            .shown(noted),
    );
    body.button(
        Parent::Panel,
        IDLE_BUTTON_SKIN,
        Some(BUTTON_FONT),
        Target::Default,
        Look::at(places.default).text(DEFAULT_TEXT),
    );
}

#[cfg(test)]
mod tests;
