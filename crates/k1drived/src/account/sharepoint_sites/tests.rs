use super::*;

/// A personal account and a Google Drive have no libraries; a work account finds them once it
/// has the consent, and is told to give it before.
#[test]
fn sites_are_found_only_with_the_consent_and_only_for_a_onedrive_account() {
    assert_eq!(find_sites_refusal(true, LibrariesConsent::Given), None);
    assert_eq!(find_sites_refusal(true, LibrariesConsent::NotGiven), Some(NOT_ALLOWED));
    assert_eq!(find_sites_refusal(true, LibrariesConsent::NotKnown), Some(NOT_KNOWN), "nobody is told to allow what may be allowed");
    assert_eq!(find_sites_refusal(true, LibrariesConsent::Unavailable), Some(NO_LIBRARIES_HERE), "a personal account");
    for consent in [LibrariesConsent::Given, LibrariesConsent::NotGiven, LibrariesConsent::Unavailable, LibrariesConsent::NotKnown] {
        assert_eq!(find_sites_refusal(false, consent), Some(NO_LIBRARIES_HERE), "a Google Drive: {consent:?}");
    }
}
