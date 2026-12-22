//! What `library` says: the libraries an account has, those that can be added, and what adding
//! and removing one did (#70).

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
/// suggested. While the account has not given the consent to reach all files (`is_reached`
/// false), that its libraries wait for it.
pub fn library_list_text(rows: &[LibraryRow], is_reached: bool, prefix: &str) -> String {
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
    if !is_reached {
        out.push_str(&format!(
            "\nK1Drive may not reach this account's SharePoint libraries now, as after a sign-out: their folders wait, with \
             the files that are downloaded. `{prefix} account consent` allows it again.\n"
        ));
    }
    out
}

/// `library find` or `library add` before the account `label` gave the consent to reach all
/// files, which its libraries need.
pub fn consent_first_text(label: &str, prefix: &str) -> String {
    format!("K1Drive may not reach the SharePoint libraries of {label} yet: allow it with `{prefix} account consent` first")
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

/// `library add` went through: `folder` shows the library from now on.
pub fn library_added_text(row: &LibraryRow) -> String {
    format!(
        "Added the library {}. Its files show up in {}, and can be read there but not changed.\n",
        row.label(),
        row.folder
    )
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
    let wanted = wanted.trim();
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
