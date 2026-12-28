//! What a folder shared with the account is, in words: the access and the state that
//! `Folder.SharedFolders` sends, as the window's "Shared With You" and `k1drivectl sync state`
//! show them.

use k1drive_cloud::LibraryReadOnly;

use crate::{fill, library_rules, Client, DriveKind, Sentence};

/// The words of the access `access` as sent: "Can edit", "Can view"; `None` for `unknown` and
/// for any this build does not know, which say nothing.
pub fn access_text(access: &str) -> Option<&'static str> {
    match access {
        "write" => Some("Can edit"),
        "read" => Some("Can view"),
        _ => None,
    }
}

/// The line `client` shows of the state `state` as sent, the account's drive being
/// `drive`: what keeps the folder from syncing, or from taking changes, and what to do. `None` for
/// `syncing`, and for a state this build does not know.
pub fn state_text(state: &str, client: Client, drive: DriveKind) -> Option<String> {
    let sentence = match state {
        "unreachable" => Sentence::Same("It cannot be read: its owner may have stopped sharing it or deleted it. Ask the owner to share it again."),
        "library-unreachable" => Sentence::Same("It cannot be read: your access may have been taken away, or the library deleted. Ask the owner of its SharePoint site."),
        "not-granted" => Sentence::Each {
            desktop: "K1Drive may not reach the files shared with this account yet: Allow Access… on Drive Settings.",
            command_line: "K1Drive may not reach the files shared with this account yet: allow it with `account consent`.",
        },
        "changes-not-listed" => Sentence::Same("The owner's {service} does not list its changes, so it is not synced: open it on the web."),
        word if LibraryReadOnly::from_word(word) == Some(LibraryReadOnly::ViewOnly) => Sentence::Same("You can only view it. If you are allowed to edit it, two-way sync goes on by itself."),
        word if LibraryReadOnly::from_word(word) == Some(LibraryReadOnly::WritesNotGranted) => Sentence::Each {
            desktop: "K1Drive is not allowed to change this library yet, so it is read-only here: Allow Access… on Drive Settings.",
            command_line: "K1Drive is not allowed to change this library yet, so it is read-only here: allow it with `account consent`.",
        },
        word => return library_rules::text(word).map(str::to_owned),
    };
    sentence.of(client).map(|sentence| fill(sentence, &[("service", drive.name())]))
}

/// Whether `state` as sent says that the folder cannot be read, which somebody is to mend: not one
/// that syncs, nor a library that is only read here.
pub fn is_unreadable(state: &str) -> bool {
    matches!(state, "unreachable" | "library-unreachable" | "not-granted" | "changes-not-listed")
}

/// What `k1drivectl sync state` says of an item in a shared folder of `owner` (empty when not
/// read yet) with the access `access` as sent.
pub fn item_text(owner: &str, access: &str) -> String {
    let whose = match owner {
        "" => "In a folder shared with you".to_owned(),
        owner => format!("In a folder {owner} shared with you"),
    };
    match access {
        "write" => format!("{whose}: you can edit it."),
        "read" => format!("{whose}: it is read-only, nothing in it can be changed."),
        _ => format!("{whose}."),
    }
}

#[cfg(test)]
mod tests;
