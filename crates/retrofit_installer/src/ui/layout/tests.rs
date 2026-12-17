use retrofit_installer::plan::Action;

use super::*;
use crate::pages::{self, Command, Row, State};
use crate::ui::theme::spec;

/// A measure with a fixed advance per role, plus the role's tracking after every character.
pub struct Fake {
    pub dpi: u32,
}

impl Fake {
    fn advance(font: Font) -> i32 {
        match font {
            Font::Lead | Font::Wordmark => 13,
            Font::Button => 10,
            Font::Body => 7,
            Font::Note | Font::Tab | Font::Count | Font::Version => 7,
            Font::Section | Font::State | Font::Credit | Font::Tagline => 6,
            Font::Cap => 6,
        }
    }
}

impl Measure for Fake {
    fn width(&self, font: Font, text: &str) -> i32 {
        let count = i32::try_from(font.shown(text).chars().count()).expect("short");
        count * (scale(Self::advance(font), self.dpi) + tracking(font, self.dpi))
    }

    fn line(&self, font: Font) -> i32 {
        scale(spec(font).size * 6 / 5, self.dpi)
    }
}

fn command(choice: Choice, label: &str, note: &[&str]) -> Command {
    Command {
        choice,
        label: label.to_owned(),
        note: note.iter().map(|line| (*line).to_owned()).collect(),
    }
}

fn update_page() -> Page {
    Page {
        tab: Tab {
            action: "Update",
            done: false,
        },
        notice: None,
        lead: "Update Retrofit 0.3.1 to 0.4.0?".to_owned(),
        rows: vec![
            Row {
                label: "Scrap Mechanic",
                value: r"D:\Steam\steamapps\common\Scrap Mechanic".to_owned(),
                state: Some(State::Found),
            },
            Row {
                label: "Mod loader",
                value: "SM-DLL-Injector".to_owned(),
                state: Some(State::InPlace),
            },
            Row {
                label: "Retrofit",
                value: "0.3.1, installed by this setup".to_owned(),
                state: Some(State::Update),
            },
        ],
        paragraphs: Vec::new(),
        commands: vec![
            command(
                Choice::Run(Action::Install),
                "Update",
                &[r"Write DLLModules\retrofit.dll"],
            ),
            command(
                Choice::Run(Action::Uninstall),
                "Uninstall",
                &[r"Delete DLLModules\retrofit.dll"],
            ),
        ],
        credit: Some(Credit {
            text: "Includes SM-DLL-Injector by QuestionableM, GPL-3.0",
            source: Source::Link("its source code"),
        }),
    }
}

pub fn laid(screen: &Screen, details: bool, dpi: u32) -> Layout {
    layout(screen, details, &Fake { dpi }, dpi)
}

fn page_at(page: Page, dpi: u32) -> Layout {
    laid(&Screen::Page(page), false, dpi)
}

fn ids(layout: &Layout) -> Vec<i32> {
    layout
        .elements
        .iter()
        .filter(|element| {
            matches!(
                element.kind,
                Kind::Button { .. }
                    | Kind::Link
                    | Kind::Toggle
                    | Kind::Details { .. }
                    | Kind::Steps { .. }
            )
        })
        .map(|element| element.id)
        .collect()
}

fn find(layout: &Layout, id: i32) -> &Element {
    layout
        .elements
        .iter()
        .find(|element| element.id == id)
        .expect("an element with the id")
}

// The accessible name of control `id`, taken from the hidden label created just before it.
fn name_of(layout: &Layout, id: i32) -> &str {
    let at = layout
        .elements
        .iter()
        .position(|element| element.id == id)
        .expect("an element with the id");
    let label = &layout.elements[at.checked_sub(1).expect("an element before it")];
    assert_eq!(label.kind, Kind::Name, "{label:?}");
    assert_eq!((label.rect.width, label.rect.height), (0, 0));
    &label.text
}

fn of_kind(layout: &Layout, kind: Kind) -> Vec<&str> {
    layout
        .elements
        .iter()
        .filter(|element| element.kind == kind)
        .map(|element| element.text.as_str())
        .collect()
}

/// Asserts that every element is inside the window, no two overlap, and body elements stay within the panel.
pub fn assert_inside_and_apart(layout: &Layout, dpi: u32) {
    let (width, height) = (scale(CLIENT.0, dpi), scale(CLIENT.1, dpi));
    let panel = (scale(PANEL_TOP, dpi), scale(CLIENT.1 - FOOTER, dpi));
    for (at, element) in layout.elements.iter().enumerate() {
        let rect = element.rect;
        assert!(
            rect.x >= 0 && rect.y >= 0 && rect.right() <= width && rect.bottom() <= height,
            "{element:?} leaves the window"
        );
        if !matches!(
            element.kind,
            Kind::Button { .. } | Kind::Credit | Kind::Link
        ) {
            assert!(
                rect.y >= panel.0 && rect.bottom() <= panel.1,
                "{element:?} leaves the panel at {dpi}"
            );
        }
        for other in &layout.elements[at + 1..] {
            let apart = rect.right() <= other.rect.x
                || other.rect.right() <= rect.x
                || rect.bottom() <= other.rect.y
                || other.rect.bottom() <= rect.y;
            assert!(apart, "{element:?} overlaps {other:?}");
            // Adjacent buttons keep the footer gap; a long label must not squeeze it away.
            if matches!(element.kind, Kind::Button { .. })
                && matches!(other.kind, Kind::Button { .. })
            {
                let room = (other.rect.x - rect.right()).max(rect.x - other.rect.right());
                assert!(
                    room >= scale(GAP, dpi),
                    "{element:?} and {other:?} are {room} px apart at {dpi}"
                );
            }
        }
    }
}

#[test]
fn the_footer_runs_left_to_right_with_enter_on_the_right_edge() {
    for dpi in [96, 120, 144] {
        let layout = page_at(update_page(), dpi);
        // Tab order: the details toggle, the source link (at the panel's foot, since three buttons leave the credit
        // no room beside them), Uninstall, Close, Update.
        assert_eq!(ids(&layout), [TOGGLE, LINK, 101, CLOSE, 100]);
        assert_eq!(layout.default, 100);
        let update = find(&layout, 100);
        assert_eq!(update.rect.right(), scale(CLIENT.0 - MARGIN, dpi));
        assert_eq!(
            update.kind,
            Kind::Button {
                primary: true,
                shield: false,
                cap: Some(Key::Enter)
            }
        );
        assert_eq!(
            find(&layout, CLOSE).kind,
            Kind::Button {
                primary: false,
                shield: false,
                cap: Some(Key::Escape)
            }
        );
        assert_eq!(find(&layout, 101).rect.x, scale(MARGIN, dpi));
        assert!(find(&layout, CLOSE).rect.right() < update.rect.x);
        assert_inside_and_apart(&layout, dpi);
    }
}

#[test]
fn a_page_whose_only_command_uninstalls_leaves_enter_on_close() {
    let mut page = update_page();
    page.commands.remove(0);
    let layout = page_at(page, 96);
    assert_eq!(layout.default, CLOSE);
    let close = find(&layout, CLOSE);
    assert_eq!(close.rect.right(), scale(CLIENT.0 - MARGIN, 96));
    assert_eq!(
        close.kind,
        Kind::Button {
            primary: true,
            shield: false,
            cap: Some(Key::Enter)
        }
    );
    assert_eq!(
        find(&layout, 100).kind,
        Kind::Button {
            primary: false,
            shield: false,
            cap: None
        }
    );
}

#[test]
fn rows_put_the_label_the_value_and_the_state_in_their_columns() {
    let layout = page_at(update_page(), 96);
    assert_eq!(of_kind(&layout, Kind::Section), ["Game"]);
    assert_eq!(
        of_kind(&layout, Kind::Label),
        ["Scrap Mechanic", "Mod loader", "Retrofit"]
    );
    assert_eq!(of_kind(&layout, Kind::State(Tone::Good)).len(), 3);
    let value = layout
        .elements
        .iter()
        .find(|element| element.kind == Kind::Value)
        .expect("a value");
    assert_eq!(value.rect.x, scale(MARGIN + LABEL_WIDTH + GAP, 96));
    let state = layout
        .elements
        .iter()
        .find(|element| matches!(element.kind, Kind::State(_)))
        .expect("a state");
    assert_eq!(state.rect.right(), scale(CLIENT.0 - MARGIN, 96));
    assert_eq!(state.rect.y, value.rect.y);
    // One divider under the section heading and one under each row.
    let lines = layout
        .decor
        .iter()
        .filter(|decor| matches!(decor, Decor::Line(_)))
        .count();
    assert_eq!(lines, 4);
}

#[test]
fn the_details_show_what_each_command_changes_in_place_of_the_rows() {
    let closed = page_at(update_page(), 96);
    assert!(closed.elements.iter().all(|element| element.id != DETAILS));
    assert_eq!(of_kind(&closed, Kind::Toggle), ["Show details"]);
    assert_eq!(
        of_kind(&closed, Kind::Summary),
        [
            "Update makes 1 change in the game folder.",
            "Uninstall makes 1 change in the game folder."
        ]
    );
    for dpi in [96, 120, 144] {
        let open = laid(&Screen::Page(update_page()), true, dpi);
        assert!(of_kind(&open, Kind::Label).is_empty());
        assert_eq!(of_kind(&open, Kind::Toggle), ["Hide details"]);
        assert_eq!(
            find(&open, DETAILS).text,
            "Update\r\n    Write DLLModules\\retrofit.dll\r\n\r\nUninstall\r\n    Delete DLLModules\\retrofit.dll"
        );
        assert_eq!(ids(&open), [TOGGLE, DETAILS, LINK, 101, CLOSE, 100]);
        assert_inside_and_apart(&open, dpi);
    }
    let mut page = update_page();
    page.commands.truncate(1);
    let open = laid(&Screen::Page(page), true, 96);
    assert_eq!(find(&open, DETAILS).text, "Write DLLModules\\retrofit.dll");
}

#[test]
fn paragraphs_that_do_not_fit_wait_in_the_details_whole_and_in_order() {
    let mut page = update_page();
    page.paragraphs = (1..=6)
        .map(|n| format!("Paragraph {n}: {}", "words ".repeat(20)))
        .collect();
    for dpi in [96, 120, 144] {
        let layout = page_at(page.clone(), dpi);
        let shown = of_kind(&layout, Kind::Paragraph);
        assert!(shown.len() < page.paragraphs.len());
        assert_eq!(shown, page.paragraphs[..shown.len()]);
        assert_eq!(of_kind(&layout, Kind::Toggle), ["Show details"]);
        assert_inside_and_apart(&layout, dpi);
        let open = laid(&Screen::Page(page.clone()), true, dpi);
        let details = &find(&open, DETAILS).text;
        assert!(
            page.paragraphs
                .iter()
                .all(|paragraph| details.contains(paragraph.as_str()))
        );
        assert!(details.ends_with("Delete DLLModules\\retrofit.dll"));
        assert!(matches!(
            find(&open, DETAILS).kind,
            Kind::Details { scroll: true }
        ));
        assert_eq!(name_of(&open, DETAILS), "Details");
        assert_inside_and_apart(&open, dpi);
    }
}

#[test]
fn a_notice_sits_in_its_box_and_a_long_one_goes_to_the_details() {
    let mut page = update_page();
    page.commands.clear();
    page.credit = None;
    page.rows.clear();
    page.lead = "Retrofit could not be installed".to_owned();
    page.notice = Some("Could not write DLLModules\\retrofit.dll: access is denied.".to_owned());
    page.paragraphs = vec!["Close it, then try again.".to_owned()];
    let layout = page_at(page.clone(), 96);
    assert_eq!(of_kind(&layout, Kind::Notice).len(), 1);
    assert!(
        layout
            .decor
            .iter()
            .any(|decor| matches!(decor, Decor::Notice(_)))
    );
    assert!(layout.elements.iter().all(|element| element.id != DETAILS));
    assert_eq!(
        of_kind(&layout, Kind::Paragraph),
        ["Close it, then try again."]
    );
    assert_inside_and_apart(&layout, 96);

    let long = format!(
        "Could not write it. Not put back: {}.",
        "D:\\Games\\file.dll; ".repeat(40)
    );
    page.notice = Some(long.clone());
    for dpi in [96, 144] {
        let layout = page_at(page.clone(), dpi);
        assert!(of_kind(&layout, Kind::Notice).is_empty());
        assert!(find(&layout, DETAILS).text.starts_with(&long));
        assert_inside_and_apart(&layout, dpi);
    }
}

// Guards the link of a credit wrapped to two lines beside the buttons: it goes below, not on the second line.
#[test]
fn a_credit_that_wraps_beside_the_buttons_has_the_link_under_its_last_line() {
    let mut page = update_page();
    page.commands = vec![command(
        Choice::Run(Action::Install),
        "Repair",
        &["Write DLLModules\\Retrofit\\slots.txt"],
    )];
    for dpi in [96, 120, 144] {
        let layout = page_at(page.clone(), dpi);
        let credit = layout
            .elements
            .iter()
            .find(|element| element.kind == Kind::Credit)
            .expect("the page has a credit");
        assert!(credit.rect.y >= scale(CLIENT.1 - FOOTER, dpi), "{credit:?}");
        assert_eq!(credit.rect.height, 2 * leading(Font::Credit, dpi));
        assert_eq!(find(&layout, LINK).rect.y, credit.rect.bottom());
        assert_eq!(ids(&layout), [TOGGLE, LINK, CLOSE, 100]);
        assert_inside_and_apart(&layout, dpi);
    }
}

// Beside three buttons the credit was squeezed to a few characters per line. It moves to the panel's foot instead,
// with the body above it and its link ahead of the buttons in Tab order.
#[test]
fn a_credit_crowded_out_of_the_footer_lies_at_the_panels_foot() {
    let mut page = update_page();
    page.commands[0].label = "Finish installing".to_owned();
    for dpi in [96, 120, 144] {
        let layout = page_at(page.clone(), dpi);
        let credit = layout
            .elements
            .iter()
            .find(|element| element.kind == Kind::Credit)
            .expect("the page has a credit");
        let link = find(&layout, LINK);
        let foot = scale(CLIENT.1 - FOOTER, dpi) - scale(BODY_PADDING_BOTTOM, dpi);
        assert_eq!(credit.rect.x, scale(MARGIN, dpi));
        assert_eq!(credit.rect.bottom(), foot);
        assert_eq!(credit.rect.height, leading(Font::Credit, dpi));
        assert_eq!(link.rect.y, credit.rect.y);
        assert_eq!(link.rect.x, credit.rect.right() + scale(GAP, dpi));
        for element in &layout.elements {
            if !matches!(
                element.kind,
                Kind::Button { .. } | Kind::Credit | Kind::Link
            ) {
                assert!(
                    element.rect.bottom() <= credit.rect.y,
                    "{element:?} reaches the credit"
                );
            }
        }
        assert_eq!(ids(&layout), [TOGGLE, LINK, 101, CLOSE, 100]);
        assert_inside_and_apart(&layout, dpi);
    }
}

// A credit that fits in two lines stays beside the buttons; a third line sends it to the panel's foot.
#[test]
fn a_credit_three_lines_tall_beside_the_buttons_goes_to_the_panel() {
    let dpi = 96;
    let mut page = update_page();
    page.commands.truncate(1);
    let measure = Fake { dpi };
    let builder = Builder {
        measure: &measure,
        dpi,
        elements: Vec::new(),
        decor: Vec::new(),
        next_static: FIRST_STATIC,
        panel_credit: 0,
    };
    let (left, right) = builder.footer_columns(&page).credit;
    let leading = leading(Font::Credit, dpi);
    let mut text = String::new();
    while builder.lines(Kind::Credit, &text, right - left) < 3 * leading {
        text.push_str("word ");
    }
    page.credit = Some(Credit {
        text: Box::leak(text.trim_end().to_owned().into_boxed_str()),
        source: Source::Link("its source code"),
    });
    let layout = page_at(page, dpi);
    let credit = layout
        .elements
        .iter()
        .find(|element| element.kind == Kind::Credit)
        .expect("the page has a credit");
    assert!(
        credit.rect.bottom() < scale(CLIENT.1 - FOOTER, dpi),
        "{credit:?}"
    );
    assert_inside_and_apart(&layout, dpi);
}

// For every set of commands a page can offer, with the credit as a link and written out, measured in the window's
// real fonts: the buttons fit the footer and the credit is not squeezed into a sliver beside them.
#[test]
fn every_footer_fits_in_the_window_fonts() {
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC};

    use crate::ui::paint::DcMeasure;
    use crate::ui::theme::Theme;

    let install = |label: &str| {
        command(
            Choice::Run(Action::Install),
            label,
            &[r"Write DLLModules\retrofit.dll"],
        )
    };
    let uninstall = command(
        Choice::Run(Action::Uninstall),
        "Uninstall",
        &[r"Delete DLLModules\retrofit.dll"],
    );
    let subscribe = command(Choice::Subscribe, pages::SUBSCRIBE_ON_STEAM, &[]);
    let skip = command(Choice::Skip, pages::SKIP_FOR_NOW, &[]);
    let sets = [
        vec![install("Install")],
        vec![install("Update"), uninstall.clone()],
        vec![install("Repair"), uninstall.clone()],
        vec![install("Install the older version"), uninstall.clone()],
        vec![install("Finish installing"), uninstall.clone()],
        vec![
            command(
                Choice::Run(Action::TakeOver),
                "Take over this copy",
                &[r"Write DLLModules\Retrofit\slots.txt"],
            ),
            uninstall.clone(),
        ],
        vec![uninstall.clone()],
        vec![command(
            Choice::ChooseFolder,
            "Choose the game's folder",
            &[],
        )],
        vec![command(
            Choice::Elevate,
            "Run this setup as administrator",
            &["This game folder lets only administrators change it."],
        )],
        // The Workshop step: the status page without a subscription, the page waiting for one (only Skip when
        // running as administrator), and the final page with the rating offer.
        vec![subscribe.clone(), uninstall],
        vec![subscribe, skip.clone()],
        vec![skip],
        vec![command(Choice::Rate, pages::RATE_ON_STEAM, &[])],
    ];
    let sources = [
        Source::Link("its source code"),
        Source::Text("source: github.com/QuestionableM/SM-DLL-Injector".to_owned()),
    ];
    for dpi in [96, 120, 144] {
        let theme = Theme::new(dpi);
        // SAFETY: a memory DC for measuring text, deleted at the end of the iteration.
        let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        let measure = DcMeasure { dc, theme: &theme };
        for commands in &sets {
            for source in &sources {
                let mut page = update_page();
                page.commands.clone_from(commands);
                page.credit = Some(Credit {
                    text: "Includes SM-DLL-Injector by QuestionableM, GPL-3.0",
                    source: source.clone(),
                });
                let laid = layout(&Screen::Page(page), false, &measure, dpi);
                assert_inside_and_apart(&laid, dpi);
                let credit = laid
                    .elements
                    .iter()
                    .find(|element| element.kind == Kind::Credit)
                    .expect("the page has a credit");
                let shown = Font::Credit.shown(&credit.text);
                let lines = wrap(&shown, credit.rect.width, &|line| {
                    measure.width(Font::Credit, line)
                })
                .len();
                let limit = if matches!(source, Source::Link(_)) {
                    2
                } else {
                    3
                };
                assert!(lines <= limit, "{lines} lines: {credit:?}");
                assert_eq!(
                    credit.rect.height,
                    i32::try_from(lines).expect("few") * leading(Font::Credit, dpi),
                    "{credit:?}"
                );
            }
        }
        // SAFETY: the DC created above, no longer used.
        unsafe { DeleteDC(dc) };
    }
}

// The status page when the Workshop item is not subscribed: a fourth row, Subscribe beside Uninstall, the summary,
// and the credit pushed to the panel's foot. The rows shrink so the summary stays clear of the credit.
#[test]
fn four_rows_their_summary_and_the_credit_at_the_foot_fit_in_the_window_fonts() {
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC};

    use crate::ui::paint::DcMeasure;
    use crate::ui::theme::Theme;

    let mut page = update_page();
    page.rows.push(Row {
        label: "Steam Workshop",
        value: pages::NOT_SUBSCRIBED.to_owned(),
        state: Some(State::Missing),
    });
    page.commands = vec![
        command(Choice::Subscribe, pages::SUBSCRIBE_ON_STEAM, &[]),
        command(
            Choice::Run(Action::Uninstall),
            "Uninstall",
            &[r"Delete DLLModules\retrofit.dll"],
        ),
    ];
    let sources = [
        Source::Link("its source code"),
        Source::Text("source: github.com/QuestionableM/SM-DLL-Injector".to_owned()),
    ];
    for dpi in [96, 120, 144] {
        let theme = Theme::new(dpi);
        // SAFETY: a memory DC for measuring text, deleted at the end of the iteration.
        let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        let measure = DcMeasure { dc, theme: &theme };
        for source in &sources {
            page.credit = Some(Credit {
                text: "Includes SM-DLL-Injector by QuestionableM, GPL-3.0",
                source: source.clone(),
            });
            let laid = layout(&Screen::Page(page.clone()), false, &measure, dpi);
            assert_inside_and_apart(&laid, dpi);
            let labels: Vec<&Element> = laid
                .elements
                .iter()
                .filter(|element| element.kind == Kind::Label)
                .collect();
            assert_eq!(labels.len(), 4);
            for label in labels {
                assert!(
                    label.rect.height >= scale(LEAST_ROW_HEIGHT - 1, dpi),
                    "{label:?} at {dpi}"
                );
            }
            assert!(
                laid.elements
                    .iter()
                    .any(|element| element.kind == Kind::Summary)
            );
        }
        // SAFETY: the DC created above, no longer used.
        unsafe { DeleteDC(dc) };
    }
}

#[test]
fn a_credit_written_out_has_no_link() {
    let mut page = update_page();
    page.credit = Some(Credit {
        text: "Includes SM-DLL-Injector by QuestionableM, GPL-3.0",
        source: Source::Text("source: example.org".to_owned()),
    });
    let layout = page_at(page.clone(), 96);
    assert!(layout.elements.iter().all(|element| element.id != LINK));
    assert!(
        layout
            .elements
            .iter()
            .any(|element| element.kind == Kind::Credit
                && element.text
                    == "Includes SM-DLL-Injector by QuestionableM, GPL-3.0, source: example.org")
    );
    assert_inside_and_apart(&layout, 96);
    // Beside the buttons, without a link line below, the credit is centred vertically in the footer.
    page.commands.truncate(1);
    for dpi in [96, 120, 144] {
        let layout = page_at(page.clone(), dpi);
        let credit = layout
            .elements
            .iter()
            .find(|element| element.kind == Kind::Credit)
            .expect("the page has a credit");
        let top = scale(CLIENT.1 - FOOTER, dpi);
        assert_eq!(
            credit.rect.y,
            top + (scale(FOOTER, dpi) - credit.rect.height) / 2,
            "{credit:?} at {dpi}"
        );
    }
}

#[test]
fn the_administrator_command_carries_the_shield() {
    let mut page = update_page();
    page.commands = vec![command(
        Choice::Elevate,
        "Run this setup as administrator",
        &["This game folder lets only administrators change it."],
    )];
    page.credit = None;
    for dpi in [96, 144] {
        let layout = page_at(page.clone(), dpi);
        assert_eq!(
            find(&layout, 100).kind,
            Kind::Button {
                primary: true,
                shield: true,
                cap: Some(Key::Enter)
            }
        );
        assert_inside_and_apart(&layout, dpi);
    }
}

#[test]
fn the_done_page_shows_the_badge_above_its_lead() {
    let page = Page {
        tab: Tab {
            action: "Install",
            done: true,
        },
        notice: None,
        lead: "Retrofit 0.4.0 is installed".to_owned(),
        rows: Vec::new(),
        paragraphs: vec!["Start Scrap Mechanic through Steam as usual.".to_owned()],
        commands: Vec::new(),
        credit: None,
    };
    let layout = page_at(page, 96);
    let Some(Decor::Badge(badge)) = layout.decor.first() else {
        panic!("no badge: {:?}", layout.decor);
    };
    let lead = layout
        .elements
        .iter()
        .find(|element| element.kind == Kind::Lead)
        .expect("a lead");
    assert_eq!(lead.rect.y, badge.bottom() + 16);
    assert_eq!(layout.default, CLOSE);
    assert_inside_and_apart(&layout, 96);
}

#[test]
fn a_running_action_shows_its_progress_and_lists_its_steps() {
    let working = Working {
        tab: Tab {
            action: "Install",
            done: false,
        },
        lead: "Installing Retrofit 0.4.0".to_owned(),
        steps: (1..=12).map(|n| format!("Write file {n}")).collect(),
        done: 1,
        now: Some("Write file 2".to_owned()),
    };
    for dpi in [96, 120, 144] {
        let layout = laid(&Screen::Working(working.clone()), false, dpi);
        assert_eq!(
            find(&layout, PROGRESS).kind,
            Kind::Progress { done: 1, total: 12 }
        );
        assert_eq!(find(&layout, COUNT).text, "2 of 12");
        assert_eq!(find(&layout, NOW).text, "Write file 2");
        let steps = find(&layout, DETAILS);
        assert!(steps.text.starts_with("Write file 1\nWrite file 2\n"));
        let Kind::Steps { item } = steps.kind else {
            panic!("{steps:?}");
        };
        assert_eq!(steps.rect.height % item, 0);
        assert_eq!(name_of(&layout, DETAILS), "Steps");
        assert_eq!(layout.default, CLOSE);
        assert_inside_and_apart(&layout, dpi);
    }
    assert_eq!(Mark::of(&working, 0), Mark::Done);
    assert_eq!(Mark::of(&working, 1), Mark::Now);
    assert_eq!(Mark::of(&working, 2), Mark::Pending);
}

#[test]
fn button_ids_and_command_indexes_round_trip() {
    assert_eq!(command_index(command_id(3)), Some(3));
    assert_eq!(command_index(CLOSE), None);
    assert_eq!(command_index(LINK), None);
    assert_eq!(command_index(TOGGLE), None);
    assert_eq!(command_index(DETAILS), None);
}
