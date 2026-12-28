//! What `library` says: the libraries that can be added, and what adding one did (#70).

/// A site that was found, with its libraries as (name, address), or why they cannot be listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteRow {
    pub name: String,
    pub web_url: String,
    pub libraries: Result<Vec<(String, String)>, String>,
}

/// `library find` or `library add` before the account `label` gave the consent to find its
/// organization's libraries.
pub fn consent_first_text(label: &str, prefix: &str) -> String {
    format!("K1Drive may not look for the SharePoint libraries of {label} yet: allow it with `{prefix} account consent --libraries` first")
}

/// `library find`: the `sites` found, by the text `searched` or, with none, as the ones the
/// person follows, each with its libraries' addresses; `is_cut` when there are more.
pub fn library_find_text(sites: &[SiteRow], is_cut: bool, searched: Option<&str>, prefix: &str) -> String {
    if sites.is_empty() {
        return match searched {
            Some(text) => format!("No SharePoint site was found for {text:?}.\n"),
            None => format!("This account follows no SharePoint site. `{prefix} library find <TEXT>` searches for one.\n"),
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
    out.push_str(&format!("\nAdd a library with `{prefix} library add '<ADDRESS>' <FOLDER>`.\n"));
    out
}

/// `library add` went through: the account `label` is the library, and `folder` shows it from now
/// on, as the account's mode has it. `prefix` starts a command about that account.
pub fn library_added_text(label: &str, folder: &str, is_read_write: bool, prefix: &str) -> String {
    let use_of_it = match is_read_write {
        true => "What you change there is uploaded to SharePoint.".to_owned(),
        false => format!("It is read-only: its files can be read there but not changed. `{prefix} account mode read-write` changes that."),
    };
    format!("Added the library {label}, as an account of its own. Its files show up in {folder}. {use_of_it}\n")
}

#[cfg(test)]
mod tests;
