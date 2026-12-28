use k1drive_cloud::{DriveKind, LibraryReadOnly};

use super::{access_text, decide_permission_need, is_unreadable, item_text, state_text, PermissionNeed};
use crate::Client;

/// Every state that keeps a folder from syncing has a whole sentence for each client and
/// service; `syncing` has none, and neither has a state this build does not know.
#[test]
fn every_state_but_syncing_has_a_sentence_for_each_client() {
    for drive in DriveKind::ALL {
        for client in [Client::Desktop, Client::CommandLine] {
            for state in ["unreachable", "library-unreachable", "not-granted", "changes-not-listed"].into_iter().chain(LibraryReadOnly::ALL.map(LibraryReadOnly::as_str)) {
                let sentence = state_text(state, client, drive).unwrap_or_else(|| panic!("{state}"));
                assert!(sentence.starts_with(char::is_uppercase) && sentence.ends_with('.') && !sentence.contains(['{', '}']), "{sentence}");
            }
            assert_eq!((state_text("syncing", client, drive), state_text("later", client, drive)), (None, None));
        }
    }
    for state in ["not-granted", LibraryReadOnly::WritesNotGranted.as_str()] {
        assert!(state_text(state, Client::CommandLine, DriveKind::OneDrive).unwrap().contains("`account consent`"), "{state}");
        assert!(state_text(state, Client::Desktop, DriveKind::OneDrive).unwrap().contains("needs your permission"), "{state}");
    }
    assert!(state_text("changes-not-listed", Client::Desktop, DriveKind::OneDrive).unwrap().starts_with("The owner's OneDrive"));
}

/// Only the person's permission is asked for, and only while it is not given: a folder to view only
/// waits for its owner.
#[test]
fn a_folder_waits_for_the_permission_it_is_kept_back_by() {
    for (state, consent, need) in [
        ("not-granted", "not-given", Some(PermissionNeed::Sync)),
        ("writes-not-granted", "not-given", Some(PermissionNeed::Change)),
        ("writes-not-granted", "given-to-read", Some(PermissionNeed::Change)),
        ("writes-not-granted", "given", None),
        ("not-granted", "", None),
        ("not-granted", "not-needed", None),
        ("view-only", "not-given", None),
        ("unreachable", "not-given", None),
        ("syncing", "not-given", None),
    ] {
        assert_eq!(decide_permission_need(state, consent), need, "{state} {consent}");
    }
}

/// A library that is only read here is no fault to mend; one that cannot be read is.
#[test]
fn a_library_that_takes_no_changes_is_read_all_the_same() {
    assert!(is_unreadable("library-unreachable") && is_unreadable("unreachable") && !is_unreadable("syncing"));
    assert!(LibraryReadOnly::ALL.iter().all(|rule| !is_unreadable(rule.as_str())));
}

#[test]
fn the_access_and_the_line_of_an_item_say_whose_folder_and_what_may_be_done() {
    assert_eq!((access_text("write"), access_text("read"), access_text("unknown")), (Some("Can edit"), Some("Can view"), None));
    assert_eq!(item_text("Ann", "read"), "In a folder Ann shared with you: it is read-only, nothing in it can be changed.");
    assert_eq!(item_text("Ann", "write"), "In a folder Ann shared with you: you can edit it.");
    assert_eq!(item_text("", "unknown"), "In a folder shared with you.");
}
