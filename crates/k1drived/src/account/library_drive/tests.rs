use super::*;

fn account(state: SignInState, consent: AllFilesConsent) -> AccountSnapshot {
    AccountSnapshot { state, all_files_consent: consent, ..AccountSnapshot::default() }
}

fn library(account: &AccountSnapshot) -> DriveAvailability {
    decide_library_availability(account, DriveId::new("b!library").as_ref())
}

#[test]
fn a_library_is_read_while_its_account_has_the_consent_to_reach_all_files() {
    let refusal = |state, consent| library(&account(state, consent)).read_refusal;
    assert_eq!(refusal(SignInState::SignedIn, AllFilesConsent::Given), None);
    assert_eq!(refusal(SignInState::SignedIn, AllFilesConsent::NotGiven), Some(ReadRefusal::ConsentMissing));
    assert_eq!(refusal(SignInState::SignedIn, AllFilesConsent::NotNeeded), Some(ReadRefusal::ConsentMissing));
    assert_eq!(refusal(SignInState::SignedIn, AllFilesConsent::NotKnown), Some(ReadRefusal::ConsentNotKnown), "nobody is asked to allow what may be allowed");
    // The sign-in comes first: an account signed out has no grant, whatever was allowed.
    for consent in [AllFilesConsent::Given, AllFilesConsent::NotGiven, AllFilesConsent::NotKnown] {
        assert_eq!(refusal(SignInState::SignedOut, consent), Some(ReadRefusal::SignedOut));
        assert_eq!(refusal(SignInState::SigningIn, consent), Some(ReadRefusal::SigningIn));
        assert_eq!(refusal(SignInState::WaitingForSecretService, consent), Some(ReadRefusal::WaitingForSecretService));
    }
}

#[test]
fn a_library_has_its_accounts_mode_and_its_own_drive() {
    let read_write = AccountSnapshot { mode: Mode::ReadWrite, live_drive: "b!own".into(), ..account(SignInState::SignedIn, AllFilesConsent::Given) };
    let seen = library(&read_write);
    assert_eq!((seen.mode, seen.live_drive, seen.all_files_consent), (Mode::ReadWrite, DriveId::new("b!library"), AllFilesConsent::Given));
    assert_eq!(library(&AccountSnapshot { mode: Mode::ReadOnly, ..read_write.clone() }).mode, Mode::ReadOnly);
    assert_eq!(decide_library_availability(&read_write, None).live_drive, None, "never the account's");
}

#[test]
fn a_refusal_about_the_accounts_own_drive_is_not_said_of_a_library() {
    let refusal = |refusal: WritesRefusal| library(&AccountSnapshot { writes_refusal: Some(refusal), ..account(SignInState::SignedIn, AllFilesConsent::Given) }).writes_refusal;
    for of_every_drive in [WritesRefusal::ConfigUnreadable, WritesRefusal::SignInToWrite] {
        assert_eq!(refusal(of_every_drive.clone()), Some(of_every_drive));
    }
    for of_the_own_drive in [WritesRefusal::NoDriveRecorded, WritesRefusal::DriveNotSeen, WritesRefusal::DriveMismatch { live: "D2".into(), recorded: "D1".into() }] {
        assert_eq!(refusal(of_the_own_drive), None);
    }
}
