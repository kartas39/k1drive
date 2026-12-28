//! Why a SharePoint library that is to be synced both ways is read-only, in words: what
//! `Account.LibraryReadOnly` sends, as the window's Drive Settings and Status and `k1drivectl` show it.

use k1drive_cloud::LibraryReadOnly;

/// The sentence of `word` as sent: why the library is read-only, what works all the same, and what ends it.
/// `None` for the empty word of any other account, and for one this build does not know.
pub fn text(word: &str) -> Option<&'static str> {
    Some(match LibraryReadOnly::from_word(word)? {
        LibraryReadOnly::ViewOnly => {
            "You can only view this library, so it is read-only here. Files open and download as usual, and nothing is uploaded. \
             If you are allowed to edit it, two-way sync goes on by itself."
        }
        LibraryReadOnly::CheckOut => {
            "This library is read-only here: its owner requires files to be checked out before they are changed. Files open and \
             download as usual, and nothing is uploaded. If the owner turns this off, two-way sync goes on by itself."
        }
        LibraryReadOnly::Approval => {
            "This library is read-only here: its owner has every change approved before others see it. Files open and download \
             as usual, and nothing is uploaded. If the owner turns this off, two-way sync goes on by itself."
        }
        LibraryReadOnly::Drafts => {
            "This library is read-only here: its owner hides drafts from readers, so others would not see your changes. Files \
             open and download as usual, and nothing is uploaded. If the owner turns this off, two-way sync goes on by itself."
        }
        LibraryReadOnly::WritesNotGranted => {
            "K1Drive is not allowed to change this library yet, so it is read-only here. Files open and download as usual, and \
             nothing is uploaded. If this stays so, sign in again and allow it."
        }
        LibraryReadOnly::NotChecked => "Whether this library takes changes has not been checked yet. It is read-only until SharePoint answers.",
        LibraryReadOnly::NotSaid => "SharePoint does not say whether this library takes changes, so it is read-only here.",
    })
}

/// What stands under the switch of two-way sync that `word` keeps off: why, and what comes once it ends,
/// whether two-way sync had been chosen or not. `None` for a word that rules nothing out.
pub fn switch_text(word: &str) -> Option<String> {
    let reason = LibraryReadOnly::from_word(word).filter(|reason| reason.rules_out_two_way_sync())?;
    let (why, end) = match reason {
        LibraryReadOnly::ViewOnly => ("you can only view this library", "Once you are allowed to edit it"),
        LibraryReadOnly::CheckOut => ("the library's owner requires files to be checked out before they are changed", "Once the owner turns this off"),
        LibraryReadOnly::Approval => ("the library's owner has every change approved before others see it", "Once the owner turns this off"),
        LibraryReadOnly::Drafts => ("the library's owner hides drafts from readers, so others would not see your changes", "Once the owner turns this off"),
        LibraryReadOnly::WritesNotGranted | LibraryReadOnly::NotChecked | LibraryReadOnly::NotSaid => return None,
    };
    Some(format!("Not available: {why}. Files open and download as usual, and nothing is uploaded. {end}, two-way sync comes back if you had it on, or can be turned on here."))
}

/// The same in a few words, behind the account's mode.
pub fn short_text(word: &str) -> Option<&'static str> {
    Some(match LibraryReadOnly::from_word(word)? {
        LibraryReadOnly::ViewOnly => "you can only view the library",
        LibraryReadOnly::CheckOut => "the library requires check-out",
        LibraryReadOnly::Approval => "the library requires approval",
        LibraryReadOnly::Drafts => "the library hides drafts",
        LibraryReadOnly::WritesNotGranted => "K1Drive is not allowed to change the library yet",
        LibraryReadOnly::NotChecked => "the library has not been checked yet",
        LibraryReadOnly::NotSaid => "SharePoint does not say whether the library takes changes",
    })
}
