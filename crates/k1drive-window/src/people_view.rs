//! The people signed in already whom a drive can be added with, for the dialog that asks which
//! account: a SharePoint library ([`for_library`]), or their OneDrive ([`for_onedrive`]).

use k1drive_text::CloudService;

use crate::account_list::AccountList;
use crate::account_record::{AccountRecord, ALL_FILES_GIVEN, ALL_FILES_NOT_GIVEN, SIGNED_IN};
use crate::PersonRow;

/// Whether the person of the account `record` may add a library with its sign-in: signed in to
/// Microsoft, with an account of an organization.
fn finds_libraries(record: &AccountRecord) -> bool {
    let account = &record.account;
    let organization = record.is_library() || [ALL_FILES_GIVEN, ALL_FILES_NOT_GIVEN].contains(&account.all_files_consent.as_str());
    account.service == CloudService::OneDrive && account.state == SIGNED_IN && organization
}

/// Whether the OneDrive of the person of `library` is an account here already, whichever app
/// registration it signs in with.
fn has_onedrive(list: &AccountList, library: &AccountRecord) -> bool {
    list.records().iter().filter(|other| !other.is_library() && other.account.service == CloudService::OneDrive).any(|own| {
        let (own, library) = (&own.account, &library.account);
        let is_known = !own.person.is_empty() && !library.person.is_empty();
        if is_known { own.person == library.person } else { !own.email.is_empty() && own.email.eq_ignore_ascii_case(&library.email) }
    })
}

/// The people a library can be added with.
pub fn for_library(list: &AccountList) -> Vec<PersonRow> {
    rows(list, finds_libraries)
}

/// The people whose OneDrive can be added with no new sign-in: a library of theirs is signed in, and
/// their OneDrive is not here.
pub fn for_onedrive(list: &AccountList) -> Vec<PersonRow> {
    rows(list, |record| record.is_library() && record.account.state == SIGNED_IN && !has_onedrive(list, record))
}

/// One row for each person with one app registration among the accounts `offers` takes: their drives
/// share the sign-in.
fn rows(list: &AccountList, offers: impl Fn(&AccountRecord) -> bool) -> Vec<PersonRow> {
    let mut people = Vec::new();
    let mut rows = Vec::new();
    for record in list.records().iter().filter(|record| offers(record)) {
        let account = &record.account;
        let name = if account.email.is_empty() { record.label() } else { account.email.as_str() };
        let person = (name.to_lowercase(), account.registration.client_id.to_lowercase());
        if people.contains(&person) {
            continue;
        }
        let own = !account.registration.client_id.is_empty();
        people.push(person);
        rows.push(PersonRow {
            path: record.path.as_str().into(),
            name: name.into(),
            description: if own { "Signed in with your own app registration." } else { "" }.into(),
        });
    }
    rows
}

#[cfg(test)]
mod tests;
