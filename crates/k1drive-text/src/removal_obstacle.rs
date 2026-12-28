//! Why a directory cannot be removed here: the sentence of every `RemovalObstacle`, the detail of
//! the activity log's `not-removed-here` event. The same for every client. Each sentence stands
//! alone, after the client's own "cannot be removed here".
//!
//! In the account's own files it says to remove the directory in the cloud. In a folder shared with
//! the account it does not: there, that deletes what the directory holds for everyone, the owner
//! first.
//!
//! The places of a sentence: `{shortcut}`, the full path of the shortcut a folder in the directory
//! is shown at; `{service}`, the name of the account's drive.

use k1drive_cloud::DriveKind;
use k1drive_dbus::RemovalObstacle;

use crate::fill;

/// The sentence of what keeps a directory in an account whose drive is `drive`, as the daemon sends it.
pub fn text(code: &str, drive: DriveKind) -> String {
    let (sentence, shortcut) = match RemovalObstacle::parse(code) {
        RemovalObstacle::ItemsNotShown => ("It holds items that can't be shown in the folder. Remove it in {service}.", String::new()),
        RemovalObstacle::OwnersItemsNotShown => ("It holds items of a folder shared with you that can't be shown here. Deleting it in the cloud deletes them for everyone.", String::new()),
        RemovalObstacle::ShownAtShortcut { shortcut } => ("It holds a folder that is shown at its own shortcut, {shortcut}. Deleting it in {service} deletes that folder for everyone.", shortcut),
    };
    fill(sentence, &[("shortcut", &shortcut), ("service", drive.name())])
}

#[cfg(test)]
mod tests;
