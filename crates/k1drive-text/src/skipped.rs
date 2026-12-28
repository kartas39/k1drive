//! Why an item the cloud has is not shown in the folder: the reasons of
//! `Folder.Skipped()`, which are also those of a name taken in the cloud
//! ([`name_obstacle`](crate::name_obstacle)); and `onenote`, of such a name alone: a notebook
//! holds a name it is not shown under.
//!
//! The place of a sentence: `{service}`, the name of the account's drive.

use crate::{fill, DriveKind};

/// The sentence of `reason` as sent; one for every reason this build does not
/// know. `drive` is the account's.
pub fn text(reason: &str, drive: DriveKind) -> String {
    let sentence = match reason {
        "personal-vault" => "The Personal Vault is locked separately and is not synced.",
        "shared" => "A shortcut to a shared file or notebook, to a folder of your own OneDrive, or inside a folder shared with you: only shortcuts in your own files to folders shared with you or SharePoint libraries are synced.",
        "library" => "A shortcut to a SharePoint library, which an earlier K1Drive did not show: it comes with the listing under way.",
        "onenote" => "A OneNote notebook, shown here as a file: its name and .onenote.html.",
        "shown-at-shortcut" => "A folder inside a shared folder that has a shortcut of its own in your files: it is shown there.",
        "no-valid-size" => "{service} gives no valid size for this file, so it can't be opened safely here. Use {service} on the web.",
        "reserved-name" => "The name begins with .k1drive-, which K1Drive keeps for itself.",
        _ => "It is neither a file nor a folder K1Drive can show.",
    };
    fill(sentence, &[("service", drive.name())])
}
