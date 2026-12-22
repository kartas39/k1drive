use super::*;
use crate::account::quota::QuotaFigures;

fn account(state: SignInState, consent: AllFilesConsent) -> AccountSnapshot {
    AccountSnapshot { state, all_files_consent: consent, ..AccountSnapshot::default() }
}

fn library(account: &AccountSnapshot) -> AccountSnapshot {
    derive(account, &AccountSnapshot::default())
}

#[test]
fn a_library_is_signed_in_while_its_account_has_the_consent_to_reach_all_files() {
    for state in [SignInState::SignedOut, SignInState::SigningIn, SignInState::SignedIn, SignInState::WaitingForSecretService] {
        assert_eq!(library(&account(state, AllFilesConsent::Given)).state, state);
    }
    for consent in [AllFilesConsent::NotGiven, AllFilesConsent::NotKnown, AllFilesConsent::NotNeeded] {
        assert_eq!(library(&account(SignInState::SignedIn, consent)).state, SignInState::SignedOut, "{consent:?}: its token reaches no library");
    }
}

#[test]
fn a_library_has_its_accounts_mode() {
    let wish = Some(crate::account::state::ReadOnlyWish { unsent: 3 });
    let read_write = AccountSnapshot { mode: Mode::ReadWrite, read_only_wish: wish, ..account(SignInState::SignedIn, AllFilesConsent::Given) };
    let seen = library(&read_write);
    assert_eq!((seen.state, seen.mode, seen.read_only_wish), (SignInState::SignedIn, Mode::ReadWrite, None), "the wish is the account's to show");
    assert_eq!(library(&AccountSnapshot { mode: Mode::ReadOnly, ..read_write }).mode, Mode::ReadOnly);
}

#[test]
fn a_library_keeps_its_own_drive_and_quota_as_its_account_changes() {
    let quota = |used| QuotaFigures { used, ..QuotaFigures::default() };
    let own = AccountSnapshot { label: "Marketing - Documents".into(), live_drive: "b!library".into(), quota: quota(7), ..AccountSnapshot::default() };
    let changed = AccountSnapshot { label: "Work".into(), live_drive: "b!own".into(), quota: quota(9), ..account(SignInState::SignedIn, AllFilesConsent::Given) };
    let seen = derive(&changed, &own);
    assert_eq!((seen.label, seen.live_drive, seen.quota), (own.label, own.live_drive, own.quota));
}
