use super::*;

/// Only a signed-in account's drive is read, and each other state says which it is.
#[test]
fn the_own_drive_is_read_only_while_its_account_is_signed_in() {
    let cases = [
        (SignInState::SignedIn, None),
        (SignInState::SignedOut, Some(ReadRefusal::SignedOut)),
        (SignInState::SigningIn, Some(ReadRefusal::SigningIn)),
        (SignInState::WaitingForSecretService, Some(ReadRefusal::WaitingForSecretService)),
    ];
    for (state, read_refusal) in cases {
        let account = AccountSnapshot { state, ..AccountSnapshot::default() };
        assert_eq!(decide_own_drive_availability(&account).read_refusal, read_refusal, "{state:?}");
    }
}

/// The rest is what the account says, beside the sign-in and whatever that is.
#[test]
fn the_own_drives_mode_refusal_drive_and_consent_are_the_accounts() {
    for state in [SignInState::SignedIn, SignInState::SignedOut] {
        let account = AccountSnapshot {
            state,
            mode: Mode::ReadWrite,
            writes_refusal: Some(WritesRefusal::SignInToWrite),
            live_drive: "d1".into(),
            all_files_consent: AllFilesConsent::Given,
            ..AccountSnapshot::default()
        };
        let availability = decide_own_drive_availability(&account);
        assert_eq!((availability.mode, availability.writes_refusal), (Mode::ReadWrite, Some(WritesRefusal::SignInToWrite)));
        assert_eq!((availability.live_drive, availability.all_files_consent), (DriveId::new("d1"), AllFilesConsent::Given));
    }
}

/// An account that never saw a drive names none.
#[test]
fn no_drive_is_named_before_one_was_seen() {
    assert_eq!(decide_own_drive_availability(&AccountSnapshot::default()).live_drive, None);
}
