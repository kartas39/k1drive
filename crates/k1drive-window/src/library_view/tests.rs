use k1drive_dbus::rows::{SharePointLibrary, SharePointSite};
use zbus::{OwnedObjectPath, Variant};

use super::*;
use crate::account_connection::AccountEvent;
use crate::daemon_connection::DaemonEvent;
use crate::properties::testing::of;

const ACCOUNT: &str = "/io/github/kartas39/K1Drive/Accounts/aaaaaaaaaaaa";
const LIBRARY: &str = "/io/github/kartas39/K1Drive/Accounts/aaaaaaaaaaaa/Libraries/cccccccccccc";

fn path(text: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(text).unwrap()
}

fn with_library() -> AccountList {
    let mut list = AccountList::new(String::new(), "1", "c");
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(vec![path(ACCOUNT)]))]))));
    list.apply_account(&path(ACCOUNT), AccountEvent::LibrariesFetched(Ok(of([("List", Variant::from(vec![path(LIBRARY)]))]))));
    list.apply_account(
        &path(LIBRARY),
        AccountEvent::LibraryFetched(Ok(of([("Name", Variant::from("Documents")), ("Site", Variant::from("Team"))]))),
    );
    list
}

#[test]
fn an_account_lists_its_libraries_with_their_rows_in_the_sidebar() {
    let list = with_library();
    let rows = account_libraries(&list, list.record(ACCOUNT), "/home/u");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Documents");
    assert_eq!(rows[0].site, "Team");
    assert_eq!(rows[0].index, 1);
    assert!(account_libraries(&list, list.record(LIBRARY), "/home/u").is_empty());
}

#[test]
fn add_library_asks_for_the_consent_until_it_is_given() {
    let mut list = with_library();
    assert!(add_library(list.record(ACCOUNT)).consent_needed);
    list.apply_account(
        &path(ACCOUNT),
        AccountEvent::AccountFetched { then_mode_call: None, properties: Ok(of([("LibrariesConsent", Variant::from(LIBRARIES_GIVEN))])) },
    );
    assert!(!add_library(list.record(ACCOUNT)).consent_needed);
}

#[test]
fn a_site_opened_lists_its_libraries_under_it_and_the_one_chosen() {
    let mut list = with_library();
    let record = list.record_mut(ACCOUNT).unwrap();
    record.finder.start();
    let site = |id: &str| SharePointSite { id: id.into(), name: format!("Site {id}"), web_url: format!("https://x/sites/{id}") };
    record.finder.sites_found(1, Ok((vec![site("a"), site("b")], false)));
    record.finder.toggle_site("a");
    assert_eq!(choices(Some(record)).iter().map(|row| row.kind.to_string()).collect::<Vec<_>>(), ["site", "loading", "site"]);
    record.finder.site_libraries_found("a", Ok(vec![SharePointLibrary { name: "Documents".into(), web_url: "https://x/sites/a/Documents".into() }]));
    record.finder.choose("https://x/sites/a/Documents");
    let rows = choices(Some(record));
    assert_eq!(rows[1].kind, "library");
    assert!(rows[1].chosen);
    assert!(rows[0].open);
    record.finder.toggle_site("b");
    record.finder.site_libraries_found("b", Ok(Vec::new()));
    assert_eq!(choices(Some(record))[3].name, "This site has no document library.");
}
