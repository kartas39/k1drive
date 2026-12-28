use super::*;

#[test]
fn each_reason_is_read_back_from_its_word() {
    for reason in LibraryReadOnly::ALL {
        assert_eq!(LibraryReadOnly::from_word(reason.as_str()), Some(reason));
    }
    assert_eq!(LibraryReadOnly::from_word(""), None);
}

#[test]
fn what_a_reading_says_of_the_library_stands_until_another_answer() {
    use LibraryReadOnly::{CheckOut, NotChecked, NotSaid};
    let (unanswered, not_said) = (Err(LibraryRuleUnread::Unanswered("503".into())), Err(LibraryRuleUnread::NotSaid("403".into())));
    for (before, read, after) in [
        (Some(NotChecked), Ok(None), None),
        (None, Ok(Some(CheckOut)), Some(CheckOut)),
        (Some(CheckOut), Ok(None), None),
        // No answer before: it stays unknown, or SharePoint does not say.
        (Some(NotChecked), unanswered.clone(), Some(NotChecked)),
        (Some(NotChecked), not_said.clone(), Some(NotSaid)),
        // The last answer stands.
        (None, unanswered.clone(), None),
        (None, not_said.clone(), None),
        (Some(CheckOut), unanswered.clone(), Some(CheckOut)),
        (Some(CheckOut), not_said, Some(CheckOut)),
        (Some(NotSaid), unanswered, Some(NotSaid)),
    ] {
        assert_eq!(decide_library_rule_after(before, &read), after, "{before:?}, then {read:?}");
    }
}

#[test]
fn the_last_answer_is_read_back_as_it_was_kept() {
    for rule in LibraryReadOnly::ALL.map(Some).into_iter().chain([None]) {
        assert_eq!(library_rule_from_kept(kept_library_rule(rule)), rule);
    }
    assert_eq!(library_rule_from_kept(""), Some(LibraryReadOnly::NotChecked), "kept by a build before, or no answer yet");
}
