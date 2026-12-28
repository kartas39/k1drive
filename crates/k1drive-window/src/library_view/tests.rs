use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use zbus::{OwnedObjectPath, Variant};

use super::*;
use crate::daemon_connection::DaemonEvent;
use crate::properties::testing::of;

const PATHS: [&str; 6] = [
    "/io/github/kartas39/K1Drive/Accounts/aaaaaaaaaaaa",
    "/io/github/kartas39/K1Drive/Accounts/bbbbbbbbbbbb",
    "/io/github/kartas39/K1Drive/Accounts/cccccccccccc",
    "/io/github/kartas39/K1Drive/Accounts/dddddddddddd",
    "/io/github/kartas39/K1Drive/Accounts/eeeeeeeeeeee",
    "/io/github/kartas39/K1Drive/Accounts/ffffffffffff",
];

/// Of the accounts listed, each person of an organization who is signed in comes once for each
/// app registration.
#[test]
fn a_library_is_added_with_the_people_of_organizations_signed_in() {
    let mut list = AccountList::new(String::new(), "1", "c");
    let paths: Vec<OwnedObjectPath> = PATHS.iter().map(|path| OwnedObjectPath::try_from(*path).unwrap()).collect();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(paths))]))));
    let mut set = |index: usize, email: &str, consent: &str, change: &dyn Fn(&mut AccountRecord)| {
        let record = list.record_mut(PATHS[index]).unwrap();
        record.account.state = SIGNED_IN.into();
        record.account.email = email.into();
        record.account.all_files_consent = consent.into();
        change(record);
    };
    set(0, "anna@contoso.com", ALL_FILES_NOT_GIVEN, &|_| {});
    // A library of the same person.
    set(1, "Anna@contoso.com", "", &|record| record.account.library.0 = "Documents".into());
    set(2, "anna@contoso.com", ALL_FILES_GIVEN, &|record| record.account.registration.client_id = "1234".into());
    set(3, "home@outlook.com", "not-needed", &|_| {});
    set(4, "bob@contoso.com", ALL_FILES_GIVEN, &|record| record.account.state = "signed-out".into());
    set(5, "carl@gmail.com", "", &|record| record.account.service = CloudService::GoogleDrive);
    let rows: Vec<(String, String, bool)> =
        accounts(&list).into_iter().map(|row| (row.path.into(), row.name.into(), row.description.is_empty())).collect();
    assert_eq!(rows, [(PATHS[0].to_owned(), "anna@contoso.com".to_owned(), true), (PATHS[2].to_owned(), "anna@contoso.com".to_owned(), false)]);
}

#[test]
fn a_site_opened_lists_its_libraries_under_it_and_the_one_chosen() {
    let (mut finder, _) = LibraryFinder::start(1);
    assert!(add_library(Some(&finder)).finding && !add_library(None).finding);
    let site = |id: &str| SharePointSite { id: id.into(), name: format!("Site {id}"), web_url: format!("https://x/sites/{id}") };
    finder.sites_found(1, Ok((vec![site("a"), site("b")], false)));
    finder.toggle_site("a");
    assert_eq!(choices(Some(&finder)).iter().map(|row| row.kind.to_string()).collect::<Vec<_>>(), ["site", "loading", "site"]);
    finder.site_libraries_found("a", Ok(vec![SharePointLibrary { name: "Documents".into(), web_url: "https://x/sites/a/Documents".into() }]));
    finder.choose("https://x/sites/a/Documents");
    let rows = choices(Some(&finder));
    assert_eq!(rows[1].kind, "library");
    assert!(rows[1].chosen);
    assert!(rows[0].open);
    finder.toggle_site("b");
    finder.site_libraries_found("b", Ok(Vec::new()));
    assert_eq!(choices(Some(&finder))[3].name, "This site has no document library.");
}
