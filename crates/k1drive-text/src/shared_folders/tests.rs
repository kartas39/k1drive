use k1drive_cloud::{DriveKind, LibraryReadOnly};

use super::{access_text, is_unreadable, item_text, state_text};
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
        assert!(state_text(state, Client::Desktop, DriveKind::OneDrive).unwrap().contains("Allow Access…"), "{state}");
    }
    assert!(state_text("changes-not-listed", Client::Desktop, DriveKind::OneDrive).unwrap().starts_with("The owner's OneDrive"));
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
