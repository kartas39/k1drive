use k1drive_dbus::rows::SharedFolder;
use zbus::{OwnedObjectPath, Variant};

use super::*;
use crate::account_record::ALL_FILES_GIVEN;
use crate::daemon_connection::DaemonEvent;
use crate::properties::testing::of;

const PATH: &str = "/io/github/kartas39/K1Drive/Accounts/0123456789ab";

/// A list with one organization's account, read-write, whose shared folders are `folders`: name and state.
fn list(folders: &[(&str, &str)]) -> AccountList {
    let mut list = AccountList::new(String::new(), "1", "c");
    let path = OwnedObjectPath::try_from(PATH).unwrap();
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(vec![path]))]))));
    let record = list.record_mut(PATH).unwrap();
    record.account_available = true;
    record.sync_available = true;
    record.account.state = SIGNED_IN.into();
    record.account.mode = READ_WRITE.into();
    record.account.all_files_consent = ALL_FILES_NOT_GIVEN.into();
    share(&mut list, folders);
    list
}

fn share(list: &mut AccountList, folders: &[(&str, &str)]) {
    let folder = |(name, state): &(&str, &str)| SharedFolder { path: format!("/home/u/One Drive/{name}"), owner: String::new(), access: "write".into(), state: (*state).into() };
    list.record_mut(PATH).unwrap().folder.shared_folders = folders.iter().map(folder).collect();
}

fn title(memory: &PermissionCardMemory, list: &AccountList) -> Option<String> {
    memory.card(list.record(PATH).unwrap()).map(|card| card.title())
}

#[test]
fn the_card_names_one_folder_and_counts_several() {
    let memory = PermissionCardMemory::default();
    let said = |folders: &[(&str, &str)]| title(&memory, &list(folders));
    assert_eq!(said(&[("Trips", "syncing"), ("Team", "view-only"), ("Gone", "unreachable")]), None);
    assert_eq!(said(&[("Docs", "not-granted"), ("Trips", "syncing")]).as_deref(), Some("“Docs” needs your permission"));
    assert_eq!(said(&[("Docs", "writes-not-granted")]).as_deref(), Some("K1Drive can't change “Docs” yet"));
    assert_eq!(said(&[("Docs", "writes-not-granted"), ("Team", "not-granted")]).as_deref(), Some("2 shared folders need your permission"));
    let several = |is_read_write| PermissionCard::Several { count: 2, is_read_write }.text();
    assert!(several(true).contains("upload your changes") && !several(false).contains("upload"), "a read-only account uploads nothing");
}

#[test]
fn nothing_waits_once_allowed_or_while_signed_out() {
    let mut list = list(&[("Docs", "writes-not-granted")]);
    for (state, consent, waiting) in [(SIGNED_IN, ALL_FILES_GIVEN_TO_READ, 1), (SIGNED_IN, ALL_FILES_GIVEN, 0), ("signed-out", ALL_FILES_NOT_GIVEN, 0)] {
        let record = list.record_mut(PATH).unwrap();
        record.account.state = state.into();
        record.account.all_files_consent = consent.into();
        assert_eq!(list_waiting(record).len(), waiting, "{state} {consent}");
    }
}

/// Closed for the folders that wait, it is back for a new one alone, and says it once.
#[test]
fn a_closed_card_comes_back_only_for_another_folder() {
    let mut list = list(&[("Docs", "not-granted"), ("Team", "not-granted")]);
    let mut memory = PermissionCardMemory::default();
    assert!(memory.take_untold(list.record(PATH).unwrap()).is_some());
    memory.close(list.record(PATH).unwrap());
    assert_eq!((title(&memory, &list), memory.take_untold(list.record(PATH).unwrap())), (None, None));
    share(&mut list, &[("Docs", "not-granted"), ("Team", "not-granted"), ("Plans", "not-granted")]);
    assert_eq!(title(&memory, &list).as_deref(), Some("“Plans” needs your permission"));
    let told = memory.take_untold(list.record(PATH).unwrap());
    assert_eq!(told.map(|card| card.title()).as_deref(), Some("“Plans” needs your permission"));
}

/// After a start each folder says that it waits in its own time: one card, one notification; and
/// none again after the next start.
#[test]
fn a_card_is_told_once_however_many_folders_join_it() {
    let mut list = list(&[("Docs", "not-granted"), ("Team", "syncing")]);
    let mut memory = PermissionCardMemory::default();
    assert!(memory.take_untold(list.record(PATH).unwrap()).is_some());
    share(&mut list, &[("Docs", "not-granted"), ("Team", "not-granted")]);
    assert_eq!(memory.take_untold(list.record(PATH).unwrap()), None);
    share(&mut list, &[("Docs", "syncing"), ("Team", "not-granted")]);
    assert_eq!(memory.take_untold(list.record(PATH).unwrap()), None, "a start: the first folder has not been refused yet");
}

#[test]
fn what_was_told_is_forgotten_once_allowed_or_with_its_account_and_not_before_the_service_answers() {
    let mut list = list(&[("Docs", "not-granted")]);
    let mut kept = PermissionCardMemory::default();
    kept.take_untold(list.record(PATH).unwrap());
    kept.close(list.record(PATH).unwrap());
    assert_eq!((kept.notified.len(), kept.closed.len()), (1, 1));
    let after = |list: &AccountList| {
        let mut memory = kept.clone();
        memory.forget_settled(list);
        memory
    };
    assert_eq!(after(&list), kept);
    assert_eq!(after(&AccountList::new(String::new(), "1", "c")), kept, "no account told yet");
    list.record_mut(PATH).unwrap().account.all_files_consent = ALL_FILES_GIVEN.into();
    assert_eq!(after(&list), PermissionCardMemory::default());
    list.apply_daemon(DaemonEvent::Fetched(Ok(of([("List", Variant::from(Vec::<OwnedObjectPath>::new()))]))));
    assert_eq!(after(&list), PermissionCardMemory::default(), "the account is gone");
}

#[test]
fn access_is_allowed_while_nothing_else_of_the_account_is_asked() {
    let mut list = list(&[("Docs", "not-granted")]);
    let record = list.record_mut(PATH).unwrap();
    assert!(is_allow_access_enabled(record));
    record.switching_to = READ_WRITE.into();
    assert!(!is_allow_access_enabled(record), "not while a switch waits");
    record.switching_to.clear();
    record.account.read_only_wanted = true;
    assert!(!is_allow_access_enabled(record));
    record.account.read_only_wanted = false;
    record.ask_all_files_consent();
    assert!(!is_allow_access_enabled(record));
}
