//! What adding a SharePoint library shows: the people it can be added with ([`accounts`]), then
//! Add Library ([`add_library`]) and the rows of its list ([`choices`]).

use k1drive_text::CloudService;

use crate::account_list::AccountList;
use crate::account_record::{AccountRecord, ALL_FILES_GIVEN, ALL_FILES_NOT_GIVEN, SIGNED_IN};
use crate::library_finder::LibraryFinder;
use crate::{AddLibraryData, LibraryAccountRow, LibraryChoiceRow};

/// Whether the person of the account `record` may add a library with its sign-in: signed in to
/// Microsoft, with an account of an organization.
fn finds_libraries(record: &AccountRecord) -> bool {
    let account = &record.account;
    let organization = record.is_library() || [ALL_FILES_GIVEN, ALL_FILES_NOT_GIVEN].contains(&account.all_files_consent.as_str());
    account.service == CloudService::OneDrive && account.state == SIGNED_IN && organization
}

/// The people a library can be added with who are signed in already, one row each: the drives of
/// one person with one app registration share their sign-in.
pub fn accounts(list: &AccountList) -> Vec<LibraryAccountRow> {
    let mut people = Vec::new();
    let mut rows = Vec::new();
    for record in list.records().iter().filter(|record| finds_libraries(record)) {
        let account = &record.account;
        let name = if account.email.is_empty() { record.label() } else { account.email.as_str() };
        let person = (name.to_lowercase(), account.registration.client_id.to_lowercase());
        if people.contains(&person) {
            continue;
        }
        let own = !account.registration.client_id.is_empty();
        people.push(person);
        rows.push(LibraryAccountRow {
            path: record.path.as_str().into(),
            name: name.into(),
            description: if own { "Signed in with your own app registration." } else { "" }.into(),
        });
    }
    rows
}

/// What Add Library shows of `finder`.
pub fn add_library(finder: Option<&LibraryFinder>) -> AddLibraryData {
    let Some(finder) = finder else { return AddLibraryData::default() };
    AddLibraryData {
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
pub fn choices(finder: Option<&LibraryFinder>) -> Vec<LibraryChoiceRow> {
    let Some(finder) = finder else { return Vec::new() };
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
