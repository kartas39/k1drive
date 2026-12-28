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
    use LibraryReadOnly::{CheckOut, NotChecked, NotSaid, ViewOnly, WritesNotGranted};
    let (unanswered, not_said) = (Err(LibraryRuleUnread::Unanswered("503".into())), Err(LibraryRuleUnread::NotSaid("403".into())));
    for (before, read, after) in [
        (Some(NotChecked), Ok(None), None),
        (None, Ok(Some(CheckOut)), Some(CheckOut)),
        (Some(CheckOut), Ok(None), None),
        (Some(ViewOnly), Ok(Some(WritesNotGranted)), Some(WritesNotGranted)),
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

/// The four reasons SharePoint gives are kept, and stand while no answer comes. That it takes
/// changes, or did not say, is not, nor that K1Drive was not allowed to write: the switch to two-way sync is free then, and asks anew.
#[test]
fn a_library_set_to_read_only_keeps_a_reason_sharepoint_gave_and_nothing_else() {
    use LibraryReadOnly::{Approval, CheckOut, Drafts, NotChecked, NotSaid, ViewOnly, WritesNotGranted};
    for reason in [ViewOnly, CheckOut, Approval, Drafts] {
        assert!(reason.rules_out_two_way_sync());
        assert_eq!(library_rule_while_read_only(Some(reason)), Some(reason));
        assert_eq!(decide_library_rule_after_while_read_only(Some(NotChecked), &Ok(Some(reason))), Some(reason));
    }
    for rule in [None, Some(WritesNotGranted), Some(NotChecked), Some(NotSaid)] {
        assert_eq!(library_rule_while_read_only(rule), Some(NotChecked));
    }
    let (unanswered, not_said) = (Err(LibraryRuleUnread::Unanswered("503".into())), Err(LibraryRuleUnread::NotSaid("403".into())));
    for (before, read, after) in [
        (CheckOut, Ok(None), NotChecked),
        (ViewOnly, Ok(Some(WritesNotGranted)), NotChecked),
        (CheckOut, unanswered.clone(), CheckOut),
        (CheckOut, not_said.clone(), NotChecked),
        (NotChecked, unanswered, NotChecked),
        (NotChecked, not_said, NotChecked),
    ] {
        assert_eq!(decide_library_rule_after_while_read_only(Some(before), &read), Some(after), "{before:?}, then {read:?}");
    }
}

#[test]
fn the_last_answer_is_read_back_as_it_was_kept() {
    for rule in LibraryReadOnly::ALL.map(Some).into_iter().chain([None]) {
        assert_eq!(library_rule_from_kept(kept_library_rule(rule)), rule);
    }
    assert_eq!(library_rule_from_kept(""), Some(LibraryReadOnly::NotChecked), "kept by a build before, or no answer yet");
}
