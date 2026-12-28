//! What `library` says: the libraries that can be added, and what adding one did (#70).

use super::status::read_write_done_text;

/// A site that was found, with its libraries as (name, address), or why they cannot be listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteRow {
    pub name: String,
    pub web_url: String,
    pub libraries: Result<Vec<(String, String)>, String>,
}

/// How the sign-in of `library find` or `library add` ended (`Accounts.SignInFinished`, with
/// `k1drive_dbus::sign_in`'s outcomes): `Err` is what the command fails with.
pub fn library_sign_in_ended(outcome: &str, message: &str) -> Result<(), String> {
    use k1drive_dbus::sign_in::{CANCELLED, READY};
    match outcome {
        READY => Ok(()),
        CANCELLED => Err("another sign-in replaced this one. Nothing was added".to_owned()),
        _ if !message.is_empty() => Err(message.to_owned()),
        other => Err(format!("the sign-in did not go through: the daemon answered {other:?}")),
    }
}

/// `library find`: the `sites` found, by the text `searched` or, with none, as the ones the
/// person follows, each with its libraries' addresses; `is_cut` when there are more. `prefix` and
/// `options` start and end a command that finds them as the same person.
pub fn library_find_text(sites: &[SiteRow], is_cut: bool, searched: Option<&str>, prefix: &str, options: &str) -> String {
    if sites.is_empty() {
        return match searched {
            Some(text) => format!("No SharePoint site was found for {text:?}.\n"),
            None => format!("This account follows no SharePoint site. `{prefix} library find <TEXT>{options}` searches for one.\n"),
        };
    }
    let mut out = String::new();
    for site in sites {
        out.push_str(&format!("{}  {}\n", site.name, site.web_url));
        match &site.libraries {
            Ok(libraries) if libraries.is_empty() => out.push_str("  (no document library)\n"),
            Ok(libraries) => libraries.iter().for_each(|(name, address)| out.push_str(&format!("  {name}\n    {address}\n"))),
            Err(why) => out.push_str(&format!("  (its libraries cannot be listed: {why})\n")),
        }
    }
    if is_cut {
        out.push_str("There are more sites: search for more of the name.\n");
    }
    out.push_str(&format!("\nAdd a library with `{prefix} library add '<ADDRESS>' <FOLDER> --mode read-only{options}`, or --mode read-write to change its files.\n"));
    out
}

/// `library add` went through: the account `label` is the library, and `folder` shows it from now
/// on, in the mode that was chosen: `is_read_write`. `library_read_only` is `Account.LibraryReadOnly`
/// as sent: why a library chosen to be read-write takes no changes yet. `prefix` starts a command about that account.
pub fn library_added_text(label: &str, folder: &str, is_read_write: bool, library_read_only: &str, prefix: &str) -> String {
    let use_of_it = match is_read_write {
        true if !library_read_only.is_empty() => read_write_done_text(library_read_only).to_owned(),
        true => "What you change there is uploaded to SharePoint.".to_owned(),
        false => format!("It is read-only: its files can be read there but not changed. `{prefix} account mode read-write` changes that."),
    };
    format!("Added the library {label}, as an account of its own. Its files show up in {folder}. {use_of_it}\n")
}

#[cfg(test)]
mod tests;
