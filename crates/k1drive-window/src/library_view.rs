//! What the window shows of an account's SharePoint libraries: the rows of its Account Settings
//! ([`account_libraries`]), and Add Library ([`add_library`], [`choices`]).

use crate::account_list::AccountList;
use crate::account_record::{AccountRecord, ALL_FILES_GIVEN, SIGNED_IN};
use crate::{folder_text, AccountLibraryRow, AddLibraryData, LibraryChoiceRow};

/// The libraries of the account `record`, each with the place of its row in the sidebar.
pub fn account_libraries(list: &AccountList, record: Option<&AccountRecord>, home: &str) -> Vec<AccountLibraryRow> {
    let Some(record) = record.filter(|record| !record.is_library()) else { return Vec::new() };
    let rows = list.rows();
    list.libraries_of(record.path.as_str())
        .map(|library| {
            let index = rows.iter().position(|row| row.path == library.path).map_or(-1, |index| index as i32);
            let site = library.library.as_ref().map(|library| library.site.as_str()).unwrap_or_default();
            AccountLibraryRow {
                name: library.label().into(),
                site: site.into(),
                folder: folder_text::text(&library.folder.path, home).into(),
                index,
            }
        })
        .collect()
}

/// What Add Library shows for the account `record`.
pub fn add_library(record: Option<&AccountRecord>) -> AddLibraryData {
    let Some(record) = record.filter(|record| !record.is_library()) else { return AddLibraryData::default() };
    let finder = &record.finder;
    AddLibraryData {
        consent_needed: record.account.all_files_consent != ALL_FILES_GIVEN,
        allow_enabled: record.account.state == SIGNED_IN && !record.asking_all_files() && !record.changing_registration(),
        finding: finder.finding,
        searched: finder.searched.as_str().into(),
        find_error: finder.find_error.as_str().into(),
        more: finder.more,
        chosen: finder.chosen.as_str().into(),
        folder: finder.folder.as_str().into(),
        adding: finder.adding,
        add_error: finder.add_error.as_str().into(),
        can_add: finder.can_add(&finder.folder),
    }
}

/// The rows of Add Library's list: each site found, and under each site opened its libraries,
/// or a row that says they are read, or could not be.
pub fn choices(record: Option<&AccountRecord>) -> Vec<LibraryChoiceRow> {
    let Some(record) = record.filter(|record| !record.is_library()) else { return Vec::new() };
    let finder = &record.finder;
    let mut rows = Vec::new();
    for entry in &finder.sites {
        let site = &entry.site;
        rows.push(LibraryChoiceRow {
            kind: "site".into(),
            site_id: site.id.as_str().into(),
            name: site.name.as_str().into(),
            address: site.web_url.as_str().into(),
            open: entry.open,
            chosen: false,
        });
        if !entry.open {
            continue;
        }
        let row = |kind: &str, name: &str, address: &str| LibraryChoiceRow {
            kind: kind.into(),
            site_id: site.id.as_str().into(),
            name: name.into(),
            address: address.into(),
            open: false,
            chosen: !address.is_empty() && finder.chosen == address,
        };
        match &entry.libraries {
            None => rows.push(row("loading", "Reading the libraries…", "")),
            Some(Err(error)) => rows.push(row("error", &format!("The libraries could not be read: {error}"), "")),
            Some(Ok(libraries)) if libraries.is_empty() => rows.push(row("error", "This site has no document library.", "")),
            Some(Ok(libraries)) => rows.extend(libraries.iter().map(|library| row("library", &library.name, &library.web_url))),
        }
    }
    rows
}

#[cfg(test)]
mod tests;
