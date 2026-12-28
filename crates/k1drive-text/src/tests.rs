use std::collections::BTreeSet;

use k1drive_cloud::DriveKind;
use k1drive_reason::{Reason, WaitsFor};

use super::reasons::{self, REASONS};
use super::skipped;
use super::waits::{self, WaitSentence, STILL_HERE, WAITS};
use super::{fill, pieces, Client, Sentence};

fn bytes(n: u64) -> String {
    format!("{n} B")
}

fn said(stored: &str, client: Client) -> String {
    reasons::text(stored, client, DriveKind::OneDrive, &bytes)
}

fn said_of_google(stored: &str, client: Client) -> String {
    reasons::text(stored, client, DriveKind::GoogleDrive, &bytes)
}

/// Every key of `k1drive-reason` has an entry, and every entry is a key:
/// a new code without words, or with no decision that it has none, fails here.
#[test]
fn every_key_of_a_reason_has_an_entry() {
    let keys: BTreeSet<&str> = Reason::ALL.iter().map(Reason::key).collect();
    let entries: Vec<&str> = REASONS.iter().map(|entry| entry.key).collect();
    let unique: BTreeSet<&str> = entries.iter().copied().collect();
    assert_eq!(unique.len(), entries.len(), "a key has two entries");
    assert_eq!(unique, keys);
    // A service's own entry is a key, once.
    for drive in DriveKind::ALL {
        let own: Vec<&str> = reasons::own(drive).iter().map(|entry| entry.key).collect();
        assert_eq!(own.iter().collect::<BTreeSet<_>>().len(), own.len(), "{drive:?}: a key has two entries");
        assert!(own.iter().all(|key| keys.contains(key)), "{drive:?}: {own:?}");
    }
}

/// One of every variant of `WaitsFor` but `Other`. A new variant does not
/// compile until it is listed.
fn every_wait() -> Vec<WaitsFor> {
    let path = || "a/b".to_owned();
    let all = vec![
        WaitsFor::Cycle,
        WaitsFor::Uploads(3),
        WaitsFor::OpenForWriting(path()),
    ];
    for waits in &all {
        match waits {
            WaitsFor::Cycle
            | WaitsFor::Uploads(_)
            | WaitsFor::OpenForWriting(_) => {}
            WaitsFor::Other(_) => unreachable!("not a key of its own"),
        }
    }
    all
}

/// The same for what keeps an item here; and each sentence has the place
/// its variant fills.
#[test]
fn every_key_of_what_is_waited_for_has_an_entry() {
    let all = every_wait();
    let keys: Vec<&str> = all.iter().map(WaitsFor::key).collect();
    let entries: Vec<&str> = WAITS.iter().map(|entry| entry.key).collect();
    assert_eq!(entries, keys);
    for waits in &all {
        let text = waits::text(&waits.to_string()).unwrap();
        match waits::entry(waits.key()).unwrap().sentence {
            WaitSentence::Path(_) => assert!(text.contains("a/b") && !text.contains('{'), "{text}"),
            WaitSentence::Count { .. } => assert_eq!(text, "Still on this computer: 3 changes in it wait to be uploaded."),
            WaitSentence::Plain => assert_eq!(text, STILL_HERE),
        }
    }
    assert_eq!(waits::text(""), None);
    assert_eq!(waits::text("uploads:1").unwrap(), "Still on this computer: 1 change in it waits to be uploaded.");
    // What no key spells, though it begins like one.
    for stored in ["uploads:many", "cycle:1", "something-new:a/b"] {
        assert_eq!(waits::text(stored).unwrap(), STILL_HERE, "{stored}");
    }
}

/// A sentence is written as the window shows it, names only places that are
/// filled, and the clients differ only where an entry says so.
#[test]
fn the_sentences_are_whole_and_their_places_are_filled() {
    for entry in DriveKind::ALL.iter().flat_map(|&drive| reasons::own(drive)).chain(REASONS) {
        for (sentence, places) in [(entry.bare, &["key", "service"][..]), (entry.detailed, &["detail", "needs", "free", "service"][..])] {
            let Some(sentence) = sentence else { continue };
            for client in [Client::Desktop, Client::CommandLine] {
                let text = sentence.of(client).expect("a reason's sentence is every client's");
                // A capital, or the service's name, which has one.
                assert!(text.starts_with(char::is_uppercase) || text.starts_with("{service}"), "{}: {text}", entry.key);
                for piece in pieces(text) {
                    match piece {
                        Ok(written) => assert!(!written.contains(['{', '}', '%']), "{}: {text}", entry.key),
                        Err(name) => assert!(places.contains(&name), "{}: no place {{{name}}} here: {text}", entry.key),
                    }
                }
                // A sentence ends with a full stop, or with the detail it gives.
                assert!(text.ends_with('.') || text.ends_with("{detail}"), "{}: {text}", entry.key);
            }
            if let Sentence::Each { desktop, command_line } = sentence {
                assert_ne!(desktop, command_line, "{}: one sentence is enough", entry.key);
            }
        }
        // Nothing with a detail is worded while the key alone is not.
        assert!(entry.bare.is_some() || entry.detailed.is_none(), "{}", entry.key);
    }
}

/// How a stored reason is cut and worded: the key alone, a detail, sizes,
/// and what has no sentence, which comes back as it was sent.
#[test]
fn a_stored_reason_is_worded_by_its_key_and_what_stands_behind_it() {
    assert_eq!(reasons::split("refused: bad: name"), ("refused", Some("bad: name")));
    assert_eq!(reasons::split("too-big:300:20"), ("too-big", Some("300:20")));
    assert_eq!(reasons::split("network"), ("network", None));

    assert_eq!(said("refused", Client::Desktop), "Refused by OneDrive.");
    assert_eq!(said("refused: bad: name", Client::CommandLine), "OneDrive refused it: bad: name");
    assert_eq!(said("refused: {key}", Client::Desktop), "OneDrive refused it: {key}");
    assert_eq!(said("blocked", Client::Desktop), "K1Drive's record of this change is incomplete (blocked): it stays here until the file is changed again.");
    assert_eq!(said("too-big:300:20", Client::Desktop), "Too big: needs 300 B, 20 B free.");
    assert_eq!(said("too-big:0300:+20", Client::CommandLine), "Too big: needs 300 B, 20 B free.");
    assert_eq!(said("not allowed now: the folder is read-only", Client::Desktop), "Uploads are not allowed now: it goes on when they are (the folder is read-only).");
    for stored in ["download-failed", "download-failed: errno 5", "network: connection reset", "symlink: x", "too-big: x", "too-big:x:1", "too-big:", "ignored", "something-new", ""] {
        for client in [Client::Desktop, Client::CommandLine] {
            assert_eq!(said(stored, client), stored);
        }
    }
    assert_eq!(fill("{a} and {b}, {a}", &[("a", "{b}"), ("b", "2")]), "{b} and 2, {b}");
}

/// The reasons of an upload tried again or waiting for its folder: the daemon writes the key
/// alone, and each client says its sentence.
#[test]
fn upload_retry_and_destination_reasons_have_their_sentence() {
    let cases = [
        (Reason::NotFound, "OneDrive could not find the item or its destination folder, so K1Drive will check for changes."),
        (Reason::Changed, "The local file changed before or during upload, so K1Drive will try again."),
        (
            Reason::Parent,
            "K1Drive cannot send this change because the destination folder is missing from OneDrive or is never uploaded; it will be sent once that folder is uploaded.",
        ),
        (Reason::Hash, "The file contents in OneDrive did not match what was sent, so K1Drive will retry the upload from the beginning."),
    ];
    for (reason, sentence) in cases {
        for client in [Client::Desktop, Client::CommandLine] {
            assert_eq!(said(reason.key(), client), sentence);
        }
    }
}

/// The clients say the same but where each names its own controls.
#[test]
fn the_clients_differ_only_in_their_own_controls() {
    let differing: Vec<&str> = REASONS.iter().filter(|entry| said(entry.key, Client::Desktop) != said(entry.key, Client::CommandLine)).map(|entry| entry.key).collect();
    assert_eq!(differing, ["forbidden", "waiting-for-space", "too-big", "not-granted", "removal-not-confirmed"]);
    assert_eq!(said("not-granted", Client::CommandLine), "In a folder shared with you, which K1Drive may not change yet: allow it with `account consent`.");
    assert_eq!(said("removal-not-confirmed", Client::Desktop), "Removed here, in a folder shared with you: it is still in the cloud and waits for your answer.");
    assert_eq!(said("waiting-for-space", Client::Desktop), "OneDrive is full: free up space in OneDrive, then choose Sync Now.");
    assert_eq!(said("waiting-for-space", Client::CommandLine), "Waiting for space: OneDrive is full.");
    assert_eq!(said("too-big", Client::CommandLine), "Too big for the space left in OneDrive: free up space there, then `sync refresh`.");
    let differing: Vec<&str> =
        REASONS.iter().filter(|entry| said_of_google(entry.key, Client::Desktop) != said_of_google(entry.key, Client::CommandLine)).map(|entry| entry.key).collect();
    assert_eq!(differing, ["forbidden", "waiting-for-space", "too-big", "not-granted", "removal-not-confirmed"]);
}

/// A Google Drive account's reasons name Google Drive, and the storage that is full is the Google
/// account's, which Gmail and Google Photos share.
#[test]
fn a_google_drive_accounts_reasons_are_googles() {
    assert_eq!(said_of_google("refused: bad: name", Client::CommandLine), "Google Drive refused it: bad: name");
    assert_eq!(said_of_google("network", Client::Desktop), "Google Drive could not be reached: tried again later.");
    assert!(said_of_google("quota-exceeded", Client::Desktop).contains("Gmail and Google Photos share it"));
    assert_eq!(said_of_google("waiting-for-space", Client::CommandLine), "Waiting for space: the Google account's storage is full.");
    assert_eq!(said_of_google("too-big:300:20", Client::Desktop), "Too big: needs 300 B, 20 B free.");
    for entry in REASONS {
        assert!(!said_of_google(entry.key, Client::Desktop).replace("K1Drive", "").contains("OneDrive"), "{}", entry.key);
    }
}

/// A library's reasons name SharePoint, and what is full is the storage of its site: nobody is told
/// to free up space in their OneDrive.
#[test]
fn a_librarys_reasons_are_sharepoints() {
    let said_of_library = |stored: &str, client| reasons::text(stored, client, DriveKind::SharePoint, &bytes);
    assert_eq!(said_of_library("network", Client::Desktop), "SharePoint could not be reached: tried again later.");
    assert_eq!(said_of_library("waiting-for-space", Client::CommandLine), "Waiting for space: the SharePoint site's storage is full.");
    assert_eq!(said_of_library("too-big:300:20", Client::Desktop), "Too big: needs 300 B, 20 B free.");
    for key in ["quota-exceeded", "waiting-for-space", "too-big"] {
        assert!(said_of_library(key, Client::Desktop).contains("ask its owner for more space"), "{key}");
    }
    for entry in REASONS {
        assert!(!said_of_library(entry.key, Client::Desktop).contains("OneDrive"), "{}", entry.key);
    }
}

/// Each reason an item is not shown has a sentence of its own, and a reason this build does
/// not know the one for anything else (`unsupported`).
#[test]
fn each_reason_an_item_is_not_shown_has_its_sentence() {
    let text = |reason: &str| skipped::text(reason, DriveKind::OneDrive);
    let known = ["personal-vault", "shared", "library", "onenote", "shown-at-shortcut", "no-valid-size", "reserved-name"];
    let sentences: BTreeSet<String> = known.iter().map(|reason| text(reason)).collect();
    assert_eq!(sentences.len(), known.len(), "two reasons share a sentence");
    assert!(!sentences.contains(&text("unsupported")));
    assert_eq!(text("something-new"), text("unsupported"));
    assert!(text("onenote").starts_with("A OneNote notebook"));
}

#[test]
fn every_reason_of_a_read_only_library_has_its_words() {
    for reason in k1drive_cloud::LibraryReadOnly::ALL {
        for client in [Client::Desktop, Client::CommandLine] {
            assert!(crate::library_rules::text(reason.as_str(), client).is_some_and(|text| text.contains("read-only") && text.ends_with('.')), "{reason:?}");
        }
        assert!(crate::library_rules::short_text(reason.as_str()).is_some());
        assert_eq!(crate::library_rules::switch_text(reason.as_str()).is_some(), reason.rules_out_two_way_sync(), "{reason:?}");
    }
    assert_eq!((crate::library_rules::text("", Client::Desktop), crate::library_rules::short_text("of-a-later-build")), (None, None));
}
