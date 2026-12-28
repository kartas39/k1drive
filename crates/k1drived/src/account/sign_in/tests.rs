use k1drive_onedrive::sign_in::{READ_WRITE_SCOPES, SCOPES};
use k1drive_google_drive::sign_in::{READ_ONLY_SCOPE as GOOGLE_READ_ONLY, READ_WRITE_SCOPE as GOOGLE_READ_WRITE};

use super::*;

/// Read-only chosen: the sign-in asks for the service's read-only scope (`Files.Read`,
/// `drive.readonly`), and the entry says read-only.
#[test]
fn a_new_account_chosen_read_only_asks_to_read_and_is_recorded_read_only() {
    assert_eq!(new_account_access(CloudService::OneDrive, Mode::ReadOnly), NewAccountAccess { scope: SCOPES, mode: Mode::ReadOnly });
    assert_eq!(new_account_access(CloudService::GoogleDrive, Mode::ReadOnly), NewAccountAccess { scope: GOOGLE_READ_ONLY, mode: Mode::ReadOnly });
}

/// Two-way sync chosen: the sign-in asks for the service's scope that writes
/// (`Files.ReadWrite`, `drive`), and the entry says read-write.
#[test]
fn a_new_account_chosen_read_write_asks_to_write_and_is_recorded_read_write() {
    assert_eq!(new_account_access(CloudService::OneDrive, Mode::ReadWrite), NewAccountAccess { scope: READ_WRITE_SCOPES, mode: Mode::ReadWrite });
    assert_eq!(new_account_access(CloudService::GoogleDrive, Mode::ReadWrite), NewAccountAccess { scope: GOOGLE_READ_WRITE, mode: Mode::ReadWrite });
}

/// The entry a sign-in makes carries the mode it was given.
#[test]
fn a_new_account_is_written_with_the_mode_chosen() {
    let mut config = Config::default();
    let identity = Identity { drive: DriveId::new("D2"), person: Some("P1".into()), email: None };
    let new = claim_new(&mut config, &identity, &NewAccountRegistration::onedrive(AppRegistration::BuiltIn), Mode::ReadWrite, &[]).unwrap();
    assert_eq!((new.mode, new.person.as_str()), (Mode::ReadWrite, "P1"));
    assert_eq!(config.account(&new.id).map(|account| account.mode), Some(Mode::ReadWrite));
}

/// An own drive's sign-in is known by the drive; a library's by the person, whatever drive they
/// have, or none.
#[test]
fn a_sign_in_is_of_a_library_by_its_person_and_of_an_own_drive_by_the_drive() {
    let sign_in = |drive: Option<&str>, person: &str| Identity { drive: drive.and_then(DriveId::new), person: Some(person.into()), email: None };
    let mut mine = AccountConfig::new(AccountId::new("3f9a1c0e5b7d"), "Ann");
    assert_eq!(decide_sign_in_of(&mine, &sign_in(Some("D1"), "P1")), SignInOf::NotKnown);
    (mine.drive_id, mine.person) = (DriveId::new("D1"), "P1".into());
    assert_eq!(decide_sign_in_of(&mine, &sign_in(Some("D1"), "P1")), SignInOf::TheAccount);
    assert_eq!(decide_sign_in_of(&mine, &sign_in(Some("D2"), "P1")), SignInOf::AnotherOne);

    mine.library = Some(LibraryConfig { name: "Documents".into(), ..LibraryConfig::default() });
    assert_eq!(decide_sign_in_of(&mine, &sign_in(None, "P1")), SignInOf::TheAccount);
    assert_eq!(decide_sign_in_of(&mine, &sign_in(None, "P2")), SignInOf::AnotherOne);
    mine.person.clear();
    assert_eq!(decide_sign_in_of(&mine, &sign_in(None, "P1")), SignInOf::NotKnown);
}
