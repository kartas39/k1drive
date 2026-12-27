use k1drive_onedrive::sign_in::{ACCESS_SCOPES as MICROSOFT, ALL_FILES_SCOPES, LIBRARIES_READ_WRITE_SCOPES, LIBRARIES_SCOPES, SCOPES};

use super::*;

#[test]
fn the_libraries_consent_stands_by_the_service_the_kind_the_mode_and_the_grant() {
    let organization = Some(AccountKind::Organization);
    let google = &k1drive_google_drive::sign_in::ACCESS_SCOPES;
    let cases = [
        (google, organization, Mode::ReadWrite, "", LibrariesConsent::Unavailable),
        (google, None, Mode::ReadOnly, "", LibrariesConsent::Unavailable),
        (&MICROSOFT, Some(AccountKind::Personal), Mode::ReadOnly, LIBRARIES_SCOPES, LibrariesConsent::Unavailable),
        (&MICROSOFT, None, Mode::ReadOnly, LIBRARIES_SCOPES, LibrariesConsent::NotKnown),
        (&MICROSOFT, organization, Mode::ReadOnly, SCOPES, LibrariesConsent::NotGiven),
        // A consent of before libraries: all files, and no sites.
        (&MICROSOFT, organization, Mode::ReadOnly, ALL_FILES_SCOPES, LibrariesConsent::NotGiven),
        (&MICROSOFT, organization, Mode::ReadOnly, LIBRARIES_SCOPES, LibrariesConsent::Given),
        (&MICROSOFT, organization, Mode::ReadWrite, LIBRARIES_READ_WRITE_SCOPES, LibrariesConsent::Given),
        // The sites, and all files of the other mode only: after a switch of the mode.
        (&MICROSOFT, organization, Mode::ReadWrite, "Files.Read.All Files.ReadWrite Sites.Read.All User.Read", LibrariesConsent::NotGiven),
        (&MICROSOFT, organization, Mode::ReadOnly, LIBRARIES_READ_WRITE_SCOPES, LibrariesConsent::NotGiven),
    ];
    for (scopes, kind, mode, granted, consent) in cases {
        assert_eq!(decide_libraries_consent(scopes, kind, mode, granted), consent, "{kind:?} {mode:?} {granted:?}");
    }
    let words = [LibrariesConsent::Unavailable, LibrariesConsent::NotGiven, LibrariesConsent::Given, LibrariesConsent::NotKnown].map(LibrariesConsent::as_str);
    assert_eq!(words, ["unavailable", "not-given", "given", ""]);
}
