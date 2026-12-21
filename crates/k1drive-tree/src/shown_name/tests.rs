use std::ffi::OsString;

use super::{make_shown_name, shorten_name, SHORTENED_MAX};

/// A name of `letters` Cyrillic letters and then `end`.
fn cyrillic(letters: usize, end: &str) -> String {
    format!("{}{end}", "я".repeat(letters))
}

fn text(name: &OsString) -> &str {
    name.to_str().expect("a shown name is text")
}

#[test]
fn a_name_linux_takes_is_shown_as_it_is() {
    for name in ["Report.docx", ".bashrc", "Report (2).docx", &"a".repeat(255), &cyrillic(125, ".pdf")] {
        assert_eq!(make_shown_name(name, None, None), name, "{name}");
    }
    assert_eq!(make_shown_name("Budget", Some(".gsheet.html"), None), "Budget.gsheet.html");
    assert_eq!(make_shown_name("Report", None, Some(2)), "Report (2)");
}

#[test]
fn a_longer_name_keeps_its_beginning_and_its_end() {
    let name = format!("{}{}", "a".repeat(200), "b".repeat(56));
    assert_eq!(name.len(), 256);
    let shown = shorten_name(&name);
    assert_eq!(shown, format!("{}…{}", "a".repeat(157), "a".repeat(24) + &"b".repeat(56)));
    assert_eq!(shown.len(), SHORTENED_MAX);
    assert_eq!(SHORTENED_MAX, 240);
    for name in [cyrillic(130, ".pdf"), "Иванов И.И. Отчёт ".repeat(20), cyrillic(400, "")] {
        let shown = shorten_name(&name);
        assert!(shown.len() <= SHORTENED_MAX, "{} bytes", shown.len());
        assert!(shown.contains('…'));
        assert!(name.starts_with(shown.split('…').next().unwrap()) && name.ends_with(shown.split('…').nth(1).unwrap()), "{shown}");
    }
}

#[test]
fn a_shortened_name_is_whole_letters_of_any_script() {
    for name in [cyrillic(200, ".pdf"), "漢字".repeat(60) + ".docx", "😀".repeat(80) + ".txt", "aЯ漢😀".repeat(30)] {
        let shown = shorten_name(&name);
        assert!(name.len() > 255 && shown.len() <= SHORTENED_MAX, "{name}: {} bytes", shown.len());
        assert!(shown.ends_with(name.chars().last().unwrap()), "{shown}");
    }
}

#[test]
fn names_that_differ_at_their_end_stay_apart() {
    let beginning = "Акт сверки взаимных расчётов между обществом с ограниченной ответственностью и индивидуальным предпринимателем за период с января по декабрь прошлого года, ";
    let shown: Vec<OsString> = ["часть первая.pdf", "часть вторая.pdf", "часть 1.pdf", "часть 2.pdf"].map(|end| make_shown_name(&format!("{beginning}{end}"), None, None)).into();
    for (at, one) in shown.iter().enumerate() {
        assert!(text(one).ends_with(".pdf") && one.len() <= SHORTENED_MAX, "{one:?}");
        assert!(shown.iter().skip(at + 1).all(|other| other != one), "{one:?}");
    }
    assert!(text(&shown[3]).ends_with("часть 2.pdf"));
}

#[test]
fn a_web_links_extension_stays_whole_at_the_end() {
    let shown = make_shown_name(&cyrillic(150, ""), Some(".onenote.html"), None);
    assert!(text(&shown).ends_with("я.onenote.html") && shown.len() <= SHORTENED_MAX, "{shown:?}");
    let numbered = make_shown_name(&cyrillic(150, ""), Some(".onenote.html"), Some(2));
    assert!(text(&numbered).ends_with("я (2).onenote.html"), "{numbered:?}");
}

/// The rule that a number never costs a shortened name anything: at the most a shortened name
/// can have, with the first number, the largest given (`NUMBER_TRIES` from 2) and the largest a
/// row can hold.
#[test]
fn a_number_after_a_shortened_name_cuts_nothing_of_it() {
    let names = [("a".repeat(300) + ".pdf", None), (cyrillic(200, ".pdf"), None), ("漢".repeat(100) + ".docx", None), ("😀".repeat(80), None), (cyrillic(150, ""), Some(".onenote.html"))];
    for (name, extension) in names {
        let shortened = make_shown_name(&name, extension, None);
        for (number, mark) in [(2, " (2)"), (1001, " (1001)"), (u32::MAX, " (4294967295)")] {
            let numbered = make_shown_name(&name, extension, Some(number));
            assert!(numbered.len() <= 255, "{numbered:?}: {} bytes", numbered.len());
            assert_eq!(numbered.len(), shortened.len() + mark.len(), "{numbered:?}");
            assert_eq!(text(&numbered).replacen(mark, "", 1), text(&shortened), "nothing of it was cut");
        }
    }
    let longest = make_shown_name(&"a".repeat(300), None, None);
    assert_eq!(longest.len(), SHORTENED_MAX);
    assert_eq!([2, 1001, u32::MAX].map(|number| make_shown_name(&"a".repeat(300), None, Some(number)).len()), [244, 247, 253]);
}
