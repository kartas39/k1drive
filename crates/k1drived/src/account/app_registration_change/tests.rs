use super::*;

fn config_with(drive: Option<&str>) -> (Config, AccountId) {
    let id = AccountId::new("3f9a1c0e5b7d");
    let mut account = AccountConfig::new(id.clone(), "ann@contoso.com");
    account.drive_id = drive.and_then(DriveId::new);
    (Config { accounts: vec![account], ..Config::default() }, id)
}

/// The sign-in of the person P1 that reaches `drive`.
fn of_drive(drive: &str) -> attempt::Identity {
    attempt::Identity { drive: DriveId::new(drive), person: Some("P1".into()), email: None }
}

#[test]
fn the_accounts_own_drive_is_taken() {
    let (config, id) = config_with(Some("D1"));
    assert_eq!(registration_change_refusal(&config, &id, &of_drive("D1"), "ann@contoso.com"), None);
}

#[test]
fn another_drive_is_another_cloud() {
    let (config, id) = config_with(Some("D1"));
    assert_eq!(
        registration_change_refusal(&config, &id, &of_drive("D2"), "ann@contoso.com"),
        Some(AppRegistrationFailure::OtherCloud { who: "ann@contoso.com".into() })
    );
}

#[test]
fn no_drive_recorded_has_nothing_to_compare_with() {
    let (config, id) = config_with(None);
    assert_eq!(registration_change_refusal(&config, &id, &of_drive("D1"), "x"), Some(AppRegistrationFailure::DriveNotKnown));
}

#[test]
fn a_removed_account_takes_nothing() {
    let (config, _) = config_with(Some("D1"));
    let gone = AccountId::new("000000000000");
    assert_eq!(registration_change_refusal(&config, &gone, &of_drive("D1"), "x"), Some(AppRegistrationFailure::Removed));
}
