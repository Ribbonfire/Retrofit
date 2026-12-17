//! The notice that marks a test build.
//!
//! Every build that is not a release says it is a personal test build, not to be shared, and names the person it was
//! made for. The setup of such a build writes [`FILE`] into Retrofit's folder with the notice and the name, and the
//! core reads the name back from its first line for the main menu label; a build made for nobody in particular only
//! says that it is a test build. The core cannot carry the name itself, because every tester's core comes from the
//! same closed Workshop item. The notice also binds the build to the tester's Steam account by a signature
//! ([`crate::tester`]).

/// Whether this is a test build: a DEV build bound to the closed Workshop item, a build under the test key, or one
/// built with `test-build` on purpose. Both key features turn `test-build` on.
pub const IS_TEST_BUILD: bool = cfg!(feature = "test-build");

/// The notice file next to the settings, `DLLModules\Retrofit\README-TEST-BUILD.txt`.
pub const FILE: &str = "README-TEST-BUILD.txt";
/// An upper bound on the notice's size; a longer file is not read.
pub const MOST_BYTES: usize = 4096;
/// Names are cut to this many characters.
pub const MOST_NAME_CHARS: usize = 32;

const FIRST_LINE: &str = "Retrofit test build for ";

/// The notice for `recipient`, with CRLF line endings. Its first line names the recipient in the form [`recipient`]
/// parses.
pub fn readme(recipient: &str) -> String {
    let name = shown_name(recipient);
    let first = format!("{FIRST_LINE}{name}");
    let rule = "=".repeat(first.chars().count());
    [
        first.as_str(),
        rule.as_str(),
        "",
        &format!("This is a personal test build of Retrofit, made for {name} alone."),
        "Please do not share it, its setup or these files with anyone.",
        "It runs only on your own Steam account, while you are subscribed to its closed",
        "Steam Workshop item.",
        "",
        &format!("Це тестова збірка Retrofit особисто для {name}. Не поширюй її,"),
        "її setup і ці файли.",
        "Вона працює лише на твоєму акаунті Steam і лише поки ти підписаний на її закритий",
        "предмет у Steam Workshop.",
        "",
    ]
    .join("\r\n")
}

/// The recipient named on the first line of `text`, if that line is one [`readme`] writes.
pub fn recipient(text: &str) -> Option<String> {
    let first = text.lines().next()?.trim_start_matches('\u{feff}');
    let name = shown_name(first.strip_prefix(FIRST_LINE)?);
    (!name.is_empty()).then_some(name)
}

/// Cleans `name` for display in the game and the setup: drops control characters and `#` (MyGUI's colour and tag
/// prefix), trims spaces at both ends and keeps at most [`MOST_NAME_CHARS`] characters.
pub fn shown_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control() && *c != '#')
        .collect::<String>()
        .trim()
        .chars()
        .take(MOST_NAME_CHARS)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_names_its_recipient_on_its_first_line_and_reads_back() {
        let text = readme("Tester1");
        assert!(
            text.starts_with(
                "Retrofit test build for Tester1\r\n===============================\r\n"
            )
        );
        assert!(text.contains("made for Tester1 alone."));
        assert!(text.contains("Це тестова збірка Retrofit особисто для Tester1."));
        assert!(text.len() < MOST_BYTES);
        assert_eq!(recipient(&text).as_deref(), Some("Tester1"));
        assert_eq!(recipient(&readme("Тестер")).as_deref(), Some("Тестер"));
    }

    #[test]
    fn a_name_is_kept_to_one_short_line_without_the_games_tag_sign() {
        assert_eq!(shown_name("  #ff0000Bob\r\nX  "), "ff0000BobX");
        let long = "n".repeat(MOST_NAME_CHARS + 5);
        assert_eq!(shown_name(&long).chars().count(), MOST_NAME_CHARS);
        assert_eq!(recipient(&readme(&long)), Some("n".repeat(MOST_NAME_CHARS)));
    }

    #[test]
    fn any_other_text_names_no_one() {
        assert_eq!(recipient(""), None);
        assert_eq!(recipient("Retrofit test build for \r\n"), None);
        assert_eq!(recipient("Some other file\r\n"), None);
        assert_eq!(
            recipient("\u{feff}Retrofit test build for Ann\r\n").as_deref(),
            Some("Ann")
        );
    }
}
