//! What `library` says: the libraries an account has, those that can be added, and what adding
//! and removing one did (#70).

use k1drive_dbus::overall::Reason;

use super::formats::{indented, shell_word};

/// One library of an account, as `library list` shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryRow {
    pub id: String,
    pub site: String,
    pub name: String,
    pub web_url: String,
    /// `Folder.Path`: empty with no folder.
    pub folder: String,
    /// `Folder.State`.
    pub state: String,
    /// `Folder.Trouble`.
    pub trouble: String,
    /// `Folder.Overall`'s reason; `None` for one this build does not know.
    pub reason: Option<Reason>,
}

impl LibraryRow {
    /// What people see of it: its site and its name, for many libraries are called "Documents".
    pub fn label(&self) -> String {
        match self.site.is_empty() {
            true => self.name.clone(),
            false => format!("{} - {}", self.site, self.name),
        }
    }
}

/// A site that was found, with its libraries as (name, address), or why they cannot be listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteRow {
    pub name: String,
    pub web_url: String,
    pub libraries: Result<Vec<(String, String)>, String>,
}

/// `library list`: each library with its folder and its trouble; `prefix` starts the commands
/// suggested. While the account is signed out, or has not given the consent to reach all files,
/// that its libraries wait for it.
pub fn library_list_text(rows: &[LibraryRow], prefix: &str) -> String {
    if rows.is_empty() {
        return format!("No SharePoint libraries. `{prefix} library find` lists those you can add.\n");
    }
    let mut out = String::new();
    for row in rows {
        let folder = match row.folder.is_empty() {
            true => "(no folder)".to_owned(),
            false => format!("{} ({})", row.folder, row.state),
        };
        out.push_str(&format!("{}  {}\n  Folder:  {folder}\n  Address: {}\n", row.id, row.label(), row.web_url));
        if !row.trouble.is_empty() {
            out.push_str(&format!("  Trouble: {}\n", indented(&row.trouble).trim()));
        }
    }
    let is_any = |reason| rows.iter().any(|row| row.reason == Some(reason));
    if is_any(Reason::ConsentMissing) {
        out.push_str(&format!(
            "\nK1Drive may not reach this account's SharePoint libraries now: their folders wait, with the files that are \
             downloaded. `{prefix} account consent` allows it.\n"
        ));
    } else if is_any(Reason::SignedOut) {
        out.push_str(&format!(
            "\nThis account is signed out: its libraries' folders wait, with the files that are downloaded. `{prefix} login` \
             signs it in.\n"
        ));
    }
    out
}

/// `library find` or `library add` before the account `label` gave the consent to reach all
/// files, which its libraries need.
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

/// `library add` went through: `folder` shows the library from now on, as the account's mode
/// has it.
pub fn library_added_text(row: &LibraryRow, is_read_write: bool, prefix: &str) -> String {
    let use_of_it = match is_read_write {
        true => "What you change there is uploaded to SharePoint.".to_owned(),
        false => format!("The account is read-only, so they can be read there but not changed: `{prefix} account mode read-write` changes that for the whole account."),
    };
    format!("Added the library {}. Its files show up in {}. {use_of_it}\n", row.label(), row.folder)
}

/// What `library remove` says before its question, as `account remove` does: what the folder of
/// the library `row` is left as.
pub fn remove_library_question_text(row: &LibraryRow) -> String {
    match row.folder.as_str() {
        "" => format!("K1Drive forgets the library {} on this computer. Nothing in SharePoint is deleted.", row.label()),
        folder => format!(
            "K1Drive stops syncing {folder}, the library {}. The files downloaded so far, and your own, stay there as \
             local files; the rest are only in SharePoint. Nothing in SharePoint is deleted.",
            row.label()
        ),
    }
}

/// What `account remove` adds to what it says before its question, for an account with `count`
/// SharePoint libraries: they go with it. Empty for none.
pub fn libraries_removed_too_text(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => " Its SharePoint library is removed too; its folder stays as it is.".to_owned(),
        count => format!(" Its {count} SharePoint libraries are removed too; their folders stay as they are."),
    }
}

/// `library remove` went through.
pub fn library_removed_text(row: &LibraryRow) -> String {
    let kept = match row.folder.is_empty() {
        true => "It had no folder.".to_owned(),
        false => format!("Kept: the folder {}, with the files that were downloaded. A file that was never downloaded is not in it.", row.folder),
    };
    format!("Removed the library {}: it is no longer synced. Nothing was changed in SharePoint.\n{kept}\n", row.label())
}

/// The library `wanted` names: by its id, its name, its site and name as `library list` shows
/// them, its folder or its address, in any case. `Err` is what to tell the person when there is
/// not exactly one.
pub fn choose_library<'a>(rows: &'a [LibraryRow], wanted: &str, prefix: &str) -> Result<&'a LibraryRow, String> {
    // A shell completes a folder with a `/` after it.
    let wanted = Some(wanted.trim().trim_end_matches('/')).filter(|wanted| !wanted.is_empty()).unwrap_or(wanted);
    let is_named = |value: &str| !value.is_empty() && value.to_lowercase() == wanted.to_lowercase();
    let named: Vec<&LibraryRow> =
        rows.iter().filter(|row| [&row.id, &row.name, &row.label(), &row.folder, &row.web_url].into_iter().any(|value| is_named(value))).collect();
    match named.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("{wanted:?} is no library of this account. `{prefix} library list` shows them")),
        several => {
            let ids: Vec<String> = several.iter().map(|row| format!("{} ({})", row.label(), row.id)).collect();
            Err(format!("{} names several libraries: {}. Name one by its id", shell_word(wanted), ids.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests;
