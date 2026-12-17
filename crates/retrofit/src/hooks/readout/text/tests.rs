use super::*;
use crate::hooks::readout::text;

fn reading_at(ticks_per_second: f64) -> Reading {
    Reading {
        frames_per_second: 143.5,
        ticks_per_second,
        shortest_ms: 5.04,
        mean_ms: 6.97,
        longest_ms: 12.25,
    }
}

#[test]
fn the_line_rounds_the_rates_and_keeps_to_ascii_with_a_hash_only_in_colour_and_language_tags() {
    let simple = text::line(&reading_at(39.6), None);
    assert_eq!(simple.as_c_str(), c"144 FPS   40 TPS");
    let detail = Detail {
        low_fps: Some(87.4),
        levels: Levels::default().with(8),
        speed_up: None,
    };
    let detailed = text::line(&reading_at(39.6), Some(&detail));
    assert_eq!(
        detailed.as_c_str(),
        c"144 FPS   40 TPS\n7.0 ms (5.0-12.2)   1% low 87 FPS\n#{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}: #{MENU_OPTIONS_GAMEPLAY_PHYSICS_ADVANCED}"
    );
    let early = Detail {
        low_fps: None,
        levels: Levels::default(),
        speed_up: Some("Physics speed-up: #fec72e#{OFF}".to_owned()),
    };
    let early = text::line(&reading_at(39.6), Some(&early));
    assert_eq!(
        early.as_c_str(),
        c"144 FPS   40 TPS\n7.0 ms (5.0-12.2)\nPhysics speed-up: #fec72e#{OFF}#ffffff"
    );
    let every_level = Detail {
        levels: (0..12).fold(Levels::default(), Levels::with),
        ..detail
    };
    let every_level = text::line(&reading_at(39.4), Some(&every_level));
    let simple_levels: String = (1..=8)
        .map(|n| format!("#{{MENU_OPTIONS_GAMEPLAY_PHYSICS_SIMPLE{n}}} / "))
        .collect();
    assert!(
        CStr::to_str(&every_level)
            .expect("ASCII")
            .ends_with(&format!(
                ": {simple_levels}#{{MENU_OPTIONS_GAMEPLAY_PHYSICS_ADVANCED}} / \
             #{{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART}} / #{{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART_FAST}} / \
             #{{MENU_OPTIONS_GAMEPLAY_PHYSICS_ADVANCED_FAST}}"
            )),
        "0..7 are Simple 1..8, then Advanced, Smart, Smart (Fast) and Advanced (Fast): {every_level:?}"
    );
    for line in [simple, detailed, early, every_level] {
        let bytes = CStr::to_bytes(&line);
        let mut untagged = String::from_utf8_lossy(bytes)
            .replace("#fec72e", "")
            .replace("#ffffff", "");
        while let Some(start) = untagged.find("#{") {
            let end = start + untagged[start..].find('}').expect("a closed tag") + 1;
            assert!(
                untagged[start + 2..end - 1]
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'),
                "{line:?}"
            );
            untagged.replace_range(start..end, "");
        }
        assert!(bytes.is_ascii() && !untagged.contains('#'), "{line:?}");
    }
}

#[test]
fn the_tick_rate_takes_the_warning_colour_below_40_and_the_critical_one_below_30_then_white_again()
{
    let line = |rate| text::line(&reading_at(rate), None);
    assert_eq!(line(40.0).as_c_str(), c"144 FPS   40 TPS");
    assert_eq!(line(39.4).as_c_str(), c"144 FPS   #fec72e39 TPS#ffffff");
    assert_eq!(line(29.6).as_c_str(), c"144 FPS   #fec72e30 TPS#ffffff");
    assert_eq!(line(29.4).as_c_str(), c"144 FPS   #e52c2c29 TPS#ffffff");
    let detail = Detail {
        low_fps: None,
        levels: Levels::default(),
        speed_up: None,
    };
    let detailed = text::line(&reading_at(12.0), Some(&detail));
    assert_eq!(
        detailed.as_c_str(),
        c"144 FPS   #e52c2c12 TPS#ffffff\n7.0 ms (5.0-12.2)",
        "the lines under it in the box's white"
    );
}

#[test]
fn detailed_says_the_level_and_the_speed_up_each_on_a_line_of_its_own_as_each_applies() {
    let line = |levels: Levels, speed_up: Option<&str>| {
        let detail = Detail {
            low_fps: None,
            levels,
            speed_up: speed_up.map(str::to_owned),
        };
        text::line(&reading_at(40.0), Some(&detail))
    };
    let smart = Levels::default().with(9);
    let russian = Some("Ускорение физики: #fec72e#{OFF}");
    assert_eq!(
        line(smart, russian).to_str(),
        Ok(
            "144 FPS   40 TPS\n7.0 ms (5.0-12.2)\n#{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}: \
             #{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART}\nУскорение физики: #fec72e#{OFF}#ffffff"
        )
    );
    assert_eq!(
        line(smart, None).as_c_str(),
        c"144 FPS   40 TPS\n7.0 ms (5.0-12.2)\n#{MENU_OPTIONS_GAMEPLAY_PHYSICS_QUALITY}: #{MENU_OPTIONS_GAMEPLAY_PHYSICS_SMART}"
    );
    assert_eq!(
        line(Levels::default(), russian).to_str(),
        Ok("144 FPS   40 TPS\n7.0 ms (5.0-12.2)\nУскорение физики: #fec72e#{OFF}#ffffff")
    );
    assert_eq!(
        line(Levels::default(), None).as_c_str(),
        c"144 FPS   40 TPS\n7.0 ms (5.0-12.2)"
    );
}

#[test]
fn a_lines_count_is_its_breaks_and_one() {
    assert_eq!(text::line_count(c""), 1);
    assert_eq!(text::line_count(c"144 FPS   40 TPS"), 1);
    assert_eq!(text::line_count(c"a\nb"), 2);
    let four = text::line(
        &reading_at(40.0),
        Some(&Detail {
            low_fps: None,
            levels: Levels::default().with(9),
            speed_up: Some("物理加速: #{ON}".to_owned()),
        }),
    );
    assert_eq!(text::line_count(&four), 4);
}
