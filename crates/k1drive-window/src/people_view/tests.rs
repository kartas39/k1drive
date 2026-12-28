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
/// sign-in.
#[test]
fn a_library_is_added_with_the_people_of_organizations_signed_in() {
    let mut list = AccountList::new(String::new(), "1", "c");
    let paths: Vec<OwnedObjectPath> = PATHS.iter().map(|path| OwnedObjectPath::try_from(*path).unwrap()).collect();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(paths))]))));
    let mut set = |index: usize, email: &str, consent: &str, change: &dyn Fn(&mut AccountRecord)| {
        let record = list.record_mut(PATHS[index]).unwrap();
        record.account.state = SIGNED_IN.into();
        record.account.email = email.into();
        record.account.person = email.to_lowercase();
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
        for_library(&list).into_iter().map(|row| (row.path.into(), row.name.into(), row.description.is_empty())).collect();
    assert_eq!(rows, [(PATHS[0].to_owned(), "anna@contoso.com".to_owned(), true), (PATHS[2].to_owned(), "anna@contoso.com".to_owned(), false)]);
}

/// A person's OneDrive is offered while a library of theirs is signed in and it is not here itself,
/// under whichever app registration and whether signed in or not.
#[test]
fn a_onedrive_is_added_with_the_people_of_libraries_who_have_none_here() {
    let mut list = AccountList::new(String::new(), "1", "c");
    let paths: Vec<OwnedObjectPath> = PATHS[..4].iter().map(|path| OwnedObjectPath::try_from(*path).unwrap()).collect();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(paths))]))));
    for (index, person, email) in [(0, "P1", "anna@contoso.com"), (1, "P1", "anna@contoso.com"), (2, "P2", "bob@contoso.com")] {
        let account = &mut list.record_mut(PATHS[index]).unwrap().account;
        (account.state, account.library.0) = (SIGNED_IN.into(), "Documents".into());
        (account.person, account.email) = (person.into(), email.into());
    }
    let names = |list: &AccountList| for_onedrive(list).into_iter().map(|row| (row.path.into(), row.name.into())).collect::<Vec<(String, String)>>();
    let (anna, bob) = ((PATHS[0].to_owned(), "anna@contoso.com".to_owned()), (PATHS[2].to_owned(), "bob@contoso.com".to_owned()));
    assert_eq!(names(&list), [anna.clone(), bob.clone()]);

    let own = &mut list.record_mut(PATHS[3]).unwrap().account;
    own.person = "P1".into();
    own.registration.client_id = "1234".into();
    assert_eq!(names(&list), [bob]);
    // One whose person is not known yet is told by the email.
    let own = &mut list.record_mut(PATHS[3]).unwrap().account;
    (own.person, own.email) = (String::new(), "Bob@contoso.com".into());
    assert_eq!(names(&list), [anna]);
}
